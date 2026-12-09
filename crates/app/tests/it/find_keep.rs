use crate::common::*;
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::state::AppState;
use iron_sheets_core::config::ViewMode;
use std::path::PathBuf;
use std::time::Duration;

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn note() -> String {
    let mut t = String::from("# Top needle\n\n");
    for i in 0..150 {
        t.push_str(&format!("Filler paragraph {i}.\n\n"));
    }
    t.push_str("Middle needle here.\n\n");
    for i in 0..150 {
        t.push_str(&format!("More filler {i}.\n\n"));
    }
    t.push_str("Last needle.\n");
    t
}

fn open_with(
    fx: &Fx,
    view: ViewMode,
    config: impl FnOnce(&mut iron_sheets_core::config::AppConfig),
) -> (H, PathBuf) {
    let path = fx.notes().join("N.md");
    std::fs::write(&path, note()).expect("write note");
    let mut o = fx.opts(vec![fx.notes()]);
    config(&mut o.config);
    let mut h = harness(o);
    st(&mut h).indexer.wait_idle(Duration::from_secs(10));
    st(&mut h).commands.push(Command::OpenPath {
        path: path.clone(),
        new_tab: false,
        line: None,
    });
    st(&mut h).commands.push(Command::SetViewMode(view));
    settle(&mut h);
    (h, path)
}

fn open(fx: &Fx, view: ViewMode) -> (H, PathBuf) {
    open_with(fx, view, |_| {})
}

fn find_bar(h: &mut H) {
    st(h).commands.push(Command::FindInNote);
    settle(h);
}

fn type_query(h: &mut H, q: &str) {
    h.get_by_label("Find in note").type_text(q);
    for _ in 0..10 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    settle(h);
}

fn label(h: &H, l: &str) -> bool {
    h.query_by_label(l).is_some()
}

fn byte_of(path: &std::path::Path, h: &mut H, what: &str) -> usize {
    st(h)
        .docs
        .get(path)
        .expect("doc")
        .text
        .find(what)
        .expect("text")
}

#[test]
fn enter_steps_through_the_matches_in_every_view_mode() {
    for view in [
        ViewMode::Source,
        ViewMode::Live,
        ViewMode::Split,
        ViewMode::Preview,
    ] {
        let fx = Fx::new();
        let (mut h, _) = open(&fx, view);
        find_bar(&mut h);
        type_query(&mut h, "needle");
        assert!(label(&h, "1/3"), "{view:?}: first match");
        for want in ["2/3", "3/3", "1/3"] {
            h.key_press(Key::Enter);
            settle(&mut h);
            assert!(label(&h, want), "{view:?}: Enter goes to {want}");
        }
        h.key_press_modifiers(Modifiers::SHIFT, Key::Enter);
        settle(&mut h);
        assert!(label(&h, "3/3"), "{view:?}: Shift+Enter goes back");
        h.key_press_modifiers(Modifiers::SHIFT, Key::Enter);
        settle(&mut h);
        assert!(label(&h, "2/3"), "{view:?}: Shift+Enter again");
        shot(&mut h, &format!("find_enter_{view:?}"));
    }
}

#[derive(Clone, Copy, Debug)]
enum Nav {
    Enter,
    NextButton,
    F3,
    Typing,
}

#[derive(Clone, Copy, Debug)]
enum Close {
    Escape,
    Button,
}

#[test]
fn closing_find_keeps_the_caret_and_scroll_at_the_current_match() {
    for view in [ViewMode::Source, ViewMode::Live, ViewMode::Split] {
        for (nav, close) in [
            (Nav::Enter, Close::Escape),
            (Nav::NextButton, Close::Escape),
            (Nav::F3, Close::Button),
            (Nav::Typing, Close::Escape),
            (Nav::Typing, Close::Button),
        ] {
            let what = format!("{view:?} {nav:?} {close:?}");
            let fx = Fx::new();
            let (mut h, path) = open(&fx, view);
            find_bar(&mut h);
            match nav {
                Nav::Typing => type_query(&mut h, "Last needle"),
                _ => {
                    type_query(&mut h, "needle");
                    for _ in 0..2 {
                        match nav {
                            Nav::Enter => h.key_press(Key::Enter),
                            Nav::F3 => h.key_press(Key::F3),
                            _ => h.get_by_label("Next").click(),
                        }
                        settle(&mut h);
                    }
                    assert!(label(&h, "3/3"), "{what}");
                }
            }
            let last = byte_of(&path, &mut h, "Last needle")
                + if matches!(nav, Nav::Typing) { 0 } else { 5 };
            let at_match = st(&mut h)
                .tabs
                .active_tab()
                .expect("tab")
                .editor_scroll
                .offset;
            assert!(at_match > 500.0, "{what}: scrolled to the last match");
            match close {
                Close::Escape => h.key_press(Key::Escape),
                Close::Button => h.get_by_label("Close").click(),
            }
            settle(&mut h);
            assert!(!label(&h, "Find in note"), "{what}: closed");
            let tab = st(&mut h).tabs.active_tab().expect("tab");
            assert_eq!(
                tab.cursor.clone().map(|c| c.start),
                Some(last),
                "{what}: the caret stays at the match"
            );
            let after = tab.editor_scroll.offset;
            assert!(
                (after - at_match).abs() < 150.0,
                "{what}: the scroll stays, {at_match} -> {after}"
            );
            shot(&mut h, &format!("find_closed_{view:?}_{nav:?}_{close:?}"));
        }
    }
}

#[test]
fn closing_find_in_the_preview_keeps_its_scroll() {
    let fx = Fx::new();
    let (mut h, _) = open(&fx, ViewMode::Preview);
    find_bar(&mut h);
    type_query(&mut h, "needle");
    h.key_press(Key::Enter);
    settle(&mut h);
    h.key_press(Key::Enter);
    settle(&mut h);
    assert!(label(&h, "3/3"));
    let at_match = st(&mut h)
        .tabs
        .active_tab()
        .expect("tab")
        .preview_scroll
        .offset;
    assert!(at_match > 500.0, "scrolled to the last match");
    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(!label(&h, "Find in note"));
    let after = st(&mut h)
        .tabs
        .active_tab()
        .expect("tab")
        .preview_scroll
        .offset;
    assert!(
        (after - at_match).abs() < 50.0,
        "the preview stays, {at_match} -> {after}"
    );
}

fn regex_on(h: &mut H) -> bool {
    type_query(h, "(");
    let bad = label(h, "bad regex");
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.key_press(Key::Backspace);
    settle(h);
    bad
}

#[test]
fn the_find_regex_toggle_survives_closing_and_restarts() {
    let fx = Fx::new();
    let (mut h, _) = open(&fx, ViewMode::Source);
    find_bar(&mut h);
    assert!(!regex_on(&mut h), "off by default");
    h.get_by_label("Regular expression").click();
    settle(&mut h);
    assert!(st(&mut h).config.find_regex, "the toggle is saved");
    h.key_press(Key::Escape);
    settle(&mut h);
    find_bar(&mut h);
    assert!(regex_on(&mut h), "still on after reopening");
    drop(h);
    let fx2 = Fx::new();
    let (mut h, _) = open_with(&fx2, ViewMode::Source, |c| c.find_regex = true);
    find_bar(&mut h);
    assert!(regex_on(&mut h), "on after a restart");
    shot(&mut h, "find_regex_restored");
}

#[test]
fn the_workspace_search_regex_toggle_is_saved() {
    let fx = Fx::new();
    let (mut h, _) = open(&fx, ViewMode::Source);
    st(&mut h).commands.push(Command::SetSidebarView(
        iron_sheets::state::SidebarView::Search,
    ));
    settle(&mut h);
    h.get_by_label("Regular expression").click();
    settle(&mut h);
    assert!(st(&mut h).ui.search.regex && st(&mut h).config.search_regex);
    drop(h);
    let fx2 = Fx::new();
    let (mut h, _) = open_with(&fx2, ViewMode::Source, |c| c.search_regex = true);
    st(&mut h).commands.push(Command::SetSidebarView(
        iron_sheets::state::SidebarView::Search,
    ));
    settle(&mut h);
    assert!(st(&mut h).ui.search.regex, "on after a restart");
}
