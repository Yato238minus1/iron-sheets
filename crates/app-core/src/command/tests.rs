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
    assert_eq!(save_target(d, "idea").unwrap(), d.join("idea.md"));
    assert_eq!(save_target(d, "idea.typ").unwrap(), d.join("idea.typ"));
    assert_eq!(save_target(d, "v1.2").unwrap(), d.join("v1.2.md"));
    assert_eq!(
        save_target(d, "sub/idea").unwrap(),
        d.join("sub").join("idea.md")
    );
    assert_eq!(
        save_target(d, "sub\\idea").unwrap(),
        d.join("sub").join("idea.md")
    );
    assert!(save_target(d, "../idea").is_err());
    assert!(save_target(d, "/idea").is_err());
    assert!(save_target(d, "missing/idea").is_err());
    assert!(save_target(d, "sub/").is_err());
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
    assert_eq!(suggested_name(&state, &p), "My plan  v2");
    state.docs.get_mut(&p).unwrap().apply_edit(0..0, "");
    let q = iron_sheets_core::untitled::path_for(&state.tabs.untitled_dir, 2);
    state.docs.open(&q).unwrap();
    assert_eq!(suggested_name(&state, &q), "Untitled");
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
    let n = state.notice.as_ref().expect("about notice");
    assert!(n.text.contains(env!("CARGO_PKG_VERSION")));
    assert!(matches!(
        &n.action,
        Some((_, Command::OpenUrl(u))) if u == "https://github.com/Yato238minus1/iron-sheets/blob/main/README.md"
    ));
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
            dont_ask: Some((false, _)),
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
            t0.elapsed() < std::time::Duration::from_secs(5),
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
    let _ = execute(&mut state, &mut TestPlatform, Command::TrashConfirmed(a.clone()));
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
            assert!(t0.elapsed() < std::time::Duration::from_secs(5));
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
    assert!(state.status.current().is_some_and(|m| !m.error));
}

fn wait_saves(state: &mut crate::state::AppState, p: &Path) {
    let t0 = std::time::Instant::now();
    while state.docs.is_saving(p) {
        assert!(
            t0.elapsed() < std::time::Duration::from_secs(5),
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
    assert!(!state.docs.changed_on_disk(&p));
    wait_saves(&mut state, &p);
    assert!(!state.docs.changed_on_disk(&p));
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
fn sync_save_waits_for_the_write_in_flight() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "hello")], "a.md", "X");
    autosave_async(&mut state, &p);
    state.docs.get_mut(&p).unwrap().apply_edit(0..0, "Y");
    assert!(save_path(&mut state, &p, false));
    assert!(!state.docs.is_saving(&p));
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "YXhello");
    assert!(!state.docs.get(&p).unwrap().is_dirty());
}

#[test]
fn write_errors_surface_as_before() {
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
    assert!(!state.docs.changed_on_disk(&p));
    let t0 = std::time::Instant::now();
    while std::fs::read_to_string(&p).unwrap() != "Xhello" {
        assert!(t0.elapsed() < std::time::Duration::from_secs(5));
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
fn removing_a_doc_waits_for_its_write() {
    let (_d, mut state, p) = dirty_doc(&[("a.md", "hello")], "a.md", "X");
    autosave_async(&mut state, &p);
    state.docs.remove(&p);
    assert!(!state.docs.is_saving(&p));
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
    assert_eq!(message, "Note 'Missing' does not exist.");
    assert_eq!(ok_label, "Create");
    assert!(focus);
    for cmd in on_ok {
        let _ = execute(&mut state, &mut TestPlatform, cmd);
    }
    assert!(missing.exists(), "confirming Create must create Missing.md");
    assert_eq!(state.tabs.active_path(), Some(missing.as_path()));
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
        assert!(t0.elapsed() < std::time::Duration::from_secs(5));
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
        assert!(t0.elapsed() < std::time::Duration::from_secs(5));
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
        assert!(t0.elapsed() < std::time::Duration::from_secs(5));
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
            .wait_idle(std::time::Duration::from_secs(5));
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
        .wait_idle(std::time::Duration::from_secs(5));
    let _ = state.docs.take_open(&a);
    if !prefetch_link_targets(&mut state) {
        state.indexer.update_from_text(&late, "see [[A]]\n");
        state.indexer.wait_idle(std::time::Duration::from_secs(10));
    }
    while prefetch_link_targets(&mut state) {
        state
            .docs
            .prefetch
            .wait_idle(std::time::Duration::from_secs(5));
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
    state.indexer.update_from_text(&path, &text);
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
        assert!(t0.elapsed() < std::time::Duration::from_secs(5));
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
        assert!(t0.elapsed() < std::time::Duration::from_secs(5));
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
        assert!(t0.elapsed() < std::time::Duration::from_secs(5));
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
    while state.tabs.tabs[0].path == a && t0.elapsed() < std::time::Duration::from_secs(5) {
        poll_open(&mut state);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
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
    assert_eq!(
        save::save_as_dirs(Ok(d.clone())),
        vec![("Current folder".to_string(), d)]
    );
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
    let _ = execute(&mut state, &mut TestPlatform, Command::NewNote { dir: None });
    let Some(Dialog::Prompt {
        value, hint, ext, ..
    }) = &state.dialogs.current
    else {
        panic!("a prompt opens");
    };
    assert!(value.is_empty());
    assert_eq!(hint, "Untitled");
    let ext = ext.as_ref().expect("an extension picker");
    assert_eq!((ext.list.clone(), ext.sel), (vec!["md".into(), "txt".into()], 1));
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
    let _ = execute(&mut state, &mut TestPlatform, Command::AddNoteExt(".log".into()));
    submit(&mut state, ".log", "x");
    assert!(state.vault_path("x.log").exists());
    assert_eq!(state.config.note_ext, "log");
    assert_eq!(state.config.note_exts, ["md", "typ", "txt", "log"]);
    submit(&mut state, "txt", "y.typ");
    assert!(state.vault_path("y.typ").exists(), "a typed known extension wins");
    submit(&mut state, "md", "v1.2");
    assert!(state.vault_path("v1.2.md").exists());
    let _ = execute(&mut state, &mut TestPlatform, Command::AddNoteExt("csv".into()));
    assert_eq!(state.config.note_exts.last().map(String::as_str), Some("csv"));
    assert_eq!(state.config.note_ext, "md", "adding does not choose");
    let before = state.config.note_exts.clone();
    let _ = execute(&mut state, &mut TestPlatform, Command::AddNoteExt(" a/b ".into()));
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
    let _ = execute(&mut state, &mut TestPlatform, Command::NewNote { dir: None });
    let Some(Dialog::Prompt { ext: Some(x), .. }) = &state.dialogs.current else {
        panic!("a prompt with an extension picker");
    };
    assert_eq!((x.list.clone(), x.sel), (vec!["typ".into(), "txt".into()], 0));
}

#[test]
fn a_typed_extension_does_not_hide_folder_parts_in_the_name() {
    let (_d, mut state) = crate::test_support::state_with(&[("a.md", "a")]);
    let dir = state.vault_path("");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    let _ = execute(
        &mut state,
        &mut TestPlatform,
        Command::PromptSubmit(PromptAction::NewNote { dir: dir.clone() }, "sub/x.md".into()),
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
