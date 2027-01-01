use super::nav::LINK_GIVE_UP;
use super::*;

#[test]
fn export_pdf_command_exists_only_with_the_pdf_feature() {
    assert_eq!(
        all_commands().iter().any(|c| c.id == "file.export_pdf"),
        cfg!(feature = "pdf")
    );
}

#[test]
fn switching_between_preview_and_writing_keeps_the_top_line() {
    use crate::scrollsync::ScrollMap;
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "x")]);
    crate::test_support::activate_tab(&mut state, "a.md");
    let set = |state: &mut crate::state::AppState, m| {
        let _ = execute(state, &mut TestPlatform, Command::SetViewMode(m));
    };
    set(&mut state, ViewMode::Source);
    let t = state.tabs.active_tab_mut().expect("tab");
    t.editor_scroll.map = ScrollMap::from_points(vec![(0.0, 0.0), (100.0, 2000.0)]);
    t.editor_scroll.offset = 500.0;
    set(&mut state, ViewMode::Preview);
    let t = state.tabs.active_tab_mut().expect("tab");
    assert_eq!(t.preview_scroll.restore_line, Some(25.0));
    set(&mut state, ViewMode::Source);
    let t = state.tabs.active_tab_mut().expect("tab");
    assert_eq!(
        t.editor_scroll.restore_line,
        Some(25.0),
        "a line still pending in the hidden pane is passed on"
    );
    set(&mut state, ViewMode::Preview);
    let t = state.tabs.active_tab_mut().expect("tab");
    t.preview_scroll.map = ScrollMap::from_points(vec![(0.0, 0.0), (100.0, 4000.0)]);
    t.preview_scroll.restore_line = None;
    t.preview_scroll.offset = 2000.0;
    set(&mut state, ViewMode::Live);
    let t = state.tabs.active_tab_mut().expect("tab");
    assert_eq!(
        (t.editor_scroll.restore_line, t.preview_scroll.restore_line),
        (Some(50.0), None)
    );
    set(&mut state, ViewMode::Split);
    let t = state.tabs.active_tab().expect("tab");
    assert_eq!(
        (t.editor_scroll.restore_line, t.preview_scroll.restore_line),
        (Some(50.0), Some(50.0)),
        "split shows the pending line in both panes"
    );
}

#[test]
fn a_preview_outside_the_open_chapter_keeps_its_place_when_the_view_changes() {
    use crate::scrollsync::{Part, ScrollMap};
    let (_d, mut state) = crate::test_support::state_with(&[("a.typ", "x")]);
    crate::test_support::activate_tab(&mut state, "a.typ");
    let set = |state: &mut crate::state::AppState, m| {
        let _ = execute(state, &mut TestPlatform, Command::SetViewMode(m));
    };
    for (part, sync, from, to, line) in [
        (
            Part::Between(500.0, 900.0),
            true,
            ViewMode::Preview,
            ViewMode::Split,
            None,
        ),
        (
            Part::Between(500.0, 900.0),
            true,
            ViewMode::Split,
            ViewMode::Preview,
            None,
        ),
        (
            Part::Between(500.0, 900.0),
            false,
            ViewMode::Source,
            ViewMode::Split,
            None,
        ),
        (
            Part::Between(500.0, 900.0),
            true,
            ViewMode::Source,
            ViewMode::Split,
            Some(25.0),
        ),
        (
            Part::Between(500.0, 9000.0),
            true,
            ViewMode::Preview,
            ViewMode::Split,
            Some(100.0),
        ),
        (Part::Nowhere, true, ViewMode::Source, ViewMode::Split, None),
        (
            Part::Nowhere,
            true,
            ViewMode::Preview,
            ViewMode::Split,
            None,
        ),
    ] {
        state.config.sync_scroll = sync;
        set(&mut state, from);
        let t = state.tabs.active_tab_mut().expect("tab");
        t.split_shown = (true, true);
        let e = &mut t.editor_scroll;
        e.map = ScrollMap::from_points(vec![(0.0, 0.0), (100.0, 2000.0)]);
        (e.offset, e.restore_line) = (500.0, None);
        let p = &mut t.preview_scroll;
        p.map = ScrollMap::from_points(vec![(0.0, 500.0), (100.0, 900.0)]);
        (p.offset, p.viewport_h, p.part, p.restore_line) = (3000.0, 600.0, part, None);
        set(&mut state, to);
        let t = state.tabs.active_tab().expect("tab");
        let what = format!("{part:?} {sync} {from:?} {to:?}");
        assert_eq!(t.preview_scroll.restore_line, line, "{what}");
        if part == Part::Nowhere {
            assert_eq!(t.editor_scroll.restore_line, Some(25.0), "{what}");
        }
    }
    keep_top_lines(&mut state.tabs);
    let t = state.tabs.active_tab_mut().expect("tab");
    t.preview_scroll.restore_line = None;
    t.preview_scroll.part = Part::Between(500.0, 900.0);
    keep_top_lines(&mut state.tabs);
    let t = state.tabs.active_tab().expect("tab");
    assert_eq!(t.preview_scroll.restore_line, None, "zoom");
}

#[test]
fn without_sync_scroll_split_brings_the_other_pane_back_to_its_own_line() {
    use crate::scrollsync::ScrollMap;
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "x")]);
    crate::test_support::activate_tab(&mut state, "a.md");
    state.config.sync_scroll = false;
    let set = |state: &mut crate::state::AppState, m| {
        let _ = execute(state, &mut TestPlatform, Command::SetViewMode(m));
    };
    set(&mut state, ViewMode::Split);
    let t = state.tabs.active_tab_mut().expect("tab");
    t.editor_scroll.map = ScrollMap::from_points(vec![(0.0, 0.0), (100.0, 2000.0)]);
    t.editor_scroll.offset = 500.0;
    t.preview_scroll.map = ScrollMap::from_points(vec![(0.0, 0.0), (100.0, 4000.0)]);
    t.preview_scroll.offset = 2000.0;
    set(&mut state, ViewMode::Source);
    let t = state.tabs.active_tab_mut().expect("tab");
    assert_eq!(t.split_lines, (Some(25.0), Some(50.0)));
    t.editor_scroll.restore_line = None;
    t.editor_scroll.offset = 800.0;
    set(&mut state, ViewMode::Split);
    let t = state.tabs.active_tab_mut().expect("tab");
    assert_eq!(
        (t.editor_scroll.restore_line, t.preview_scroll.restore_line),
        (Some(40.0), Some(50.0)),
        "the shown editor keeps its line, the preview gets its own back"
    );
    set(&mut state, ViewMode::Source);
    let t = state.tabs.active_tab_mut().expect("tab");
    t.editor_scroll = Default::default();
    set(&mut state, ViewMode::Split);
    let t = state.tabs.active_tab().expect("tab");
    assert_eq!(
        (t.editor_scroll.restore_line, t.preview_scroll.restore_line),
        (None, Some(50.0)),
        "a shown pane without a line still lets the other pane come back"
    );
}

#[test]
fn leaving_a_split_that_showed_only_the_editor_keeps_the_editor_line() {
    use crate::scrollsync::ScrollMap;
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "x")]);
    crate::test_support::activate_tab(&mut state, "a.md");
    let set = |state: &mut crate::state::AppState, m| {
        let _ = execute(state, &mut TestPlatform, Command::SetViewMode(m));
    };
    set(&mut state, ViewMode::Split);
    let t = state.tabs.active_tab_mut().expect("tab");
    t.split_shown = (true, false);
    t.editor_scroll.map = ScrollMap::from_points(vec![(0.0, 0.0), (100.0, 2000.0)]);
    t.editor_scroll.offset = 500.0;
    t.preview_scroll.map = ScrollMap::from_points(vec![(0.0, 0.0), (100.0, 4000.0)]);
    t.preview_scroll.offset = 0.0;
    set(&mut state, ViewMode::Preview);
    let t = state.tabs.active_tab().expect("tab");
    assert_eq!(t.preview_scroll.restore_line, Some(25.0));
}

#[test]
fn showing_another_note_forgets_the_split_lines() {
    let mut t = crate::tabs::Tab::new(1, "a.md".into());
    t.split_lines = (Some(3.0), Some(4.0));
    t.reset_panes();
    assert_eq!(t.split_lines, (None, None));
}

#[test]
fn cycle_view_mode_visits_live_only_for_markdown() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "x"), ("b.typ", "x")]);
    crate::test_support::activate_tab(&mut state, "a.md");
    let mut seen = Vec::new();
    for _ in 0..4 {
        let _ = execute(&mut state, &mut TestPlatform, Command::CycleViewMode);
        seen.push(state.tabs.active_tab().map(|t| t.view));
    }
    assert_eq!(
        seen,
        [
            ViewMode::Live,
            ViewMode::Split,
            ViewMode::Preview,
            ViewMode::Source
        ]
        .map(Some)
    );
    crate::test_support::activate_tab(&mut state, "b.typ");
    let _ = execute(&mut state, &mut TestPlatform, Command::CycleViewMode);
    assert_eq!(
        state.tabs.active_tab().map(|t| t.view),
        Some(ViewMode::Split),
        "a .typ note skips Live"
    );
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::SetViewMode(ViewMode::Live),
    );
    assert_eq!(
        state.tabs.active_tab().map(|t| t.view),
        Some(ViewMode::Source),
        "Live on a .typ note is Source"
    );
}

#[test]
fn a_typ_note_gets_editor_and_preview_when_live_is_wanted_and_source_is_hidden() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "x"), ("b.typ", "x")]);
    state.config.default_view = ViewMode::Live;
    state.config.toolbar_mode_source = false;
    let typ = state.vault_path("b.typ");
    assert_eq!(state.default_view_for(&typ), ViewMode::Split);
    assert_eq!(
        state.default_view_for(&state.vault_path("a.md")),
        ViewMode::Live
    );
    crate::test_support::activate_tab(&mut state, "b.typ");
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::SetViewMode(ViewMode::Live),
    );
    assert_eq!(
        state.tabs.active_tab().map(|t| t.view),
        Some(ViewMode::Split)
    );
    state.config.module_live = false;
    assert_eq!(
        state.default_view_for(&state.vault_path("a.md")),
        ViewMode::Split,
        "Markdown without the Live module falls back the same way"
    );
    state.config.toolbar_mode_source = true;
    assert_eq!(state.default_view_for(&typ), ViewMode::Source);
    assert_eq!(
        state.default_view_for(&state.vault_path("a.md")),
        ViewMode::Source
    );
}

#[test]
fn cycle_view_mode_skips_hidden_toolbar_modes_unless_turned_off() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "x")]);
    crate::test_support::activate_tab(&mut state, "a.md");
    state.config.toolbar_mode_live = false;
    state.config.toolbar_mode_preview = false;
    let mut seen = Vec::new();
    for _ in 0..3 {
        let _ = execute(&mut state, &mut TestPlatform, Command::CycleViewMode);
        seen.push(state.tabs.active_tab().map(|t| t.view));
    }
    assert_eq!(
        seen,
        [ViewMode::Split, ViewMode::Source, ViewMode::Split].map(Some)
    );
    state.config.cycle_skips_hidden = false;
    let _ = execute(&mut state, &mut TestPlatform, Command::CycleViewMode);
    assert_eq!(
        state.tabs.active_tab().map(|t| t.view),
        Some(ViewMode::Preview)
    );
}

#[test]
fn untitled_note_gets_an_editor_when_the_default_view_is_preview() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "x")]);
    state.config.default_view = ViewMode::Preview;
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::StartUntitled { text: "h".into() },
    );
    assert_eq!(
        state.tabs.active_tab().map(|t| t.view),
        Some(ViewMode::Live)
    );
    let _ = execute(&mut state, &mut TestPlatform, Command::CloseActiveTab);
    let _ = execute(&mut state, &mut TestPlatform, Command::ReopenClosedTab);
    assert_eq!(
        state.tabs.active_tab().map(|t| t.view),
        Some(ViewMode::Live),
        "a reopened untitled note keeps an editor"
    );
    state.config.untitled_view = iron_sheets_core::config::UntitledView::Split;
    let _ = execute(&mut state, &mut TestPlatform, Command::NewTab);
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::StartUntitled { text: "h".into() },
    );
    assert_eq!(
        state.tabs.active_tab().map(|t| t.view),
        Some(ViewMode::Split)
    );
    state.config.default_view = ViewMode::Source;
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::StartUntitled { text: "h".into() },
    );
    assert_eq!(
        state.tabs.active_tab().map(|t| t.view),
        Some(ViewMode::Source)
    );
}

#[test]
fn open_random_note_opens_an_indexed_note_and_hides_with_its_setting() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "x"), ("b.typ", "x")]);
    let _ = execute(&mut state, &mut TestPlatform, Command::OpenRandomNote);
    let cmds = std::mem::take(&mut state.commands);
    assert!(
        matches!(&cmds[..], [Command::OpenPath { path, .. }]
            if *path == state.vault_path("a.md") || *path == state.vault_path("b.typ")),
        "{cmds:?}"
    );
    assert!(!crate::command::hidden(&state.config, "file.random_note"));
    state.config.newtab_random_note = false;
    assert!(crate::command::hidden(&state.config, "file.random_note"));
}

#[test]
fn open_random_note_without_notes_says_so() {
    let (_d, mut state) = crate::test_support::state_with(&[]);
    let _ = execute(&mut state, &mut TestPlatform, Command::OpenRandomNote);
    assert!(state.commands.is_empty());
    assert!(!state.status.msgs.is_empty());
}

#[test]
fn save_target_names() {
    let t = tempfile::tempdir().unwrap();
    std::fs::create_dir(t.path().join("sub")).unwrap();
    let d = t.path();
    assert_eq!(save_target(d, "idea", &[]).unwrap(), d.join("idea.md"));
    assert_eq!(save_target(d, "idea.typ", &[]).unwrap(), d.join("idea.typ"));
    assert_eq!(save_target(d, "v1.2", &[]).unwrap(), d.join("v1.2.md"));
    assert_eq!(
        save_target(d, "sub/idea", &[]).unwrap(),
        d.join("sub").join("idea.md")
    );
    assert_eq!(
        save_target(d, "sub\\idea", &[]).unwrap(),
        d.join("sub").join("idea.md")
    );
    assert!(save_target(d, "../idea", &[]).is_err());
    assert!(save_target(d, "/idea", &[]).is_err());
    assert!(save_target(d, "missing/idea", &[]).is_err());
    assert!(save_target(d, "sub/", &[]).is_err());
    let txt = &["txt".to_string()];
    assert_eq!(save_target(d, "a.txt", txt).unwrap(), d.join("a.txt"));
    assert_eq!(save_target(d, "a.rs", txt).unwrap(), d.join("a.rs.md"));
    let upper = &["TXT".to_string()];
    assert_eq!(save_target(d, "b.txt", upper).unwrap(), d.join("b.txt"));
}

#[test]
fn a_link_waiting_too_long_for_the_index_is_dropped_with_an_error() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "x")]);
    let idx = state.indexer.index();
    let _busy = idx.write();
    open_link(&mut state.core_mut(), "a", None, None, true);
    let p = state
        .pending_link
        .as_mut()
        .expect("pending while the index is busy");
    p.since -= LINK_GIVE_UP;
    poll_open(&mut state);
    assert!(state.pending_link.is_none(), "no endless retry");
    assert!(
        state
            .status
            .msgs
            .iter()
            .any(|m| m.error && m.text.contains("Index busy"))
    );
}

#[test]
fn suggested_names_come_from_the_first_line() {
    let (_d, mut state) = crate::test_support::state_with(&[]);
    let p = iron_sheets_core::untitled::path_for(&state.tabs.untitled_dir, 1);
    state
        .docs
        .open(&p)
        .unwrap()
        .apply_edit(0..0, "\n## My: plan / v2?\nbody");
    assert_eq!(save::suggested_name_parts(&state.docs, &p), "My plan  v2");
    state.docs.get_mut(&p).unwrap().apply_edit(0..0, "");
    let q = iron_sheets_core::untitled::path_for(&state.tabs.untitled_dir, 2);
    state.docs.open(&q).unwrap();
    assert_eq!(save::suggested_name_parts(&state.docs, &q), "Untitled");
}

fn four_tabs() -> (tempfile::TempDir, crate::state::AppState) {
    let (d, mut state) = crate::test_support::state_with(&[
        ("a.md", "a"),
        ("b.md", "b"),
        ("c.md", "c"),
        ("d.md", "d"),
    ]);
    state.config.autosave = false;
    for f in ["a.md", "b.md", "c.md", "d.md"] {
        crate::test_support::activate_tab(&mut state, f);
    }
    (d, state)
}

fn names(state: &crate::state::AppState) -> Vec<String> {
    state
        .tabs
        .tabs
        .iter()
        .map(|t| t.path.file_name().unwrap().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn close_to_the_right_keeps_dirty_tabs_and_a_sane_active_tab() {
    let (_d, mut state) = four_tabs();
    let c = state.vault_path("c.md");
    state.docs.open(&c).unwrap().apply_edit(0..0, "x");
    state.tabs.active = Some(3);
    let _ = execute(&mut state, &mut TestPlatform, Command::CloseTabsToRight(1));
    assert_eq!(
        names(&state),
        ["a.md", "b.md", "c.md"],
        "d closed, dirty c kept"
    );
    assert!(state.tabs.active.is_some_and(|i| i < 3));
    assert!(
        state
            .status
            .msgs
            .iter()
            .any(|m| m.text.contains("1 tab with unsaved"))
    );
    let _ = execute(&mut state, &mut TestPlatform, Command::CloseTabsToRight(2));
    assert_eq!(names(&state), ["a.md", "b.md", "c.md"]);
}

#[test]
fn close_all_keeps_dirty_and_untitled_with_text_but_drops_blank_ones() {
    let (_d, mut state) = four_tabs();
    let b = state.vault_path("b.md");
    state.docs.open(&b).unwrap().apply_edit(0..0, "x");
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::StartUntitled {
            text: "keep me".into(),
        },
    );
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::StartUntitled {
            text: String::new(),
        },
    );
    assert_eq!(state.tabs.tabs.len(), 6);
    let _ = execute(&mut state, &mut TestPlatform, Command::CloseAllTabs);
    let n = names(&state);
    assert_eq!(n.len(), 2, "{n:?}");
    assert!(
        n.contains(&"b.md".to_string()) && n.iter().any(|x| x.starts_with("Untitled")),
        "{n:?}"
    );
    assert!(state.tabs.active.is_some_and(|i| i < 2));
}

struct TestPlatform;
impl Platform for TestPlatform {
    fn waker(&self) -> std::sync::Arc<dyn crate::platform::Waker> {
        std::sync::Arc::new(crate::test_support::NoopWaker)
    }
    fn clipboard_set(&mut self, _: &str) {}
    fn close_window(&mut self) {}
    fn set_title(&mut self, _: &str) {}
}

fn doc_text(state: &crate::state::AppState, p: &Path) -> String {
    state
        .docs
        .get(p)
        .map(|d| d.text.clone())
        .unwrap_or_default()
}

#[test]
fn apply_commands_respect_read_only_and_bad_ranges_and_set_the_caret() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "héllo")]);
    crate::test_support::activate_tab(&mut state, "a.md");
    let p = state.vault_path("a.md");
    state.docs.open(&p).unwrap();
    let edit = |range: Range<usize>, insert: &str| Command::ApplyEdit {
        path: p.clone(),
        range,
        insert: insert.into(),
        select: None,
    };
    let run = |state: &mut crate::state::AppState, c: Command| {
        let _ = execute(state, &mut TestPlatform, c);
    };
    run(&mut state, edit(2..2, "x"));
    run(&mut state, edit(0..99, "x"));
    assert_eq!(doc_text(&state, &p), "héllo");
    assert!(state.tabs.tabs[0].pending_cursor.is_none());
    run(&mut state, edit(0..0, "ab"));
    assert_eq!(doc_text(&state, &p), "abhéllo");
    assert_eq!(state.tabs.tabs[0].pending_cursor, Some(2..2));
    let mut tx = Transaction::one(0..2, "", Origin::Command);
    tx.select = Some(Selections::single(1..3));
    state.tabs.tabs[0].pending_cursor = None;
    run(&mut state, Command::Apply(p.clone(), tx));
    assert_eq!(
        (
            doc_text(&state, &p).as_str(),
            state.tabs.tabs[0].pending_cursor.clone()
        ),
        ("héllo", Some(1..3))
    );
    state.tabs.tabs[0].pending_cursor = None;
    state.docs.get_mut(&p).unwrap().read_only = true;
    run(&mut state, edit(0..0, "zz"));
    assert_eq!(doc_text(&state, &p), "héllo");
    assert!(state.tabs.tabs[0].pending_cursor.is_none());
    assert!(state.docs.get_mut(&p).unwrap().undo().is_none());
}

#[test]
fn about_shows_the_version_with_a_readme_link() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "x")]);
    let _ = execute(&mut state, &mut TestPlatform, Command::About);
    let Some(Dialog::Confirm {
        message,
        on_ok,
        alt,
        link,
        ..
    }) = state.dialogs.current.take()
    else {
        panic!("about dialog");
    };
    assert!(message.contains(env!("CARGO_PKG_VERSION")));
    let (label, open) = link.expect("licenses link");
    assert!(label.contains("THIRD-PARTY-LICENSES.txt"));
    assert!(
        matches!(
            open.as_slice(),
            [Command::OpenUrl(u)] if u.ends_with("/THIRD-PARTY-LICENSES.txt")
        ),
        "no file next to the test binary: the online copy"
    );
    let (label, copy) = alt.into_iter().next().expect("copy version");
    assert_eq!(label, "Copy version");
    let _ = execute(&mut state, &mut TestPlatform, copy[0].clone());
    assert!(
        state.status.msgs.iter().any(|m| m.text.contains("copied")),
        "says it copied"
    );
    assert!(matches!(
        on_ok.as_slice(),
        [Command::OpenUrl(u)] if u == "https://github.com/Yato238minus1/iron-sheets/blob/main/README.md"
    ));
}

#[test]
fn clear_undo_histories_asks_first() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "x")]);
    let make = all_commands()
        .iter()
        .find(|c| c.id == "history.clear")
        .expect("command")
        .make;
    let cmd = make(&state.tabs).expect("enabled");
    let _ = execute(&mut state, &mut TestPlatform, cmd);
    let Some(Dialog::Confirm { on_ok, .. }) = state.dialogs.current.take() else {
        panic!("confirm first");
    };
    assert!(matches!(on_ok.as_slice(), [Command::ClearUndoHistories]));
}

#[test]
fn trash_asks_unless_disabled() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "hello")]);
    let p = state.vault_path("missing.md");
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::Trash { path: p.clone() },
    );
    assert!(matches!(
        state.dialogs.current,
        Some(crate::dialogs::Dialog::Confirm {
            dont_ask: Some((false, ..)),
            ..
        })
    ));
    assert!(!state.has_pending_trash());
    state.dialogs.current = None;
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::SetConfirmTrash(false),
    );
    assert!(!state.config.confirm_trash && state.config_dirty_at.is_some());
    let _ = execute(&mut state, &mut TestPlatform, Command::Trash { path: p });
    assert!(state.dialogs.current.is_none());
    let queued = state
        .commands
        .drain(..)
        .any(|c| matches!(c, Command::TrashConfirmed(_)));
    assert!(queued, "goes straight to the trash");
}

#[test]
fn trash_many_asks_once_for_all() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "hello")]);
    let ps = vec![state.vault_path("x.md"), state.vault_path("y.md")];
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::TrashMany(ps.clone()),
    );
    let Some(crate::dialogs::Dialog::Confirm { message, on_ok, .. }) = &state.dialogs.current
    else {
        panic!("one confirmation");
    };
    assert!(message.contains('2'), "{message}");
    let confirmed: Vec<_> = on_ok
        .iter()
        .filter_map(|c| match c {
            Command::TrashConfirmed(p) => Some(p.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(confirmed, ps);
    state.dialogs.current = None;
    state.config.confirm_trash = false;
    let _ = execute(&mut state, &mut TestPlatform, Command::TrashMany(ps));
    assert!(state.dialogs.current.is_none());
    let queued = state
        .commands
        .drain(..)
        .filter(|c| matches!(c, Command::TrashConfirmed(_)))
        .count();
    assert_eq!(queued, 2);
}

#[test]
fn trash_confirmed_runs_in_background_and_polls_completion() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "hello")]);
    let missing = state.vault_path("missing.md");
    state.config.keep_tab_on_delete = false;
    state.tabs.push_tab(missing.clone(), ViewMode::Source, true);
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::TrashConfirmed(missing.clone()),
    );
    assert!(
        !state.tabs.is_open(&missing),
        "matching tab closes immediately"
    );
    assert!(state.has_pending_trash(), "trash runs on background thread");
    let t0 = std::time::Instant::now();
    while state.has_pending_trash() {
        assert!(
            t0.elapsed() < std::time::Duration::from_secs(30),
            "trash worker timeout"
        );
        poll_trash(&mut state);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(
        state
            .status
            .current()
            .is_some_and(|m| m.error && m.text.contains("Cannot move to trash"))
    );
    assert!(
        state.status.current().is_some_and(|m| m.action.is_none()),
        "a file that is gone has nothing to reveal"
    );
}

#[test]
fn one_undo_brings_all_trashed_notes_back() {
    let names = ["a.md", "b.md", "c.md"];
    let files = names.map(|n| (n, "text"));
    let (_d, mut state) = crate::test_support::state_with(&files);
    state.config.confirm_trash = false;
    let paths = names.map(|n| state.vault_path(n));
    state.docs.open(&paths[1]).unwrap();
    state.docs.get_mut(&paths[1]).unwrap().apply_edit(0..0, "x");
    let there = |n: usize| paths[..n].iter().filter(|p| p.exists()).count();
    for (n, told) in [(3, "Moved 3 items to trash"), (1, "Moved a.md to trash")] {
        state.commands.push(Command::TrashMany(paths[..n].to_vec()));
        let t0 = std::time::Instant::now();
        while state.notice.is_none() {
            assert!(t0.elapsed().as_secs() < 10, "no notice");
            poll_saves(&mut state);
            run_queued(&mut state);
            poll_trash(&mut state);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(there(n), 0);
        let notice = state.notice.take().unwrap();
        assert_eq!(notice.text, told);
        state.commands.push(notice.action.expect("undo").1);
        run_queued(&mut state);
        while state.journal.restoring > 0 {
            assert!(t0.elapsed().as_secs() < 10, "not restored");
            crate::change_history::poll(&mut state);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(there(n), n);
        let text = std::fs::read_to_string(&paths[1]).unwrap();
        assert_eq!(text, "xtext", "what was typed last is there too");
    }
    let said = state.status.msgs.iter().rev().map(|m| m.text.as_str());
    let said: Vec<_> = said.filter(|t| t.starts_with("Restored")).collect();
    assert_eq!(
        said,
        [
            "Restored a.md from the trash",
            "Restored 3 items from the trash"
        ]
    );
}

#[test]
fn a_delete_never_drops_text_that_cannot_be_saved_without_asking() {
    let (_d, mut state, p) = dirty_doc(&[("d/a.md", "hello"), ("d/b.md", "b")], "d/a.md", "X");
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&p, "theirs").unwrap();
    let dir = p.parent().unwrap().to_path_buf();
    let cmd = Command::TrashConfirmed(dir.clone());
    let _ = execute(&mut state, &mut TestPlatform, cmd);
    assert!(dir.exists() && !state.has_pending_trash());
    assert_eq!(state.docs.get(&p).unwrap().text, "Xhello");
    let Some(Dialog::Unsaved {
        message,
        save,
        discard,
    }) = state.dialogs.current.take()
    else {
        panic!("asks");
    };
    assert!(message.ends_with("\na.md"), "{message}");
    assert!(matches!(&save[..], [Command::SaveAs { path, .. }] if *path == p));
    for c in discard {
        let _ = execute(&mut state, &mut TestPlatform, c);
    }
    assert!(state.has_pending_trash() && state.docs.get(&p).is_none());
    files::finish_trash(&mut state.core_mut());
    assert!(!dir.exists());
}

#[test]
fn each_deleted_note_that_cannot_be_saved_gets_its_question() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "a"), ("b.md", "b")]);
    let notes = ["a.md", "b.md"].map(|n| state.vault_path(n));
    for p in &notes {
        state.docs.open(p).unwrap().apply_edit(0..0, "X");
    }
    std::thread::sleep(std::time::Duration::from_millis(20));
    for p in &notes {
        std::fs::write(p, "theirs").unwrap();
        state.commands.push(Command::TrashConfirmed(p.clone()));
    }
    for p in &notes {
        frames(&mut state, |s| s.dialogs.current.is_some());
        let Some(Dialog::Unsaved { discard, .. }) = state.dialogs.current.take() else {
            panic!("asks");
        };
        assert!(matches!(&discard[..], [Command::TrashUnsaved(q)] if q == p));
        state.commands.extend(discard);
    }
    run_queued(&mut state);
    files::finish_trash(&mut state.core_mut());
    assert!(notes.iter().all(|p| !p.exists()));
}

#[test]
fn a_delete_of_notes_that_are_gone_keeps_their_text_and_asks_nothing_about_pictures() {
    let (_d, mut state) = crate::test_support::state_with(&[("d/a.md", "text")]);
    let (a, pic) = (state.vault_path("d/a.md"), state.vault_path("d/pic.png"));
    std::fs::write(&pic, "x").unwrap();
    for p in [&a, &pic] {
        state.docs.open(p).unwrap();
        std::fs::remove_file(p).unwrap();
        state.docs.get_mut(p).unwrap().deleted = true;
    }
    let cmd = Command::TrashConfirmed(state.vault_path("d"));
    let _ = execute(&mut state, &mut TestPlatform, cmd);
    assert!(state.dialogs.current.is_none() && state.has_pending_trash());
    files::finish_trash(&mut state.core_mut());
    state
        .commands
        .push(Command::RestoreFromTrash(vec![state.vault_path("d")]));
    run_queued(&mut state);
    while state.journal.restoring > 0 {
        crate::change_history::poll(&mut state);
    }
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "text");
}

#[test]
fn trashing_an_open_note_keeps_its_tab_as_an_empty_tab_when_set() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "hello"), ("b.md", "x")]);
    let a = state.vault_path("a.md");
    let b = state.vault_path("b.md");
    state.tabs.push_tab(b.clone(), ViewMode::Source, true);
    state.tabs.push_tab(a.clone(), ViewMode::Source, true);
    state.tabs.active = Some(1);
    let _ = state.docs.open(&a);
    state.tabs.recent.push(a.clone());
    let (n, id) = (state.tabs.tabs.len(), state.tabs.tabs[1].id);
    assert!(state.config.keep_tab_on_delete);
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::TrashConfirmed(a.clone()),
    );
    assert_eq!(state.tabs.tabs.len(), n, "no tab closes");
    assert_eq!(state.tabs.tabs[1].id, id, "the same tab stays");
    assert!(state.tabs.tabs[1].is_blank() && !state.tabs.is_open(&a));
    assert_eq!(state.tabs.active, Some(1));
    assert!(state.docs.get(&a).is_none());
    assert!(
        !state.tabs.recent.contains(&a),
        "the blank tab's Recent notes do not offer the trashed note"
    );
    assert!(state.tabs.is_open(&b));
}

#[test]
fn a_note_that_cannot_be_trashed_gets_its_tab_back() {
    for keep in [true, false] {
        for others in [true, false] {
            let (_d, mut st) = crate::test_support::state_with(&[("b.md", "x"), ("c.md", "y")]);
            st.config.keep_tab_on_delete = keep;
            let [a, b, c] = ["a.md", "b.md", "c.md"].map(|n| st.vault_path(n));
            let open = if others { vec![&b, &a, &c] } else { vec![&a] };
            for p in &open {
                st.tabs.push_tab((*p).clone(), ViewMode::Source, true);
            }
            let at = st.tabs.find(&a).unwrap();
            st.tabs.active = Some(at);
            let before = st.vault_path("before.md");
            st.tabs.tabs[at].set_history(vec![before, a.clone()], Vec::new(), 1);
            st.tabs.tabs[at].cursor = Some(3..3);
            let _ = execute(
                &mut st,
                &mut TestPlatform,
                Command::TrashConfirmed(a.clone()),
            );
            assert!(!st.tabs.is_open(&a), "closes at once");
            let wait = std::time::Duration::from_secs(30);
            let (path, res) = st.trash_rx.recv_timeout(wait).unwrap();
            st.pending_trash -= 1;
            std::fs::write(&a, "still here").unwrap();
            files::apply_trash_result(&mut st.core_mut(), path, res);
            let paths: Vec<_> = st.tabs.tabs.iter().map(|t| &t.path).collect();
            assert_eq!(paths, open, "keep {keep}, others {others}");
            let t = &st.tabs.tabs[at];
            assert!(t.can_back() && t.view == ViewMode::Source);
            assert_eq!(t.pending_cursor, Some(3..3));
            assert!(st.status.current().is_some_and(|m| m.error));
            assert!(st.copies.trashing.is_empty());
        }
    }
}

#[test]
fn a_copied_folder_says_which_links_it_left_out() {
    let (d, mut st) = crate::test_support::state_with(&[("a.md", "hello")]);
    let (src, other) = (d.path().join("outside/src"), d.path().join("outside/other"));
    std::fs::create_dir_all(src.join("sub")).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(src.join("n.md"), "n").unwrap();
    let link = src.join("sub/linked");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&other, &link).unwrap();
    #[cfg(windows)]
    {
        let (link, other) = (link.display().to_string(), other.display().to_string());
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .args([link.replace('/', "\\"), other.replace('/', "\\")])
            .output()
            .unwrap();
        assert!(made.status.success());
    }
    let dir = st.workspace.roots[0].clone();
    let copy = Command::CopyInto {
        dir: dir.clone(),
        paths: vec![src],
        how: CopyHow::Drop,
    };
    let _ = execute(&mut st, &mut TestPlatform, copy);
    let t0 = std::time::Instant::now();
    while st.status.current().is_none() {
        assert!(t0.elapsed() < std::time::Duration::from_secs(30));
        poll_copies(&mut st);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(dir.join("src/n.md").is_file() && !dir.join("src/sub/linked").exists());
    let m = st.status.current().unwrap();
    assert!(m.text.ends_with("left out: linked"), "{}", m.text);
}

#[test]
fn copy_into_copies_in_background_and_offers_retry_on_failure() {
    let (d, mut state) = crate::test_support::state_with(&[("a.md", "hello")]);
    let outside = d.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let src = outside.join("a.md");
    std::fs::write(&src, "from outside").unwrap();
    let dir = state.workspace.roots[0].clone();
    let run = |state: &mut crate::state::AppState, paths: Vec<PathBuf>| {
        assert!(
            execute(
                state,
                &mut TestPlatform,
                Command::CopyInto {
                    dir: dir.clone(),
                    paths,
                    how: CopyHow::Keep,
                },
            )
            .is_none()
        );
        assert!(
            state.has_pending_copies(),
            "copy runs on a background thread"
        );
        let t0 = std::time::Instant::now();
        while state.has_pending_copies() {
            assert!(t0.elapsed() < std::time::Duration::from_secs(30));
            poll_copies(state);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    run(&mut state, vec![src.clone(), outside.join("gone.md")]);
    assert_eq!(
        std::fs::read_to_string(state.vault_path("a (2).md")).unwrap(),
        "from outside"
    );
    assert_eq!(
        std::fs::read_to_string(state.vault_path("a.md")).unwrap(),
        "hello"
    );
    assert!(src.exists());
    assert!(
        state
            .status
            .current()
            .is_some_and(|m| m.error && m.text.contains("gone.md"))
    );
    let retry = state.notice.as_ref().and_then(|n| n.action.clone());
    assert!(
        matches!(&retry, Some((_, Command::CopyInto { paths, .. })) if paths == &[outside.join("gone.md")])
    );
    run(&mut state, vec![src]);
    assert!(state.vault_path("a (3).md").exists());
    assert!(state.status.msgs.last().is_some_and(|m| !m.error));
}

fn wait_saves(state: &mut crate::state::AppState, p: &Path) {
    let t0 = std::time::Instant::now();
    while state.docs.is_saving(p) || state.docs.checks_pending() > 0 {
        assert!(
            t0.elapsed() < std::time::Duration::from_secs(30),
            "save worker timeout"
        );
        poll_saves(state);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    poll_saves(state);
}

fn dirty_doc(
    files: &[(&str, &str)],
    rel: &str,
    insert: &str,
) -> (tempfile::TempDir, crate::state::AppState, PathBuf) {
    let (d, mut state) = crate::test_support::state_with(files);
    let p = state.vault_path(rel);
    state.docs.open(&p).unwrap().apply_edit(0..0, insert);
    (d, state, p)
}

#[test]
fn autosave_runs_on_the_worker_and_marks_clean_on_completion() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "hello")], "a.md", "X");
    autosave_async(&mut state, &p);
    assert!(state.docs.is_saving(&p), "returns with the write in flight");
    assert!(state.docs.get(&p).unwrap().is_dirty());
    wait_saves(&mut state, &p);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "Xhello");
    let d = state.docs.get(&p).unwrap();
    assert!(!d.is_dirty() && d.save_error.is_none());
    assert!(
        !state.docs.changed_on_disk(&p),
        "our own write is not an external change"
    );
}

#[test]
fn explicit_save_announces_when_done() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "hello")], "a.md", "X");
    save_path_async(&mut state, &p, true);
    wait_saves(&mut state, &p);
    assert!(
        state
            .status
            .current()
            .is_some_and(|m| !m.error && m.text == "Saved")
    );
}

#[test]
fn watcher_event_during_a_write_is_not_an_external_change() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "hello")], "a.md", "X");
    autosave_async(&mut state, &p);
    state.docs.verify(&p);
    wait_saves(&mut state, &p);
    let d = state.docs.get(&p).unwrap();
    assert!(!d.external_change && !d.is_dirty());
    assert_eq!(state.docs.reloading(), 0);
    assert!(!state.docs.changed_on_disk(&p));
}

#[test]
fn a_change_that_keeps_the_old_time_is_noticed() {
    let outside = |p: &Path| {
        let old = std::fs::metadata(p).unwrap().modified().unwrap();
        std::fs::write(p, "HELLO").unwrap();
        let f = std::fs::File::options().write(true).open(p).unwrap();
        f.set_modified(old).unwrap();
    };
    let (_d, mut state, p) = dirty_doc(&[("a.md", "hello")], "a.md", "X");
    outside(&p);
    state.docs.verify(&p);
    wait_saves(&mut state, &p);
    assert!(state.docs.get(&p).unwrap().external_change);
    let (_d, mut state, p) = dirty_doc(&[("b.md", "hello")], "b.md", "X");
    outside(&p);
    autosave_async(&mut state, &p);
    wait_saves(&mut state, &p);
    assert_eq!(
        std::fs::read_to_string(&p).unwrap(),
        "HELLO",
        "not overwritten"
    );
    let (_d, mut state, p) = dirty_doc(&[("c.md", "hello")], "c.md", "");
    save_path(&mut state, &p, false);
    outside(&p);
    state.docs.verify(&p);
    wait_saves(&mut state, &p);
    let w: std::sync::Arc<dyn crate::platform::Waker> =
        std::sync::Arc::new(crate::test_support::NoopWaker);
    for _ in 0..2000 {
        state.docs.poll_reloads(&w);
        if state.docs.reloading() == 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(state.docs.get(&p).unwrap().text, "HELLO", "clean: reloaded");
}

#[test]
fn a_file_event_is_checked_on_the_worker_then_reloads_or_flags() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "hello")], "a.md", "X");
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&p, "outside").unwrap();
    state.docs.verify(&p);
    assert!(!state.docs.get(&p).unwrap().external_change, "no stat here");
    wait_saves(&mut state, &p);
    assert!(
        state.docs.get(&p).unwrap().external_change,
        "dirty: flagged"
    );
    let (_d, mut state, p) = dirty_doc(&[("b.md", "hello")], "b.md", "X");
    save_path(&mut state, &p, false);
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&p, "outside").unwrap();
    state.docs.verify(&p);
    wait_saves(&mut state, &p);
    assert_eq!(
        state.docs.reloading(),
        1,
        "clean: reloads in the background"
    );
}

#[test]
fn trash_and_close_wait_for_a_save_in_flight_without_blocking() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "hello")], "a.md", "X");
    autosave_async(&mut state, &p);
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::TrashConfirmed(p.clone()),
    );
    assert!(p.exists(), "not trashed while the write is in flight");
    assert!(matches!(&state.after_saves[..], [Command::TrashConfirmed(q)] if *q == p));
    wait_saves(&mut state, &p);
    assert!(matches!(&state.commands[..], [Command::TrashConfirmed(_)]));
    let (_d, mut state, p) = dirty_doc(&[("b.md", "hello")], "b.md", "X");
    autosave_async(&mut state, &p);
    state.docs.remove(&p);
    assert!(state.docs.get(&p).is_some(), "kept until the write is done");
    wait_saves(&mut state, &p);
    assert!(state.docs.get(&p).is_none());
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "Xhello");
}

#[test]
fn edit_during_a_write_stays_dirty_and_the_next_save_writes_it() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "hello")], "a.md", "X");
    autosave_async(&mut state, &p);
    state.docs.get_mut(&p).unwrap().apply_edit(0..0, "Y");
    autosave_async(&mut state, &p);
    wait_saves(&mut state, &p);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "YXhello");
    assert!(!state.docs.get(&p).unwrap().is_dirty());
}

#[test]
fn edit_during_a_write_without_a_follow_up_request_stays_dirty() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "hello")], "a.md", "X");
    autosave_async(&mut state, &p);
    state.docs.get_mut(&p).unwrap().apply_edit(0..0, "Y");
    wait_saves(&mut state, &p);
    assert!(state.docs.get(&p).unwrap().is_dirty());
    state.docs.get_mut(&p).unwrap().apply_edit(0..1, "");
    assert!(!state.docs.get(&p).unwrap().is_dirty());
}

#[test]
fn sync_save_during_a_write_is_chained_not_waited_for() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "hello")], "a.md", "X");
    autosave_async(&mut state, &p);
    state.docs.get_mut(&p).unwrap().apply_edit(0..0, "Y");
    assert!(save_path(&mut state, &p, false));
    assert!(state.docs.is_saving(&p), "returns at once");
    wait_saves(&mut state, &p);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "YXhello");
    assert!(!state.docs.get(&p).unwrap().is_dirty());
}

#[test]
fn a_save_into_a_folder_that_is_gone_leads_to_save_as() {
    let (_d, mut state, p) = dirty_doc(&[("sub/a.md", "hello")], "sub/a.md", "X");
    std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
    autosave_async(&mut state, &p);
    wait_saves(&mut state, &p);
    let d = state.docs.get(&p).unwrap();
    assert!(d.save_error.is_some() && d.last_save_fail.is_some() && d.is_dirty());
    assert!(
        state
            .status
            .current()
            .is_some_and(|m| m.error && m.text.contains("Cannot save"))
    );
    assert!(matches!(
        state.status.current().and_then(|m| m.action.as_ref()),
        Some(("Save as...", Command::SaveAs { .. }))
    ));
}

fn make_read_only(p: &Path) {
    let mut only = std::fs::metadata(p).unwrap().permissions();
    only.set_readonly(true);
    std::fs::set_permissions(p, only).unwrap();
}

#[test]
fn a_read_only_file_keeps_its_text_and_the_message_leads_to_save_as() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "hello")], "a.md", "X");
    make_read_only(&p);
    autosave_async(&mut state, &p);
    wait_saves(&mut state, &p);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "hello");
    let d = state.docs.get(&p).unwrap();
    assert!(d.is_dirty() && d.text == "Xhello");
    let msg = state.status.current().expect("a message");
    let (label, cmd) = msg.action.clone().expect("a way out");
    assert!(msg.error && label == "Save as...", "{} {label}", msg.text);
    let _ = execute(&mut state, &mut TestPlatform, cmd);
    assert_eq!(state.tabs.active_path(), Some(p.as_path()), "shown again");
    let Some(Dialog::Prompt { action, .. }) = &state.dialogs.current else {
        panic!("Save as asks for a name");
    };
    let submit = Command::PromptSubmit(action.clone(), "copy".into());
    let _ = execute(&mut state, &mut TestPlatform, submit);
    let copy = state.vault_path("copy.md");
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), "Xhello");
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "hello");
    assert!(!state.docs.get(&copy).unwrap().is_dirty());
}

#[test]
fn quit_writes_before_it_returns() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "hello")], "a.md", "X");
    state.config.autosave = true;
    let _ = execute(&mut state, &mut TestPlatform, Command::Quit);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "Xhello");
    assert!(!state.docs.get(&p).unwrap().is_dirty());
}

#[test]
fn autosave_ui_thread_time_for_a_big_note() {
    let text = "lorem ipsum dolor sit amet\n".repeat(40_000);
    let (_d, mut state, p) = dirty_doc(&[("big.md", &text)], "big.md", "X");
    autosave_async(&mut state, &p);
    wait_saves(&mut state, &p);
    state.docs.get_mut(&p).unwrap().apply_edit(0..0, "Y");
    let t = std::time::Instant::now();
    autosave_async(&mut state, &p);
    let async_us = t.elapsed().as_micros();
    wait_saves(&mut state, &p);
    state.docs.get_mut(&p).unwrap().apply_edit(0..0, "Z");
    let t = std::time::Instant::now();
    assert!(autosave_path(&mut state, &p));
    let sync_us = t.elapsed().as_micros();
    eprintln!("autosave 1 MB: UI thread async {async_us} us, sync {sync_us} us");
}

#[test]
fn undo_to_the_old_text_during_a_write_leaves_the_note_dirty() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "hello")], "a.md", "X");
    autosave_async(&mut state, &p);
    state.docs.get_mut(&p).unwrap().undo().expect("undo");
    assert_eq!(state.docs.get(&p).unwrap().text, "hello");
    wait_saves(&mut state, &p);
    assert!(
        state.docs.get(&p).unwrap().is_dirty(),
        "disk has Xhello, the buffer hello"
    );
    assert!(save_path(&mut state, &p, false));
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "hello");
    assert!(!state.docs.get(&p).unwrap().is_dirty());
}

#[test]
fn external_write_landing_during_a_flight_is_detected_after_it() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "hello")], "a.md", "X");
    autosave_async(&mut state, &p);
    let t0 = std::time::Instant::now();
    while std::fs::read_to_string(&p).unwrap() != "Xhello" {
        assert!(t0.elapsed() < std::time::Duration::from_secs(30));
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    std::thread::sleep(std::time::Duration::from_millis(100));
    std::fs::write(&p, "external").unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    std::fs::File::options()
        .write(true)
        .open(&p)
        .unwrap()
        .set_modified(later)
        .unwrap();
    state.docs.verify(&p);
    state.docs.get_mut(&p).unwrap().apply_edit(0..0, "Y");
    wait_saves(&mut state, &p);
    assert!(state.docs.get(&p).unwrap().external_change);
    assert_eq!(
        std::fs::read_to_string(&p).unwrap(),
        "external",
        "the follow-up save did not overwrite it"
    );
}

#[test]
fn removing_a_doc_lets_its_write_finish_then_drops_it() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "hello")], "a.md", "X");
    autosave_async(&mut state, &p);
    state.docs.remove(&p);
    wait_saves(&mut state, &p);
    assert!(state.docs.get(&p).is_none());
    std::fs::remove_file(&p).unwrap();
    poll_saves(&mut state);
    assert!(!p.exists(), "no write after the delete");
}

#[test]
fn dead_wikilink_opens_confirmation_without_creating_file() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "hello [[Missing]]")]);
    let a = state.vault_path("a.md");
    let missing = a.parent().unwrap().join("Missing.md");
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::OpenLink {
            note: "Missing".into(),
            heading: None,
            from: Some(a),
            new_tab: false,
        },
    );
    assert!(
        !missing.exists(),
        "clicking dead link must not create file immediately"
    );
    let Some(Dialog::Confirm {
        message,
        ok_label,
        on_ok,
        focus,
        ..
    }) = state.dialogs.current.take()
    else {
        panic!("expected Confirm dialog");
    };
    assert!(
        message.starts_with("Note 'Missing' does not exist. Create Missing.md in "),
        "{message}"
    );
    assert_eq!(ok_label, "Create");
    assert!(focus);
    for cmd in on_ok {
        let _ = execute(&mut state, &mut TestPlatform, cmd);
    }
    assert!(missing.exists(), "confirming Create must create Missing.md");
    assert_eq!(state.tabs.active_path(), Some(missing.as_path()));
}

#[test]
fn dead_wikilink_with_an_extension_creates_that_file() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "[[Report.typ]]")]);
    let a = state.vault_path("a.md");
    let report = a.parent().unwrap().join("Report.typ");
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::OpenLink {
            note: "Report.typ".into(),
            heading: None,
            from: Some(a),
            new_tab: false,
        },
    );
    let Some(Dialog::Confirm { message, on_ok, .. }) = state.dialogs.current.take() else {
        panic!("expected Confirm dialog");
    };
    assert!(
        message.starts_with("Note 'Report.typ' does not exist. Create Report.typ in "),
        "{message}"
    );
    for cmd in on_ok {
        let _ = execute(&mut state, &mut TestPlatform, cmd);
    }
    assert!(report.exists());
}

#[test]
fn dead_wikilink_without_roots_reports_error() {
    let (_d, mut state) = crate::test_support::state_with(&[]);
    state.workspace.roots.clear();
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::OpenLink {
            note: "Missing".into(),
            heading: None,
            from: None,
            new_tab: false,
        },
    );
    assert!(state.dialogs.current.is_none());
    assert!(
        state
            .status
            .current()
            .is_some_and(|m| m.error && m.text.contains("Add a folder"))
    );
    assert!(matches!(
        state.status.current().and_then(|m| m.action.as_ref()),
        Some((_, Command::AddRootDialog))
    ));
}

fn open_and_wait(state: &mut AppState<()>, path: &std::path::Path) {
    let _ = execute(
        state,
        &mut TestPlatform,
        Command::OpenPath {
            path: path.to_path_buf(),
            new_tab: false,
            line: None,
        },
    );
    let t0 = std::time::Instant::now();
    while state.is_active_tab_loading() {
        assert!(t0.elapsed() < std::time::Duration::from_secs(30));
        poll_open(state);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

#[test]
fn an_external_change_reloads_in_the_background() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "alpha\nbeta")]);
    let a = state.vault_path("a.md");
    open_and_wait(&mut state, &a);
    let sync_before = state.docs.sync_loads;
    std::thread::sleep(std::time::Duration::from_millis(5));
    std::fs::write(&a, "changed on disk\ngamma").expect("rewrite");
    assert!(state.docs.changed_on_disk(&a));
    let waker = state.waker.clone();
    state.docs.reload_async(&a, waker);
    assert_eq!(
        state.docs.get(&a).expect("doc").text,
        "alpha\nbeta",
        "the old text stays until the read is back"
    );
    let t0 = std::time::Instant::now();
    while state.docs.get(&a).expect("doc").text != "changed on disk\ngamma" {
        assert!(t0.elapsed() < std::time::Duration::from_secs(30));
        poll_open(&mut state);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(
        state.docs.sync_loads, sync_before,
        "the reload must not read on the UI thread"
    );
    let d = state.docs.get(&a).expect("doc");
    assert!(!d.is_dirty() && !d.external_change);
    let runs = d.full_count_runs();
    assert!(
        d.current_lines().is_some(),
        "the line index came from the background read"
    );
    d.counts();
    assert_eq!(
        d.full_count_runs(),
        runs,
        "the word count came from the background read"
    );
}

#[test]
fn the_reload_command_discards_edits_without_reading_on_the_ui_thread() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "alpha\nbeta")]);
    let a = state.vault_path("a.md");
    open_and_wait(&mut state, &a);
    let edit = |state: &mut AppState, insert: &str| {
        let _ = execute(
            state,
            &mut TestPlatform,
            Command::ApplyEdit {
                path: a.clone(),
                range: 0..0,
                insert: insert.into(),
                select: None,
            },
        );
    };
    let reload = |state: &mut AppState, meanwhile: &str| {
        state.docs.prefetch.set_open_paused(true);
        let _ = execute(state, &mut TestPlatform, Command::ReloadDoc(a.clone()));
        let d = state.docs.get(&a).expect("doc");
        assert!(d.text.ends_with("alpha\nbeta") && d.autosave_blocked());
        if !meanwhile.is_empty() {
            edit(state, meanwhile);
        }
        state.docs.prefetch.set_open_paused(false);
        let t0 = std::time::Instant::now();
        while state.docs.reloading() > 0 {
            assert!(t0.elapsed() < std::time::Duration::from_secs(30));
            poll_open(state);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    edit(&mut state, "mine ");
    reload(&mut state, "");
    let d = state.docs.get(&a).expect("doc");
    assert_eq!(d.text, "alpha\nbeta", "also when the file did not change");
    assert!(!d.is_dirty() && !d.external_change);
    edit(&mut state, "mine ");
    reload(&mut state, "later ");
    let d = state.docs.get(&a).expect("doc");
    assert_eq!(d.text, "later mine alpha\nbeta", "typed after the command");
    assert!(d.is_dirty() && d.external_change);
}

fn wait_reloads(state: &mut AppState) {
    let t0 = std::time::Instant::now();
    while state.docs.reloading() > 0 || state.docs.any_saving() || state.docs.checks_pending() > 0 {
        assert!(t0.elapsed() < std::time::Duration::from_secs(30));
        poll_open(state);
        poll_saves(state);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[test]
fn after_a_reload_undo_brings_my_version_back() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "one\ntwo\nthree")], "a.md", "mine ");
    std::fs::write(&p, "one\nTWO theirs\nthree").unwrap();
    state.docs.verify(&p);
    wait_reloads(&mut state);
    assert!(state.docs.get(&p).unwrap().external_change);
    let _ = execute(&mut state, &mut TestPlatform, Command::ReloadDoc(p.clone()));
    wait_reloads(&mut state);
    let d = state.docs.get_mut(&p).unwrap();
    assert_eq!(d.text, "one\nTWO theirs\nthree");
    assert!(!d.is_dirty() && !d.external_change);
    d.undo().expect("the reload is a step");
    assert_eq!(d.text, "mine one\ntwo\nthree");
    assert!(d.is_dirty());
    d.redo().expect("and back");
    assert_eq!(d.text, "one\nTWO theirs\nthree");
    assert!(!d.is_dirty());
    d.undo().expect("undo");
    d.undo().expect("my own step is still there");
    assert_eq!(d.text, "one\ntwo\nthree");
}

#[test]
fn after_keep_mine_undo_shows_the_version_on_disk() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "one\ntwo\nthree")], "a.md", "mine ");
    std::fs::write(&p, "one\nTWO theirs\nthree").unwrap();
    state.docs.verify(&p);
    wait_reloads(&mut state);
    let d = state.docs.get(&p).unwrap();
    d.counts();
    let runs = d.full_count_runs();
    let _ = execute(&mut state, &mut TestPlatform, Command::KeepMine(p.clone()));
    wait_reloads(&mut state);
    let d = state.docs.get(&p).unwrap();
    assert_eq!(d.text, "mine one\ntwo\nthree");
    assert!(d.is_dirty() && !d.external_change);
    d.counts();
    assert_eq!(d.full_count_runs(), runs, "my text was not counted again");
    assert!(save_path(&mut state, &p, false));
    let disk = |p: &std::path::Path| std::fs::read_to_string(p).unwrap();
    assert_eq!(disk(&p), "mine one\ntwo\nthree");
    let d = state.docs.get_mut(&p).unwrap();
    d.undo().expect("their version is one step away");
    assert_eq!(d.text, "one\nTWO theirs\nthree");
    assert!(save_path(&mut state, &p, false));
    assert_eq!(disk(&p), "one\nTWO theirs\nthree");
    let d = state.docs.get_mut(&p).unwrap();
    d.undo().expect("mine again");
    assert_eq!(d.text, "mine one\ntwo\nthree");
    d.undo().expect("my own step");
    assert_eq!(d.text, "one\ntwo\nthree");
}

#[test]
fn a_clean_note_reloaded_after_an_outside_write_keeps_its_undo_steps() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "one\ntwo")], "a.md", "1 ");
    state.docs.wait_undo();
    assert!(state.docs.get_mut(&p).unwrap().apply_edit(0..0, "2 "));
    assert!(save_path(&mut state, &p, false));
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&p, "2 1 one\ntwo\nfrom the sync client").unwrap();
    state.docs.verify(&p);
    wait_reloads(&mut state);
    let d = state.docs.get_mut(&p).unwrap();
    assert_eq!(d.text, "2 1 one\ntwo\nfrom the sync client");
    assert!(!d.is_dirty() && d.history_dropped.is_none());
    for text in ["2 1 one\ntwo", "1 one\ntwo", "one\ntwo"] {
        d.undo().expect("a step");
        assert_eq!(d.text, text);
    }
}

#[test]
fn a_reload_never_trades_my_text_for_a_damaged_file() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "one")], "a.md", "mine ");
    std::fs::write(&p, b"caf\xe9").unwrap();
    let _ = execute(&mut state, &mut TestPlatform, Command::ReloadDoc(p.clone()));
    wait_reloads(&mut state);
    let d = state.docs.get(&p).unwrap();
    assert_eq!(d.text, "mine one");
    assert!(d.is_dirty() && d.external_change && !d.read_only);
    let m = state.status.current().expect("a message");
    assert!(m.error && m.text.contains("UTF-8"), "{}", m.text);
}

#[test]
fn keep_mine_and_save_at_once_writes_my_version() {
    for (theirs, all) in [
        (&b"theirs"[..], false),
        (b"\0 not text", false),
        (b"theirs", true),
    ] {
        let (_d, mut state, p) = dirty_doc(&[("a.md", "one")], "a.md", "mine ");
        std::fs::write(&p, theirs).unwrap();
        state.docs.verify(&p);
        wait_reloads(&mut state);
        state.docs.prefetch.set_open_paused(true);
        let _ = execute(&mut state, &mut TestPlatform, Command::KeepMine(p.clone()));
        if all {
            save_all_force(&mut state);
        } else {
            save_path_async(&mut state, &p, true);
        }
        state.docs.prefetch.set_open_paused(false);
        wait_reloads(&mut state);
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "mine one");
        let d = state.docs.get(&p).unwrap();
        assert!(!d.is_dirty() && !d.external_change && d.save_error.is_none());
    }
}

fn in_conflict_and_keeping_mine(state: &mut AppState, p: &Path) {
    std::fs::write(p, "theirs").unwrap();
    state.docs.verify(p);
    wait_reloads(state);
    assert!(state.docs.get(p).unwrap().external_change);
    state.docs.prefetch.set_open_paused(true);
    let _ = execute(state, &mut TestPlatform, Command::KeepMine(p.to_path_buf()));
}

#[test]
fn quitting_while_keep_mine_reads_does_not_drop_an_untitled_note() {
    let (_d, mut state) = crate::test_support::state_with(&[]);
    assert!(state.config.restore_session && state.start_untitled("mine"));
    let p = state.tabs.active_path().unwrap().to_path_buf();
    assert!(save_path(&mut state, &p, false));
    state.docs.get_mut(&p).unwrap().apply_edit(0..0, "still ");
    std::thread::sleep(std::time::Duration::from_millis(20));
    in_conflict_and_keeping_mine(&mut state, &p);
    let _ = execute(&mut state, &mut TestPlatform, Command::Quit);
    run_queued(&mut state);
    assert!(!state.quit_ok);
    assert!(matches!(
        state.dialogs.current,
        Some(Dialog::Unsaved { .. })
    ));
    state.docs.prefetch.set_open_paused(false);
    wait_reloads(&mut state);
    let _ = execute(&mut state, &mut TestPlatform, Command::Quit);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "still mine");
}

#[test]
fn a_tab_closed_while_keep_mine_reads_is_still_saved() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "one")], "a.md", "mine ");
    state.tabs.push_tab(p.clone(), ViewMode::Source, true);
    in_conflict_and_keeping_mine(&mut state, &p);
    let close = Command::CloseTabByPath {
        path: p.clone(),
        discard: false,
    };
    let _ = execute(&mut state, &mut TestPlatform, close);
    assert!(!state.tabs.is_open(&p));
    state.docs.prefetch.set_open_paused(false);
    wait_reloads(&mut state);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "mine one");
}

#[test]
fn a_renamed_note_still_keeps_mine() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "one")], "a.md", "mine ");
    in_conflict_and_keeping_mine(&mut state, &p);
    let to = state.vault_path("b.md");
    std::fs::rename(&p, &to).unwrap();
    state.docs.rename(&p, &to);
    state.docs.prefetch.set_open_paused(false);
    wait_reloads(&mut state);
    assert!(!state.docs.get(&to).unwrap().external_change);
    assert!(save_path(&mut state, &to, false));
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "mine one");
}

#[cfg(unix)]
#[test]
fn a_version_that_cannot_be_read_is_not_overwritten_by_keep_mine() {
    use std::os::unix::fs::PermissionsExt;
    let (_d, mut state, p) = dirty_doc(&[("a.md", "one")], "a.md", "mine ");
    in_conflict_and_keeping_mine(&mut state, &p);
    let mode = |m| std::fs::set_permissions(&p, PermissionsExt::from_mode(m)).unwrap();
    mode(0o200);
    if std::fs::read(&p).is_ok() {
        return;
    }
    save_path_async(&mut state, &p, true);
    state.docs.prefetch.set_open_paused(false);
    wait_reloads(&mut state);
    mode(0o600);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "theirs");
    assert!(state.docs.get(&p).unwrap().external_change);
    let told = state.status.current().is_some_and(|m| m.error);
    assert!(told);
}

#[test]
fn a_failed_reload_of_an_unsaved_note_leaves_autosave_on() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "one")], "a.md", "mine ");
    let content = std::fs::read(&p).unwrap();
    for bad in [None, Some(&b"\0 not text"[..])] {
        match bad {
            None => std::fs::remove_file(&p).unwrap(),
            Some(b) => std::fs::write(&p, b).unwrap(),
        }
        for _ in 0..2 {
            state.docs.reload_discarding(&p, state.waker.clone());
        }
        wait_reloads(&mut state);
        assert!(!state.docs.get(&p).unwrap().external_change);
        assert_eq!(state.docs.get(&p).unwrap().text, "mine one");
    }
    std::fs::write(&p, content).unwrap();
}

#[test]
fn a_locked_file_on_windows_leads_to_retry_and_a_read_only_one_to_save_as() {
    use std::io::{Error, ErrorKind};
    let own = Error::new(ErrorKind::PermissionDenied, "read-only file");
    let system = Error::from_raw_os_error(if cfg!(windows) { 5 } else { 13 });
    assert_eq!(system.kind(), ErrorKind::PermissionDenied);
    let on = |windows| [&own, &system].map(|e| save::needs_another_place(e, windows));
    assert_eq!((on(true), on(false)), ([true, false], [true, true]));
}

#[cfg(windows)]
#[test]
fn a_note_another_program_holds_for_a_moment_is_not_in_conflict() {
    use std::os::windows::fs::OpenOptionsExt;
    let (_d, mut state, p) = dirty_doc(&[("a.md", "one")], "a.md", "mine ");
    let hold = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&p)
        .unwrap();
    assert!(state.docs.save(&p).is_err());
    state.docs.verify(&p);
    wait_reloads(&mut state);
    let d = state.docs.get(&p).unwrap();
    assert!(!d.external_change && d.is_dirty(), "only busy");
    drop(hold);
    state.docs.save(&p).unwrap();
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "mine one");
}

#[test]
fn a_note_in_conflict_saved_under_a_new_name_is_an_ordinary_note() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "one")], "a.md", "mine ");
    state.tabs.push_tab(p.clone(), ViewMode::Source, true);
    let d = state.docs.get_mut(&p).unwrap();
    (d.external_change, d.deleted) = (true, true);
    let to = state.vault_path("b.md");
    let cmd = Command::SaveAsTo {
        from: p,
        to: to.clone(),
        after: AfterSave::Nothing,
    };
    let _ = execute(&mut state, &mut TestPlatform, cmd);
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "mine one");
    assert!(!state.docs.get(&to).unwrap().is_stuck());
}

#[test]
fn a_note_that_is_not_saved_any_more_says_so_once() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "one"), ("b.md", "two")], "a.md", "mine ");
    tell_stuck(&mut state);
    assert!(state.status.current().is_none(), "only unsaved: no message");
    let conflict = |state: &mut AppState, text: &str| {
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&p, text).unwrap();
        state.docs.verify(&p);
        wait_reloads(state);
        assert!(state.docs.get(&p).unwrap().external_change);
        state.status.msgs.clear();
        tell_stuck(state);
        tell_stuck(state);
        state.status.msgs.len()
    };
    assert_eq!(conflict(&mut state, "theirs"), 1);
    let m = state.status.current().expect("a message");
    assert!(m.error && m.text.starts_with("a.md "), "{}", m.text);
    assert_eq!(conflict(&mut state, "theirs again"), 0, "already told");
    let _ = execute(&mut state, &mut TestPlatform, Command::KeepMine(p.clone()));
    wait_reloads(&mut state);
    tell_stuck(&mut state);
    assert_eq!(conflict(&mut state, "a new conflict"), 1);
    let b = state.vault_path("b.md");
    open_and_wait(&mut state, &b);
    state.docs.get_mut(&p).unwrap().external_change = false;
    tell_stuck(&mut state);
    state.docs.get_mut(&p).unwrap().deleted = true;
    state.status.msgs.clear();
    let wait = tell_stuck(&mut state).expect("asks to be called again");
    assert!(state.status.current().is_none(), "it may have been moved");
    std::thread::sleep(wait);
    assert_eq!(tell_stuck(&mut state), None);
    let m = state.status.current().expect("a message");
    assert!(m.text.contains("deleted"), "{}", m.text);
    let (_, show) = m
        .action
        .clone()
        .expect("a way to the note in the background");
    let _ = execute(&mut state, &mut TestPlatform, show);
    assert_eq!(state.tabs.active_path(), Some(p.as_path()));
    assert_eq!(state.tabs.tabs.len(), 2);
}

#[test]
fn a_rescan_checks_the_open_notes_too() {
    let files = [("a.md", "one"), ("dir/b.md", "two"), ("c.md", "three")];
    let (_d, mut state) = crate::test_support::state_with(&files);
    let [a, b, c] = files.map(|f| state.vault_path(f.0));
    for p in [&a, &b, &c] {
        state.docs.open(p).unwrap();
    }
    assert!(state.start_untitled("x"));
    let new = state.tabs.active_path().unwrap().to_path_buf();
    save_path(&mut state, &new, false);
    assert!(new.exists());
    state.docs.get_mut(&new).unwrap().apply_edit(0..1, "");
    save_path(&mut state, &new, false);
    assert!(!new.exists(), "an empty untitled note has no file");
    let mut rescan = |text: &str| {
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&a, text).unwrap();
        let _ = execute(&mut state, &mut TestPlatform, Command::Rescan);
        wait_reloads(&mut state);
        assert_eq!(state.docs.get(&a).unwrap().text, text);
        [&a, &b, &c, &new].map(|p| state.docs.get(p).unwrap().deleted)
    };
    let dir = b.parent().unwrap();
    std::fs::rename(dir, dir.with_file_name("moved")).unwrap();
    assert_eq!(rescan("from git"), [false, true, false, false]);
    std::fs::rename(dir.with_file_name("moved"), dir).unwrap();
    assert_eq!(rescan("again"), [false; 4], "the file is back");
}

#[test]
fn a_rescue_keeps_every_unsaved_text_and_leaves_the_files_alone() {
    let files = [
        ("typed.md", "one"),
        ("conflict.md", "two"),
        ("deleted.md", "three"),
        ("saved.md", "four"),
    ];
    let (d, mut state) = crate::test_support::state_with(&files);
    let paths = files.map(|f| state.vault_path(f.0));
    for p in &paths {
        state.docs.open(p).unwrap();
    }
    for p in &paths[..2] {
        state.docs.get_mut(p).unwrap().apply_edit(0..0, "new ");
    }
    std::fs::write(&paths[1], "theirs").unwrap();
    state.docs.get_mut(&paths[1]).unwrap().external_change = true;
    std::fs::remove_file(&paths[2]).unwrap();
    state.docs.get_mut(&paths[2]).unwrap().deleted = true;
    assert!(state.start_untitled("draft"));
    let draft = state.tabs.active_path().unwrap().to_path_buf();
    let message = rescue(&mut state);
    let on_disk = |p: &PathBuf| std::fs::read_to_string(p).unwrap_or_default();
    assert_eq!(paths.each_ref().map(on_disk), ["one", "theirs", "", "four"]);
    assert!(!paths[2].exists() && !draft.exists());
    let dir = state.tabs.untitled_dir.clone();
    let mut kept: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| on_disk(&e.unwrap().path()))
        .collect();
    kept.sort();
    assert_eq!(kept, ["draft", "new one", "new two", "three"]);
    for name in ["typed.md", "conflict.md", "deleted.md", "Untitled"] {
        assert!(message.contains(name), "{message}");
    }
    assert!(!message.contains("saved.md"));
    drop(state);
    let locks = iron_sheets_core::paths::AppDirs::at(&d.path().join("home")).locks();
    let none = std::collections::HashMap::new();
    let offered = iron_sheets_core::instance::idle_notes(&dir, &locks, 2, None, Some(&none));
    assert_eq!(offered.iter().filter(|n| n.lost).count(), 4);
}

#[test]
fn a_rescue_that_cannot_write_says_so_and_nothing_unsaved_means_no_message() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "one")]);
    let p = state.vault_path("a.md");
    state.docs.open(&p).unwrap();
    assert_eq!(rescue(&mut state), "");
    state.docs.get_mut(&p).unwrap().apply_edit(0..0, "new ");
    let dir = state.tabs.untitled_dir.clone();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::write(&dir, "a file in the way").unwrap();
    let message = rescue(&mut state);
    assert!(
        message.contains("Cannot save") && message.contains("a.md"),
        "{message}"
    );
}

#[test]
fn save_again_on_a_deleted_note_keeps_its_undo_steps() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "one")], "a.md", "1");
    state.docs.wait_undo();
    save_path(&mut state, &p, false);
    std::fs::remove_file(&p).unwrap();
    state.docs.get_mut(&p).unwrap().deleted = true;
    let _ = execute(&mut state, &mut TestPlatform, Command::SaveAgain(p.clone()));
    wait_saves(&mut state, &p);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "1one");
    let doc = state.docs.get_mut(&p).unwrap();
    assert!(!doc.is_dirty() && !doc.deleted);
    doc.apply_edit(0..0, "2");
    assert!(doc.undo().is_some() && doc.undo().is_some());
    assert_eq!(doc.text, "one");
}

#[test]
fn a_viewed_file_that_is_deleted_is_not_called_unsaved() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "one")]);
    let pic = state.vault_path("pic.png");
    std::fs::write(&pic, "x").unwrap();
    state.docs.open(&pic).unwrap();
    state.docs.get_mut(&pic).unwrap().deleted = true;
    tell_stuck(&mut state);
    assert!(state.status.current().is_none());
    assert!(!state.docs.get(&pic).unwrap().is_stuck());
}

#[test]
fn a_repeated_autosave_error_is_told_once_and_an_explicit_save_always_answers() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "one")], "a.md", "mine ");
    make_read_only(&p);
    let mut told = Vec::new();
    for explicit in [false, false, true, true] {
        state.status.msgs.clear();
        if explicit {
            save_path_async(&mut state, &p, true);
        } else {
            autosave_async(&mut state, &p);
        }
        wait_saves(&mut state, &p);
        told.push(state.status.msgs.len());
    }
    assert_eq!(told, [1, 0, 1, 1]);
}

#[test]
fn a_save_that_works_again_ends_the_error_about_the_note() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "one")], "a.md", "mine ");
    let shown = |state: &mut AppState| {
        tell_stuck(state);
        state.status.current().map(|m| (m.error, m.text.clone()))
    };
    let before = std::fs::metadata(&p).unwrap().permissions();
    make_read_only(&p);
    save_path_async(&mut state, &p, true);
    wait_saves(&mut state, &p);
    let (error, text) = shown(&mut state).expect("told");
    assert!(error && text.contains("Cannot save"), "{text}");
    std::fs::set_permissions(&p, before).unwrap();
    save_path_async(&mut state, &p, true);
    wait_saves(&mut state, &p);
    assert_eq!(shown(&mut state), Some((false, "Saved".into())));

    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&p, "theirs").unwrap();
    state.docs.get_mut(&p).unwrap().apply_edit(0..0, "more ");
    state.docs.verify(&p);
    wait_reloads(&mut state);
    let (error, text) = shown(&mut state).expect("told");
    assert!(error && text.contains("changed on disk"), "{text}");
    let _ = execute(&mut state, &mut TestPlatform, Command::KeepMine(p.clone()));
    wait_reloads(&mut state);
    save_path_async(&mut state, &p, true);
    wait_saves(&mut state, &p);
    assert_eq!(shown(&mut state), Some((false, "Saved".into())));
}

#[test]
fn the_message_about_a_changed_file_goes_when_the_file_is_deleted() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "one")], "a.md", "mine ");
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&p, "theirs").unwrap();
    state.docs.verify(&p);
    wait_reloads(&mut state);
    tell_stuck(&mut state);
    let said = |state: &AppState| state.status.current().map(|m| m.text.clone());
    assert!(said(&state).is_some_and(|t| t.contains("changed on disk")));
    std::fs::remove_file(&p).unwrap();
    state.docs.get_mut(&p).unwrap().deleted = true;
    tell_stuck(&mut state);
    assert_eq!(said(&state), None);
}

#[test]
fn a_conflict_can_be_solved_from_the_palette() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "one")], "a.md", "mine ");
    open_and_wait(&mut state, &p);
    let make = |state: &AppState, id: &str| {
        let c = all_commands().iter().find(|c| c.id == id).expect(id);
        (c.make)(&state.tabs)
    };
    let keep = make(&state, "file.keep_mine").expect("offered");
    let _ = execute(&mut state, &mut TestPlatform, keep.clone());
    assert_eq!(state.docs.reloading(), 0, "nothing to decide");
    assert!(state.status.current().is_some_and(|m| !m.error));
    std::fs::write(&p, "theirs").unwrap();
    state.docs.verify(&p);
    wait_reloads(&mut state);
    let _ = execute(&mut state, &mut TestPlatform, keep);
    wait_reloads(&mut state);
    assert_eq!(state.docs.get(&p).unwrap().text, "mine one");
    let reload = make(&state, "file.reload").expect("offered");
    let _ = execute(&mut state, &mut TestPlatform, reload);
    wait_reloads(&mut state);
    assert_eq!(state.docs.get(&p).unwrap().text, "theirs");
    std::fs::remove_file(&p).unwrap();
    state.docs.get_mut(&p).unwrap().deleted = true;
    let again = make(&state, "file.save_again").expect("offered");
    let _ = execute(&mut state, &mut TestPlatform, again);
    wait_saves(&mut state, &p);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "theirs");
    let _ = execute(&mut state, &mut TestPlatform, Command::NewTab);
    for id in ["file.keep_mine", "file.reload", "file.save_again"] {
        assert!(make(&state, id).is_none(), "{id} needs a note");
    }
}

#[test]
fn keeping_or_saving_the_edits_cancels_a_reload_still_being_read() {
    for (cmd, autosave) in [("keep", false), ("save", false), ("save first", false)] {
        let (_d, mut state) = crate::test_support::state_with(&[("a.md", "disk")]);
        state.config.autosave = autosave;
        let a = state.vault_path("a.md");
        open_and_wait(&mut state, &a);
        let run = |state: &mut AppState, c: Command| {
            let _ = execute(state, &mut TestPlatform, c);
        };
        run(
            &mut state,
            Command::ApplyEdit {
                path: a.clone(),
                range: 0..0,
                insert: "mine ".into(),
                select: None,
            },
        );
        if cmd == "save first" {
            save_path_async(&mut state, &a, false);
        }
        run(&mut state, Command::ReloadDoc(a.clone()));
        let t0 = std::time::Instant::now();
        while state.docs.prefetch.has_pending_open(&a) {
            assert!(t0.elapsed() < std::time::Duration::from_secs(30));
            std::thread::yield_now();
        }
        match cmd {
            "keep" => run(&mut state, Command::KeepMine(a.clone())),
            "save" => save_path_async(&mut state, &a, true),
            _ => {}
        }
        while state.docs.reloading() > 0 || state.docs.is_saving(&a) {
            assert!(t0.elapsed() < std::time::Duration::from_secs(30));
            poll_open(&mut state);
            poll_saves(&mut state);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let d = state.docs.get(&a).expect("doc");
        assert_eq!(d.text, "mine disk", "{cmd}");
        assert!(!d.external_change, "{cmd}");
        assert_eq!(d.is_dirty(), cmd == "keep", "{cmd}");
        let disk = std::fs::read_to_string(&a).expect("read");
        assert_eq!(disk == "mine disk", cmd != "keep", "{cmd}");
    }
}

#[test]
fn autosave_does_not_write_text_a_reload_is_discarding() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "disk")]);
    let a = state.vault_path("a.md");
    open_and_wait(&mut state, &a);
    let edit = Command::ApplyEdit {
        path: a.clone(),
        range: 0..0,
        insert: "mine ".into(),
        select: None,
    };
    let _ = execute(&mut state, &mut TestPlatform, edit);
    let _ = execute(&mut state, &mut TestPlatform, Command::ReloadDoc(a.clone()));
    state.docs.get_mut(&a).expect("doc").external_change = false;
    autosave_async(&mut state, &a);
    let t0 = std::time::Instant::now();
    while state.docs.reloading() > 0 || state.docs.is_saving(&a) {
        assert!(t0.elapsed() < std::time::Duration::from_secs(30));
        poll_open(&mut state);
        poll_saves(&mut state);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(state.docs.get(&a).expect("doc").text, "disk");
    assert_eq!(std::fs::read_to_string(&a).expect("read"), "disk");
}

#[test]
fn the_index_holds_the_disk_text_after_a_reload() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "# Disk\n")]);
    let a = state.vault_path("a.md");
    open_and_wait(&mut state, &a);
    state.docs.prefetch.set_open_paused(true);
    let _ = execute(&mut state, &mut TestPlatform, Command::ReloadDoc(a.clone()));
    state.indexer.update_from_text(&a, "# Discarded\n");
    state.docs.prefetch.set_open_paused(false);
    let t0 = std::time::Instant::now();
    while state.docs.reloading() > 0 {
        assert!(t0.elapsed() < std::time::Duration::from_secs(30));
        poll_open(&mut state);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(state.indexer.wait_idle(std::time::Duration::from_secs(10)));
    let ix = state.indexer.index();
    let ix = ix.read();
    let note = ix.by_path(&a).and_then(|id| ix.get(id)).expect("note");
    assert_eq!(note.headings[0].text, "Disk");
}

#[test]
#[ignore = "perf measurement"]
fn ui_thread_time_of_the_reload_command_at_5mb() {
    let para = "A paragraph with some words in it and a bit more text.\n\n";
    let text = para.repeat(93_000);
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", text.as_str())]);
    let a = state.vault_path("a.md");
    open_and_wait(&mut state, &a);
    let word = |w: &str| {
        let half = para.repeat(46_500);
        format!("{half}{w}\n{half}")
    };
    let all = |w: &str| text.replace("bit", w);
    let cases = [
        ("same text", [text.clone(), text.clone()]),
        ("a word in the middle", [word("one"), word("two")]),
        ("every paragraph", [all("lot"), all("tad")]),
    ];
    for (what, texts) in cases {
        let worst = [0, 1, 0, 1, 0, 1].map(|k| {
            std::fs::write(&a, &texts[k]).expect("write");
            let _ = state.docs.get(&a).expect("doc").shared_text();
            let step = |state: &mut AppState<()>, f: &dyn Fn(&mut AppState<()>)| {
                let t = std::time::Instant::now();
                f(state);
                state.docs.get_mut(&a).expect("doc").line_index();
                let _ = state.docs.get(&a).expect("doc").counts();
                t.elapsed()
            };
            let mut worst = step(&mut state, &|state| {
                let _ = execute(state, &mut TestPlatform, Command::ReloadDoc(a.clone()));
            });
            while state.docs.reloading() > 0 {
                worst = worst.max(step(&mut state, &|state| {
                    poll_open(state);
                }));
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            assert!(state.docs.get(&a).expect("doc").text == texts[k]);
            worst.as_secs_f64() * 1000.0
        });
        println!("PERF reload command, 5 MB note, {what}: longest UI thread step {worst:.2?} ms");
    }
}

#[test]
fn a_background_reload_keeps_edits_made_meanwhile() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "alpha\nbeta")]);
    let a = state.vault_path("a.md");
    open_and_wait(&mut state, &a);
    std::thread::sleep(std::time::Duration::from_millis(5));
    std::fs::write(&a, "changed on disk\ngamma").expect("rewrite");
    state.docs.prefetch.set_open_paused(true);
    let waker = state.waker.clone();
    state.docs.reload_async(&a, waker);
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::ApplyEdit {
            path: a.clone(),
            range: 0..0,
            insert: "mine ".into(),
            select: None,
        },
    );
    state.docs.prefetch.set_open_paused(false);
    let t0 = std::time::Instant::now();
    while !state.docs.get(&a).expect("doc").external_change {
        assert!(t0.elapsed() < std::time::Duration::from_secs(30));
        poll_open(&mut state);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let d = state.docs.get(&a).expect("doc");
    assert_eq!(d.text, "mine alpha\nbeta", "the user's edit is kept");
    assert!(d.is_dirty());
}

#[test]
fn the_links_of_the_active_note_are_prefetched_in_the_background() {
    let (_d, mut state) = crate::test_support::state_with(&[
        (
            "hub.md",
            "See [[A]] and [[B|alias]] plus ![[C]] and [[Missing]].\n",
        ),
        ("A.md", "aaa"),
        ("B.md", "bbb"),
        ("C.md", "ccc"),
    ]);
    let hub = state.vault_path("hub.md");
    open_and_wait(&mut state, &hub);
    let mut queued = 0;
    while prefetch_link_targets(&mut state) {
        state
            .docs
            .prefetch
            .wait_idle(std::time::Duration::from_secs(30));
        queued += 1;
    }
    assert_eq!(
        queued, 3,
        "A, B and the embed C; Missing resolves to nothing"
    );
    for n in ["A.md", "B.md", "C.md"] {
        assert!(state.docs.prefetch.has(&state.vault_path(n)), "{n} cached");
    }
    assert!(
        !prefetch_link_targets(&mut state),
        "the same note is not queued twice"
    );
    let a = state.vault_path("A.md");
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::OpenPath {
            path: a.clone(),
            new_tab: true,
            line: None,
        },
    );
    assert!(
        state.docs.get(&a).is_some_and(|d| d.text == "aaa"),
        "a prefetched link opens from the cache without a loading state"
    );
}

#[test]
fn link_prefetch_waits_for_the_reader_and_follows_the_index() {
    let (_d, mut state) = crate::test_support::state_with(&[("A.md", "aaa")]);
    let a = state.vault_path("A.md");
    let late = state.vault_path("late.md");
    std::fs::write(&late, "see [[A]]\n").expect("write");
    open_and_wait(&mut state, &late);
    state.docs.prefetch.set_open_paused(true);
    let waker = state.waker.clone();
    state.docs.prefetch.request_open(&a, waker);
    assert!(
        prefetch_link_targets(&mut state),
        "it asks for another frame while the reader is busy"
    );
    assert!(!state.docs.prefetch.has(&a));
    state.docs.prefetch.set_open_paused(false);
    state
        .docs
        .prefetch
        .wait_idle(std::time::Duration::from_secs(30));
    let _ = state.docs.take_open(&a);
    if !prefetch_link_targets(&mut state) {
        state.indexer.update_from_text(&late, "see [[A]]\n");
        state.indexer.wait_idle(std::time::Duration::from_secs(10));
    }
    while prefetch_link_targets(&mut state) {
        state
            .docs
            .prefetch
            .wait_idle(std::time::Duration::from_secs(30));
    }
    assert!(
        state.docs.prefetch.has(&a),
        "the link is prefetched once the reader and the index are ready"
    );
}

#[test]
#[ignore = "perf measurement"]
fn typing_pause_at_50k_notes_keeps_the_index_generation_and_the_palette_cache() {
    let (_d, mut state) = crate::test_support::state_with_many(50_000);
    let path = state.vault_path("f000/Note Ünï 00000.md");
    open_and_wait(&mut state, &path);
    let index = state.indexer.index();
    let generation = || index.read().generation();
    let mut m = crate::palette_model::PaletteModel::default();
    m.begin(crate::palette_model::PaletteMode::Files);
    m.query = "note 12".into();
    m.refresh(&state);
    let g0 = generation();
    let end = state.docs.get(&path).map(|d| d.text.len()).expect("doc");
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::ApplyEdit {
            path: path.clone(),
            range: end..end,
            insert: "some more prose here\n".into(),
            select: None,
        },
    );
    let text = state.docs.get(&path).map(|d| d.text.clone()).expect("doc");
    state.indexer.update_from_text(&path, text.as_str());
    assert!(state.indexer.wait_idle(std::time::Duration::from_secs(30)));
    let after_typing = generation() - g0;
    save_one(&mut state, &path);
    assert!(state.indexer.wait_idle(std::time::Duration::from_secs(30)));
    let after_save = generation() - g0;
    let mut samples = Vec::new();
    for q in ["note 1234", "note 12345", "note 123456"] {
        m.query = q.into();
        let t = std::time::Instant::now();
        m.refresh(&state);
        samples.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    println!(
        "PERF typing pause at 50k notes: generation bumps after the re-index {after_typing}, after the save {after_save}; quick-open keystrokes after it {:.1} / {:.1} / {:.1} ms",
        samples[0], samples[1], samples[2]
    );
    for i in 1..=3 {
        let g = generation();
        let text = "\n".repeat(i) + &text;
        state.indexer.update_from_text(&path, text.as_str());
        assert!(state.indexer.wait_idle(std::time::Duration::from_secs(30)));
        m.query = format!("note 12{i}");
        let t = std::time::Instant::now();
        m.refresh(&state);
        while m.pending.is_some() {
            assert!(t.elapsed() < std::time::Duration::from_secs(10));
            std::thread::sleep(std::time::Duration::from_micros(200));
            m.refresh(&state);
        }
        println!(
            "PERF lines moved at 50k notes: generation bumps {}, quick-open results after {:.1} ms",
            generation() - g,
            t.elapsed().as_secs_f64() * 1000.0
        );
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

#[test]
fn history_back_evicted_note_is_non_blocking_and_restores_cursor_and_scroll() {
    let (_d, mut state) =
        crate::test_support::state_with(&[("a.md", "alpha\nbeta\ngamma"), ("b.md", "second")]);
    let a = state.vault_path("a.md");
    let b = state.vault_path("b.md");
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::OpenPath {
            path: a.clone(),
            new_tab: false,
            line: None,
        },
    );
    let t0 = std::time::Instant::now();
    while state.is_active_tab_loading() {
        assert!(t0.elapsed() < std::time::Duration::from_secs(30));
        poll_open(&mut state);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    state.tabs.tabs[0].cursor = Some(6..6);
    state.tabs.tabs[0].editor_scroll.offset = 123.5;

    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::OpenPath {
            path: b,
            new_tab: false,
            line: None,
        },
    );
    let t0 = std::time::Instant::now();
    while state.is_active_tab_loading() {
        assert!(t0.elapsed() < std::time::Duration::from_secs(30));
        poll_open(&mut state);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(state.docs.get(&a).is_none());
    let sync_before = state.docs.sync_loads;

    state.docs.prefetch.set_open_paused(true);
    let _ = execute(&mut state, &mut TestPlatform, Command::HistoryBack);
    assert_eq!(
        state.docs.sync_loads, sync_before,
        "HistoryBack must not sync-load"
    );
    assert_eq!(state.tabs.active_path(), Some(a.as_path()));
    assert!(state.is_active_tab_loading());

    state.docs.prefetch.set_open_paused(false);
    let t0 = std::time::Instant::now();
    while state.is_active_tab_loading() {
        assert!(t0.elapsed() < std::time::Duration::from_secs(30));
        poll_open(&mut state);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(
        state.docs.sync_loads, sync_before,
        "async poll_open must not sync-load"
    );
    assert_eq!(state.tabs.tabs[0].pending_cursor, Some(6..6));
    assert_eq!(state.tabs.tabs[0].editor_scroll.force, Some(123.5));
}

#[test]
fn history_back_failed_load_rolls_back_without_corrupting_history() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "alpha"), ("b.md", "beta")]);
    let a = state.vault_path("a.md");
    let b = state.vault_path("b.md");
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::OpenPath {
            path: a.clone(),
            new_tab: false,
            line: None,
        },
    );
    while state.is_active_tab_loading() {
        poll_open(&mut state);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::OpenPath {
            path: b.clone(),
            new_tab: false,
            line: None,
        },
    );
    while state.is_active_tab_loading() {
        poll_open(&mut state);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    std::fs::remove_file(&a).unwrap();
    let _ = execute(&mut state, &mut TestPlatform, Command::HistoryBack);
    let t0 = std::time::Instant::now();
    while state.tabs.tabs[0].path == a && t0.elapsed() < std::time::Duration::from_secs(30) {
        poll_open(&mut state);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(state.tabs.tabs.len(), 2);
    assert_eq!(state.tabs.active_path(), Some(a.as_path()));
    assert!(state.tabs.tabs[1].load_error.is_some());
    assert_eq!(state.tabs.tabs[0].path, b);
    assert_eq!(state.tabs.tabs[0].hist_pos, 1);
    assert_eq!(state.tabs.tabs[0].history, vec![a, b]);
    assert!(
        state
            .status
            .current()
            .is_some_and(|m| m.error && m.text.contains("Cannot open"))
    );
}

#[test]
fn reopen_closed_tab_and_unloaded_untitled_do_not_sync_load() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "alpha")]);
    let a = state.vault_path("a.md");
    state.tabs.closed.push(a.clone().into());
    let sync_before = state.docs.sync_loads;
    state.docs.prefetch.set_open_paused(true);
    let _ = execute(&mut state, &mut TestPlatform, Command::ReopenClosedTab);
    assert_eq!(state.docs.sync_loads, sync_before);
    assert_eq!(state.tabs.active_path(), Some(a.as_path()));
    state.docs.prefetch.set_open_paused(false);

    let u = iron_sheets_core::untitled::path_for(&state.tabs.untitled_dir, 9);
    std::fs::create_dir_all(u.parent().unwrap()).unwrap();
    std::fs::write(&u, "saved untitled content").unwrap();
    let idx = state.tabs.new_untitled(u.clone(), ViewMode::Source);
    assert!(state.docs.get(&u).is_none());
    let _ = execute(&mut state, &mut TestPlatform, Command::CloseTab(idx));
    assert_eq!(
        state.docs.sync_loads, sync_before,
        "CloseTab on unloaded untitled must not sync-open"
    );
    assert!(u.exists(), "unloaded untitled file must not be deleted");
    assert!(state.tabs.is_open(&u), "tab stays open until loaded");
}

#[test]
fn line_start_counts_newlines_and_stops_at_the_end() {
    let t = "a\nbb\nc";
    assert_eq!(
        [0, 1, 2, 3, 9].map(|l| nth_line_start(t, l)),
        [0, 2, 5, 6, 6]
    );
    assert_eq!(nth_line_start("", 1), 0);
}

#[test]
fn insert_text_with_a_cursor_past_the_end_inserts_at_the_end() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "abc")]);
    crate::test_support::activate_tab(&mut state, "a.md");
    let p = state.vault_path("a.md");
    state.docs.open(&p).unwrap();
    state.tabs.tabs[0].cursor = Some(10..12);
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::InsertText("x".into()),
    );
    for c in std::mem::take(&mut state.commands) {
        let _ = execute(&mut state, &mut TestPlatform, c);
    }
    assert_eq!(doc_text(&state, &p), "abcx");
    assert_eq!(state.tabs.tabs[0].pending_cursor, Some(4..4));
    state.docs.get_mut(&p).unwrap().apply_edit(0..4, "é");
    state.tabs.tabs[0].cursor = Some(1..1);
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::InsertText("y".into()),
    );
    for c in std::mem::take(&mut state.commands) {
        let _ = execute(&mut state, &mut TestPlatform, c);
    }
    assert_eq!(doc_text(&state, &p), "yé");
}

#[test]
fn save_as_folders_never_hold_an_empty_path() {
    let dirs = save::save_as_dirs(Err(std::io::Error::other("gone")));
    assert!(
        dirs.iter().all(|(_, p)| !p.as_os_str().is_empty()),
        "{dirs:?}"
    );
    let d = PathBuf::from("x");
    let dirs = save::save_as_dirs(Ok(d.clone()));
    let (last, home) = dirs.split_last().unwrap();
    assert_eq!(last, &("Current folder".to_string(), d));
    assert!(home.len() <= 1, "{home:?}");
    for (label, dir) in home {
        assert_eq!(label, "Home folder");
        assert_eq!(save::save_as_dirs(Ok(dir.clone())), home, "listed once");
    }
}

#[test]
fn next_tab_without_an_active_tab_activates_the_first() {
    let (_d, mut state) = four_tabs();
    state.tabs.active = None;
    let _ = execute(&mut state, &mut TestPlatform, Command::NextTab);
    assert_eq!(state.tabs.active, Some(0));
    state.tabs.active = None;
    let _ = execute(&mut state, &mut TestPlatform, Command::PrevTab);
    assert_eq!(
        state.tabs.active,
        Some(3),
        "Prev from nothing is the last tab"
    );
    let _ = execute(&mut state, &mut TestPlatform, Command::CloseTabsToRight(0));
    assert_eq!(state.tabs.tabs.len(), 1);
    state.tabs.active = None;
    let _ = execute(&mut state, &mut TestPlatform, Command::NextTab);
    assert_eq!(state.tabs.active, Some(0));
}

#[test]
fn reopened_tab_keeps_its_history() {
    let (_d, mut state) =
        crate::test_support::state_with(&[("a.md", "alpha"), ("b.md", "beta"), ("c.md", "gamma")]);
    let (a, b, c) = (
        state.vault_path("a.md"),
        state.vault_path("b.md"),
        state.vault_path("c.md"),
    );
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::OpenPath {
            path: a.clone(),
            new_tab: true,
            line: None,
        },
    );
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::OpenPath {
            path: b.clone(),
            new_tab: false,
            line: None,
        },
    );
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::OpenPath {
            path: c.clone(),
            new_tab: false,
            line: None,
        },
    );
    let _ = execute(&mut state, &mut TestPlatform, Command::HistoryBack);
    assert_eq!(state.tabs.active_path(), Some(b.as_path()));
    let _ = execute(&mut state, &mut TestPlatform, Command::CloseActiveTab);
    let _ = execute(&mut state, &mut TestPlatform, Command::ReopenClosedTab);
    let t = &state.tabs.tabs[state.tabs.active.expect("active")];
    assert_eq!(
        (t.path.clone(), t.history.clone(), t.hist_pos),
        (b.clone(), vec![a, b, c.clone()], 1)
    );
    let _ = execute(&mut state, &mut TestPlatform, Command::HistoryForward);
    assert_eq!(state.tabs.active_path(), Some(c.as_path()));
}

#[test]
fn live_preview_extension_off_has_no_live_mode() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "alpha")]);
    let a = state.vault_path("a.md");
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::OpenPath {
            path: a,
            new_tab: true,
            line: None,
        },
    );
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::SetViewMode(ViewMode::Live),
    );
    let view = |s: &AppState<()>| s.tabs.active_tab().expect("tab").view;
    assert_eq!(view(&state), ViewMode::Live);
    state.config.module_live = false;
    crate::settings_model::apply(&mut state, false);
    assert_eq!(view(&state), ViewMode::Source, "a Live tab shows Source");
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::SetViewMode(ViewMode::Live),
    );
    assert_eq!(view(&state), ViewMode::Source);
    let _ = execute(&mut state, &mut TestPlatform, Command::CycleViewMode);
    assert_eq!(view(&state), ViewMode::Split, "cycling skips Live");
    assert!(crate::command::hidden(&state.config, "view.live"));
}

#[test]
fn insert_table_starts_on_its_own_line_and_leaves_a_blank_line_after() {
    let t = |text: &str, at: usize| edit::table_snippet(text, at..at);
    let grid = "|   |   |   |\n| --- | --- | --- |\n|   |   |   |";
    assert_eq!(t("", 0), (format!("{grid}\n"), 2));
    assert_eq!(
        t("ab", 1),
        (format!("\n\n{grid}\n\n"), 5),
        "mid-line: a paragraph break on both sides"
    );
    assert_eq!(
        t("p\n", 2),
        (format!("\n{grid}\n"), 5),
        "under a paragraph line"
    );
    assert_eq!(t("p\n\n", 3), (format!("{grid}\n"), 5));
    assert_eq!(
        t("x\n\nnext", 1),
        (format!("\n\n{grid}"), 5),
        "blank line follows already"
    );
    assert_eq!(t("x\nnext", 1), (format!("\n\n{grid}\n"), 5));
}

#[test]
fn insert_table_inserts_a_three_column_two_row_table_at_the_caret() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "Text\n")]);
    crate::test_support::activate_tab(&mut state, "a.md");
    let path = state
        .tabs
        .active_path()
        .map(Path::to_path_buf)
        .expect("tab");
    state.docs.open(&path).expect("open");
    state.tabs.tabs[0].cursor = Some(5..5);
    let cmd = all_commands()
        .iter()
        .find(|c| c.id == "table.insert")
        .and_then(|c| (c.make)(&state.tabs));
    assert!(matches!(cmd, Some(Command::InsertTable)));
    let _ = execute(&mut state, &mut TestPlatform, Command::InsertTable);
    let text = &state.docs.get(&path).expect("doc").text;
    assert_eq!(
        text,
        "Text\n\n|   |   |   |\n| --- | --- | --- |\n|   |   |   |\n"
    );
    let t = iron_sheets_md::table::parse(text, 6..text.len() - 1).expect("a table");
    assert_eq!((t.rows.len(), t.aligns.len()), (3, 3));
}

#[test]
fn typewriter_command_toggles_config_and_notifies_status() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "alpha")]);
    let cmd = all_commands()
        .iter()
        .find(|c| c.id == "view.typewriter")
        .expect("view.typewriter command");
    assert!(cmd.shortcut.is_none());
    assert!(state.keymap.index_of("view.typewriter").is_some());
    assert!(!state.config.typewriter);
    let gen0 = state.config_gen;
    let action = (cmd.make)(&state.tabs).expect("command");
    let _ = execute(&mut state, &mut TestPlatform, action.clone());
    assert!(state.config.typewriter);
    assert_eq!(state.config_gen, gen0 + 1);
    assert!(!state.status.msgs.is_empty());
    let _ = execute(&mut state, &mut TestPlatform, action);
    assert!(!state.config.typewriter);
    assert_eq!(state.config_gen, gen0 + 2);
}

#[test]
fn history_back_restores_the_view_mode_an_image_changed() {
    use iron_sheets_core::config::ViewMode;
    let (_d, mut state) =
        crate::test_support::state_with(&[("a.md", "alpha"), ("pic.png", "not really a png")]);
    let a = state.vault_path("a.md");
    let pic = state.vault_path("pic.png");
    let open = |state: &mut _, path: std::path::PathBuf| {
        let _ = execute(
            state,
            &mut TestPlatform,
            Command::OpenPath {
                path,
                new_tab: false,
                line: None,
            },
        );
    };
    open(&mut state, a.clone());
    while state.is_active_tab_loading() {
        poll_open(&mut state);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    state.tabs.tabs[0].view = ViewMode::Split;
    open(&mut state, pic);
    assert_ne!(
        state.tabs.tabs[0].view,
        ViewMode::Split,
        "an image opens as a preview"
    );
    let _ = execute(&mut state, &mut TestPlatform, Command::HistoryBack);
    assert_eq!(state.tabs.active_path(), Some(a.as_path()));
    assert_eq!(state.tabs.tabs[0].view, ViewMode::Split);
    let _ = execute(&mut state, &mut TestPlatform, Command::HistoryForward);
    assert_ne!(state.tabs.tabs[0].view, ViewMode::Split);
}

#[test]
fn reopening_a_note_without_a_target_restores_where_it_was_left() {
    let (_d, mut state) =
        crate::test_support::state_with(&[("a.md", "one\ntwo\nthree\nfour"), ("b.md", "bee")]);
    let a = state.vault_path("a.md");
    let b = state.vault_path("b.md");
    let open = |state: &mut _, path: std::path::PathBuf, line: Option<u32>| {
        let _ = execute(
            state,
            &mut TestPlatform,
            Command::OpenPath {
                path,
                new_tab: false,
                line,
            },
        );
        while state.is_active_tab_loading() {
            poll_open(state);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    open(&mut state, a.clone(), None);
    let t = &mut state.tabs.tabs[0];
    t.editor_scroll.offset = 240.0;
    t.editor_scroll.map = crate::scrollsync::ScrollMap::from_points(vec![(0.0, 0.0), (4.0, 400.0)]);
    t.preview_scroll.map =
        crate::scrollsync::ScrollMap::from_points(vec![(0.0, 0.0), (4.0, 800.0)]);
    t.preview_scroll.offset = 600.0;
    t.cursor = Some(8..8);
    open(&mut state, b.clone(), None);
    assert!(
        state.tabs.tabs[0].restore.is_none(),
        "a note never shown starts at the top"
    );
    open(&mut state, a.clone(), None);
    let t = &state.tabs.tabs[0];
    assert_eq!(t.editor_scroll.force, Some(240.0));
    let r = t.restore.expect("restore");
    assert_eq!((r.editor, r.preview), (Some(2.4), Some(3.0)));
    open(&mut state, b, None);
    open(&mut state, a, Some(1));
    let t = &state.tabs.tabs[0];
    assert!(
        t.restore.is_none() && t.editor_scroll.force.is_none(),
        "a line target wins"
    );
}

#[test]
fn exclude_folder_excludes_just_that_folder_once() {
    let (_d, mut state) =
        crate::test_support::state_with(&[("a/sub/x.md", "x"), ("b/sub/y.md", "y")]);
    let dir = state.vault_path("a/sub");
    state.tree.set_focus(Some(dir.clone()));
    let before = state.config.exclude_globs.len();
    for _ in 0..2 {
        let _ = execute(
            &mut state,
            &mut TestPlatform,
            Command::ExcludeFolder(dir.clone()),
        );
    }
    assert_eq!(state.config.exclude_globs.len(), before + 1);
    assert_eq!(
        state.config.exclude_globs.last().map(String::as_str),
        Some("/a/sub")
    );
    assert!(state.config.tree_hide_globs.is_empty());
    assert_eq!(state.tree.focus(), None);
    let set = iron_sheets_core::glob::ExcludeSet::new(&state.config.exclude_globs);
    assert!(set.matches("a/sub", "sub"));
    assert!(!set.matches("b/sub", "sub"));
    let root = state.workspace.roots[0].clone();
    let _ = execute(&mut state, &mut TestPlatform, Command::ExcludeFolder(root));
    assert_eq!(state.config.exclude_globs.len(), before + 1, "a root stays");
    let wild = state.vault_path("draft?");
    let _ = execute(&mut state, &mut TestPlatform, Command::ExcludeFolder(wild));
    assert_eq!(
        state.config.exclude_globs.len(),
        before + 1,
        "a glob character is refused"
    );
}

#[test]
fn hide_folder_hides_it_in_the_tree_but_keeps_it_indexed() {
    let (_d, mut state) =
        crate::test_support::state_with(&[("assets/pic.md", "x"), ("Note.md", "![[pic]]")]);
    let dir = state.vault_path("assets");
    let excludes = state.config.exclude_globs.clone();
    for _ in 0..2 {
        let _ = execute(
            &mut state,
            &mut TestPlatform,
            Command::HideFolder(dir.clone()),
        );
    }
    assert_eq!(state.config.tree_hide_globs, ["/assets"]);
    assert_eq!(state.config.exclude_globs, excludes, "not excluded");
    state.tree.wait_idle();
    let names: Vec<String> = state
        .tree
        .rows()
        .iter()
        .map(|r| r.entry.name.clone())
        .collect();
    assert!(!names.iter().any(|n| n == "assets"), "{names:?}");
    assert!(names.iter().any(|n| n == "Note.md"), "{names:?}");
    assert!(state.indexer.wait_idle(std::time::Duration::from_secs(10)));
    let ix = state.indexer.index();
    assert!(
        ix.read().resolve("pic", None).is_some(),
        "links still resolve"
    );
}

#[test]
fn collapse_tree_is_in_the_palette() {
    assert!(all_commands().iter().any(|c| c.id == "view.collapse_tree"));
}

#[test]
fn save_folders_list_roots_and_every_ancestor_once_in_order() {
    let t = tempfile::tempdir().unwrap();
    let (a, b) = (t.path().join("notes"), t.path().join("journal"));
    let ws = Workspace {
        roots: vec![a.clone(), b.clone()],
        ..Default::default()
    };
    let dirs = save::save_folders(
        &ws,
        [
            a.join("Projects").join("Archive"),
            a.join("Projects 2"),
            a.join("Projects"),
            b.join("2024"),
            t.path().join("outside"),
        ]
        .iter()
        .map(PathBuf::as_path),
    );
    let labels: Vec<&str> = dirs.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(
        labels,
        [
            "notes",
            "notes/Projects",
            "notes/Projects/Archive",
            "notes/Projects 2",
            "journal",
            "journal/2024"
        ]
    );
    assert_eq!(dirs[2].1, a.join("Projects").join("Archive"));
    assert_eq!(dirs[5].1, b.join("2024"));
}

#[test]
fn save_as_prompt_lists_subfolders_and_preselects_the_active_notes_folder() {
    let (_d, mut state) =
        crate::test_support::state_with(&[("top.md", "x"), ("Projects/Archive/old.md", "y")]);
    let p = iron_sheets_core::untitled::path_for(&state.tabs.untitled_dir, 1);
    state.docs.open(&p).unwrap().apply_edit(0..0, "draft");
    state.tabs.push_tab(p.clone(), ViewMode::Source, true);
    crate::test_support::activate_tab(&mut state, "Projects/Archive/old.md");
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::SaveAs {
            path: p.clone(),
            after: AfterSave::Nothing,
        },
    );
    let Some(Dialog::Prompt { dirs, dir_sel, .. }) = &state.dialogs.current else {
        panic!("no prompt");
    };
    assert!(
        dirs[*dir_sel]
            .1
            .ends_with(Path::new("Projects").join("Archive")),
        "{dirs:?} {dir_sel}"
    );
    assert!(dirs.iter().any(|(l, _)| l.ends_with("/Projects")));
    assert_eq!(state.tabs.active_path(), Some(p.as_path()));
}

#[test]
fn folder_filter_ranks_fuzzy_matches_and_empty_shows_all() {
    let dirs: Vec<(String, PathBuf)> = [
        "notes",
        "notes/Projects",
        "notes/Projects/Archive",
        "journal",
    ]
    .iter()
    .map(|l| (l.to_string(), PathBuf::from(l)))
    .collect();
    assert_eq!(crate::dialogs::filter_dirs(&dirs, " "), vec![0, 1, 2, 3]);
    assert_eq!(crate::dialogs::filter_dirs(&dirs, "Arch"), vec![2]);
    assert!(crate::dialogs::filter_dirs(&dirs, "zzz").is_empty());
}

#[test]
fn folding_moves_a_caret_out_of_the_hidden_section_and_toggles_at_the_caret() {
    let text = "# A\na1\n## B\nb1\n# C\nc1\n";
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", text)]);
    crate::test_support::activate_tab(&mut state, "a.md");
    let p = state.vault_path("a.md");
    state.docs.open(&p).unwrap();
    let b1 = text.find("b1").unwrap();
    state.tabs.tabs[0].set_sel(Selections::caret(b1));
    let fold = |state: &mut crate::state::AppState, op| {
        let _ = execute(state, &mut TestPlatform, Command::Fold(op));
    };
    fold(&mut state, crate::fold::FoldOp::Caret);
    let heads = |state: &crate::state::AppState| state.docs.get(&p).unwrap().folds.heads().to_vec();
    assert_eq!(heads(&state), vec![text.find("## B").unwrap()]);
    assert_eq!(
        state.tabs.tabs[0].sel.primary().head,
        b1 - 1,
        "end of the ## B line"
    );
    fold(&mut state, crate::fold::FoldOp::All);
    assert_eq!(
        state.tabs.tabs[0].sel.primary().head,
        3,
        "end of the # A line"
    );
    fold(&mut state, crate::fold::FoldOp::None);
    assert!(heads(&state).is_empty());
}

#[cfg(unix)]
#[test]
fn file_uri_percent_encodes_everything_but_path_characters() {
    assert_eq!(
        super::files::file_uri(Path::new("/home/a b/Ü#1.md")),
        "file:///home/a%20b/%C3%9C%231.md"
    );
}

#[test]
fn closing_the_last_tab_closes_it_and_leaves_one_fresh_new_tab() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "a")]);
    state.config.autosave = false;
    let _ = execute(&mut state, &mut TestPlatform, Command::NewTab);
    let old = state.tabs.tabs[0].id;
    let _ = execute(&mut state, &mut TestPlatform, Command::CloseTab(0));
    assert_eq!(state.tabs.tabs.len(), 1);
    assert!(state.tabs.tabs[0].is_blank() && state.tabs.tabs[0].id != old);
    assert_eq!(state.tabs.active, Some(0));

    crate::test_support::activate_tab(&mut state, "a.md");
    let _ = execute(&mut state, &mut TestPlatform, Command::CloseTab(0));
    let _ = execute(&mut state, &mut TestPlatform, Command::CloseActiveTab);
    assert_eq!(state.tabs.tabs.len(), 1);
    assert!(state.tabs.tabs[0].is_blank());
}

#[test]
fn new_note_prompt_starts_empty_with_a_hint_and_the_last_extension() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "a")]);
    state.config.note_exts = vec!["md".into(), "txt".into()];
    state.config.note_ext = "txt".into();
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::NewNote { dir: None },
    );
    let Some(Dialog::Prompt {
        value, hint, ext, ..
    }) = &state.dialogs.current
    else {
        panic!("a prompt opens");
    };
    assert!(value.is_empty());
    assert_eq!(hint, "Untitled");
    let ext = ext.as_ref().expect("an extension picker");
    assert_eq!(
        (ext.list.clone(), ext.sel),
        (vec!["md".into(), "txt".into()], 1)
    );
}

#[test]
fn notes_are_created_with_the_chosen_extension_which_is_remembered() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "a")]);
    let dir = state.vault_path("");
    let submit = |state: &mut crate::state::AppState, ext: &str, name: &str| {
        let _ = execute(state, &mut TestPlatform, Command::NoteExt(ext.into()));
        let _ = execute(
            state,
            &mut TestPlatform,
            Command::PromptSubmit(PromptAction::NewNote { dir: dir.clone() }, name.into()),
        );
    };
    submit(&mut state, "txt", "Untitled");
    assert!(state.vault_path("Untitled.txt").exists());
    assert_eq!(state.config.note_ext, "txt");
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::AddNoteExt(".log".into()),
    );
    submit(&mut state, ".log", "x");
    assert!(state.vault_path("x.log").exists());
    assert_eq!(state.config.note_ext, "log");
    assert_eq!(state.config.note_exts, ["md", "typ", "txt", "log"]);
    submit(&mut state, "txt", "y.typ");
    assert!(
        state.vault_path("y.typ").exists(),
        "a typed known extension wins"
    );
    submit(&mut state, "md", "v1.2");
    assert!(state.vault_path("v1.2.md").exists());
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::AddNoteExt("csv".into()),
    );
    assert_eq!(
        state.config.note_exts.last().map(String::as_str),
        Some("csv")
    );
    assert_eq!(state.config.note_ext, "md", "adding does not choose");
    let before = state.config.note_exts.clone();
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::AddNoteExt(" a/b ".into()),
    );
    assert_eq!(state.config.note_exts, before, "a bad extension is refused");
    assert!(state.status.current().is_some_and(|m| m.error));
}

#[test]
fn clean_ext_refuses_trailing_dots_and_long_names() {
    assert_eq!(clean_ext(".md"), Some("md".into()));
    assert_eq!(clean_ext("md."), None);
    assert_eq!(clean_ext(&"x".repeat(32)), Some("x".repeat(32)));
    assert_eq!(clean_ext(&"x".repeat(33)), None);
}

#[test]
fn an_extension_removed_from_the_list_does_not_come_back() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "a")]);
    state.config.note_exts = vec!["typ".into(), "txt".into()];
    state.config.note_ext = "md".into();
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::NewNote { dir: None },
    );
    let Some(Dialog::Prompt { ext: Some(x), .. }) = &state.dialogs.current else {
        panic!("a prompt with an extension picker");
    };
    assert_eq!(
        (x.list.clone(), x.sel),
        (vec!["typ".into(), "txt".into()], 0)
    );
}

#[test]
fn a_typed_extension_does_not_hide_folder_parts_in_the_name() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "a")]);
    let dir = state.vault_path("");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::PromptSubmit(
            PromptAction::NewNote { dir: dir.clone() },
            "sub/x.md".into(),
        ),
    );
    assert!(!dir.join("x.md").exists() && !dir.join("sub").join("x.md").exists());
    assert!(state.status.current().is_some_and(|m| m.error));
}

#[test]
fn closing_the_last_tab_focuses_the_fresh_empty_page() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "a")]);
    state.config.autosave = false;
    crate::test_support::activate_tab(&mut state, "a.md");
    state.focus_empty_page = false;
    let _ = execute(&mut state, &mut TestPlatform, Command::CloseActiveTab);
    assert!(state.tabs.active_is_empty() && state.focus_empty_page);
}

#[test]
fn open_folder_creates_a_missing_folder_and_reports_opener_errors_later() {
    let (d, mut state) = crate::test_support::state_with(&[("a.md", "x")]);
    let wait_launch = |dir: &std::path::Path| {
        let t0 = std::time::Instant::now();
        loop {
            if crate::opener::LAUNCHED
                .lock()
                .is_ok_and(|l| l.iter().any(|p| std::path::Path::new(p) == dir))
            {
                return;
            }
            assert!(
                t0.elapsed() < std::time::Duration::from_secs(30),
                "opener never ran"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    let snippets = iron_sheets_core::themes::snippets_dir(&state.dirs);
    assert!(!snippets.exists());
    state.settings.theme_live.rewatch = false;
    let _ = execute(&mut state, &mut TestPlatform, Command::OpenSnippetsFolder);
    assert!(
        snippets.is_dir(),
        "the folder is created before it is opened"
    );
    assert!(
        state.settings.theme_live.rewatch,
        "the new folder is watched"
    );
    wait_launch(&snippets);
    assert!(state.status.current().is_none());

    state.dirs.config = d.path().join("fail-to-open");
    let bad = iron_sheets_core::themes::snippets_dir(&state.dirs);
    let _ = execute(&mut state, &mut TestPlatform, Command::OpenSnippetsFolder);
    wait_launch(&bad);
    let t0 = std::time::Instant::now();
    while state.status.current().is_none() {
        assert!(
            t0.elapsed() < std::time::Duration::from_secs(30),
            "no error shown"
        );
        poll_trash(&mut state);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(
        state
            .status
            .current()
            .is_some_and(|m| m.error && m.text.contains("no opener"))
    );
}

fn wait_for_message(state: &mut crate::state::AppState) {
    let t0 = std::time::Instant::now();
    while state.status.current().is_none() && t0.elapsed().as_secs() < 30 {
        poll_trash(state);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

#[test]
fn a_slow_system_program_never_holds_the_ui_up_and_its_error_still_shows() {
    let (_d, mut state) =
        crate::test_support::state_with(&[("slow-to-open fail-to-open.bin", "x")]);
    let file = state.vault_path("slow-to-open fail-to-open.bin");
    for cmd in [
        Command::OpenExternal(file),
        Command::OpenUrl("https://example.invalid/slow-to-open/fail-to-open".into()),
    ] {
        let t0 = std::time::Instant::now();
        let _ = execute(&mut state, &mut TestPlatform, cmd);
        assert!(t0.elapsed().as_millis() < 500, "{:?}", t0.elapsed());
        assert!(state.status.current().is_none(), "not known yet");
        wait_for_message(&mut state);
        let m = state.status.current().expect("message");
        assert!(m.error && m.text.contains("no opener"), "{}", m.text);
        state.status = Default::default();
    }
}

#[test]
fn opening_a_missing_file_in_the_default_app_reports_it_and_launches_nothing() {
    let (d, mut state) = crate::test_support::state_with(&[("a.md", "x")]);
    let gone = d.path().join("gone-for-open-external.md");
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::OpenExternal(gone.clone()),
    );
    wait_for_message(&mut state);
    assert!(
        state.status.current().is_some_and(|m| m.error),
        "a missing file is reported"
    );
    let launched = crate::opener::LAUNCHED.lock().expect("log");
    assert!(!launched.iter().any(|p| std::path::Path::new(p) == gone));
}

#[test]
fn a_link_is_launched_through_the_switch_that_is_off_in_tests() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "x")]);
    let url = "https://example.invalid/never-opened";
    let _ = execute(&mut state, &mut TestPlatform, Command::OpenUrl(url.into()));
    assert!(!crate::opener::allowed());
    let t0 = std::time::Instant::now();
    while t0.elapsed().as_secs() < 30 {
        let launched = crate::opener::LAUNCHED.lock().expect("log");
        if launched.iter().any(|u| u == url) {
            return;
        }
        drop(launched);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!("never launched");
}

#[test]
fn name_problems_mark_each_bad_character() {
    assert_eq!(name_problem("Plan 2026", false), None);
    assert_eq!(name_problem("", false), None, "empty takes the hint");
    let (msg, at) = name_problem("a:b?c:", false).expect("bad");
    assert_eq!(at, [1..2, 3..4, 5..6]);
    assert!(
        msg.ends_with(r#": ":" "?""#),
        "each character once, quoted: {msg}"
    );
    let (_, at) = name_problem("ä/b", false).expect("slash in a plain name");
    assert_eq!(at.as_slice(), std::slice::from_ref(&(2..3)));
    assert_eq!(name_problem("sub/b", true), None, "a save path may nest");
    let (_, at) = name_problem("sub//b", true).expect("empty part");
    assert_eq!(at.as_slice(), std::slice::from_ref(&(4..5)));
    assert!(name_problem("..", false).is_some());
    let (_, at) = name_problem("x.", false).expect("trailing dot");
    assert_eq!(at.as_slice(), std::slice::from_ref(&(1..2)));
    let (_, at) = name_problem("con", false).expect("reserved on Windows");
    assert_eq!(at.as_slice(), std::slice::from_ref(&(0..3)));
    assert_eq!(name_problem("console", false), None);
    assert!(name_problem("com1.md", false).is_some());
    assert!(name_problem("COM0", false).is_some());
    assert!(name_problem("lpt0.md", false).is_some());
}

#[test]
fn a_spacing_change_keeps_the_top_line_of_both_panes() {
    use crate::scrollsync::ScrollMap;
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "x")]);
    crate::test_support::activate_tab(&mut state, "a.md");
    crate::settings_model::apply(&mut state, true);
    let t = state.tabs.active_tab_mut().expect("tab");
    t.editor_scroll.map = ScrollMap::from_points(vec![(0.0, 0.0), (100.0, 2000.0)]);
    t.editor_scroll.offset = 500.0;
    t.preview_scroll.map = ScrollMap::from_points(vec![(0.0, 0.0), (100.0, 4000.0)]);
    t.preview_scroll.offset = 400.0;
    crate::settings_model::apply(&mut state, false);
    let t = state.tabs.active_tab().expect("tab");
    assert_eq!(t.editor_scroll.restore_line, None, "no change, no restore");
    for set in [
        |c: &mut iron_sheets_core::config::AppConfig| c.line_spacing = 1.5,
        |c: &mut iron_sheets_core::config::AppConfig| c.heading_spacing = 2.0,
        |c: &mut iron_sheets_core::config::AppConfig| c.list_spacing = 2.0,
    ] {
        set(&mut state.config);
        crate::settings_model::apply(&mut state, false);
        let t = state.tabs.active_tab().expect("tab");
        assert_eq!(
            (t.editor_scroll.restore_line, t.preview_scroll.restore_line),
            (Some(25.0), Some(10.0))
        );
    }
}

#[test]
fn zooming_keeps_the_top_line_of_both_panes() {
    use crate::scrollsync::ScrollMap;
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "x")]);
    crate::test_support::activate_tab(&mut state, "a.md");
    let t = state.tabs.active_tab_mut().expect("tab");
    t.editor_scroll.map = ScrollMap::from_points(vec![(0.0, 0.0), (100.0, 2000.0)]);
    t.editor_scroll.offset = 500.0;
    t.preview_scroll.map = ScrollMap::from_points(vec![(0.0, 0.0), (100.0, 4000.0)]);
    t.preview_scroll.offset = 400.0;
    for cmd in [Command::FontZoom(1), Command::ZoomIn, Command::ZoomReset] {
        let _ = execute(&mut state, &mut TestPlatform, cmd);
        let t = state.tabs.active_tab().expect("tab");
        assert_eq!(
            (t.editor_scroll.restore_line, t.preview_scroll.restore_line),
            (Some(25.0), Some(10.0))
        );
    }
}

fn drain(state: &mut crate::state::AppState) {
    let t0 = std::time::Instant::now();
    loop {
        for c in std::mem::take(&mut state.commands) {
            let _ = execute(state, &mut TestPlatform, c);
        }
        poll_copies(state);
        if !state.has_pending_copies() && state.commands.is_empty() {
            break;
        }
        assert!(t0.elapsed() < std::time::Duration::from_secs(30));
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

#[test]
fn dropped_folders_ask_first_unless_turned_off() {
    let (d, mut state) = crate::test_support::state_with(&[("a.md", "x")]);
    let extra = d.path().join("extra");
    std::fs::create_dir_all(&extra).unwrap();
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::DropFolders(vec![extra.clone()]),
    );
    let Some(Dialog::Confirm {
        on_ok,
        dont_ask: Some((false, remember, _)),
        ..
    }) = &state.dialogs.current
    else {
        panic!("asks first");
    };
    assert!(matches!(on_ok.as_slice(), [Command::AddRoot(p)] if *p == extra));
    assert!(matches!(
        remember.as_slice(),
        [Command::SetConfirmDropFolder(false)]
    ));
    assert_eq!(state.workspace.roots.len(), 1, "nothing added before OK");
    state.dialogs.current = None;
    state.config.confirm_drop_folder = false;
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::DropFolders(vec![extra.clone()]),
    );
    drain(&mut state);
    assert!(state.workspace.roots.contains(&extra));
}

#[test]
fn an_external_file_dropped_into_a_note_is_copied_or_linked() {
    use iron_sheets_core::config::DropExternal;
    let (d, mut state) = crate::test_support::state_with(&[("n.md", "ab")]);
    let note = state.vault_path("n.md");
    state.docs.open(&note).unwrap();
    let pic = d.path().join("outside").join("pic.png");
    std::fs::create_dir_all(pic.parent().unwrap()).unwrap();
    std::fs::write(&pic, b"png").unwrap();
    let drop = |copy| Command::DropExternal {
        doc: note.clone(),
        at: 1,
        paths: vec![pic.clone()],
        copy,
    };
    let _ = execute(&mut state, &mut TestPlatform, drop(None));
    let Some(Dialog::Confirm {
        on_ok,
        alt,
        dont_ask: Some((_, ok_remember, alt_remember)),
        ..
    }) = &state.dialogs.current
    else {
        panic!("asks by default");
    };
    assert!(matches!(
        on_ok.as_slice(),
        [Command::DropExternal {
            copy: Some(true),
            ..
        }]
    ));
    assert!(matches!(
        alt[0].1.as_slice(),
        [Command::DropExternal {
            copy: Some(false),
            ..
        }]
    ));
    assert!(matches!(
        ok_remember.as_slice(),
        [Command::SetDropExternal(DropExternal::Copy)]
    ));
    assert!(matches!(
        alt_remember.concat().as_slice(),
        [Command::SetDropExternal(DropExternal::Link)]
    ));
    state.dialogs.current = None;

    state.config.drop_external = DropExternal::Copy;
    let _ = execute(&mut state, &mut TestPlatform, drop(None));
    drain(&mut state);
    assert!(
        state.vault_path("assets/pic.png").exists(),
        "copied to the attachment location"
    );
    assert_eq!(state.docs.get(&note).unwrap().text, "a![[pic.png]]b");

    state.config.drop_external = DropExternal::Link;
    let _ = execute(&mut state, &mut TestPlatform, drop(None));
    let url = pic.display().to_string().replace('\\', "/");
    assert_eq!(
        state.docs.get(&note).unwrap().text,
        format!("a![pic.png](<{url}>)![[pic.png]]b")
    );
}

#[test]
fn a_search_hit_jump_marks_the_match_until_the_caret_moves_or_the_text_changes() {
    let (_d, mut state) =
        crate::test_support::state_with(&[("a.md", "one\nsé alpha beta\n"), ("b.md", "x\n")]);
    let (a, b) = (state.vault_path("a.md"), state.vault_path("b.md"));
    let hit = |state: &mut AppState<()>, path: &std::path::Path| {
        let _ = execute(
            state,
            &mut TestPlatform,
            Command::OpenHit {
                path: path.to_path_buf(),
                new_tab: false,
                line: 1,
                col: 3,
                text: "alpha".into(),
            },
        );
        let t0 = std::time::Instant::now();
        while state.is_active_tab_loading() {
            assert!(t0.elapsed() < std::time::Duration::from_secs(30));
            poll_open(state);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    hit(&mut state, &a);
    let text = state.docs.get(&a).expect("doc").text.clone();
    let version = state.docs.get(&a).expect("doc").version;
    let t = state.tabs.active_tab_mut().expect("tab");
    let r = t.live_hit(version).expect("marked").range.clone();
    assert_eq!(&text[r.clone()], "alpha", "the match, not the line");
    assert_eq!(t.pending_cursor, Some(r.start..r.start), "caret at the hit");
    t.pending_cursor = None;
    t.set_sel(Selections::caret(r.start));
    assert!(
        t.live_hit(version).is_some(),
        "the jump's own caret keeps it"
    );
    assert!(t.live_hit(version + 1).is_none(), "an edit clears it");
    t.hit = Some(crate::tabs::HitMark {
        range: r.clone(),
        caret: r.start..r.start,
        version,
        since: None,
    });
    t.set_sel(Selections::caret(r.start + 1));
    assert!(t.live_hit(version).is_none(), "a caret move clears it");
    hit(&mut state, &a);
    assert!(state.tabs.active_tab().is_some_and(|t| t.hit.is_some()));
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::OpenPath {
            path: b.clone(),
            new_tab: true,
            line: None,
        },
    );
    hit(&mut state, &b);
    assert!(
        state
            .tabs
            .tabs
            .iter()
            .any(|t| t.path == b && t.hit.is_some()),
        "b is marked"
    );
    state.tabs.active = state.tabs.tabs.iter().position(|t| t.path == a);
    hit(&mut state, &a);
    let marked: Vec<_> = state
        .tabs
        .tabs
        .iter()
        .filter(|t| t.hit.is_some())
        .map(|t| t.path.clone())
        .collect();
    assert_eq!(marked, [a], "another jump replaces the mark");
}

#[test]
fn a_search_hit_opens_at_its_text_after_lines_were_added_above() {
    let (_d, mut state) =
        crate::test_support::state_with(&[("a.md", "- beta\n- alpha\n- x\n- alpha\n")]);
    let a = state.vault_path("a.md");
    let jump = |state: &mut AppState<()>, line| {
        let _ = execute(
            state,
            &mut TestPlatform,
            Command::OpenHit {
                path: a.clone(),
                new_tab: false,
                line,
                col: 2,
                text: "alpha".into(),
            },
        );
        while state.is_active_tab_loading() {
            poll_open(state);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let text = &state.docs.get(&a).expect("doc").text;
        let r = &state
            .tabs
            .active_tab()
            .expect("tab")
            .hit
            .as_ref()
            .expect("hit")
            .range;
        (
            text[r.clone()].to_string(),
            text[..r.start].matches('\n').count(),
        )
    };
    std::fs::write(&a, "new\n- beta\n- alpha\n- x\n- alpha\n").expect("changed on disk");
    assert_eq!(jump(&mut state, 1), ("alpha".into(), 2), "not open yet");
    state
        .docs
        .get_mut(&a)
        .expect("doc")
        .apply_edit(0..0, "say alpha\n");
    assert_eq!(jump(&mut state, 3), ("alpha".into(), 3));
    state.docs.get_mut(&a).expect("doc").apply_edit(0..0, "\n");
    assert_eq!(jump(&mut state, 3), ("alpha".into(), 4));
    let doc = state.docs.get_mut(&a).expect("doc");
    let len = doc.text.len();
    doc.apply_edit(0..len, "x\n- alpha\nx\nx\nx\n    - alpha\n");
    assert_eq!(jump(&mut state, 5), ("alpha".into(), 5), "its own line");
}

#[test]
fn go_to_line_moves_the_caret_of_the_active_tab_of_two_with_the_same_note() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "1\n2\n3\n")]);
    let a = state.vault_path("a.md");
    let _ = state.docs.open(&a);
    for id in [901, 902] {
        state.tabs.tabs.push(crate::tabs::Tab::new(id, a.clone()));
    }
    let i = state.tabs.tabs.len() - 1;
    state.tabs.active = Some(i);
    let action = PromptAction::GoToLine { path: a };
    let cmd = Command::PromptSubmit(action, "3".into());
    let _ = execute(&mut state, &mut TestPlatform, cmd);
    assert_eq!(state.tabs.active, Some(i));
    assert_eq!(state.tabs.tabs[i].pending_cursor, Some(4..4));
}

#[test]
fn the_folder_of_a_saved_note_is_not_offered_when_it_is_home_or_a_drive() {
    let home = Path::new("/home/me");
    let fits = |d: &str| save::fits_as_root(Path::new(d), Some(home));
    assert!(fits("/home/me/notes") && fits("/data"));
    assert!(!fits("/home/me") && !fits("/home") && !fits("/"));
}

#[test]
fn move_to_folder_without_workspace_folders_asks_for_a_folder_first() {
    let (_d, mut state) = crate::test_support::state_with_roots(&[], &[]);
    let cmd = Command::MoveTo(vec![PathBuf::from("/x/Note.md")]);
    let _ = execute(&mut state, &mut TestPlatform, cmd);
    assert!(state.dialogs.current.is_none());
}

#[test]
fn rename_root_prompt_sets_a_label_that_persists_and_empty_resets_it() {
    let (_d, mut state) = crate::test_support::state_with_roots(&["work", "home"], &[]);
    let run = |state: &mut crate::state::AppState, c| {
        let _ = execute(state, &mut TestPlatform, c);
    };
    run(&mut state, Command::RenameRoot(1));
    let Some(Dialog::Prompt {
        value,
        hint,
        action,
        ..
    }) = &state.dialogs.current
    else {
        panic!("prompt");
    };
    assert_eq!((value.as_str(), hint.as_str()), ("home", "home"));
    let action = action.clone();
    state.dialogs.current = None;
    run(
        &mut state,
        Command::PromptSubmit(action.clone(), "Private".into()),
    );
    assert_eq!(state.workspace.root_label(1), "Private");
    state.wait_persist_idle();
    let saved = state.store.load("test").expect("saved");
    assert_eq!(saved.root_label(1), "Private");
    run(&mut state, Command::RenameRoot(1));
    assert!(
        matches!(&state.dialogs.current, Some(Dialog::Prompt { value, .. }) if value == "Private")
    );
    state.dialogs.current = None;
    run(&mut state, Command::PromptSubmit(action, "home".into()));
    assert!(state.workspace.labels.is_empty());
}

#[test]
fn move_root_reorders_tree_and_workspace_file() {
    let (_d, mut state) = crate::test_support::state_with_roots(&["work", "home"], &[]);
    let (work, home) = (
        state.workspace.roots[0].clone(),
        state.workspace.roots[1].clone(),
    );
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::MoveRoot { from: 0, to: 1 },
    );
    assert_eq!(state.workspace.roots, [home.clone(), work.clone()]);
    let top: Vec<_> = state
        .tree
        .rows()
        .iter()
        .filter(|r| r.depth == 0)
        .map(|r| r.entry.path.clone())
        .collect();
    assert_eq!(top, [home.clone(), work.clone()]);
    state.wait_persist_idle();
    assert_eq!(
        state.store.load("test").expect("saved").roots,
        [home.clone(), work.clone()]
    );
    assert!(state.indexer.wait_idle(std::time::Duration::from_secs(10)));
    assert_eq!(
        state.indexer.index().read().roots(),
        [home.clone(), work.clone()]
    );
    let undo = state
        .notice
        .as_ref()
        .and_then(|n| n.action.clone())
        .expect("undo")
        .1;
    let _ = execute(&mut state, &mut TestPlatform, undo);
    assert_eq!(state.workspace.roots, [work, home]);
}

#[test]
fn remove_root_drops_its_label_and_undo_restores_it() {
    let (_d, mut state) = crate::test_support::state_with_roots(&["work", "home"], &[]);
    state.workspace.set_root_label(1, "Private");
    let root = state.workspace.roots[1].clone();
    let _ = execute(&mut state, &mut TestPlatform, Command::RemoveRoot(root));
    assert!(state.workspace.labels.is_empty());
    let _ = execute(&mut state, &mut TestPlatform, Command::UndoRemoveRoot);
    assert_eq!(state.workspace.root_label(1), "Private");
}

fn run_queued(state: &mut crate::state::AppState) {
    for c in std::mem::take(&mut state.commands) {
        let _ = execute(state, &mut TestPlatform, c);
    }
}

fn saved_msgs(state: &crate::state::AppState) -> usize {
    state
        .status
        .msgs
        .iter()
        .filter(|m| m.text == "Saved")
        .count()
}

#[test]
fn quitting_with_a_write_in_flight_writes_the_chained_edits() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "hello")], "a.md", "X");
    state.config.autosave = true;
    autosave_async(&mut state, &p);
    state.docs.get_mut(&p).unwrap().apply_edit(0..0, "Y");
    let _ = execute(&mut state, &mut TestPlatform, Command::Quit);
    assert!(
        state.dialogs.current.is_none(),
        "a note whose write is in flight is not unsaved"
    );
    let _ = execute(&mut state, &mut TestPlatform, Command::QuitNow);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "YXhello");
}

#[cfg(unix)]
#[test]
fn a_write_that_fails_while_quitting_asks_before_closing() {
    use std::os::unix::fs::PermissionsExt;
    let (_d, mut state, p) = dirty_doc(&[("a.md", "hello")], "a.md", "X");
    state.config.autosave = true;
    autosave_async(&mut state, &p);
    state.docs.get_mut(&p).unwrap().apply_edit(0..0, "Y");
    let dir = p.parent().unwrap().to_path_buf();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
    let _ = execute(&mut state, &mut TestPlatform, Command::Quit);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(
        matches!(state.dialogs.current, Some(Dialog::Unsaved { .. })),
        "a failed write leaves the note unsaved, so quitting asks"
    );
}

#[test]
fn a_discarded_untitled_note_leaves_no_file_behind_its_write() {
    let (_d, mut state) = crate::test_support::state_with(&[]);
    let u = iron_sheets_core::untitled::path_for(&state.tabs.untitled_dir, 1);
    state.tabs.new_untitled(u.clone(), ViewMode::Source);
    state.docs.open(&u).unwrap().apply_edit(0..0, "secret");
    autosave_async(&mut state, &u);
    state.tabs.tabs.clear();
    drop_untitled(&mut state.core_mut(), &u);
    wait_saves(&mut state, &u);
    run_queued(&mut state);
    let (gone, _) = state.trash_rx.recv().unwrap();
    assert_eq!(gone, u);
    assert!(
        !u.exists(),
        "the write in flight must not leave the discarded text on disk"
    );
}

#[test]
fn dont_save_on_quit_does_not_write_a_queued_save() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "hello")], "a.md", "X");
    autosave_async(&mut state, &p);
    state.docs.get_mut(&p).unwrap().apply_edit(0..0, "Y");
    assert!(
        state.docs.save(&p).unwrap(),
        "queued behind the write in flight"
    );
    state.docs.get_mut(&p).unwrap().apply_edit(0..0, "Z");
    let _ = execute(&mut state, &mut TestPlatform, Command::QuitNow);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "Xhello");
}

#[test]
fn save_as_of_an_untitled_note_with_a_write_in_flight_waits_for_it() {
    let (_d, mut state) = crate::test_support::state_with(&[]);
    let u = iron_sheets_core::untitled::path_for(&state.tabs.untitled_dir, 1);
    state.tabs.new_untitled(u.clone(), ViewMode::Source);
    state.docs.open(&u).unwrap().apply_edit(0..0, "one");
    autosave_async(&mut state, &u);
    state.docs.get_mut(&u).unwrap().apply_edit(3..3, " two");
    let to = state.vault_path("n.md");
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::SaveAsTo {
            from: u.clone(),
            to: to.clone(),
            after: AfterSave::Nothing,
        },
    );
    assert!(!to.exists(), "not moved while the write is in flight");
    wait_saves(&mut state, &u);
    run_queued(&mut state);
    wait_saves(&mut state, &to);
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "one two");
    assert!(!u.exists(), "no ghost untitled file");
    assert!(!state.docs.get(&to).unwrap().is_dirty());
}

#[test]
fn save_as_of_a_saved_note_with_a_write_in_flight_waits_for_it() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "hello")], "a.md", "X");
    state.tabs.open(&p, false, true, ViewMode::Source);
    autosave_async(&mut state, &p);
    let to = state.vault_path("b.md");
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::SaveAsTo {
            from: p.clone(),
            to: to.clone(),
            after: AfterSave::Nothing,
        },
    );
    assert!(!to.exists(), "not copied while the write is in flight");
    wait_saves(&mut state, &p);
    run_queued(&mut state);
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "Xhello");
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "Xhello");
    assert_eq!(state.tabs.active_path(), Some(to.as_path()));
    assert!(!state.docs.get(&to).unwrap().is_dirty());
}

#[test]
fn save_as_refuses_a_target_that_is_open_but_gone_from_disk() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "hello"), ("c.md", "keep")], "a.md", "X");
    state.tabs.open(&p, false, true, ViewMode::Source);
    let c = state.vault_path("c.md");
    state.tabs.push_tab(c.clone(), ViewMode::Source, false);
    state.docs.open(&c).unwrap().apply_edit(0..0, "mine ");
    std::fs::remove_file(&c).unwrap();
    let u = iron_sheets_core::untitled::path_for(&state.tabs.untitled_dir, 1);
    state.tabs.new_untitled(u.clone(), ViewMode::Source);
    state.docs.open(&u).unwrap().apply_edit(0..0, "draft");
    for from in [p.clone(), u.clone()] {
        let _ = execute(
            &mut state,
            &mut TestPlatform,
            Command::SaveAsTo {
                from,
                to: c.clone(),
                after: AfterSave::Nothing,
            },
        );
        assert!(
            state
                .status
                .current()
                .is_some_and(|m| m.error && m.text.contains("already exists")),
            "{:?}",
            state.status.current().map(|m| &m.text)
        );
        assert_eq!(state.docs.get(&c).unwrap().text, "mine keep");
        assert!(!c.exists());
        state.status = Default::default();
    }
}

#[test]
fn a_note_closed_without_saving_is_not_written_by_a_later_save_all() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "hello")], "a.md", "X");
    autosave_async(&mut state, &p);
    state.docs.get_mut(&p).unwrap().apply_edit(0..0, "Y");
    state.docs.remove(&p);
    assert!(state.docs.dirty_paths().is_empty());
    save_all_force(&mut state);
    save_all_async(&mut state);
    wait_saves(&mut state, &p);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "Xhello");
    assert!(state.docs.get(&p).is_none());
}

#[test]
fn deferred_commands_run_once_no_save_is_in_flight_and_die_with_the_workspace() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "hello")], "a.md", "X");
    state.after_saves.push(Command::TrashConfirmed(p.clone()));
    poll_saves(&mut state);
    assert!(
        matches!(&state.commands[..], [Command::TrashConfirmed(_)]),
        "nothing in flight (e.g. after the save thread died): run them"
    );
    state.commands.clear();
    autosave_async(&mut state, &p);
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::TrashConfirmed(p.clone()),
    );
    assert_eq!(state.after_saves.len(), 1);
    let ws = state.workspace.clone();
    state.load_workspace(ws);
    assert!(state.after_saves.is_empty() && state.pending_move.is_none());
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "Xhello");
}

#[test]
fn a_chained_explicit_save_announces_once_its_write_is_back_and_survives_a_move() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "hello")], "a.md", "X");
    autosave_async(&mut state, &p);
    state.docs.get_mut(&p).unwrap().apply_edit(0..0, "Y");
    assert!(save_path(&mut state, &p, true));
    assert_eq!(saved_msgs(&state), 0, "not saved yet");
    assert!(state.docs.saving_under(p.parent().unwrap()));
    wait_saves(&mut state, &p);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "YXhello");
    assert_eq!(saved_msgs(&state), 1);
}

#[test]
fn the_empty_tab_is_a_back_forward_history_entry() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "alpha"), ("b.md", "beta")]);
    let a = state.vault_path("a.md");
    let b = state.vault_path("b.md");
    let open = |state: &mut crate::state::AppState, path: &PathBuf| {
        let _ = execute(
            state,
            &mut TestPlatform,
            Command::OpenPath {
                path: path.clone(),
                new_tab: false,
                line: None,
            },
        );
        while state.is_active_tab_loading() {
            poll_open(state);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    let _ = execute(&mut state, &mut TestPlatform, Command::NewTab);
    let i = state.tabs.active.expect("active");
    open(&mut state, &a);
    assert_eq!(state.tabs.active, Some(i));
    assert!(state.tabs.tabs[i].can_back());
    let _ = execute(&mut state, &mut TestPlatform, Command::HistoryBack);
    assert!(
        state.tabs.active_is_empty(),
        "back returns to the empty tab"
    );
    assert!(state.tabs.tabs[i].can_forward());
    let _ = execute(&mut state, &mut TestPlatform, Command::HistoryForward);
    while state.is_active_tab_loading() {
        poll_open(&mut state);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(state.tabs.active_path(), Some(a.as_path()));
    let _ = execute(&mut state, &mut TestPlatform, Command::HistoryBack);
    open(&mut state, &b);
    assert_eq!(
        state.tabs.tabs[i].history,
        vec![PathBuf::new(), b],
        "opening from the empty entry drops the forward entries"
    );
}

#[test]
fn a_setting_toggled_from_the_palette_goes_global_unless_the_workspace_overrides_it() {
    use crate::setting_cmds::{entry_command, entry_title, setting_cmds};
    let cmd = |id: &str| match setting_cmds().iter().find(|c| c.id == id) {
        Some(c) => c.command(),
        None => panic!("no {id}"),
    };
    let (_d, mut st) = crate::test_support::state_with(&[]);
    let before = st.config.show_line_numbers;
    let _ = execute(&mut st, &mut TestPlatform, cmd("setting:Show line numbers"));
    assert_eq!(st.config.show_line_numbers, !before);
    assert_eq!(st.config_global.show_line_numbers, !before);
    assert!(st.workspace.settings.is_empty());

    st.workspace
        .settings
        .insert("editor_wrap".into(), true.into());
    st.config.editor_wrap = true;
    let _ = execute(&mut st, &mut TestPlatform, cmd("setting:Wrap long lines"));
    assert!(!st.config.editor_wrap);
    assert_eq!(
        st.workspace.settings.get("editor_wrap"),
        Some(&false.into()),
        "the workspace override takes the change"
    );
    assert!(st.config_global.editor_wrap, "global stays");

    let _ = execute(
        &mut st,
        &mut TestPlatform,
        cmd("setting:Synchronized scroll alignment=bottom"),
    );
    assert_eq!(
        st.config_global.sync_align,
        iron_sheets_core::config::SyncAlign::Bottom
    );

    let _ = execute(&mut st, &mut TestPlatform, cmd("settings.page:Editor"));
    assert!(st.settings.open);
    assert_eq!(st.settings.section, crate::settings_model::Section::Editor);
    assert!(matches!(
        entry_command("setting:Show line numbers", &st.config, &st.tabs),
        Some(Command::SetSetting { value: None, .. })
    ));
    assert_eq!(entry_title("file.new_note").as_deref(), Some("New note..."));
}

#[test]
fn a_palette_setting_that_does_not_show_at_once_says_why() {
    use crate::setting_cmds::{Target, setting_cmds};
    let restart = setting_cmds()
        .iter()
        .find(|c| matches!(c.target, Target::Toggle(it) if it.restart))
        .expect("a restart-only toggle");
    assert!(restart.title().ends_with("(applies after restart)"));
    let (_d, mut st) = crate::test_support::state_with(&[]);
    let _ = execute(&mut st, &mut TestPlatform, restart.command());
    let last = |st: &AppState| st.status.msgs.last().map(|m| m.text.clone());
    assert_eq!(last(&st), Some(restart.title()));

    let trail = setting_cmds()
        .iter()
        .find(|c| c.id == "setting:Caret trail")
        .expect("caret trail");
    st.status.msgs.clear();
    let _ = execute(&mut st, &mut TestPlatform, trail.command());
    assert_eq!(last(&st), None, "shows at once without professional mode");
    st.config.professional = true;
    let _ = execute(&mut st, &mut TestPlatform, trail.command());
    assert!(
        last(&st).is_some_and(|t| t.starts_with("Professional mode is on")),
        "{:?}",
        last(&st)
    );
}

#[test]
fn show_only_folder_focuses_the_tree_on_it_and_shows_the_files_view() {
    let (_d, mut state) = crate::test_support::state_with(&[("a/sub/x.md", "x")]);
    state.sidebar_view = SidebarView::Outline;
    let dir = state.vault_path("a/sub");
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::ShowOnlyFolder(dir.clone()),
    );
    assert_eq!(state.tree.focuses(), [dir]);
    assert_eq!(state.sidebar_view, SidebarView::Files);
}

#[test]
fn remote_content_asks_outside_trusted_folders_and_opens_at_once_inside() {
    let (_d, mut state) = crate::test_support::state_with(&[("web/a.md", "x")]);
    let note = state.vault_path("web/a.md");
    let url = "https://www.youtube.com/embed/x";
    let opens = |c: &Command| match c {
        Command::OpenUrl(u) => u == url,
        #[cfg(feature = "webview")]
        Command::OpenWeb { url: u, new_tab } => u == url && *new_tab,
        #[cfg(feature = "webview")]
        Command::ShowRemote { url: u, from } => u == url && *from == note,
        _ => false,
    };
    let load = |state: &mut crate::state::AppState| {
        state.commands.clear();
        state.dialogs.current = None;
        let _ = execute(
            state,
            &mut TestPlatform,
            Command::LoadRemote {
                url: url.into(),
                from: note.clone(),
            },
        );
    };
    load(&mut state);
    assert!(
        state.commands.is_empty(),
        "nothing opens before the user agrees"
    );
    let Some(Dialog::Confirm {
        message,
        on_ok,
        alt,
        ..
    }) = &state.dialogs.current
    else {
        panic!("asks first");
    };
    assert!(message.contains("www.youtube.com"), "{message}");
    assert!(on_ok.iter().any(opens));
    assert_eq!(alt.len(), 2, "folder or workspace");
    let trust = alt[0].1.clone();
    assert!(matches!(&trust[0], Command::TrustRemote { on: true, .. }));
    for c in trust {
        let _ = execute(&mut state, &mut TestPlatform, c);
    }
    assert_eq!(
        state.config.trusted_folders,
        [state.vault_path("web").to_string_lossy().into_owned()]
    );
    load(&mut state);
    assert!(state.dialogs.current.is_none(), "trusted: no question");
    assert!(state.commands.iter().any(opens));
    state.config.module_webview = false;
    load(&mut state);
    let outside = |c: &Command| matches!(c, Command::OpenUrl(u) if u == url);
    assert!(state.commands.iter().any(outside), "browser tabs are off");
    state.config.module_webview = true;
    let dir = state.vault_path("web");
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::TrustRemote { dir, on: false },
    );
    assert!(state.config.trusted_folders.is_empty());
    let msg = |state: &crate::state::AppState| {
        state
            .status
            .current()
            .map(|m| m.text.clone())
            .unwrap_or_default()
    };
    assert!(msg(&state).contains("asks again"), "{}", msg(&state));
    state.config.trust_remote = true;
    for on in [true, false] {
        let dir = state.vault_path("web");
        let _ = execute(
            &mut state,
            &mut TestPlatform,
            Command::TrustRemote { dir, on },
        );
    }
    assert!(state.config.trusted_folders.is_empty());
    assert!(msg(&state).contains("still trusted"), "{}", msg(&state));
    state.config.trust_remote = false;
    state.commands.clear();
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::LoadRemote {
            url: "file:///etc/passwd".into(),
            from: note.clone(),
        },
    );
    assert!(state.commands.is_empty() && state.dialogs.current.is_none());
}

#[test]
fn a_failed_open_keeps_the_line_for_the_retry_in_its_tab() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "x")]);
    let gone = state.vault_path("a.md").with_file_name("dir.md");
    std::fs::create_dir(&gone).unwrap();
    state.docs.prefetch.request_open(&gone, state.waker.clone());
    state
        .docs
        .prefetch
        .wait_idle(std::time::Duration::from_secs(10));
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::OpenPath {
            path: gone.clone(),
            new_tab: true,
            line: Some(3),
        },
    );
    let t = state.tabs.active_tab().expect("tab");
    assert_eq!((&t.path, t.pending_line), (&gone, Some(3)));
    assert!(t.load_error.as_ref().is_some_and(|e| e.contains("folder")));
    assert!(state.status.current().is_some_and(|m| m.error));

    std::fs::remove_dir(&gone).unwrap();
    std::fs::write(&gone, "0\n1\n2\n3\n4\n").unwrap();
    let i = state.tabs.active.expect("active");
    let _ = execute(&mut state, &mut TestPlatform, Command::RetryOpen(i));
    let t = std::time::Instant::now();
    while state.docs.get(&gone).is_none() && t.elapsed().as_secs() < 10 {
        poll_open(&mut state);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    poll_open(&mut state);
    let t = state.tabs.active_tab().expect("tab");
    assert_eq!((&t.path, &t.load_error), (&gone, &None));
    assert_eq!(t.pending_cursor, Some(6..6), "the retry lands on the line");
}

#[test]
fn save_as_of_a_saved_note_writes_a_copy_and_shows_it_in_the_tab() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "hello")], "a.md", "X");
    state.tabs.open(&p, false, true, ViewMode::Source);
    let cmd = all_commands()
        .iter()
        .find(|c| c.id == "file.save_as")
        .and_then(|c| (c.make)(&state.tabs));
    assert!(matches!(cmd, Some(Command::SaveAs { .. })));
    let _ = execute(&mut state, &mut TestPlatform, cmd.expect("save as"));
    assert!(matches!(
        &state.dialogs.current,
        Some(Dialog::Prompt { action: PromptAction::SaveUntitled { path, .. }, hint, .. })
            if *path == p && hint == "a"
    ));
    assert!(
        state.tabs.tabs[state.tabs.active.expect("active")]
            .history
            .contains(&p)
    );
    let to = state.vault_path("b.md");
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::PromptSubmit(
            PromptAction::SaveUntitled {
                path: p.clone(),
                dir: to.parent().expect("dir").to_path_buf(),
                after: AfterSave::Nothing,
            },
            "b".into(),
        ),
    );
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "Xhello");
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "hello");
    assert_eq!(state.tabs.active_path(), Some(to.as_path()));
    assert!(!state.docs.get(&to).unwrap().is_dirty());
    assert!(state.docs.get(&p).is_none(), "the old edits are dropped");
    let tab = &state.tabs.tabs[state.tabs.active.expect("active")];
    assert!(!tab.history.contains(&p), "{:?}", tab.history);
    assert!(state.docs.get_mut(&to).unwrap().undo().is_some());
    assert_eq!(state.docs.get(&to).unwrap().text, "hello");
}

#[test]
fn save_as_keeps_the_extension_of_a_saved_file_and_the_other_tab_of_the_old_file() {
    let (_d, mut state, p) = dirty_doc(&[("a.txt", "hello")], "a.txt", "X");
    state.tabs.open(&p, false, true, ViewMode::Source);
    state.tabs.push_tab(p.clone(), ViewMode::Source, true);
    let to = state.vault_path("b.txt");
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::PromptSubmit(
            PromptAction::SaveUntitled {
                path: p.clone(),
                dir: to.parent().expect("dir").to_path_buf(),
                after: AfterSave::Nothing,
            },
            "b.txt".into(),
        ),
    );
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "Xhello");
    assert_eq!(state.tabs.active_path(), Some(to.as_path()));
    assert!(
        state.tabs.find(&p).is_some(),
        "the other tab still shows a.txt"
    );
    let old = state.docs.get(&p).unwrap();
    assert!(!old.is_dirty());
    assert_eq!(old.text, "hello", "the old file shows its disk text");
}

#[test]
fn save_as_of_a_saved_note_keeps_its_bom_and_crlf() {
    let (_d, mut state) = crate::test_support::state_with(&[("x.md", "\u{feff}a\r\nb\r\n")]);
    let p = state.vault_path("x.md");
    state.tabs.open(&p, false, true, ViewMode::Source);
    state.docs.open(&p).unwrap();
    let to = state.vault_path("y.md");
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::SaveAsTo {
            from: p.clone(),
            to: to.clone(),
            after: AfterSave::Nothing,
        },
    );
    let bytes = std::fs::read(&to).unwrap();
    assert!(bytes.starts_with(&[0xEF, 0xBB, 0xBF]), "{bytes:?}");
    assert!(bytes.windows(2).any(|w| w == b"\r\n"), "{bytes:?}");
}

#[test]
fn trusting_the_workspace_is_a_workspace_setting() {
    let (_d, mut state) = crate::test_support::state_with(&[("web/a.md", "x")]);
    let note = state.vault_path("web/a.md");
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::LoadRemote {
            url: "https://x.org/".into(),
            from: note.clone(),
        },
    );
    let Some(Dialog::Confirm { ok_label, alt, .. }) = state.dialogs.current.take() else {
        panic!("asks first");
    };
    let want = if cfg!(all(feature = "webview", any(windows, target_os = "linux"))) {
        "Load"
    } else if cfg!(feature = "webview") {
        "Open"
    } else {
        "Open in browser"
    };
    assert_eq!(ok_label, want);
    for c in alt[1].1.clone() {
        let _ = execute(&mut state, &mut TestPlatform, c);
    }
    assert!(state.config.remote_trusted(&state.dirs, &note));
    assert!(!state.config_global.trust_remote);
    assert!(state.config.trusted_folders.is_empty());
    assert_eq!(
        state.workspace.settings.get("trust_remote"),
        Some(&true.into())
    );
}

#[test]
fn content_written_by_others_is_never_trusted() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "x")]);
    let shared = state.dirs.config.join("shared").join("Team");
    let note = shared.join("Plan.md");
    state.config.trust_remote = true;
    state.config.trusted_folders = vec![state.dirs.config.to_string_lossy().into_owned()];
    let url = format!("https://x.org/{}", "a".repeat(5000));
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::LoadRemote { url, from: note },
    );
    assert!(
        state.commands.is_empty(),
        "nothing opened: {:?}",
        state.commands
    );
    let Some(Dialog::Confirm { alt, message, .. }) = state.dialogs.current.take() else {
        panic!("asks first");
    };
    assert!(alt.is_empty(), "no trust offered: {alt:?}");
    assert!(message.len() < 500 && message.contains("https://x.org/aaa"));
    let n = state.config.trusted_folders.len();
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::TrustRemote {
            dir: shared,
            on: true,
        },
    );
    assert_eq!(state.config.trusted_folders.len(), n);
}

#[test]
fn a_path_with_dots_opens_the_tab_of_the_file() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "x"), ("sub/b.md", "y")]);
    let a = state.vault_path("a.md");
    for path in [a.clone(), state.vault_path("sub").join("..").join("a.md")] {
        let _ = execute(
            &mut state,
            &mut TestPlatform,
            Command::OpenPath {
                path,
                new_tab: false,
                line: None,
            },
        );
    }
    assert_eq!(state.tabs.active_tab().map(|t| t.path.clone()), Some(a));
}

#[cfg(feature = "remote-images")]
#[test]
fn a_remote_image_is_not_fetched_before_the_user_agrees() {
    let (_d, mut state) = crate::test_support::state_with(&[("web/a.md", "x")]);
    let note = state.vault_path("web/a.md");
    let server = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    server.set_nonblocking(true).expect("nonblocking");
    let url = format!("http://{}/p.png", server.local_addr().expect("addr"));
    let ask = |state: &mut crate::state::AppState| {
        state.dialogs.current = None;
        let _ = execute(
            state,
            &mut TestPlatform,
            Command::LoadRemoteImage {
                url: url.clone(),
                from: note.clone(),
                consent: Consent::Ask,
            },
        );
    };
    let auto = Command::LoadRemoteImage {
        url: url.clone(),
        from: note.clone(),
        consent: Consent::Auto,
    };
    let _ = execute(&mut state, &mut TestPlatform, auto);
    assert!(state.dialogs.current.is_none(), "only a click asks");
    ask(&mut state);
    assert_eq!(state.remote_images.get(&url), None);
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(server.accept().is_err(), "no connection");
    let Some(Dialog::Confirm { on_ok, .. }) = state.dialogs.current.take() else {
        panic!("asks first");
    };
    for c in on_ok {
        let _ = execute(&mut state, &mut TestPlatform, c);
    }
    assert!(state.remote_images.get(&url).is_some());
    assert!(
        !state.config.remote_trusted(&state.dirs, &note),
        "once is not trust"
    );
    let file = Command::LoadRemoteImage {
        url: "file:///etc/passwd".into(),
        from: note.clone(),
        consent: Consent::Given,
    };
    let _ = execute(&mut state, &mut TestPlatform, file);
    assert_eq!(state.remote_images.get("file:///etc/passwd"), None);
}

#[test]
fn quitting_saves_the_link_of_a_file_whose_copy_was_still_running() {
    use iron_sheets_core::config::DropExternal;
    let (d, mut state) = crate::test_support::state_with(&[("n.md", "ab")]);
    let note = state.vault_path("n.md");
    state.docs.open(&note).unwrap();
    state.config.autosave = true;
    state.config.drop_external = DropExternal::Copy;
    let pic = d.path().join("pic.png");
    std::fs::write(&pic, b"png").unwrap();
    let c = Command::DropExternal {
        doc: note.clone(),
        at: 1,
        paths: vec![pic],
        copy: None,
    };
    let _ = execute(&mut state, &mut TestPlatform, c);
    assert!(state.has_pending_copies());
    let _ = execute(&mut state, &mut TestPlatform, Command::Quit);
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "a![[pic.png]]b");
}

fn linking_notes(n: usize) -> (tempfile::TempDir, AppState, Vec<PathBuf>) {
    let files: Vec<(String, String)> = (0..n)
        .map(|i| (format!("n{i}.md"), "[[old]]".into()))
        .collect();
    let mut refs: Vec<(&str, &str)> = files.iter().map(|(p, t)| (&**p, &**t)).collect();
    refs.push(("old.md", "x"));
    let (d, mut state) = crate::test_support::state_with(&refs);
    state.config.update_links = iron_sheets_core::config::UpdateLinks::Always;
    let notes = files.iter().map(|(p, _)| state.vault_path(p)).collect();
    (d, state, notes)
}

fn rename_old(state: &mut AppState) {
    let (from, to) = (state.vault_path("old.md"), state.vault_path("new.md"));
    let mv = Command::Move {
        from,
        to,
        links: None,
        dnd: false,
        over: crate::sidebar::moves::Over::No,
    };
    let _ = execute(state, &mut TestPlatform, mv);
}

fn dead_links(notes: &[PathBuf]) -> usize {
    let text = |p: &PathBuf| std::fs::read_to_string(p).unwrap();
    notes.iter().filter(|p| text(p) != "[[new]]").count()
}

fn frames(state: &mut AppState, until: impl Fn(&AppState) -> bool) {
    let t = std::time::Instant::now();
    while !until(state) {
        assert!(t.elapsed() < std::time::Duration::from_secs(20));
        poll_saves(state);
        poll_copies(state);
        crate::sidebar::moves::poll(state);
        run_queued(state);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[test]
fn quitting_waits_for_the_links_of_a_renamed_note_and_a_switch_does_not() {
    for cmd in [Command::Quit, Command::QuitNow] {
        let (_d, mut state, notes) = linking_notes(400);
        rename_old(&mut state);
        assert!(state.writes_running(), "signing out has to wait");
        let _ = execute(&mut state, &mut TestPlatform, cmd.clone());
        frames(&mut state, |s| s.quit_ok);
        assert_eq!(dead_links(&notes), 0, "{cmd:?} leaves dead links");
    }
    let (_d, mut state, notes) = linking_notes(400);
    state.status.error("Cannot save /home/anna/lawyer.md");
    rename_old(&mut state);
    let held = (state.vault_path("new.md"), state.vault_path("newer.md"));
    state.commands.push(Command::Move {
        from: held.0,
        to: held.1.clone(),
        links: None,
        dnd: false,
        over: crate::sidebar::moves::Over::No,
    });
    run_queued(&mut state);
    let switch = Command::SwitchWorkspace("Default".into());
    let _ = execute(&mut state, &mut TestPlatform, switch);
    assert!(state.workspace.name == "Default" && state.dialogs.current.is_none());
    let said: Vec<&str> = state.status.msgs.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(said[0], "Not moved: the workspace changed meanwhile");
    assert!(!said.iter().any(|t| t.contains("lawyer")), "{said:?}");
    frames(&mut state, |s| !s.copies.relinking());
    assert!(dead_links(&notes) == 0 && !held.1.exists());
}

#[test]
fn quitting_waits_for_a_rename_that_is_still_planned() {
    let (_t, mut state) = crate::test_support::state_with_many(1_001);
    let from = state.vault_path("f000/Note Ünï 00000.md");
    let to = state.vault_path("f000/new.md");
    state.commands.push(Command::Move {
        from: from.clone(),
        to: to.clone(),
        links: None,
        dnd: false,
        over: crate::sidebar::moves::Over::No,
    });
    run_queued(&mut state);
    assert!(from.exists(), "planned on a thread");
    let _ = execute(&mut state, &mut TestPlatform, Command::Quit);
    assert!(to.exists() && !from.exists());
}

fn confirm(state: &mut AppState) -> (String, Vec<Command>) {
    match state.dialogs.current.take() {
        Some(Dialog::Confirm { message, on_ok, .. }) => (message, on_ok),
        _ => panic!("no question"),
    }
}

#[test]
fn a_job_that_fails_while_quitting_is_told_with_a_way_to_quit() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "a"), ("file", "")]);
    let copy = Command::CopyInto {
        dir: state.vault_path("file"),
        paths: vec![state.vault_path("a.md")],
        how: CopyHow::Drop,
    };
    let _ = execute(&mut state, &mut TestPlatform, copy);
    let _ = execute(&mut state, &mut TestPlatform, Command::Quit);
    assert!(!state.quit_ok && state.commands.is_empty());
    let Some(Dialog::Confirm { details, .. }) = &state.dialogs.current else {
        panic!("no question");
    };
    assert!(details.contains("Cannot copy a.md"), "{details}");
    let (message, on_ok) = confirm(&mut state);
    assert_eq!(message, "Not everything could be done.");
    state.commands.extend(on_ok);
    run_queued(&mut state);
    assert!(matches!(state.commands[..], [Command::QuitNow]));
}

#[cfg(unix)]
#[test]
fn quitting_asks_after_a_second_and_goes_on_by_itself_when_the_links_are_done() {
    let (_d, mut state, notes) = linking_notes(3);
    std::fs::remove_file(&notes[1]).unwrap();
    let fifo = std::process::Command::new("mkfifo").arg(&notes[1]).status();
    assert!(fifo.unwrap().success());
    rename_old(&mut state);
    state.config.autosave = true;
    let q = state.vault_path("new.md");
    state.docs.open(&q).unwrap().apply_edit(0..0, "typed ");
    let t = std::time::Instant::now();
    let _ = execute(&mut state, &mut TestPlatform, Command::Quit);
    assert!(t.elapsed().as_millis() < 2500, "the window is not frozen");
    let typed = std::fs::read_to_string(&q).unwrap();
    assert_eq!(typed, "typed x", "saved before the wait");
    assert!(!state.quit_ok && state.commands.is_empty());
    let (message, on_ok) = confirm(&mut state);
    assert!(message.contains("1 note left"), "{message}");
    state.config.autosave = false;
    state.docs.get_mut(&q).unwrap().apply_edit(0..0, "X");
    for c in on_ok {
        let _ = execute(&mut state, &mut TestPlatform, c);
    }
    let unsaved = |s: &AppState| matches!(s.dialogs.current, Some(Dialog::Unsaved { .. }));
    assert!(unsaved(&state), "unsaved notes are still asked about");
    poll_copies(&mut state);
    assert!(state.copies.leave, "the answer holds for this quit");
    state.dialogs.current = None;
    poll_copies(&mut state);
    let _ = execute(&mut state, &mut TestPlatform, Command::Quit);
    assert!(
        asks_to_wait(state.dialogs.current.as_ref()).is_some(),
        "a later quit waits and asks again"
    );
    poll_copies(&mut state);
    assert!(state.dialogs.current.is_some());
    std::fs::write(&notes[1], "").unwrap();
    frames(&mut state, unsaved);
    assert!(!state.copies.relinking());
}

#[cfg(unix)]
#[test]
fn a_workspace_switch_does_not_wait_for_links() {
    let (_d, mut state, notes) = linking_notes(3);
    std::fs::remove_file(&notes[1]).unwrap();
    let fifo = std::process::Command::new("mkfifo").arg(&notes[1]).status();
    assert!(fifo.unwrap().success());
    rename_old(&mut state);
    let switch = Command::SwitchWorkspace("Default".into());
    let _ = execute(&mut state, &mut TestPlatform, switch);
    assert!(state.workspace.name == "Default" && state.dialogs.current.is_none());
    assert!(
        state.copies.relinking(),
        "the links are still being written"
    );
    std::fs::write(&notes[1], "").unwrap();
    frames(&mut state, |s| !s.copies.relinking());
}

#[test]
fn a_moved_note_with_links_moves_with_the_note_it_links_to() {
    let files = [("a/x.md", "[[a/y]]"), ("a/y.md", ""), ("b/z.md", "")];
    let (_t, mut st) = crate::test_support::state_with(&files);
    st.config.update_links = iron_sheets_core::config::UpdateLinks::Always;
    let (x, y, b) = (
        st.vault_path("a/x.md"),
        st.vault_path("a/y.md"),
        st.vault_path("b"),
    );
    let both = [(&*x, "x.md"), (&*y, "y.md")];
    let drag = crate::sidebar::moves::drop_moves(both.into_iter(), &b, None);
    run_moves(&mut st, drag);
    let text = std::fs::read_to_string(b.join("x.md")).unwrap();
    assert_eq!(text, "[[b/y]]");
    assert!(st.status.msgs.iter().all(|m| !m.error));
}

#[test]
fn a_moved_typst_project_part_keeps_its_paths_and_undo_brings_them_back() {
    let old = [
        ("main.typ", "#include \"ch/a.typ\"\n#image(\"img/\" + n)\n"),
        ("open.typ", "#import \"/ch/a.typ\": x\n"),
        ("ch/a.typ", "#image(\"../img/p.png\")\n"),
        ("img/p.png", ""),
    ];
    let (_t, mut st) = crate::test_support::state_with(&old);
    st.config.update_links = iron_sheets_core::config::UpdateLinks::Always;
    let open = st.vault_path("open.typ");
    st.docs.open(&open).unwrap();
    let read = |st: &AppState, p: &str| std::fs::read_to_string(st.vault_path(p)).unwrap();
    let move_to = |st: &mut AppState, from: &str, to: &str| Command::Move {
        from: st.vault_path(from),
        to: st.vault_path(to),
        links: None,
        dnd: false,
        over: crate::sidebar::moves::Over::No,
    };
    let there = move_to(&mut st, "ch/a.typ", "b.typ");
    run_moves(&mut st, vec![there]);
    assert_eq!(read(&st, "main.typ"), old[0].1.replace("ch/a.typ", "b.typ"));
    assert_eq!(read(&st, "b.typ"), "#image(\"img/p.png\")\n");
    assert_eq!(st.docs.get(&open).unwrap().text, "#import \"/b.typ\": x\n");
    let (_, undo) = st.notice.take().and_then(|n| n.action).expect("undo");
    run_moves(&mut st, vec![undo]);
    assert_eq!(read(&st, "main.typ"), old[0].1);
    assert_eq!(read(&st, "ch/a.typ"), old[2].1);
    assert_eq!(st.docs.get(&open).unwrap().text, old[1].1);
    assert!(st.copies.failed.is_none());
    let picture = move_to(&mut st, "img/p.png", "img/q.png");
    run_moves(&mut st, vec![picture]);
    assert_eq!(read(&st, "ch/a.typ"), "#image(\"../img/q.png\")\n");
    let failed = st.copies.failed.clone().expect("the built path is named");
    assert!(
        failed.contains("main.typ") && failed.contains("run time"),
        "{failed}"
    );
}

#[test]
fn a_typst_note_with_an_open_bracket_keeps_its_text_when_a_file_is_renamed() {
    let good = "#import \"lib.typ\"\n";
    let bad = "#import \"lib.typ\"\n#box([x]\n\nWe import \"lib.typ\" here.\n";
    let old = [
        ("lib.typ", ""),
        ("closed.typ", bad),
        ("open.typ", good),
        ("ok.typ", good),
    ];
    let (_t, mut st) = crate::test_support::state_with(&old);
    st.config.update_links = iron_sheets_core::config::UpdateLinks::Always;
    let open = st.vault_path("open.typ");
    st.docs.open(&open).unwrap();
    let d = st.docs.get_mut(&open).unwrap();
    let end = d.text.len();
    assert!(d.apply_edit(end..end, "#box([x]\n\nWe import \"lib.typ\" here.\n"));
    let there = Command::Move {
        from: st.vault_path("lib.typ"),
        to: st.vault_path("base.typ"),
        links: None,
        dnd: false,
        over: crate::sidebar::moves::Over::No,
    };
    run_moves(&mut st, vec![there]);
    let read = |p: &str| std::fs::read_to_string(st.vault_path(p)).unwrap();
    assert_eq!(read("ok.typ"), "#import \"base.typ\" as lib\n");
    assert_eq!(read("closed.typ"), bad);
    assert_eq!(st.docs.get(&open).unwrap().text, bad);
    let failed = st.copies.failed.clone().expect("both are named");
    assert!(!failed.contains("ok.typ"), "{failed}");
    for name in ["open.typ", "closed.typ"] {
        let line = failed.lines().find(|l| l.contains(name));
        assert!(line.is_some_and(|l| l.contains("not closed")), "{failed}");
    }
}

#[test]
fn a_drag_of_several_notes_is_one_move_with_one_undo() {
    let old = [
        ("a/x.md", "[[a/y]] [[a/z]] [z](z.md)"),
        ("a/y.md", "[[a/x]]"),
        ("a/z.md", "[[a/x]]"),
        ("b/z.md", "taken"),
        ("n.md", "[[a/x]] [[a/y]] [[a/z]]"),
    ];
    let (_t, mut st) = crate::test_support::state_with(&old);
    st.config.update_links = iron_sheets_core::config::UpdateLinks::Always;
    let from = ["x.md", "y.md", "z.md"].map(|n| (st.vault_path("a").join(n), n));
    let items = from.iter().map(|(p, n)| (&**p, *n));
    let b = st.vault_path("b");
    let drag = crate::sidebar::moves::drop_moves(items, &b, None);
    run_moves(&mut st, drag);
    let read = |st: &AppState, p: &str| std::fs::read_to_string(st.vault_path(p)).unwrap();
    assert_eq!(read(&st, "b/x.md"), "[[b/y]] [[a/z]] [z](../a/z.md)");
    assert_eq!(read(&st, "b/y.md"), "[[b/x]]");
    assert_eq!(read(&st, "a/z.md"), "[[b/x]]", "its name is taken");
    assert_eq!(read(&st, "b/z.md"), "taken");
    assert_eq!(read(&st, "n.md"), "[[b/x]] [[b/y]] [[a/z]]");
    poll_copies(&mut st);
    assert!(st.dialogs.current.take().is_some(), "asks about z");
    let notice = st.notice.take().unwrap();
    assert!(notice.text.starts_with("Moved 2 items. Updated"));
    let undo = notice.action.unwrap().1;
    run_moves(&mut st, vec![undo]);
    for (p, text) in old {
        assert_eq!(read(&st, p), text, "{p}");
    }
}

#[test]
fn a_drag_with_a_folder_and_a_failing_item_covers_what_moved() {
    let old = [
        ("a/x.md", "[[d/in]] [[a/y]]"),
        ("d/in.md", "[[a/x]] [[a/y]]"),
        ("n.md", "[[a/x]] [[a/y]] [[d/in]]"),
    ];
    let (_t, mut st) =
        crate::test_support::state_with(&[old[0], old[1], old[2], ("a/y.md", ""), ("b/z.md", "")]);
    st.config.update_links = iron_sheets_core::config::UpdateLinks::Always;
    std::fs::remove_file(st.vault_path("a/y.md")).unwrap();
    let from = [("a/x.md", "x.md"), ("a/y.md", "y.md"), ("d", "d")];
    let from = from.map(|(p, n)| (st.vault_path(p), n));
    let items = from.iter().map(|(p, n)| (&**p, *n));
    let drag = crate::sidebar::moves::drop_moves(items, &st.vault_path("b"), None);
    run_moves(&mut st, drag);
    let read = |st: &AppState, p: &str| std::fs::read_to_string(st.vault_path(p)).unwrap();
    assert_eq!(read(&st, "b/x.md"), "[[b/d/in]] [[a/y]]");
    assert_eq!(read(&st, "b/d/in.md"), "[[b/x]] [[a/y]]");
    assert_eq!(read(&st, "n.md"), "[[b/x]] [[a/y]] [[b/d/in]]");
    let named = |m: &crate::state::StatusMsg| m.error && m.text.starts_with("Cannot move y.md: ");
    assert!(st.status.msgs.iter().any(named));
    let notice = st.notice.take().unwrap();
    assert!(notice.text.starts_with("Moved 2 items."), "{}", notice.text);
    let undo = notice.action.unwrap().1;
    let Command::MoveMany { moves, .. } = &undo else {
        panic!("one Undo for the group");
    };
    assert_eq!(moves.len(), 2);
    run_moves(&mut st, vec![undo]);
    for (p, text) in old {
        assert_eq!(read(&st, p), text, "{p}");
    }
}

#[test]
fn a_group_move_reveals_the_last_item_that_moved() {
    let names = ["w.md", "x.md", "y.md", "z.md"];
    for gone in [None, Some("z.md")] {
        let files = names.map(|n| (format!("a/{n}"), ""));
        let mut files: Vec<_> = files.iter().map(|(p, t)| (&**p, *t)).collect();
        files.push(("b/other.md", ""));
        let (_t, mut st) = crate::test_support::state_with(&files);
        if let Some(n) = gone {
            std::fs::remove_file(st.vault_path("a").join(n)).unwrap();
        }
        let from = names.map(|n| (st.vault_path("a").join(n), n));
        let b = st.vault_path("b");
        let items = from.iter().map(|(p, n)| (&**p, *n));
        run_moves(
            &mut st,
            crate::sidebar::moves::drop_moves(items, &b, Some(false)),
        );
        let last = if gone.is_some() { "y.md" } else { "z.md" };
        assert_eq!(st.reveal_request, Some(b.join(last)), "gone: {gone:?}");
        assert!(st.tree.is_expanded(&b));
    }
}

fn run_moves(st: &mut AppState, moves: Vec<Command>) {
    st.commands.extend(moves);
    let t = std::time::Instant::now();
    while !st.commands.is_empty()
        || !st.after_saves.is_empty()
        || st.copies.relinking()
        || st.copies.moving > 0
    {
        assert!(t.elapsed() < std::time::Duration::from_secs(20));
        run_queued(st);
        crate::sidebar::moves::poll(st);
        poll_saves(st);
        std::thread::sleep(std::time::Duration::from_micros(200));
    }
}

#[test]
fn two_moves_at_once_update_both_links_of_a_note() {
    let names: Vec<String> = (0..40).map(|i| format!("i{i:02}.md")).collect();
    let mut files: Vec<(&str, &str)> = names
        .iter()
        .map(|n| (&**n, "[x](x.md) [y](y.md)"))
        .collect();
    files.extend([("x.md", ""), ("y.md", ""), ("sub/z.md", "")]);
    let (_t, mut st) = crate::test_support::state_with(&files);
    st.config.update_links = iron_sheets_core::config::UpdateLinks::Always;
    let (x, y, sub) = (
        st.vault_path("x.md"),
        st.vault_path("y.md"),
        st.vault_path("sub"),
    );
    for (p, name) in [(&x, "x.md"), (&y, "y.md")] {
        let one = std::iter::once((&**p, name));
        let drag = crate::sidebar::moves::drop_moves(one, &sub, None);
        st.commands.extend(drag);
    }
    run_queued(&mut st);
    assert!(!x.exists() && y.exists(), "one after the other");
    run_moves(&mut st, Vec::new());
    for n in &names {
        let text = std::fs::read_to_string(st.vault_path(n)).unwrap();
        assert_eq!(text, "[x](sub/x.md) [y](sub/y.md)", "{n}");
    }
    assert!(st.status.msgs.iter().all(|m| !m.error));
}

#[test]
fn an_undo_at_once_brings_every_link_back() {
    let names: Vec<String> = (0..400).map(|i| format!("i{i:03}.md")).collect();
    let mut files: Vec<(&str, &str)> = names.iter().map(|n| (&**n, "[[old]]")).collect();
    files.push(("old.md", ""));
    let (_t, mut st) = crate::test_support::state_with(&files);
    st.config.update_links = iron_sheets_core::config::UpdateLinks::Always;
    let (old, new) = (st.vault_path("old.md"), st.vault_path("new.md"));
    st.docs.open(&st.vault_path("i000.md")).unwrap();
    let mv = |from: &Path, to: &Path| Command::Move {
        from: from.into(),
        to: to.into(),
        links: None,
        dnd: false,
        over: crate::sidebar::moves::Over::No,
    };
    run_moves(&mut st, vec![mv(&old, &new), mv(&new, &old)]);
    assert!(old.exists() && !new.exists());
    let open = &st.docs.get(&st.vault_path("i000.md")).unwrap().text;
    assert_eq!(open, "[[old]]");
    for n in &names {
        let text = std::fs::read_to_string(st.vault_path(n)).unwrap();
        assert_eq!(text, "[[old]]", "{n}");
    }
}

#[test]
#[ignore = "perf measurement; set TMPDIR to a folder on a real disk"]
fn time_to_drag_50_linked_notes() {
    const DRAGGED: usize = 50;
    let name = |i: usize| format!("m{i:02}.md");
    let mut files: Vec<(String, String)> = (0..DRAGGED)
        .map(|i| {
            let (a, b) = ((i + 1) % DRAGGED, (i + 7) % DRAGGED);
            (
                format!("a/m{i:02}.md"),
                format!("[[a/m{a:02}]] [x](m{b:02}.md)\n"),
            )
        })
        .collect();
    files.extend((DRAGGED..2_000).map(|i| {
        let text = match i % 10 {
            0 => format!("[[a/m{:02}]]\n", i / 10 % DRAGGED),
            _ => format!("note {i}\n"),
        };
        (format!("f{:02}/n{i}.md", i % 40), text)
    }));
    files.push(("b/z.md".into(), String::new()));
    let refs: Vec<(&str, &str)> = files.iter().map(|(p, t)| (&**p, &**t)).collect();
    let (_t, mut st) = crate::test_support::state_with(&refs);
    st.config.update_links = iron_sheets_core::config::UpdateLinks::Always;
    st.docs.open(&st.vault_path("a/m00.md")).unwrap();
    assert!(st.indexer.wait_idle(std::time::Duration::from_secs(20)));
    let dragged: Vec<(PathBuf, String)> = (0..DRAGGED)
        .map(|i| (st.vault_path(&format!("a/{}", name(i))), name(i)))
        .collect();
    let to = st.vault_path("b");
    let items = dragged.iter().map(|(p, n)| (&**p, &**n));
    let start = std::time::Instant::now();
    st.commands = crate::sidebar::moves::drop_moves(items, &to, None);
    let (mut longest, mut moved) = (0.0f64, None);
    let wrong = |st: &AppState| {
        let bad = |p: PathBuf, own: bool| {
            let text = match st.docs.get(&p) {
                Some(d) => d.text.clone(),
                None => std::fs::read_to_string(&p).unwrap_or_default(),
            };
            usize::from(text.contains("[[a/") || (own && !text.contains("[[b/")))
                + usize::from(own && text.contains("../a/"))
        };
        let own = (0..DRAGGED).map(|i| bad(to.join(name(i)), true));
        let others = files[DRAGGED..].iter().step_by(10);
        own.sum::<usize>()
            + others
                .map(|(p, _)| bad(st.vault_path(p), false))
                .sum::<usize>()
    };
    let mut frames = 0;
    let done = loop {
        let frame = std::time::Instant::now();
        poll_saves(&mut st);
        poll_copies(&mut st);
        crate::sidebar::moves::poll(&mut st);
        run_queued(&mut st);
        frames += 1;
        let took = frame.elapsed();
        longest = longest.max(took.as_secs_f64() * 1000.0);
        if moved.is_none() && dragged.iter().all(|(p, _)| !p.exists()) {
            moved = Some(start.elapsed().as_secs_f64());
        }
        let at = start.elapsed().as_secs_f64();
        if (moved.is_some() && wrong(&st) == 0) || at > 20.0 {
            break at;
        }
        std::thread::sleep(std::time::Duration::from_micros(16_667).saturating_sub(took));
    };
    let errors = st.status.msgs.iter().filter(|m| m.error).count();
    println!(
        "PERF drag of 50 notes: moved after {:.2} s, links right after {done:.2} s, {frames} frames, longest {longest:.1} ms, {} wrong, {errors} errors",
        moved.unwrap_or(f64::NAN),
        wrong(&st)
    );
}

#[test]
fn a_note_or_folder_that_cannot_be_made_says_what_is_missing() {
    let (d, mut state) = crate::test_support::state_with(&[("a.md", "a")]);
    let root = state.workspace.roots[0].clone();
    std::fs::remove_dir_all(&root).expect("own folder");
    let said = |state: &AppState<()>| state.status.current().map(|m| m.text.clone());
    let missing = "the file or its folder does not exist (any more)";
    files::create_note(&mut state.core_mut(), &root, "new");
    assert_eq!(said(&state), Some(format!("Cannot create note: {missing}")));
    files::create_folder(&mut state.core_mut(), &root, "new");
    assert_eq!(
        said(&state),
        Some(format!("Cannot create folder: {missing}"))
    );
    nav::create_linked_note(&mut state.core_mut(), "Linked", None, false);
    assert_eq!(said(&state), Some(format!("Cannot create note: {missing}")));
    let gone = d.path().join("gone.md");
    let res = iron_sheets_core::ops::trash(&gone);
    files::apply_trash_result(&mut state.core_mut(), gone, res);
    assert_eq!(
        said(&state).as_deref(),
        Some("Cannot move to trash: it does not exist (any more)")
    );
}

#[test]
fn a_linked_note_with_a_name_windows_cannot_hold_is_refused() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "a")]);
    let root = state.workspace.roots[0].clone();
    for name in ["Meeting: x", "CON", "why?", "a*b", "x|y"] {
        nav::create_linked_note(&mut state.core_mut(), name, None, false);
        let said = state.status.current().expect("says why");
        assert!(said.error, "{name}");
        assert!(
            said.text.starts_with("Cannot create note: "),
            "{}",
            said.text
        );
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1, "{name}");
    }
    nav::create_linked_note(&mut state.core_mut(), "etc.", None, false);
    assert!(root.join("etc..md").is_file());
}

#[cfg(windows)]
#[test]
fn a_note_opened_under_another_spelling_is_the_same_note() {
    let (_d, mut state) = crate::test_support::state_with(&[("Note.md", "a")]);
    let root = state.workspace.roots[0].clone();
    nav::open_created(&mut state.core_mut(), root.join("Note.md"), true);
    nav::open_created(&mut state.core_mut(), root.join("NOTE.md"), true);
    assert_eq!((state.tabs.tabs.len(), state.docs.len()), (1, 1));
}

#[test]
fn a_known_file_error_keeps_the_text_after_its_number() {
    let e = "Permission denied (os error 13)";
    let known = error_text(e);
    let more = "; the old file is in the trash";
    assert_eq!(error_text(&format!("{e}{more}")), format!("{known}{more}"));
    #[cfg(unix)]
    assert_eq!(known, "no permission");
    let gone = "No such file or directory (os error 2)";
    assert_eq!(
        write_error_text(&format!("{gone}{more}")),
        format!("the file or its folder does not exist (any more){more}")
    );
}

mod keep;

#[test]
fn scrolling_to_a_heading_records_a_jump_and_to_a_plain_line_does_not() {
    let (_d, mut state) =
        crate::test_support::state_with(&[("a.md", "# One\ntext\n## Two\n```sh\n# note\n```\n")]);
    crate::test_support::activate_tab(&mut state, "a.md");
    let path = state.vault_path("a.md");
    state.docs.open(&path).expect("open");
    let mut jump = |line| {
        let _ = execute(&mut state, &mut TestPlatform, Command::ScrollToLine(line));
        state.tabs.active_tab().expect("tab").heading_jump
    };
    assert_eq!(jump(1), None, "a plain line is no heading jump");
    let first = jump(2).expect("jump");
    assert_eq!(first.1, 2);
    assert_eq!(jump(1), Some(first), "a plain line keeps the last jump");
    assert_eq!(jump(4), Some(first), "a comment in code is no heading");
    let again = jump(2).expect("jump");
    assert!(
        again.0 > first.0 && again.1 == 2,
        "the same heading again is a new jump"
    );
}

#[test]
fn a_heading_link_to_another_note_accepts_slugs_and_tells_of_a_missing_one() {
    let (_d, mut state) = crate::test_support::state_with(&[
        ("a.md", "links"),
        (
            "b.md",
            "intro\n\n## My **Heading**!\n\ntext\n\n## My Heading\n",
        ),
    ]);
    let (a, b) = (state.vault_path("a.md"), state.vault_path("b.md"));
    let mut follow = |heading: &str| {
        state.tabs.tabs.clear();
        state.tabs.active = None;
        state.status = Default::default();
        let _ = execute(
            &mut state,
            &mut TestPlatform,
            Command::OpenLink {
                note: "b".into(),
                heading: Some(heading.into()),
                from: Some(a.clone()),
                new_tab: false,
            },
        );
        let tab = state.tabs.active_tab().expect("tab");
        assert_eq!(tab.path, b, "{heading}");
        let told = state.status.current().map(|m| m.text.clone());
        let placed = tab.pending_cursor.as_ref().map(|c| {
            let text = &state.docs.get(&b).expect("doc").text;
            text[..c.start].matches('\n').count() as u32
        });
        (tab.pending_line.or(placed), told)
    };
    assert_eq!(follow("my heading"), (Some(6), None));
    assert_eq!(follow("my-heading"), (Some(2), None));
    assert_eq!(follow("my-heading-1"), (Some(6), None));
    assert_eq!(follow("My **Heading**!"), (Some(2), None));
    let gone = Some("Heading \"gone\" not found in b".to_string());
    assert_eq!(follow("gone"), (None, gone));
    let gone = Some("Heading \"A#B\" not found in b".to_string());
    assert_eq!(follow("A#B"), (None, gone));
    assert_eq!(follow("My **Heading**!#My Heading"), (Some(6), None));
    let (line, told) = follow("^block");
    let not_loaded_yet = told.is_none();
    assert_eq!(line, None);
    assert!(not_loaded_yet || told.as_deref() == Some("Block \"^block\" not found in b"));
}

#[test]
fn a_nested_heading_link_picks_the_subheading_under_its_parent() {
    let text = "# A\n## Tasks\n### Done\n# B\n## Tasks\n### Done\n";
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "links"), ("b.md", text)]);
    let a = state.vault_path("a.md");
    for (heading, line) in [
        ("Tasks", 1),
        ("A#Tasks", 1),
        ("B#Tasks", 4),
        ("B#Done", 5),
        ("B#Tasks#Done", 5),
    ] {
        state.tabs.tabs.clear();
        state.tabs.active = None;
        let _ = execute(
            &mut state,
            &mut TestPlatform,
            Command::OpenLink {
                note: "b".into(),
                heading: Some(heading.into()),
                from: Some(a.clone()),
                new_tab: false,
            },
        );
        let tab = state.tabs.active_tab().expect("tab");
        assert_eq!(tab.pending_line, Some(line), "{heading}");
    }
}

#[test]
fn block_links_go_to_the_blocks_line() {
    let target = "# Abc\n\ntext\n\n```\nfenced ^abc\n```\n\nhit ^abc\n";
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "a"), ("b.md", target)]);
    state.indexer.rescan();
    let t = std::time::Instant::now();
    while state.indexer.index().read().resolve("b", None).is_none() {
        assert!(t.elapsed().as_secs() < 30, "not indexed");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let a = state.vault_path("a.md");
    let b = state.vault_path("b.md");
    let link = |state: &mut AppState<()>, note: &str, heading: &str, from: &Path| {
        let _ = execute(
            state,
            &mut TestPlatform,
            Command::OpenLink {
                note: note.into(),
                heading: Some(heading.into()),
                from: Some(from.to_path_buf()),
                new_tab: false,
            },
        );
    };
    let cursor = |state: &mut AppState<()>| {
        let t = std::time::Instant::now();
        loop {
            crate::command::poll_open(state);
            let tab = state.tabs.active_tab().expect("tab");
            if tab.pending_block.is_none() && state.docs.get(&tab.path).is_some() {
                return tab.pending_cursor.clone();
            }
            assert!(t.elapsed().as_secs() < 30, "not loaded");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    let at = target.find("hit").expect("hit");
    link(&mut state, "b", "^abc", &a);
    assert_eq!(state.tabs.active_path(), Some(b.as_path()));
    assert_eq!(cursor(&mut state), Some(at..at), "a note not loaded yet");
    state.tabs.active_tab_mut().expect("tab").pending_cursor = None;
    link(&mut state, "", "^abc", &b);
    assert_eq!(cursor(&mut state), Some(at..at), "the same note");
    assert!(state.status.current().is_none());
    link(&mut state, "b", "^nope", &a);
    cursor(&mut state);
    let said = state.status.current().map(|m| m.text.clone());
    assert_eq!(said.as_deref(), Some("Block \"^nope\" not found in b"));
}
mod notes;

#[test]
fn a_pasted_or_dragged_copy_holds_what_was_typed() {
    let (_d, mut state) =
        crate::test_support::state_with(&[("a.md", "one"), ("f/b.md", "two"), ("d/x.md", "")]);
    let (a, b) = (state.vault_path("a.md"), state.vault_path("f/b.md"));
    for p in [&a, &b] {
        state.docs.open(p).unwrap().apply_edit(0..0, "new ");
    }
    let copy = Command::CopyInto {
        dir: state.vault_path("d"),
        paths: vec![a, state.vault_path("f")],
        how: CopyHow::Paste,
    };
    let _ = execute(&mut state, &mut TestPlatform, copy);
    let t0 = std::time::Instant::now();
    while state.has_pending_copies() && t0.elapsed().as_secs() < 10 {
        poll_saves(&mut state);
        run_queued(&mut state);
        poll_copies(&mut state);
    }
    let read = |p| std::fs::read_to_string(state.vault_path(p)).unwrap();
    assert_eq!(
        (read("d/a.md"), read("d/f/b.md")),
        ("new one".into(), "new two".into())
    );
}

fn everything_off() -> iron_sheets_core::config::AppConfig {
    iron_sheets_core::config::AppConfig {
        module_live: false,
        module_kanban: false,
        module_codehl: false,
        module_ligatures: false,
        module_git: false,
        module_calendar: false,
        module_spell: false,
        module_plugins: false,
        module_vlinks: false,
        module_collab: false,
        module_graph: false,
        module_terminal: false,
        module_webview: false,
        module_excalidraw: false,
        module_pdf: false,
        module_office: false,
        module_svg: false,
        render_mermaid: false,
        render_d2: false,
        ..Default::default()
    }
}

#[test]
fn every_command_of_an_optional_feature_is_gone_when_the_feature_is_switched_off() {
    let core = ["typst", "pdf", "updater"];
    let off = everything_off();
    let mut feature = None;
    let mut checked = 0;
    let mut lines = include_str!("mod.rs").lines().map(str::trim);
    while let Some(line) = lines.next() {
        if let Some(rest) = line.strip_prefix("#[cfg(") {
            feature = rest.split('"').nth(1).filter(|f| !core.contains(f));
            continue;
        }
        if line.starts_with("cmd!(") {
            let id = match line.split('"').nth(1) {
                Some(id) => id,
                None => lines.next().and_then(|l| l.split('"').nth(1)).expect("id"),
            };
            if let Some(f) = feature {
                assert!(
                    crate::command::hidden(&off, id),
                    "{id} needs cargo feature {f}, but nothing in modules::SWITCHES hides it"
                );
                checked += 1;
            }
        }
        feature = None;
    }
    assert!(checked > 25, "only {checked} commands found in the source");
    for id in ["excalidraw.to_math", "vlinks.convert", "view.live"] {
        assert!(crate::command::hidden(&off, id), "{id}");
    }
    for v in SidebarView::ALL {
        let id = format!("view.{}", v.id());
        assert_eq!(
            crate::modules::view_off(&off, *v),
            crate::command::hidden(&off, &id),
            "{id}"
        );
    }
    let on = iron_sheets_core::config::AppConfig::default();
    let kept = ["file.save", "view.files", "view.source", "edit.find"];
    assert!(kept.iter().all(|id| !crate::command::hidden(&off, id)));
    assert!(!crate::command::hidden(&on, "git.hunk"));
}

#[cfg(feature = "graph")]
#[test]
fn a_shortcut_of_a_switched_off_module_does_nothing_and_comes_back() {
    use crate::keymap::{Keymap, parse_shortcut};
    use crate::settings_model::{apply, keyboard_rows, matching_commands};
    let (_d, mut state) = crate::test_support::state_with(&[]);
    let keys = vec!["Ctrl+Alt+F9".to_string()];
    let key = parse_shortcut(&keys[0]).expect("shortcut");
    for id in ["view.graph", "view.files"] {
        state.config.keybindings.insert(id.into(), keys.clone());
    }
    state.keymap = Keymap::of(&state.config);
    let graph = state.keymap.index_of("view.graph").expect("command");
    let files = state.keymap.index_of("view.files").expect("command");
    let hit = |s: &AppState<()>| s.keymap.lookup(key.key, key.mods).map(|h| h.command);
    assert!(state.keymap.in_conflict(files));
    let found = matching_commands(&state.keymap, "graph view");
    state.config.module_graph = false;
    apply(&mut state, false);
    assert_eq!(
        hit(&state),
        Some(files),
        "the key goes to the other command"
    );
    assert!(!state.keymap.in_conflict(files));
    assert!(state.keymap.others_with(&key, files).is_empty());
    assert!(!keyboard_rows(&state.keymap, "").contains(&graph));
    assert!(matching_commands(&state.keymap, "graph view") < found);
    assert_eq!(state.config.keybindings["view.graph"], keys, "kept");
    state.config.keybindings.remove("view.files");
    state.keymap = Keymap::of(&state.config);
    assert_eq!(hit(&state), None, "the shortcut does nothing");
    state.config.module_graph = true;
    apply(&mut state, false);
    assert_eq!(hit(&state), Some(graph), "back without a restart");
}

#[cfg(all(feature = "terminal", feature = "webview"))]
#[test]
fn switching_terminal_and_browser_tabs_off_closes_their_tabs_and_starts_no_new_ones() {
    use crate::settings_model::apply;
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "x")]);
    crate::test_support::activate_tab(&mut state, "a.md");
    let ids: Vec<u64> = (0..2)
        .map(|_| {
            let i = state
                .tabs
                .push_tab(PathBuf::new(), Default::default(), true);
            state.tabs.tabs[i].id
        })
        .collect();
    let [term, web] = [1, 2].map(|i| state.tabs.tabs.len() - i);
    state.tabs.tabs[term].term = Some(std::env::temp_dir());
    state.tabs.tabs[web].web = Some(Default::default());
    state.config.module_terminal = false;
    state.config.module_webview = false;
    apply(&mut state, false);
    let closes = |c: &Command| matches!(c, Command::CloseTabs(v) if v.iter().all(|t| ids.contains(t)) && v.len() == 2);
    assert!(state.commands.iter().any(closes), "{:?}", state.commands);
    for cmd in std::mem::take(&mut state.commands) {
        let _ = execute(&mut state, &mut TestPlatform, cmd);
    }
    assert!(
        state
            .tabs
            .tabs
            .iter()
            .all(|t| t.term.is_none() && t.web.is_none())
    );
    let n = state.tabs.tabs.len();
    assert!(execute(&mut state, &mut TestPlatform, Command::NewTerminal).is_none());
    let blank = Command::OpenWeb {
        url: String::new(),
        new_tab: true,
    };
    let _ = execute(&mut state, &mut TestPlatform, blank);
    assert_eq!(state.tabs.tabs.len(), n);
}
