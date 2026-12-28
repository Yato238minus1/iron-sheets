use crate::command::{Command, autosave_path, execute, save_path};
use crate::platform::Platform;
use crate::state::{AppOptions, AppState};
use crate::test_support::NoopWaker;
use iron_sheets_core::config::ViewMode;
use iron_sheets_core::paths::AppDirs;
use iron_sheets_core::workspace::Workspace;
use std::path::Path;
use std::sync::Arc;

struct TestPlatform;
impl Platform for TestPlatform {
    fn clipboard_set(&mut self, _: &str) {}
    fn set_title(&mut self, _: &str) {}
    fn close_window(&mut self) {}
    fn waker(&self) -> Arc<dyn crate::platform::Waker> {
        Arc::new(NoopWaker)
    }
}

pub(super) fn app(home: &Path, workspace: &str) -> AppState {
    let mut o = AppOptions::new(AppDirs::at(&home.join("home")));
    o.workspace = Some(workspace.into());
    AppState::new(Arc::new(NoopWaker), o, ())
}

pub(super) fn run(st: &mut AppState, cmd: Command) {
    st.commands.push(cmd);
    for _ in 0..20 {
        for c in std::mem::take(&mut st.commands) {
            let _ = execute(st, &mut TestPlatform, c);
        }
    }
}

pub(super) fn type_note(st: &mut AppState, text: &str) -> std::path::PathBuf {
    run(st, Command::StartUntitled { text: text.into() });
    let p = st.tabs.active_path().expect("a note").to_path_buf();
    assert!(autosave_path(st, &p));
    p
}

fn note(home: &Path, name: &str, text: &str) -> std::path::PathBuf {
    let dir = home.join("vault");
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, text).unwrap();
    p
}

fn open(st: &mut AppState, p: &Path) {
    run(
        st,
        Command::OpenPath {
            path: p.to_path_buf(),
            new_tab: true,
            line: None,
        },
    );
    st.docs.open(p).unwrap();
}

#[test]
fn settings_changed_in_two_windows_are_both_kept() {
    let t = tempfile::tempdir().unwrap();
    let mut one = app(t.path(), "a");
    let mut two = app(t.path(), "b");
    one.config.editor_font_size = 22.0;
    one.save_config_now();
    two.config.tab_width += 3;
    two.save_config_now();
    one.save_config_now();
    let c = iron_sheets_core::config::AppConfig::load(&one.dirs);
    assert_eq!(c.editor_font_size, 22.0);
    assert_eq!(c.tab_width, two.config.tab_width);
}

#[test]
fn two_windows_never_share_an_untitled_note() {
    let t = tempfile::tempdir().unwrap();
    let mut one = app(t.path(), "a");
    let mut two = app(t.path(), "b");
    let a = type_note(&mut one, "from one");
    let b = {
        run(&mut two, Command::StartUntitled { text: "two".into() });
        let p = two.tabs.active_path().unwrap().to_path_buf();
        assert!(autosave_path(&mut two, &p));
        p
    };
    assert_ne!(a, b);
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "from one");
    let mut blank = app(t.path(), "c");
    let mut other = app(t.path(), "d");
    for st in [&mut blank, &mut other] {
        run(st, Command::StartUntitled { text: "x".into() });
    }
    assert_ne!(
        blank.tabs.active_path(),
        other.tabs.active_path(),
        "also before either one has a file"
    );
}

#[test]
fn a_note_saved_by_another_window_is_never_overwritten_unasked() {
    let t = tempfile::tempdir().unwrap();
    let p = note(t.path(), "n.md", "start\n");
    let mut one = app(t.path(), "a");
    let mut two = app(t.path(), "b");
    open(&mut one, &p);
    open(&mut two, &p);
    std::thread::sleep(std::time::Duration::from_millis(20));
    one.docs.get_mut(&p).unwrap().apply_edit(0..0, "one ");
    assert!(save_path(&mut one, &p, false));
    two.docs.get_mut(&p).unwrap().apply_edit(0..0, "two ");
    autosave_path(&mut two, &p);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "one start\n");
    let d = two.docs.get(&p).unwrap();
    assert!(d.external_change && d.is_dirty(), "the choice is offered");
    run(&mut two, Command::KeepMine(p.clone()));
    while two.docs.reloading() > 0 {
        crate::command::poll_open(&mut two);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(autosave_path(&mut two, &p));
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "two start\n");
    two.docs.get_mut(&p).unwrap().undo().expect("undo");
    assert_eq!(
        two.docs.get(&p).unwrap().text,
        "one start\n",
        "what the other window wrote is not lost"
    );
}

#[test]
fn a_file_touched_without_a_change_still_saves() {
    let t = tempfile::tempdir().unwrap();
    let p = note(t.path(), "n.md", "start\n");
    let mut one = app(t.path(), "a");
    open(&mut one, &p);
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&p, "start\n").unwrap();
    one.docs.get_mut(&p).unwrap().apply_edit(0..0, "one ");
    assert!(autosave_path(&mut one, &p));
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "one start\n");
}

#[test]
fn folders_added_in_two_windows_of_one_workspace_are_both_kept() {
    let t = tempfile::tempdir().unwrap();
    let mut one = app(t.path(), "w");
    let mut two = app(t.path(), "w");
    for (st, name) in [(&mut one, "x"), (&mut two, "y")] {
        let dir = t.path().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        run(st, Command::AddRoot(dir));
        st.flush_session();
    }
    one.flush_session();
    let w = one.store.load("w").unwrap();
    assert_eq!(w.roots.len(), 2, "{:?}", w.roots);
}

#[test]
fn a_workspace_comes_back_with_its_tab_history_and_closed_tabs() {
    let t = tempfile::tempdir().unwrap();
    let [a, b, c, gone] = ["a.md", "b.md", "c.md", "gone.md"].map(|n| note(t.path(), n, "x\ny\nz"));
    let check = |st: &mut AppState, what: &str| {
        let i = st.tabs.active.expect(what);
        assert_eq!(st.tabs.tabs[i].path, b, "{what}");
        assert!(st.tabs.tabs[i].can_back() && st.tabs.tabs[i].can_forward());
        let t0 = std::time::Instant::now();
        while st.tabs.closed.len() > 1 && t0.elapsed().as_secs() < 10 {
            crate::change_history::poll(st);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let closed: Vec<_> = st.tabs.closed.iter().map(|c| c.path.clone()).collect();
        assert_eq!(closed, std::slice::from_ref(&c), "{what}");
        run(st, Command::HistoryBack);
        let t = st.tabs.active_tab().unwrap();
        assert_eq!(t.path, a);
        assert_eq!(t.pending_cursor, Some(4..4), "{what}: where a was left");
        run(st, Command::HistoryForward);
    };
    let mut st = app(t.path(), "w");
    st.store.save(&Workspace::new("other")).unwrap();
    open(&mut st, &a);
    st.tabs.active_tab_mut().unwrap().cursor = Some(4..4);
    for p in [&b, &c] {
        st.tabs.open_ex(p, false, true, ViewMode::Source, false);
        st.docs.open(p).unwrap();
    }
    run(&mut st, Command::HistoryBack);
    for p in [&c, &gone] {
        open(&mut st, p);
        run(&mut st, Command::CloseActiveTab);
    }
    let i = st.tabs.find(&b).unwrap();
    run(&mut st, Command::ActivateTab(i));
    std::fs::remove_file(&gone).unwrap();
    run(&mut st, Command::SwitchWorkspace("other".into()));
    assert!(st.tabs.closed.is_empty(), "each workspace has its own");
    run(&mut st, Command::SwitchWorkspace("w".into()));
    check(&mut st, "after a switch");
    st.flush_session();
    drop(st);
    let mut st = app(t.path(), "w");
    st.check_remembered();
    check(&mut st, "after a restart");
}
