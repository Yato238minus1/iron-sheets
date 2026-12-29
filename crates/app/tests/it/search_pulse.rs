use crate::common::*;
use egui::Key;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::state::AppState;
use iron_sheets_core::config::ViewMode;
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

const LINE: &str = "Find the **zebracorn** here.";

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn note() -> String {
    let mut t = String::from("# Pulse\n\n");
    for i in 0..60 {
        t.push_str(&format!("Filler paragraph {i}.\n\n"));
    }
    t.push_str(LINE);
    t.push_str("\n\nThe end.\n");
    t
}

fn setup(view: ViewMode, f: impl FnOnce(&mut iron_sheets_core::config::AppConfig)) -> (Fx, H) {
    let fx = Fx::new();
    std::fs::write(fx.notes().join("N.md"), note()).expect("write note");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.default_view = view;
    f(&mut o.config);
    let mut h = harness_dt(o, 1.0 / 60.0);
    h.ctx
        .set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    st(&mut h).indexer.wait_idle(Duration::from_secs(10));
    st(&mut h).commands.push(Command::GlobalSearch {
        query: Some("zebracorn".into()),
    });
    let t = Instant::now();
    while !st(&mut h).ui.search.status_finished() {
        assert!(t.elapsed() < Duration::from_secs(10), "search finishes");
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    settle(&mut h);
    (fx, h)
}

fn open_hit(h: &mut H) {
    let row = format!(
        "{}: {LINE}",
        note().lines().position(|l| l == LINE).unwrap_or(0) + 1
    );
    h.get_by_label(&row).click();
    h.step();
    let t = Instant::now();
    while st(h).is_active_tab_loading() || st(h).tabs.active_tab().is_none_or(|t| t.hit.is_none()) {
        assert!(t.elapsed() < Duration::from_secs(10), "the hit opens");
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn marked(h: &mut H) -> Option<String> {
    let s = st(h);
    let t = s.tabs.active_tab()?;
    let text = &s.docs.get(&t.path)?.text;
    t.hit.as_ref().map(|m| text[m.range.clone()].to_string())
}

fn preview_hits(h: &mut H) -> usize {
    st(h)
        .ui
        .md_preview
        .hits
        .iter()
        .filter(|(_, k)| k == "search-hit")
        .count()
}

fn frames(h: &mut H, n: usize) -> usize {
    (0..n)
        .filter(|_| {
            h.step();
            wants_immediate_repaint(h)
        })
        .count()
}

#[test]
fn a_global_search_hit_pulses_in_the_preview_then_stays_without_repaints() {
    let (_fx, mut h) = setup(ViewMode::Preview, |_| {});
    open_hit(&mut h);
    assert_eq!(marked(&mut h).as_deref(), Some("zebracorn"));
    h.step();
    assert!(
        preview_hits(&mut h) >= 1,
        "the hit is painted in the preview"
    );
    assert!(
        st(&mut h)
            .tabs
            .active_tab()
            .and_then(|t| t.hit.as_ref())
            .is_some_and(|m| m.since.is_some()),
        "the pulse started on the first painted frame"
    );
    for _ in 0..8 {
        h.step();
    }
    shot(&mut h, "search_pulse_preview_mid");
    let busy = frames(&mut h, 40);
    assert!(busy >= 38, "the pulse asks for every frame: {busy}/40");
    frames(&mut h, 10);
    let quiet = frames(&mut h, 30);
    assert_eq!(quiet, 0, "no repaints once the pulse is over");
    assert_eq!(preview_hits(&mut h), 1, "the steady highlight stays");
    shot(&mut h, "search_pulse_preview_rest");
}

#[test]
fn a_global_search_hit_is_marked_in_both_split_panes_and_a_caret_move_clears_it() {
    let (_fx, mut h) = setup(ViewMode::Split, |_| {});
    open_hit(&mut h);
    for _ in 0..8 {
        h.step();
    }
    shot(&mut h, "search_pulse_split_mid");
    assert_eq!(marked(&mut h).as_deref(), Some("zebracorn"));
    assert!(preview_hits(&mut h) >= 1, "the preview marks it too");
    for _ in 0..60 {
        h.step();
    }
    assert_eq!(marked(&mut h).as_deref(), Some("zebracorn"), "still marked");
    shot(&mut h, "search_pulse_split_rest");
    h.key_press(Key::ArrowRight);
    h.step();
    h.step();
    assert_eq!(marked(&mut h), None, "a caret move clears the mark");
    assert_eq!(preview_hits(&mut h), 0);
}

#[test]
fn live_mode_marks_the_hit_and_typing_clears_it() {
    let (_fx, mut h) = setup(ViewMode::Live, |_| {});
    open_hit(&mut h);
    for _ in 0..70 {
        h.step();
    }
    assert_eq!(marked(&mut h).as_deref(), Some("zebracorn"));
    shot(&mut h, "search_pulse_live_rest");
    h.get_by_role(egui::accesskit::Role::MultilineTextInput)
        .type_text("x");
    h.step();
    h.step();
    assert_eq!(marked(&mut h), None, "an edit clears the mark");
}

#[test]
fn with_the_pulse_off_the_hit_is_marked_without_repaints() {
    let (_fx, mut h) = setup(ViewMode::Preview, |c| c.anim_search_hit = false);
    open_hit(&mut h);
    let settling = frames(&mut h, 10);
    let t = Instant::now();
    while st(&mut h).session_dirty_at.is_some() {
        assert!(t.elapsed() < Duration::from_secs(10), "session stored");
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    wait_background_idle(&mut h);
    assert_eq!(preview_hits(&mut h), 1);
    assert_eq!(
        frames(&mut h, 20),
        0,
        "a steady mark needs no frames (scroll settled after {settling})"
    );
}

#[test]
fn find_next_marks_the_match_it_jumps_to() {
    let (fx, mut h) = setup(ViewMode::Source, |_| {});
    let path = fx.notes().join("N.md");
    st(&mut h).commands.push(Command::OpenPath {
        path,
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    st(&mut h).commands.push(Command::FindInNote);
    settle(&mut h);
    h.get_by_label("Find in note").type_text("zebracorn");
    for _ in 0..10 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    h.key_press(Key::F3);
    h.step();
    h.step();
    assert_eq!(marked(&mut h).as_deref(), Some("zebracorn"));
    assert!(wants_immediate_repaint(&h), "the pulse runs");
    shot(&mut h, "search_pulse_find_next");
}
