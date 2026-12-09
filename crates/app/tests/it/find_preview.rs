use crate::common::*;
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;
use std::time::Duration;

type H = Harness<'static, Slot>;

fn note() -> String {
    let mut t = String::from("# Needle notes\n\nThe **needle** is here.\n\n");
    for i in 0..80 {
        t.push_str(&format!("Filler paragraph {i} with nothing to find.\n\n"));
    }
    t.push_str("| a | b |\n|-|-|\n| hay | needle |\n\n```rs\nlet needle = 1;\n```\n");
    t
}

fn open(view: ViewMode) -> (Fx, H) {
    let fx = Fx::new();
    let path = fx.notes().join("N.md");
    std::fs::write(&path, note()).expect("write note");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.ctx
        .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    let st = &mut h.state_mut().app().state;
    st.indexer.wait_idle(Duration::from_secs(10));
    st.commands.push(Command::OpenPath {
        path,
        new_tab: false,
        line: None,
    });
    st.commands.push(Command::SetViewMode(view));
    settle(&mut h);
    h.state_mut().app().state.commands.push(Command::FindInNote);
    settle(&mut h);
    (fx, h)
}

fn find(h: &mut H, q: &str) {
    h.get_by_label("Find in note").type_text(q);
    for _ in 0..10 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    settle(h);
}

fn hits(h: &mut H, kind: &str) -> usize {
    h.state_mut()
        .app()
        .state
        .ui
        .md_preview
        .hits
        .iter()
        .filter(|(_, k)| k == kind)
        .count()
}

fn current_hits(h: &mut H) -> usize {
    hits(h, "find-current")
}

fn preview_offset(h: &mut H) -> f32 {
    let st = &mut h.state_mut().app().state;
    st.tabs.active_tab().expect("tab").preview_scroll.offset
}

#[test]
fn find_in_the_rendered_preview_counts_highlights_and_scrolls() {
    let (_fx, mut h) = open(ViewMode::Preview);
    find(&mut h, "needle");
    shot(&mut h, "find_preview_first");
    assert!(h.query_by_label("1/4").is_some(), "heading, bold, cell, code");
    assert_eq!(current_hits(&mut h), 1, "the current match is painted");
    let top = preview_offset(&mut h);
    h.key_press(Key::Enter);
    settle(&mut h);
    assert!(h.query_by_label("2/4").is_some());
    h.key_press(Key::Enter);
    settle(&mut h);
    assert!(h.query_by_label("3/4").is_some());
    assert!(preview_offset(&mut h) > top + 200.0, "scrolled to the table");
    assert_eq!(current_hits(&mut h), 1, "the table match is on screen");
    shot(&mut h, "find_preview_table");
    h.key_press_modifiers(Modifiers::SHIFT, Key::Enter);
    settle(&mut h);
    assert!(h.query_by_label("2/4").is_some(), "previous");
}

#[test]
fn find_works_in_live_mode_and_highlights_the_split_preview() {
    let (_fx, mut h) = open(ViewMode::Live);
    find(&mut h, "needle");
    shot(&mut h, "find_live");
    assert!(h.query_by_label("1/4").is_some());
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(ViewMode::Split));
    settle(&mut h);
    shot(&mut h, "find_split");
    assert!(hits(&mut h, "find") >= 2, "the split preview marks the matches");
    assert_eq!(current_hits(&mut h), 0, "the editor owns the current match");
}
