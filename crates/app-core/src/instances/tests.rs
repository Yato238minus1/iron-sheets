use super::two_states::{app, run, type_note};
use super::*;
use crate::command::autosave_path;
use crate::dialogs::Dialog;
use iron_sheets_core::config::AppConfig;
use iron_sheets_core::workspace::Workspace;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn texts(st: &AppState) -> String {
    let all: Vec<_> = st.status.msgs.iter().map(|m| m.text.clone()).collect();
    all.join("\n")
}

#[test]
fn the_second_window_of_a_workspace_starts_empty_and_leaves_its_session_alone() {
    let t = tempfile::tempdir().unwrap();
    let mut one = app(t.path(), "w");
    let a = type_note(&mut one, "from one");
    one.flush_session();
    let mut two = app(t.path(), "w");
    assert!(!one.instance.session_elsewhere && two.instance.session_elsewhere);
    assert!(!two.tabs.is_open(&a));
    assert!(texts(&two).contains("also open in another window"));
    let b = type_note(&mut two, "from two");
    two.flush_session();
    let tabs = |st: &AppState| -> Vec<PathBuf> {
        let s = st.store.load("w").expect("saved").session;
        s.tabs.into_iter().map(|t| t.path).collect()
    };
    assert_eq!(tabs(&one), std::slice::from_ref(&a));
    run(&mut two, Command::Quit);
    assert!(
        matches!(two.dialogs.current, Some(Dialog::Unsaved { .. })),
        "its untitled text would be lost"
    );
    assert!(b.exists());
    drop(one);
    drop(two);
    let again = app(t.path(), "w");
    assert!(!again.instance.session_elsewhere && again.tabs.is_open(&a));
}

#[test]
fn a_second_window_does_not_wait_for_a_window_that_still_shows_the_workspace() {
    let t = tempfile::tempdir().unwrap();
    let store = app(t.path(), "w").store;
    let (mut one, mut two) = (Instance::default(), Instance::default());
    one.enter(&store, "w").unwrap();
    let started = Instant::now();
    two.enter_at_start(&store, "w").unwrap();
    assert!(two.session_elsewhere);
    assert!(started.elapsed() < BUSY_WAIT / 2, "{:?}", started.elapsed());
}

#[test]
fn a_window_that_quit_is_still_waited_for() {
    let t = tempfile::tempdir().unwrap();
    let mut one = app(t.path(), "w");
    let store = one.store.clone();
    assert!(store.shown_elsewhere("w"));
    run(&mut one, Command::QuitNow);
    assert!(!store.shown_elsewhere("w"));
    let exit = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        drop(one);
    });
    let mut two = Instance::default();
    two.enter_at_start(&store, "w").unwrap();
    assert!(!two.session_elsewhere);
    exit.join().unwrap();
}

#[test]
fn a_window_that_did_not_own_the_session_keeps_its_tabs_across_a_switch() {
    let t = tempfile::tempdir().unwrap();
    let mut one = app(t.path(), "w");
    let a = type_note(&mut one, "from one");
    one.flush_session();
    let mut two = app(t.path(), "w");
    two.store.save(&Workspace::new("other")).unwrap();
    let b = type_note(&mut two, "from two");
    run(&mut two, Command::SwitchWorkspace("other".into()));
    assert!(!two.instance.session_elsewhere);
    run(&mut two, Command::SwitchWorkspace("w".into()));
    assert!(two.tabs.is_open(&b) && !two.tabs.is_open(&a));
    run(&mut two, Command::SwitchWorkspace("other".into()));
    drop(one);
    run(&mut two, Command::SwitchWorkspace("w".into()));
    assert!(!two.instance.session_elsewhere);
    assert!(two.tabs.is_open(&b) && two.tabs.is_open(&a), "both sets");
}

#[test]
fn with_restore_session_off_tabs_still_survive_a_switch() {
    let t = tempfile::tempdir().unwrap();
    let mut st = app(t.path(), "w");
    st.config.restore_session = false;
    st.store.save(&Workspace::new("other")).unwrap();
    let a = type_note(&mut st, "text");
    run(&mut st, Command::SwitchWorkspace("other".into()));
    run(&mut st, Command::SwitchWorkspace("w".into()));
    assert!(st.tabs.is_open(&a));
}

#[test]
fn a_workspace_open_elsewhere_is_neither_deleted_nor_renamed() {
    let t = tempfile::tempdir().unwrap();
    let mut one = app(t.path(), "w");
    type_note(&mut one, "x");
    one.flush_session();
    let mut two = app(t.path(), "other");
    run(&mut two, Command::DeleteWorkspaceForce("w".into()));
    assert!(texts(&two).contains("open in another window"));
    let mut second = app(t.path(), "w");
    run(&mut second, Command::DeleteWorkspaceForce("w".into()));
    let rename = crate::dialogs::PromptAction::RenameWorkspace;
    run(&mut second, Command::PromptSubmit(rename, "v".into()));
    assert!(one.store.load("w").is_some() && one.store.load("v").is_none());
}

#[test]
fn the_workspace_list_switches_or_opens_a_window() {
    let _serial = crate::restart::SERIAL.lock();
    let t = tempfile::tempdir().unwrap();
    let mut st = app(t.path(), "Alpha");
    for n in ["Alpha", "Beta", "Gamma"] {
        st.store.save(&Workspace::new(n)).unwrap();
    }
    let list = |st: &mut AppState, new_window: bool| {
        run(st, Command::ListWorkspaces { new_window });
        let mut m = std::mem::take(&mut st.palette);
        m.refresh(st);
        m
    };
    let mut m = list(&mut st, false);
    let rows: Vec<_> = m
        .rows()
        .iter()
        .map(|r| (r.name.as_str(), r.hint.as_str()))
        .collect();
    assert_eq!(rows, [("Alpha", "current"), ("Beta", ""), ("Gamma", "")]);
    assert_eq!(m.selected(), 1, "the first one that is not open");
    m.query = "gam".into();
    m.query_changed();
    m.refresh(&st);
    assert_eq!(m.rows().len(), 1);
    m.press_enter(false);
    let new_window = m.take_enter().expect("settled at once");
    m.activate(m.selected(), new_window, &mut st);
    assert!(!m.open);
    run(&mut st, Command::Save);
    assert_eq!(st.workspace.name, "Gamma");

    let mut m = list(&mut st, true);
    m.activate(1, false, &mut st);
    let cmds = std::mem::take(&mut st.commands);
    assert!(matches!(&cmds[..], [Command::OpenWorkspaceWindow(n)] if n == "Beta"));
    let mut m = list(&mut st, false);
    m.activate(1, true, &mut st);
    let cmds = std::mem::take(&mut st.commands);
    assert!(matches!(&cmds[..], [Command::OpenWorkspaceWindow(n)] if n == "Beta"));
    run(&mut st, Command::OpenWorkspaceWindow("Beta & co".into()));
    let l = crate::opener::LAUNCHED.lock().unwrap();
    let want = window_args("Beta & co");
    assert!(l.windows(3).any(|w| w == want), "{l:?}");
}

pub(super) fn start(home: &Path, keep: u32) -> AppState {
    let mut st = app(home, "w");
    st.config.untitled_keep = keep;
    check_idle_notes(&mut st);
    let t0 = Instant::now();
    while st.instance.checking.is_some() && t0.elapsed() < Duration::from_secs(5) {
        poll(&mut st);
        std::thread::sleep(Duration::from_millis(1));
    }
    poll(&mut st);
    st
}

pub(super) fn asked(st: &AppState) -> Option<String> {
    match &st.dialogs.current {
        Some(Dialog::Confirm { details, .. }) => Some(details.clone()),
        _ => None,
    }
}

fn pick(st: &mut AppState, label: &str) {
    let Some(Dialog::Confirm {
        ok_label,
        on_ok,
        alt,
        ..
    }) = st.dialogs.current.take()
    else {
        panic!("a question");
    };
    let cmds = std::iter::once((ok_label, on_ok))
        .chain(alt)
        .find(|(l, _)| l == label)
        .expect(label)
        .1;
    for c in cmds {
        run(st, c);
    }
}

fn orphan(home: &Path, text: &str) -> PathBuf {
    let dir = AppDirs::at(&home.join("home")).untitled_dir();
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("Untitled-7.md");
    std::fs::write(&p, text).unwrap();
    let mut z = Workspace::new("z");
    z.session.tabs.push(TabState {
        path: p.clone(),
        ..TabState::default()
    });
    WorkspaceStore::new(&AppDirs::at(&home.join("home")))
        .save(&z)
        .unwrap();
    p
}

#[test]
fn an_unused_untitled_note_is_named_before_anything_happens_to_it() {
    let t = tempfile::tempdir().unwrap();
    let p = orphan(t.path(), "# Shopping\nmilk");
    for i in 0..3 {
        assert_eq!(asked(&start(t.path(), 3)), None, "start {i}");
    }
    let mut st = start(t.path(), 3);
    assert_eq!(asked(&st).as_deref(), Some("z: Untitled-7: # Shopping"));
    st.dialogs.current = None;
    drop(st);
    assert!(p.exists(), "no answer, no change");
    let mut st = start(t.path(), 3);
    assert!(asked(&st).is_some(), "asked again");
    pick(&mut st, "Keep");
    drop(st);
    for i in 0..2 {
        assert_eq!(asked(&start(t.path(), 3)), None, "kept, start {i}");
    }
    let mut st = start(t.path(), 3);
    pick(&mut st, "Open");
    assert!(st.tabs.is_open(&p));
}

#[test]
fn nothing_is_asked_when_off_or_in_a_second_window() {
    let t = tempfile::tempdir().unwrap();
    let p = orphan(t.path(), "text");
    for _ in 0..5 {
        assert_eq!(asked(&start(t.path(), 0)), None);
    }
    drop(start(t.path(), 1));
    let first = app(t.path(), "a");
    for _ in 0..5 {
        assert_eq!(asked(&start(t.path(), 1)), None, "not the first window");
    }
    drop(first);
    assert!(asked(&start(t.path(), 1)).is_some());
    assert!(p.exists());
}

#[test]
fn a_note_that_was_opened_or_changed_since_the_question_is_not_trashed() {
    let t = tempfile::tempdir().unwrap();
    let p = orphan(t.path(), "text");
    drop(start(t.path(), 1));
    let mut st = start(t.path(), 1);
    let mut other = app(t.path(), "b");
    run(
        &mut other,
        Command::OpenPath {
            path: p.clone(),
            new_tab: true,
            line: None,
        },
    );
    let Some(Dialog::Confirm { alt, .. }) = &st.dialogs.current else {
        panic!("a question");
    };
    let trash = alt[1].1.clone();
    pick(&mut st, "Move to trash");
    assert!(p.exists(), "open in the other window");
    drop(other);
    std::fs::write(&p, "newer").unwrap();
    let f = std::fs::File::options().write(true).open(&p).unwrap();
    f.set_modified(std::time::SystemTime::now() + Duration::from_secs(3))
        .unwrap();
    st.commands.extend(trash.clone());
    run(&mut st, Command::Save);
    assert!(p.exists(), "changed since");
    let Some(Command::IdleNotes(a, mut notes)) = trash.into_iter().next() else {
        panic!("the answer");
    };
    notes[0].modified = std::fs::metadata(&p).unwrap().modified().unwrap();
    let mut core = st.core_mut();
    answer(&mut core, a, notes);
    let (gone, _) = st.trash_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(gone, p, "an unchanged one goes to the trash");
}

#[test]
fn files_and_links_handed_over_open_here() {
    let t = tempfile::tempdir().unwrap();
    let mut st = app(t.path(), "w");
    st.commands.clear();
    crate::applink::poll(&mut st);
    let file = t.path().join("a.md").display().to_string();
    let t0 = Instant::now();
    while !iron_sheets_core::handoff::hand_over(&st.dirs.handoff(), &[&file]) {
        assert!(t0.elapsed().as_secs() < 5);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(crate::applink::poll(&mut st), "the window is raised");
    assert!(
        matches!(&st.commands[..], [Command::OpenPath { path, new_tab: true, .. }] if *path == Path::new(&file))
    );
}

#[test]
fn saving_an_untitled_note_never_takes_the_file_another_window_changed() {
    let t = tempfile::tempdir().unwrap();
    let mut st = app(t.path(), "w");
    let p = type_note(&mut st, "mine");
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&p, "theirs").unwrap();
    st.docs.get_mut(&p).unwrap().apply_edit(0..0, "all ");
    assert!(!autosave_path(&mut st, &p));
    run(&mut st, Command::Quit);
    assert!(matches!(st.dialogs.current, Some(Dialog::Unsaved { .. })));
    st.dialogs.current = None;
    let to = t.path().join("kept.md");
    run(
        &mut st,
        Command::SaveAsTo {
            from: p.clone(),
            to: to.clone(),
            after: crate::dialogs::AfterSave::Nothing,
        },
    );
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "all mine");
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "theirs");
}

#[test]
fn the_defaults_ask_after_thirty_starts() {
    let c = AppConfig::default();
    assert_eq!(
        (c.untitled_keep, c.untitled_keep_unit),
        (30, UntitledUnit::Starts)
    );
}

#[test]
#[ignore = "timing; run with -- --ignored --nocapture"]
fn timing() {
    let t = tempfile::tempdir().unwrap();
    let mut st = app(t.path(), "w");
    let dir = t.path().join("vault");
    std::fs::create_dir_all(&dir).unwrap();
    st.workspace.roots.push(dir.clone());
    for i in 0..50 {
        let p = dir.join(format!("n{i}.md"));
        std::fs::write(&p, "x").unwrap();
        let j = st
            .tabs
            .push_tab(p, iron_sheets_core::config::ViewMode::Source, true);
        st.tabs.tabs[j].history = (0..30).map(|k| dir.join(format!("h{k}.md"))).collect();
    }
    for i in 0..5 {
        type_note(&mut st, &format!("note {i}"));
    }
    let best = |what: &str, f: &mut dyn FnMut()| {
        let us = (0..50)
            .map(|_| {
                let t0 = Instant::now();
                f();
                t0.elapsed().as_secs_f64() * 1e6
            })
            .fold(f64::MAX, f64::min);
        println!("{what}: {us:.1} us");
    };
    let (dirs, store) = (AppDirs::at(&t.path().join("home")), st.store.clone());
    best("start + session lock", &mut || {
        let mut i = Instance::new(&dirs, true);
        let _ = i.enter(&store, "other");
    });
    let text = "a line of a note\n".repeat(600);
    let note = t.path().join("vault/save.md");
    std::fs::write(&note, &text).unwrap();
    let locks = std::mem::take(&mut st.docs.locks);
    for (what, locks) in [("no lock", PathBuf::new()), ("lock", locks)] {
        st.docs.locks = locks;
        best(&format!("note save, 10 KB, {what}"), &mut || {
            st.docs.open(&note).unwrap().apply_edit(0..0, "x");
            assert!(st.docs.save(&note).unwrap());
            st.docs.flush();
        });
    }
    best("claims after a command, 55 tabs", &mut || {
        sync_claims(&mut st.core_mut());
    });
    st.flush_session();
    let ws = st.workspace.clone();
    best("workspace save, plain", &mut || store.save(&ws).unwrap());
    let mut base = Some(ws.clone());
    let mut changed = ws;
    let mut n = 0;
    best("workspace save, merged", &mut || {
        n += 1;
        changed.session.active = Some(n);
        store.save_merged(&changed, &mut base, true).unwrap();
    });
    let mut c = st.config.clone();
    best("settings save, plain", &mut || c.save(&dirs).unwrap());
    let mut base = AppConfig::load_with_base(&dirs).1;
    best("settings save, merged", &mut || {
        c.tab_width += 1;
        c.save_merged(&dirs, &mut base).unwrap();
    });
    let size = std::fs::metadata(dirs.config.join("workspaces").join("w.json")).unwrap();
    println!("workspace file: {} KB", size.len() / 1024);
}
