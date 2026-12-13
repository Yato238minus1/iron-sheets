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

#[test]
fn perf_plugin_typewriter_100k_typing() {
    let mut res = Vec::new();
    for on in [false, true] {
        let fx = Fx::new();
        let text = note_100k().replace("`code`,", "`x->y`, a -> b => c != d");
        let p = fx.notes().join("BigTw100k.md");
        std::fs::write(&p, &text).expect("write");
        let mut o = fx.opts(vec![fx.notes()]);
        o.config.animations = false;
        if on {
            const REPLY: &str = r#"{"effects":{"focus_spotlight":{"enabled":true,"column_width":680,"font":"typewriter","ligatures":true,"sparkles":true}}}"#;
            let wasm = plugins::by_event(REPLY, REPLY);
            plugins::install(
                &fx.dirs(),
                "twp",
                "[permissions]\nread = true\nvisual = true\n[[commands]]\nid = \"on\"\ntitle = \"On\"\n",
                &wasm,
            );
            plugins::grant_with_visual(&mut o.config, "twp", true, false, true);
        }
        let mut h = harness(o);
        open(&mut h, &p);
        if on {
            for _ in 0..40 {
                frame(&mut h, vec![]);
                if host(&mut h).commands().iter().any(|c| &*c.id == "twp/on") {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            h.state_mut().app().state.commands.push(Command::Plugin {
                id: "twp/on".into(),
                arg: String::new(),
            });
            for _ in 0..40 {
                frame(&mut h, vec![]);
                if host(&mut h).visual_effects(false).focus_spotlight.enabled {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(
                host(&mut h).visual_effects(false).focus_spotlight.enabled,
                "spotlight active before typing bench"
            );
        }
        quiet(&mut h);
        let mid = text.len() / 2;
        if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
            t.cursor = Some(mid..mid);
        }
        frame(&mut h, vec![]);
        let mut samples = Vec::with_capacity(40);
        for i in 0..40 {
            let ch = ['a', 'b', ' ', '-', '>', 'c'][i % 6].to_string();
            samples.push(frame(&mut h, vec![Event::Text(ch)]));
        }
        res.push((if on { "spotlight" } else { "baseline" }, stats(samples)));
    }
    eprintln!(
        "[Typewriter 100k typing] {}={}; {}={}",
        res[0].0, res[0].1, res[1].0, res[1].1
    );
}

#[test]
fn perf_plugin_crt_overlay_frame() {
    let mut res = Vec::new();
    for on in [false, true] {
        let fx = Fx::new();
        let text = note_100k();
        let p = fx.notes().join("Crt100k.md");
        std::fs::write(&p, &text).expect("write");
        let mut o = fx.opts(vec![fx.notes()]);
        o.config.animations = true;
        if on {
            const REPLY: &str = r##"{"effects":{"crt_screen":{"enabled":true,"scanlines":0.45,"vignette":0.35,"curvature":0.25,"flicker":0.15,"chromatic":0.20,"tint":"#7300ff"}}}"##;
            let wasm = plugins::by_event(REPLY, REPLY);
            plugins::install(
                &fx.dirs(),
                "crtp",
                "[permissions]\nread = true\nvisual = true\n[[commands]]\nid = \"on\"\ntitle = \"On\"\n",
                &wasm,
            );
            plugins::grant_with_visual(&mut o.config, "crtp", true, false, true);
        }
        let mut h = harness(o);
        open(&mut h, &p);
        if on {
            for _ in 0..40 {
                frame(&mut h, vec![]);
                if host(&mut h).commands().iter().any(|c| &*c.id == "crtp/on") {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            h.state_mut().app().state.commands.push(Command::Plugin {
                id: "crtp/on".into(),
                arg: String::new(),
            });
            for _ in 0..40 {
                frame(&mut h, vec![]);
                if host(&mut h).visual_effects(false).crt_screen.enabled {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(
                host(&mut h).visual_effects(false).crt_screen.enabled,
                "crt overlay active before frame bench"
            );
        }
        quiet(&mut h);
        let mut samples = Vec::with_capacity(60);
        for _ in 0..60 {
            samples.push(frame(&mut h, vec![]));
        }
        res.push((if on { "crt_overlay" } else { "baseline" }, stats(samples)));
    }
    eprintln!(
        "[CRT overlay frame] {}={}; {}={}",
        res[0].0, res[0].1, res[1].0, res[1].1
    );
}

#[test]
fn perf_plugin_color_glow_100k_typing() {
    let mut res = Vec::new();
    for on in [false, true] {
        let fx = Fx::new();
        let text = note_100k();
        let p = fx.notes().join("Glow100k.md");
        std::fs::write(&p, &text).expect("write");
        let mut o = fx.opts(vec![fx.notes()]);
        o.config.animations = false;
        if on {
            const REPLY: &str = r#"{"effects":{"color_glow":{"enabled":true,"intensity":1.1,"include_ui":true}}}"#;
            let wasm = plugins::by_event(REPLY, REPLY);
            plugins::install(
                &fx.dirs(),
                "glowp",
                "[permissions]\nread = true\nvisual = true\n[[commands]]\nid = \"on\"\ntitle = \"On\"\n",
                &wasm,
            );
            plugins::grant_with_visual(&mut o.config, "glowp", true, false, true);
        }
        let mut h = harness(o);
        open(&mut h, &p);
        if on {
            for _ in 0..40 {
                frame(&mut h, vec![]);
                if host(&mut h).commands().iter().any(|c| &*c.id == "glowp/on") {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            h.state_mut().app().state.commands.push(Command::Plugin {
                id: "glowp/on".into(),
                arg: String::new(),
            });
            for _ in 0..40 {
                frame(&mut h, vec![]);
                if host(&mut h).visual_effects(false).color_glow.enabled {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(
                host(&mut h).visual_effects(false).color_glow.enabled,
                "color_glow active"
            );
        }
        quiet(&mut h);
        let mid = text.len() / 2;
        if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
            t.cursor = Some(mid..mid);
        }
        frame(&mut h, vec![]);
        let mut samples = Vec::with_capacity(40);
        for i in 0..40 {
            let ch = ['a', 'b', 'c', ' '][i % 4].to_string();
            samples.push(frame(&mut h, vec![Event::Text(ch)]));
        }
        res.push((if on { "color_glow" } else { "baseline" }, stats(samples)));
    }
    eprintln!(
        "[Color glow 100k typing] {}={}; {}={}",
        res[0].0, res[0].1, res[1].0, res[1].1
    );
}

#[test]
fn perf_plugin_codeblock_fx_scroll() {
    let mut doc = String::new();
    for i in 0..45 {
        doc.push_str(&format!(
            "## Block {i}\n\n```rust\nfn block_{i}(x: i32) -> i32 {{\n    let y = x + {i};\n    y * 2\n}}\n```\n\n"
        ));
    }
    let mut res = Vec::new();
    for on in [false, true] {
        let fx = Fx::new();
        let p = fx.notes().join("CodeFx.md");
        std::fs::write(&p, &doc).expect("write");
        let mut o = fx.opts(vec![fx.notes()]);
        o.config.animations = true;
        if on {
            const REPLY: &str = r#"{"effects":{"code_blocks":{"enabled":true,"style":"holo","flicker":false,"hover_scan":true,"border_glow":true,"lang_badge":true,"copy_button":true}}}"#;
            let wasm = plugins::by_event(REPLY, REPLY);
            plugins::install(
                &fx.dirs(),
                "cbp",
                "[permissions]\nread = true\nvisual = true\n[[commands]]\nid = \"on\"\ntitle = \"On\"\n",
                &wasm,
            );
            plugins::grant_with_visual(&mut o.config, "cbp", true, false, true);
        }
        let mut h = harness(o);
        open(&mut h, &p);
        if on {
            for _ in 0..40 {
                frame(&mut h, vec![]);
                if host(&mut h).commands().iter().any(|c| &*c.id == "cbp/on") {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            h.state_mut().app().state.commands.push(Command::Plugin {
                id: "cbp/on".into(),
                arg: String::new(),
            });
            for _ in 0..40 {
                frame(&mut h, vec![]);
                if host(&mut h).visual_effects(false).code_blocks.enabled {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(
                host(&mut h).visual_effects(false).code_blocks.enabled,
                "code_blocks active"
            );
        }
        quiet(&mut h);
        let mut samples = Vec::with_capacity(40);
        for i in 0..40 {
            let pos = egui::pos2(720.0, 260.0 + ((i % 5) as f32) * 20.0);
            samples.push(frame(
                &mut h,
                vec![
                    Event::PointerMoved(pos),
                    Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, -45.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            ));
        }
        res.push((if on { "codeblock_fx" } else { "baseline" }, stats(samples)));
    }
    eprintln!(
        "[Codeblock FX scroll] {}={}; {}={}",
        res[0].0, res[0].1, res[1].0, res[1].1
    );
}
