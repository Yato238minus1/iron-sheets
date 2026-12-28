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
    open_text(view, &note())
}

fn open_text(view: ViewMode, text: &str) -> (Fx, H) {
    let fx = Fx::new();
    let path = fx.notes().join("N.md");
    std::fs::write(&path, text).expect("write note");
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
    assert!(
        h.query_by_label("1/4").is_some(),
        "heading, bold, cell, code"
    );
    assert_eq!(current_hits(&mut h), 1, "the current match is painted");
    let top = preview_offset(&mut h);
    h.key_press(Key::Enter);
    settle(&mut h);
    assert!(h.query_by_label("2/4").is_some());
    h.key_press(Key::Enter);
    settle(&mut h);
    assert!(h.query_by_label("3/4").is_some());
    assert!(
        preview_offset(&mut h) > top + 200.0,
        "scrolled to the table"
    );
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
    assert!(
        hits(&mut h, "find") >= 2,
        "the split preview marks the matches"
    );
    let current = |h: &mut H| {
        let hits = &h.state_mut().app().state.ui.md_preview.hits;
        let mut cur = hits.iter().filter(|(_, k)| k == "find-current");
        let r = cur.next().expect("the current match is marked").0;
        assert!(cur.next().is_none());
        r
    };
    let first = current(&mut h);
    h.key_press(Key::Enter);
    settle(&mut h);
    shot(&mut h, "def2-find-split-second");
    let second = current(&mut h);
    assert!(second.top() > first.bottom(), "{first:?} {second:?}");
    assert!((20.0..120.0).contains(&second.width()), "only the word");
    let st = &mut h.state_mut().app().state;
    let p = st.tabs.active_path().expect("path").to_path_buf();
    assert!(st.docs.get_mut(&p).expect("doc").apply_edit(0..0, "ü "));
    h.step();
    assert_eq!(hits(&mut h, "find-current"), 0, "the search is stale");
    settle(&mut h);
    assert!((current(&mut h).width() - second.width()).abs() < 0.5);
}

#[test]
fn find_scrolls_a_hit_deep_inside_a_long_table_into_view() {
    let mut t = String::from("# Long table\n\n| n | v |\n|-|-|\n");
    for i in 0..200 {
        let v = if i == 170 { "needle" } else { "hay" };
        t.push_str(&format!("| {i} | {v} |\n"));
    }
    let (_fx, mut h) = open_text(ViewMode::Preview, &t);
    find(&mut h, "needle");
    settle(&mut h);
    assert!(h.query_by_label("1/1").is_some());
    assert_eq!(current_hits(&mut h), 1, "the table cell match is on screen");
    shot(&mut h, "r2-find-deep-table");
}

#[test]
fn a_long_table_paints_its_visible_rows_and_finds_in_all_of_them() {
    let mut t = String::from("# Long table\n\n| n | v |\n|-|-|\n");
    for i in 0..600 {
        let v = if i % 250 == 20 { "needle" } else { "hay" };
        t.push_str(&format!("| [[Row {i}]] | {v} |\n"));
    }
    let (_fx, mut h) = open_text(ViewMode::Preview, &t);
    let links = |h: &mut H| {
        let hits = &h.state_mut().app().state.ui.md_preview.hits;
        let links = hits.iter().filter(|(_, k)| k.starts_with("link:"));
        links.map(|(_, k)| k.clone()).collect::<Vec<_>>()
    };
    h.key_press(Key::Escape);
    settle(&mut h);
    let top = links(&mut h);
    assert!(top[0].contains("Row 0") && top.len() < 60, "{top:?}");
    let tab = h.state_mut().app().state.tabs.active_tab_mut();
    tab.expect("tab").preview_scroll.force = Some(9_000.0);
    settle(&mut h);
    let mid = links(&mut h);
    assert!(mid.len() < 60 && !mid[1].contains("Row 1 "), "{mid:?}");
    shot(&mut h, "long_table_middle");
    h.state_mut().app().state.commands.push(Command::FindInNote);
    settle(&mut h);
    find(&mut h, "needle");
    for k in 1..=3 {
        assert!(h.query_by_label(&format!("{k}/3")).is_some());
        assert_eq!(current_hits(&mut h), 1, "match {k} is on screen");
        h.key_press(Key::Enter);
        settle(&mut h);
    }
    assert!(h.query_by_label("1/3").is_some());
}

#[test]
fn a_long_table_keeps_its_header_on_screen_while_scrolled() {
    let mut t = String::from("# Long table\n\n| num | value |\n|-|-|\n");
    for i in 0..2000 {
        t.push_str(&format!("| {i} | row {i} |\n"));
    }
    let (_fx, mut h) = open_text(ViewMode::Preview, &t);
    h.state_mut()
        .app()
        .state
        .tabs
        .active_tab_mut()
        .expect("tab")
        .preview_scroll
        .force = Some(20_000.0);
    settle(&mut h);
    let t0 = std::time::Instant::now();
    for k in 0..60 {
        h.state_mut()
            .app()
            .state
            .tabs
            .active_tab_mut()
            .expect("tab")
            .preview_scroll
            .force = Some(20_000.0 + k as f32 * 7.0);
        h.step();
    }
    eprintln!(
        "long table frame: {:.3} ms",
        t0.elapsed().as_secs_f64() * 1000.0 / 60.0
    );
    shot(&mut h, "r2-sticky-table-header");
    let sticky = h
        .state_mut()
        .app()
        .state
        .ui
        .md_preview
        .hits
        .iter()
        .find(|(_, k)| k == "table-sticky-header")
        .map(|(r, _)| *r);
    assert!(sticky.is_some(), "the header row is painted at the top");
}
