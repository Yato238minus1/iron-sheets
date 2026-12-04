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
