use crate::common::*;
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;
use std::time::Duration;

type H = egui_kittest::Harness<'static, Slot>;

struct Seen {
    rows: usize,
    visible: usize,
    blank: usize,
    height: f32,
}

fn code_on_screen(h: &H) -> Option<Seen> {
    h.output().shapes.iter().find_map(|s| {
        let egui::Shape::Text(t) = &s.shape else {
            return None;
        };
        let g = &t.galley;
        if g.rows.len() < 500 {
            return None;
        }
        let inside = |r: &&egui::epaint::text::PlacedRow| {
            let y = t.pos.y + r.pos.y;
            y < s.clip_rect.max.y && y + r.size.y > s.clip_rect.min.y && !r.glyphs.is_empty()
        };
        let blank = |r: &&egui::epaint::text::PlacedRow| r.visuals.mesh.is_empty();
        Some(Seen {
            rows: g.rows.iter().filter(blank).count(),
            visible: g.rows.iter().filter(inside).count(),
            blank: g.rows.iter().filter(inside).filter(blank).count(),
            height: g.size().y,
        })
    })
}

fn note(lang: &str, lines: usize) -> String {
    let mut s = format!("# Code\n\nSome text.\n\n```{lang}\n");
    for i in 0..lines {
        s.push_str(&format!("let value_{i} = f(\"t\", {i}); // {i}\n"));
    }
    s + "```\n\nAfter the code.\n"
}

#[test]
fn a_long_code_block_fills_up_outside_the_view_and_never_shows_an_empty_line() {
    for (lang, lines) in [("", 6000), ("rust", 1500)] {
        let fx = Fx::new();
        let path = fx.notes().join("Code.md");
        std::fs::write(&path, note(lang, lines)).expect("write");
        let mut o = fx.opts(vec![fx.notes()]);
        o.config.default_view = ViewMode::Preview;
        o.config.ligatures_in_code = true;
        let mut h = harness(o);
        settle(&mut h);
        h.state_mut().app().state.commands.push(Command::OpenPath {
            path,
            new_tab: true,
            line: None,
        });
        let (mut heights, mut waiting) = (Vec::new(), 0);
        for k in 0..400 {
            if k == 12 || k == 14 {
                let to = if k == 12 { 0.7 } else { 0.3 };
                let tab = h.state_mut().app().state.tabs.active_tab_mut();
                let scroll = &mut tab.expect("tab").preview_scroll;
                scroll.force = Some(scroll.content_h * to);
            }
            h.step();
            if let Some(seen) = code_on_screen(&h) {
                assert!(seen.visible > 10, "{lang:?} frame {k}");
                assert_eq!(seen.blank, 0, "{lang:?} frame {k}");
                heights.push(seen.height);
                waiting += usize::from(seen.rows > 0);
            }
            if k > 60 {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        assert!(waiting > 0, "{lang:?}: not all lines in the first frame");
        heights.dedup();
        assert_eq!(heights.len(), 1, "{lang:?}: the page never jumps");
        wait_background_idle(&mut h);
        let seen = code_on_screen(&h).expect("code");
        assert_eq!(seen.rows, 0, "{lang:?}: every line is there at the end");
        shot(&mut h, &format!("long_code_{lang}"));
    }
}
