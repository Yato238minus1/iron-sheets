use crate::common::*;
use crate::general::{frame, note_100k, open, quiet, stats};
use egui::Event;
use iron_sheets::command::Command;
use iron_sheets::larp::gl_renderer::build_gpu_upload;
use iron_sheets_app_core::larp::galaxy::build_galaxy;
use iron_sheets_core::config::ViewMode;
use std::time::{Duration, Instant};

#[test]
fn perf_galaxy_build_and_frames_2000_notes() {
    let fx = Fx::new();
    let many = fx.notes().join("galaxy");
    std::fs::create_dir_all(&many).expect("mkdir");
    for i in 0..2000usize {
        let a = (i + 1) % 2000;
        let b = (i + 7) % 2000;
        let c = (i * 31 + 13) % 2000;
        std::fs::write(
            many.join(format!("Star_{i:04}.md")),
            format!("# Star {i}\n\n[[Star_{a:04}]] [[Star_{b:04}]] [[Star_{c:04}]]\n"),
        )
        .expect("write");
    }
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.module_larp = true;
    let mut h = harness(o);
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(30));

    let t_build = Instant::now();
    let g = {
        let ix = h.state_mut().app().state.indexer.index();
        let ix = ix.read();
        build_galaxy(&ix)
    };
    let build_ms = t_build.elapsed().as_secs_f64() * 1e3;
    assert!(g.nodes.len() >= 2000);
    assert!(g.edges.len() >= 5000);

    h.state_mut().app().state.commands.push(Command::OpenGalaxy);
    let t_wait = Instant::now();
    loop {
        frame(&mut h, vec![]);
        let st = &h.state_mut().app().state;
        if st.ui.galaxy.builder.latest.is_some() && !st.ui.galaxy.builder.in_flight {
            break;
        }
        assert!(t_wait.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(5));
    }
    for _ in 0..10 {
        frame(&mut h, vec![]);
    }

    let mut cpu_frames = Vec::with_capacity(120);
    for i in 0..120 {
        h.state_mut().app().state.ui.galaxy.camera.orbit(2.5, 0.4);
        let events = vec![Event::PointerMoved(egui::pos2(
            320.0 + ((i % 40) as f32) * 8.0,
            260.0 + ((i % 25) as f32) * 6.0,
        ))];
        cpu_frames.push(frame(&mut h, events));
    }

    h.state_mut().app().state.ui.has_gl = true;
    let mut gpu_prep_frames = Vec::with_capacity(120);
    for i in 0..120 {
        h.state_mut().app().state.ui.galaxy.camera.orbit(2.5, 0.4);
        let events = vec![Event::PointerMoved(egui::pos2(
            320.0 + ((i % 40) as f32) * 8.0,
            260.0 + ((i % 25) as f32) * 6.0,
        ))];
        gpu_prep_frames.push(frame(&mut h, events));
    }
    h.state_mut().app().state.ui.has_gl = false;

    let t_up = Instant::now();
    let up = build_gpu_upload(&g, Some(0), Some(1), "");
    let upload_ms = t_up.elapsed().as_secs_f64() * 1e3;
    std::hint::black_box(up);

    let mut pick_us = Vec::with_capacity(200);
    let st = &h.state_mut().app().state;
    let cam = st.ui.galaxy.camera;
    let graph = st.ui.galaxy.builder.latest.as_ref().expect("graph");
    for i in 0..200 {
        let t_p = Instant::now();
        std::hint::black_box(cam.pick_star(
            graph,
            i as f32 * 0.016,
            0.0,
            1100.0 / 720.0,
            [1100.0, 720.0],
            [550.0, 360.0],
            14.0,
        ));
        pick_us.push(t_p.elapsed().as_secs_f64() * 1e6);
    }
    pick_us.sort_by(|a, b| a.total_cmp(b));

    eprintln!(
        "galaxy 2000 notes ({} edges, {} systems): build {:.2} ms; gpu-prep frames {}; gpu-upload {:.2} ms; cpu-fallback frames {}; pick_star median {:.1} us, max {:.1} us",
        g.edges.len(),
        g.solar_systems.len(),
        build_ms,
        stats(gpu_prep_frames),
        upload_ms,
        stats(cpu_frames),
        pick_us[pick_us.len() / 2],
        pick_us[pick_us.len() - 1]
    );

    h.state_mut().app().state.config.larp_galaxy_solar_systems = true;
    h.state_mut().app().state.ui.galaxy.solar_mix = 1.0;
    let mut solar_cpu = Vec::with_capacity(60);
    for i in 0..60 {
        h.state_mut().app().state.ui.galaxy.camera.orbit(2.5, 0.4);
        let events = vec![Event::PointerMoved(egui::pos2(
            320.0 + ((i % 40) as f32) * 8.0,
            260.0 + ((i % 25) as f32) * 6.0,
        ))];
        solar_cpu.push(frame(&mut h, events));
    }
    h.state_mut().app().state.ui.has_gl = true;
    let mut solar_gpu = Vec::with_capacity(60);
    for i in 0..60 {
        h.state_mut().app().state.ui.galaxy.camera.orbit(2.5, 0.4);
        let events = vec![Event::PointerMoved(egui::pos2(
            320.0 + ((i % 40) as f32) * 8.0,
            260.0 + ((i % 25) as f32) * 6.0,
        ))];
        solar_gpu.push(frame(&mut h, events));
    }
    h.state_mut().app().state.ui.has_gl = false;
    eprintln!(
        "solar systems 2000 notes ({} systems): gpu-prep frames {}; cpu-fallback frames {}",
        g.solar_systems.len(),
        stats(solar_gpu),
        stats(solar_cpu)
    );
}

#[test]
fn perf_editor_typing_larp_off_vs_on() {
    for on in [false, true, false, true] {
        let fx = Fx::new();
        let text = note_100k();
        let p = fx.notes().join("Big100k.md");
        std::fs::write(&p, &text).expect("write");
        let mut o = fx.opts(vec![fx.notes()]);
        o.config.module_larp = on;
        let mut h = harness(o);
        h.state_mut()
            .app()
            .state
            .indexer
            .wait_idle(Duration::from_secs(30));
        open(&mut h, &p);
        h.state_mut()
            .app()
            .state
            .commands
            .push(Command::SetViewMode(ViewMode::Source));
        quiet(&mut h);
        let mid = (0..=text.len() / 2)
            .rev()
            .find(|&i| text.is_char_boundary(i) && text[..i].ends_with(' '))
            .unwrap_or(0);
        if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
            t.pending_cursor = Some(mid..mid);
        }
        quiet(&mut h);
        let mut keys = Vec::new();
        for k in 0..60 {
            let c = if k % 6 == 5 { " " } else { "a" };
            keys.push(frame(&mut h, vec![Event::Text(c.to_string())]));
            frame(&mut h, vec![]);
        }
        eprintln!(
            "larp {}: keystroke frame {}",
            if on { "on " } else { "off" },
            stats(keys)
        );
    }
}

#[test]
fn perf_typewriter_mode_100k_typing() {
    for tw in [false, true] {
        let fx = Fx::new();
        let text = note_100k();
        let p = fx.notes().join("BigTw100k.md");
        std::fs::write(&p, &text).expect("write");
        let mut o = fx.opts(vec![fx.notes()]);
        o.config.module_larp = true;
        o.config.larp_typewriter = tw;
        let mut h = harness(o);
        h.state_mut()
            .app()
            .state
            .indexer
            .wait_idle(Duration::from_secs(30));
        open(&mut h, &p);
        h.state_mut()
            .app()
            .state
            .commands
            .push(Command::SetViewMode(ViewMode::Source));
        quiet(&mut h);
        let mid = (0..=text.len() / 2)
            .rev()
            .find(|&i| text.is_char_boundary(i) && text[..i].ends_with(' '))
            .unwrap_or(0);
        if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
            t.pending_cursor = Some(mid..mid);
        }
        quiet(&mut h);
        let mut keys = Vec::new();
        for k in 0..60 {
            let c = if k % 6 == 5 { " " } else { "a" };
            keys.push(frame(&mut h, vec![Event::Text(c.to_string())]));
            frame(&mut h, vec![]);
        }
        eprintln!(
            "typewriter {}: keystroke frame {}",
            if tw { "on " } else { "off" },
            stats(keys)
        );
    }
}

#[test]
fn perf_rose_glow_100k_typing() {
    for theme_id in ["", "rose"] {
        let fx = Fx::new();
        let text = note_100k();
        let p = fx.notes().join("BigRose100k.md");
        std::fs::write(&p, &text).expect("write");
        let mut o = fx.opts(vec![fx.notes()]);
        o.config.theme = iron_sheets_core::config::ThemePref::Dark;
        o.config.theme_file = theme_id.into();
        let mut h = harness(o);
        h.state_mut()
            .app()
            .state
            .indexer
            .wait_idle(Duration::from_secs(30));
        open(&mut h, &p);
        h.state_mut()
            .app()
            .state
            .commands
            .push(Command::SetViewMode(ViewMode::Source));
        quiet(&mut h);
        let mid = (0..=text.len() / 2)
            .rev()
            .find(|&i| text.is_char_boundary(i) && text[..i].ends_with(' '))
            .unwrap_or(0);
        if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
            t.pending_cursor = Some(mid..mid);
        }
        quiet(&mut h);
        let mut keys = Vec::new();
        for k in 0..60 {
            let c = if k % 6 == 5 { " " } else { "a" };
            keys.push(frame(&mut h, vec![Event::Text(c.to_string())]));
            frame(&mut h, vec![]);
        }
        eprintln!(
            "theme {}: keystroke frame {}",
            if theme_id.is_empty() { "default" } else { "rose   " },
            stats(keys)
        );
    }
}
