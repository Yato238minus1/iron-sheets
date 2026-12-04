use crate::common::*;
use crate::general::{frame, note_100k, open, quiet, stats};
use egui::Event;
use iron_sheets::command::Command;
use iron_sheets_app_core::modules::{Module, VLINKS};
use iron_sheets_app_core::vlinks::VLinks;
use iron_sheets_core::config::ViewMode;
use std::time::{Duration, Instant};

type H = egui_kittest::Harness<'static, Slot>;

fn setup(on: bool) -> (Fx, H, String) {
    let fx = Fx::new();
    for name in ["Ideas", "Lorem", "Section", "Paragraph", "quote"] {
        std::fs::write(fx.notes().join(format!("{name}.md")), "x\n").expect("write");
    }
    let many = fx.notes().join("many");
    std::fs::create_dir_all(&many).expect("mkdir");
    for i in 0..2000 {
        std::fs::write(many.join(format!("Filler note {i}.md")), "x\n").expect("write");
    }
    let text = note_100k();
    let p = fx.notes().join("Big100k.md");
    std::fs::write(&p, &text).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.module_vlinks = on;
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
    if on {
        let t = Instant::now();
        while h
            .state_mut()
            .app()
            .state
            .modules
            .get::<VLinks>(VLINKS)
            .is_none_or(|m| m.dict().is_none_or(|d| d.len() < 2000) || m.in_flight() > 0)
        {
            assert!(t.elapsed() < Duration::from_secs(30), "dictionary built");
            frame(&mut h, vec![]);
            std::thread::sleep(Duration::from_millis(5));
        }
        quiet(&mut h);
    }
    (fx, h, text)
}

#[test]
fn perf_typing_100k_vlinks() {
    for on in [false, true, false, true] {
        let (_fx, mut h, text) = setup(on);
        let mid = (0..=text.len() / 2)
            .rev()
            .find(|&i| text.is_char_boundary(i) && text[..i].ends_with(' '))
            .unwrap_or(0);
        if let Some(t) = h.state_mut().app().state.tabs.active_tab_mut() {
            t.pending_cursor = Some(mid..mid);
        }
        quiet(&mut h);
        let mut keys = Vec::new();
        let mut next = Vec::new();
        for k in 0..60 {
            let c = if k % 6 == 5 { " " } else { "a" };
            keys.push(frame(&mut h, vec![Event::Text(c.to_string())]));
            next.push(frame(&mut h, vec![]));
            std::thread::sleep(Duration::from_millis(30));
        }
        eprintln!(
            "virtual links {}: keystroke frame {}; next frame {}",
            if on { "on " } else { "off" },
            stats(keys),
            stats(next)
        );
    }
}

#[test]
fn perf_preview_100k_vlinks() {
    for on in [false, true, false, true] {
        let (_fx, mut h, _text) = setup(on);
        h.state_mut()
            .app()
            .state
            .commands
            .push(Command::SetViewMode(ViewMode::Preview));
        let first = frame(&mut h, vec![]);
        frame(&mut h, vec![]);
        let mut frames = Vec::new();
        let mut y = 0.0;
        loop {
            let st = &mut h.state_mut().app().state;
            let Some(t) = st.tabs.active_tab_mut() else {
                break;
            };
            let total = t.preview_scroll.content_h;
            if y > total {
                break;
            }
            t.preview_scroll.force = Some(y);
            frames.push(frame(&mut h, vec![]));
            y += 600.0;
        }
        let sum: Duration = frames.iter().sum();
        eprintln!(
            "virtual links {} preview: first frame {:.2} ms; scroll through {} pages {:.1} ms total, per page {}",
            if on { "on " } else { "off" },
            first.as_secs_f64() * 1e3,
            frames.len(),
            sum.as_secs_f64() * 1e3,
            stats(frames)
        );
    }
}
