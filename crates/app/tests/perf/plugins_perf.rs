use crate::common::*;
use crate::general::{frame, note_100k, open, quiet, stats};
use egui::Event;
use iron_sheets::command::Command;
use iron_sheets::core::modules::{Module, PLUGINS};
use iron_sheets::core::plugins::PluginHost;
use iron_sheets_core::config::ViewMode;
use std::time::{Duration, Instant};

fn host<'a>(h: &'a mut egui_kittest::Harness<'static, Slot>) -> &'a PluginHost {
    h.state_mut()
        .app()
        .state
        .modules
        .get::<PluginHost>(PLUGINS)
        .expect("plugin host")
}

fn settled(h: &mut egui_kittest::Harness<'static, Slot>) {
    let t = Instant::now();
    while host(h).cached() == 0 || host(h).in_flight() > 0 {
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "decorations answered"
        );
        frame(h, vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn perf_typing_100k_decorate_plugin() {
    for on in [false, true, false, true] {
        let fx = Fx::new();
        let text = note_100k();
        let p = fx.notes().join("Big100k.md");
        std::fs::write(&p, &text).expect("write");
        let mut o = fx.opts(vec![fx.notes()]);
        o.config.module_plugins = on;
        if on {
            plugins::install(&fx.dirs(), "deco", plugins::DECORATE, &plugins::decorate());
            plugins::grant(&mut o.config, "deco", true, false);
        }
        let mut h = harness(o);
        h.state_mut()
            .app()
            .state
            .indexer
            .wait_idle(Duration::from_secs(10));
        open(&mut h, &p);
        h.state_mut()
            .app()
            .state
            .commands
            .push(Command::SetViewMode(ViewMode::Source));
        quiet(&mut h);
        if on {
            settled(&mut h);
        }
        let mid = (0..=text.len() / 2)
            .rev()
            .find(|&i| text.is_char_boundary(i) && text[..i].ends_with(' '))
            .unwrap_or(0);
        if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
            t.pending_cursor = Some(mid..mid);
        }
        quiet(&mut h);
        let cached = if on { host(&mut h).cached() } else { 0 };
        let mut keys = Vec::new();
        let mut next = Vec::new();
        for k in 0..40 {
            let c = if k % 6 == 5 { " " } else { "a" };
            keys.push(frame(&mut h, vec![Event::Text(c.to_string())]));
            next.push(frame(&mut h, vec![]));
            std::thread::sleep(Duration::from_millis(30));
        }
        let asked = if on {
            settled(&mut h);
            host(&mut h).cached() - cached
        } else {
            0
        };
        eprintln!(
            "decorate plugin {}: keystroke frame {}; next frame {}; paragraphs asked again {asked}",
            if on { "on " } else { "off" },
            stats(keys),
            stats(next)
        );
        if on {
            assert!(asked <= 40, "one paragraph per keystroke at most: {asked}");
        }
    }
}

#[test]
fn perf_plugin_galaxy_2000_notes() {
    use iron_sheets::core::plugins::galaxy::build_galaxy;
    use iron_sheets::plugin_visual::galaxy_gl::build_gpu_upload;

    let fx = Fx::new();
    let many = fx.notes().join("galaxy");
    std::fs::create_dir_all(&many).expect("dir");
    for i in 0..2000 {
        let next = (i + 1) % 2000;
        let jump = (i + 37) % 2000;
        let hub = i % 16;
        let body = format!(
            "# Note {i}\n\n#cluster{hub}\n\nLinks: [[N{next}]] [[N{jump}]] [[N{hub}]]\n"
        );
        std::fs::write(many.join(format!("N{i}.md")), body).expect("write");
    }
    const REPLY: &str = r#"{"pane":{"id":"galaxy","title":"Galaxy Graph","galaxy":{"solar_systems":false,"glow":1.0,"show_labels":true,"paused":false}}}"#;
    let wasm = plugins::by_event(REPLY, REPLY);
    plugins::install(
        &fx.dirs(),
        "gal",
        "[permissions]\nread = true\nvisual = true\n[[panes]]\nid = \"galaxy\"\ntitle = \"Galaxy Graph\"\n",
        &wasm,
    );
    let mut o = fx.opts(vec![fx.notes()]);
    plugins::grant_with_visual(&mut o.config, "gal", true, false, true);
    let mut h = harness(o);
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(20));

    let ix_arc = h.state_mut().app().state.indexer.index();
    let t_build = Instant::now();
    let built = {
        let ix = ix_arc.read();
        build_galaxy(&ix)
    };
    let build_ms = t_build.elapsed().as_secs_f64() * 1000.0;
    let t_up = Instant::now();
    let up = build_gpu_upload(&built, Some(0), Some(1), "");
    let up_ms = t_up.elapsed().as_secs_f64() * 1000.0;
    assert!(up.star_count >= 2000);

    for _ in 0..30 {
        frame(&mut h, vec![]);
        if h.state_mut()
            .app()
            .state
            .modules
            .get::<PluginHost>(PLUGINS)
            .is_some_and(|p| p.commands().iter().any(|c| &*c.id == "gal/@pane/galaxy"))
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    h.state_mut().app().state.commands.push(Command::Plugin {
        id: "gal/@pane/galaxy".into(),
        arg: String::new(),
    });
    for _ in 0..80 {
        frame(&mut h, vec![]);
        let st = &h.state_mut().app().state;
        if st.ui.plugin_visual.galaxy.builder.latest.is_some()
            && !st.ui.plugin_visual.galaxy.builder.in_flight
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    let mut gal_frames = Vec::new();
    for _ in 0..30 {
        h.state_mut()
            .app()
            .state
            .ui
            .plugin_visual
            .galaxy
            .camera
            .orbit(2.5, 0.4);
        gal_frames.push(frame(&mut h, vec![]));
    }
    h.state_mut()
        .app()
        .state
        .ui
        .plugin_visual
        .galaxy
        .solar_systems = true;
    let mut solar_frames = Vec::new();
    for _ in 0..30 {
        h.state_mut()
            .app()
            .state
            .ui
            .plugin_visual
            .galaxy
            .camera
            .orbit(2.5, 0.4);
        solar_frames.push(frame(&mut h, vec![]));
    }
    eprintln!(
        "[Galaxy 2000 notes] build={build_ms:.2} ms; gpu_upload={up_ms:.2} ms (stars={} edge_v={}); galaxy={}; solar={}",
        up.star_count,
        up.edge_vertex_count,
        stats(gal_frames),
        stats(solar_frames)
    );
}
