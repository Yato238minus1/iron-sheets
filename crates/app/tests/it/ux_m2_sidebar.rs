use crate::common::*;
use egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::state::{AppState, SidebarView};
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn wait(h: &mut H, what: &str, f: impl Fn(&mut AppState) -> bool) {
    let t = Instant::now();
    loop {
        h.step();
        if f(st(h)) {
            return;
        }
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "timeout waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn editor_focused(h: &mut H) -> bool {
    let id = {
        let s = st(h);
        let t = s.tabs.active_tab().expect("active tab");
        egui::Id::NULL.with(("editor", t.id, t.nav_gen))
    };
    h.ctx.memory(|m| m.has_focus(id))
}

#[test]
fn ctrl_shift_e_focuses_sidebar_and_view_switch_auto_focuses() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes(), fx.journal()]));
    wait(&mut h, "index", |s| s.indexer.index().read().len() >= 8);
    st(&mut h).commands.push(Command::OpenPath {
        path: fx.notes().join("Reading.md"),
        new_tab: true,
        line: None,
    });
    settle(&mut h);
    assert!(editor_focused(&mut h), "editor focused after opening note");

    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::E);
    settle(&mut h);
    assert!(
        !editor_focused(&mut h),
        "Ctrl+Shift+E moved focus out of editor"
    );

    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Outline));
    settle(&mut h);
    assert!(
        h.ctx
            .memory(|m| m.has_focus(egui::Id::NULL.with("outline_keys")))
    );
    shot(&mut h, "m2-outline-focus-ring");

    h.key_press(Key::End);
    settle(&mut h);
    let sel_end = st(&mut h).ui.outline.selected();
    assert!(sel_end.is_some());
    h.key_press(Key::Home);
    settle(&mut h);
    assert_eq!(st(&mut h).ui.outline.selected(), Some(0));

    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(
        editor_focused(&mut h),
        "Esc from Outline returns focus to editor"
    );

    st(&mut h).commands.push(Command::FocusSidebar);
    settle(&mut h);
    assert_eq!(st(&mut h).ui.outline.selected(), Some(0));

    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Links));
    settle(&mut h);
    wait(&mut h, "links for Reading", |s| {
        !s.ui.links.model.is_pending()
    });
    settle(&mut h);
    assert!(
        h.ctx
            .memory(|m| m.has_focus(egui::Id::NULL.with("links_keys")))
    );
    let first = st(&mut h).ui.links.model.step_sel(None, 1);
    assert!(first.is_some());
    assert_eq!(st(&mut h).ui.links.selected(), first);
    shot(&mut h, "m2-links-focus-ring");

    h.key_press(Key::ArrowDown);
    settle(&mut h);
    assert!(st(&mut h).ui.links.selected().is_some());
    let preserved = st(&mut h).ui.links.selected();
    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(
        editor_focused(&mut h),
        "Esc from Links returns focus to editor"
    );
    assert_eq!(
        st(&mut h).ui.links.selected(),
        preserved,
        "selection kept across focus loss"
    );

    st(&mut h).commands.push(Command::OpenPath {
        path: fx.notes().join("Ideas.md"),
        new_tab: true,
        line: None,
    });
    settle(&mut h);
    assert_eq!(st(&mut h).ui.links.selected(), None);
    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Outline));
    settle(&mut h);
    assert_eq!(st(&mut h).ui.outline.selected(), None);
}

#[test]
fn search_panel_clear_button_and_full_keyboard_nav() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes(), fx.journal()]));
    wait(&mut h, "index", |s| s.indexer.index().read().len() >= 8);
    st(&mut h).commands.push(Command::OpenPath {
        path: fx.notes().join("Welcome.md"),
        new_tab: true,
        line: None,
    });
    settle(&mut h);

    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Search));
    settle(&mut h);
    h.event(Event::Text("plan".into()));
    wait(&mut h, "search finished", |s| s.ui.search.status_finished());
    settle(&mut h);
    assert!(!st(&mut h).ui.search.query.is_empty());
    assert!(st(&mut h).ui.search.selected().is_some());
    shot(&mut h, "m2-search-focus-ring");

    h.get_by_label("Clear search").click();
    settle(&mut h);
    assert!(st(&mut h).ui.search.query.is_empty());

    h.event(Event::Text("plan".into()));
    wait(&mut h, "search finished 2", |s| {
        s.ui.search.status_finished()
    });
    settle(&mut h);
    h.key_press(Key::ArrowDown);
    settle(&mut h);
    let after_down = st(&mut h).ui.search.selected();
    h.key_press(Key::End);
    settle(&mut h);
    let at_end = st(&mut h).ui.search.selected();
    assert!(at_end >= after_down);
    h.key_press(Key::Home);
    settle(&mut h);
    assert!(st(&mut h).ui.search.selected() <= after_down);

    h.get_by_label("Search in workspace").click();
    settle(&mut h);
    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(
        st(&mut h).ui.search.query.is_empty(),
        "first Esc clears search query"
    );
    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(editor_focused(&mut h), "second Esc returns focus to editor");
}

#[test]
fn search_enter_during_debounce_runs_now() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes(), fx.journal()]));
    wait(&mut h, "index", |s| s.indexer.index().read().len() >= 8);
    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Search));
    settle(&mut h);
    h.event(Event::Text("plan".into()));
    h.step();
    assert!(st(&mut h).ui.search.is_pending());
    h.key_press(Key::Enter);
    h.step();
    assert!(
        !st(&mut h).ui.search.is_pending(),
        "Enter must start the pending search"
    );
}

#[test]
fn files_panel_initial_focus_and_escape_returns_to_editor() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes(), fx.journal()]));
    wait(&mut h, "index", |s| s.indexer.index().read().len() >= 8);
    st(&mut h).commands.push(Command::OpenPath {
        path: fx.notes().join("Welcome.md"),
        new_tab: true,
        line: None,
    });
    settle(&mut h);
    assert!(editor_focused(&mut h));

    st(&mut h).commands.push(Command::FocusSidebar);
    settle(&mut h);
    assert!(!editor_focused(&mut h), "FocusSidebar focuses tree panel");

    h.key_press(Key::ArrowDown);
    settle(&mut h);
    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(
        editor_focused(&mut h),
        "Esc in FilesPanel returns focus to editor"
    );
}

#[test]
fn search_regex_toggle_finds_patterns_and_shows_bad_ones_inline() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes(), fx.journal()]));
    wait(&mut h, "index", |s| s.indexer.index().read().len() >= 8);
    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Search));
    settle(&mut h);
    h.get_by_label("Regular expression").click();
    settle(&mut h);
    assert!(st(&mut h).ui.search.regex);
    h.get_by_label("Search in workspace").click();
    h.event(Event::Text(r"\[\[(Ideas|Reading)".into()));
    wait(&mut h, "regex search", |s| s.ui.search.status_finished());
    settle(&mut h);
    shot(&mut h, "search_regex_hits");
    let (hits, _) = st(&mut h).ui.search.counts();
    assert!(hits >= 3, "{hits} links to Ideas or Reading");
    assert_eq!(st(&mut h).ui.search.error(), None);
    h.get_by_label("Search in workspace").click();
    h.event(Event::Text("(".into()));
    wait(&mut h, "error", |s| s.ui.search.error().is_some());
    settle(&mut h);
    shot(&mut h, "search_regex_error");
    assert_eq!(st(&mut h).ui.search.counts(), (0, 0));
    assert!(
        h.query_by_label_contains("Invalid regular expression")
            .is_some(),
        "the error is shown inline"
    );
    h.get_by_label("Regular expression").click();
    wait(&mut h, "plain search", |s| {
        s.ui.search.error().is_none() && s.ui.search.status_finished()
    });
}
