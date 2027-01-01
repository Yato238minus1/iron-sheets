use super::two_states::{app, run, type_note};
use super::*;
use crate::command::{autosave_path, save_path};
use crate::dialogs::Dialog;
use iron_sheets_core::untitled::path_for;
use iron_sheets_core::workspace::Workspace;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub(super) fn said(st: &AppState) -> String {
    let all: Vec<_> = st.status.msgs.iter().map(|m| m.text.clone()).collect();
    all.join("\n")
}

fn without_restore(home: &Path) -> AppState {
    let mut st = app(home, "w");
    st.config.restore_session = false;
    st.save_config_now();
    st.store.save(&Workspace::new("other")).unwrap();
    st
}

fn unsaved(st: &AppState) -> Option<String> {
    match &st.dialogs.current {
        Some(Dialog::Unsaved { message, .. }) => Some(message.clone()),
        _ => None,
    }
}

fn answer_unsaved(st: &mut AppState, save_it: bool) {
    let Some(Dialog::Unsaved { save, discard, .. }) = st.dialogs.current.take() else {
        panic!("a question");
    };
    for c in if save_it { save } else { discard } {
        run(st, c);
    }
}

fn external(p: &Path, text: &str) {
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(p, text).unwrap();
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap_or_default()
}

#[test]
fn d1_a_restored_note_that_was_never_shown_survives_quitting() {
    let t = tempfile::tempdir().unwrap();
    let mut st = without_restore(t.path());
    let a = type_note(&mut st, "first");
    let b = type_note(&mut st, "second");
    run(&mut st, Command::SwitchWorkspace("other".into()));
    run(&mut st, Command::SwitchWorkspace("w".into()));
    assert!(st.tabs.is_open(&a) && st.tabs.is_open(&b));
    run(&mut st, Command::Quit);
    assert!(unsaved(&st).is_some(), "both hold text: ask");
    assert!(!st.quit_ok);
    st.docs.open(&a).unwrap();
    answer_unsaved(&mut st, false);
    assert!(st.quit_ok);
    assert_eq!(read(&b), "second", "never shown, never removed");
}

#[test]
fn d2_quitting_names_the_untitled_notes_left_in_another_workspace() {
    let t = tempfile::tempdir().unwrap();
    let mut st = without_restore(t.path());
    let a = type_note(&mut st, "left behind");
    run(&mut st, Command::SwitchWorkspace("other".into()));
    run(&mut st, Command::Quit);
    let Some(Dialog::Confirm {
        details,
        on_ok,
        alt,
        ..
    }) = st.dialogs.current.take()
    else {
        panic!("a question");
    };
    assert!(details.contains("left behind"), "{details}");
    for c in on_ok {
        run(&mut st, c);
    }
    assert!(st.tabs.is_open(&a) && !st.quit_ok);
    for c in alt.into_iter().next().unwrap().1 {
        run(&mut st, c);
    }
    assert!(st.quit_ok);
}

#[test]
fn d2_after_a_crash_a_note_in_no_session_is_offered_at_the_next_start() {
    let t = tempfile::tempdir().unwrap();
    let one = app(t.path(), "w");
    let mut two = app(t.path(), "w");
    let lost = type_note(&mut two, "typed in the second window");
    drop(two);
    drop(one);
    let st = super::tests::start(t.path(), 30);
    let named = super::tests::asked(&st).expect("offered at once");
    assert!(named.contains("typed in the second window"), "{named}");
    assert!(lost.exists());
}

#[test]
fn d3_no_save_replaces_text_the_user_has_not_decided_about() {
    let t = tempfile::tempdir().unwrap();
    let mut st = app(t.path(), "w");
    let p = t.path().join("n.md");
    std::fs::write(&p, "start").unwrap();
    st.docs.open(&p).unwrap();
    st.tabs
        .push_tab(p.clone(), iron_sheets_core::config::ViewMode::Source, true);
    st.docs.get_mut(&p).unwrap().apply_edit(0..0, "mine ");
    external(&p, "theirs");
    for _ in 0..2 {
        save_path(&mut st, &p, true);
        run(&mut st, Command::SaveAll);
        st.docs.flush();
        assert_eq!(read(&p), "theirs");
    }
    run(&mut st, Command::Quit);
    let asked = unsaved(&st).expect("asked");
    assert!(asked.contains("n.md"), "names the note: {asked}");
    answer_unsaved(&mut st, true);
    assert_eq!(read(&p), "theirs");
    assert!(!st.quit_ok);
    let copy = t.path().join("copy.md");
    let Some(Dialog::Prompt { action, .. }) = st.dialogs.current.take() else {
        panic!("a name for the copy");
    };
    let crate::dialogs::PromptAction::SaveUntitled { path, after, .. } = action else {
        panic!("save as");
    };
    run(
        &mut st,
        Command::SaveAsTo {
            from: path,
            to: copy.clone(),
            after,
        },
    );
    assert_eq!(read(&copy), "mine start");
    assert!(st.quit_ok);
    assert_eq!(read(&p), "theirs");
}

#[cfg(unix)]
fn mode(p: &Path, m: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();
}

#[cfg(unix)]
#[test]
fn d4_a_failed_save_of_an_untitled_note_stops_the_quit_and_leaves_a_way_out() {
    let t = tempfile::tempdir().unwrap();
    let mut st = app(t.path(), "w");
    st.config.autosave = false;
    let p = type_note(&mut st, "text");
    st.docs.get_mut(&p).unwrap().apply_edit(0..0, "more ");
    let dir = p.parent().unwrap().to_path_buf();
    mode(&dir, 0o555);
    run(&mut st, Command::Quit);
    let stopped = !st.quit_ok && unsaved(&st).is_some();
    let to = t.path().join("elsewhere.md");
    run(
        &mut st,
        Command::SaveAsTo {
            from: p.clone(),
            to: to.clone(),
            after: crate::dialogs::AfterSave::Quit,
        },
    );
    mode(&dir, 0o755);
    assert!(stopped, "asked instead of quitting");
    assert_eq!(read(&to), "more text");
    assert!(st.quit_ok);
}

#[test]
fn d5_an_untitled_note_of_another_window_is_not_opened() {
    let t = tempfile::tempdir().unwrap();
    let mut one = app(t.path(), "a");
    let mut two = app(t.path(), "b");
    let p = type_note(&mut one, "from one");
    let open = Command::OpenPath {
        path: p.clone(),
        new_tab: true,
        line: None,
    };
    run(&mut two, open.clone());
    assert!(!two.tabs.is_open(&p));
    assert!(said(&two).contains("another window"), "{}", said(&two));
    drop(one);
    run(&mut two, open);
    assert!(two.tabs.is_open(&p), "free again");
}

#[test]
fn d9_a_note_that_is_busy_for_a_moment_is_restored_and_a_taken_one_stays_listed() {
    let t = tempfile::tempdir().unwrap();
    let mut st = app(t.path(), "w");
    let p = type_note(&mut st, "text");
    st.flush_session();
    let (locks, dir) = (st.dirs.locks(), st.tabs.untitled_dir.clone());
    drop(st);
    let n = number_of(&dir, &p).unwrap();
    let mut other = Claims::new(locks.clone(), None);
    assert!(other.take(n));
    let h = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(60));
        drop(other);
    });
    let st = app(t.path(), "w");
    h.join().unwrap();
    assert!(st.tabs.is_open(&p), "free a moment later");
    drop(st);
    let mut other = Claims::new(locks, None);
    assert!(other.take(n));
    let mut st = app(t.path(), "w");
    assert!(!st.tabs.is_open(&p));
    assert!(said(&st).contains("another window"), "{}", said(&st));
    st.flush_session();
    drop(st);
    drop(other);
    assert!(app(t.path(), "w").tabs.is_open(&p), "still in the session");
}

#[test]
fn d10_a_workspace_is_read_after_its_session_lock_is_taken() {
    let t = tempfile::tempdir().unwrap();
    let mut one = app(t.path(), "w");
    one.flush_session();
    let mut two = app(t.path(), "other");
    let before = Workspace::new("w");
    let p = type_note(&mut one, "typed after the other window read the file");
    one.flush_session();
    drop(one);
    two.load_workspace(before);
    assert!(two.tabs.is_open(&p));
}

#[test]
fn d11_a_file_that_was_only_touched_is_no_change() {
    let t = tempfile::tempdir().unwrap();
    let mut st = app(t.path(), "w");
    let p = t.path().join("n.md");
    std::fs::write(&p, "same").unwrap();
    st.docs.open(&p).unwrap();
    st.docs.get_mut(&p).unwrap().apply_edit(0..0, "x ");
    let check = |st: &mut AppState| {
        st.docs.verify(&p);
        let t0 = Instant::now();
        while st.docs.checks_pending() > 0 && t0.elapsed() < Duration::from_secs(5) {
            st.docs.poll_saves();
            std::thread::sleep(Duration::from_millis(1));
        }
        st.docs.get(&p).unwrap().external_change
    };
    external(&p, "same");
    assert!(!check(&mut st));
    external(&p, "other");
    assert!(check(&mut st));
}

#[test]
fn d14_a_workspace_shown_in_a_second_window_is_neither_renamed_nor_deleted() {
    let t = tempfile::tempdir().unwrap();
    let mut owner = app(t.path(), "w");
    type_note(&mut owner, "x");
    owner.flush_session();
    let second = app(t.path(), "w");
    let rename =
        || Command::PromptSubmit(crate::dialogs::PromptAction::RenameWorkspace, "v".into());
    run(&mut owner, rename());
    run(&mut owner, Command::DeleteWorkspaceForce("w".into()));
    assert!(owner.store.load("w").is_some() && owner.store.load("v").is_none());
    assert!(said(&owner).contains("another window"));
    drop(second);
    run(&mut owner, rename());
    assert_eq!(owner.workspace.name, "v");
    assert!(owner.store.load("w").is_none());
}

#[test]
fn a_discarded_note_goes_to_the_trash_and_an_unread_one_stays() {
    let t = tempfile::tempdir().unwrap();
    let mut st = app(t.path(), "w");
    let p = type_note(&mut st, "discarded");
    run(
        &mut st,
        Command::CloseTabByPath {
            path: p.clone(),
            discard: true,
        },
    );
    let (gone, res) = st
        .trash_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("moved to the trash, not deleted");
    assert_eq!(gone, p);
    res.unwrap();
    assert!(!p.exists());
    let q = path_for(&st.tabs.untitled_dir, 9);
    std::fs::write(&q, "on disk").unwrap();
    st.tabs
        .push_tab(q.clone(), iron_sheets_core::config::ViewMode::Source, true);
    run(
        &mut st,
        Command::CloseTabByPath {
            path: q.clone(),
            discard: true,
        },
    );
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(read(&q), "on disk");
}

#[test]
fn saving_an_emptied_note_under_a_name_leaves_text_changed_elsewhere_alone() {
    let t = tempfile::tempdir().unwrap();
    let mut st = app(t.path(), "w");
    let p = type_note(&mut st, "text");
    let n = st.docs.get(&p).unwrap().text.len();
    st.docs.get_mut(&p).unwrap().apply_edit(0..n, "");
    external(&p, "theirs");
    let to: PathBuf = t.path().join("empty.md");
    run(
        &mut st,
        Command::SaveAsTo {
            from: p.clone(),
            to: to.clone(),
            after: crate::dialogs::AfterSave::Nothing,
        },
    );
    assert!(to.exists());
    assert_eq!(read(&p), "theirs");
    let _ = autosave_path(&mut st, &to);
}

#[test]
fn u6_the_session_is_offered_once_its_window_is_gone() {
    let t = tempfile::tempdir().unwrap();
    let mut one = app(t.path(), "w");
    let a = type_note(&mut one, "one");
    one.flush_session();
    let mut two = app(t.path(), "w");
    let b = type_note(&mut two, "two");
    focused(&mut two);
    assert!(two.notice.is_none(), "still open");
    drop(one);
    focused(&mut two);
    let (_, take) = two.notice.take().unwrap().action.expect("an action");
    focused(&mut two);
    assert!(two.notice.is_none(), "told once");
    run(&mut two, take);
    assert!(!two.instance.session_elsewhere);
    assert!(two.tabs.is_open(&a) && two.tabs.is_open(&b));
}

#[test]
fn only_a_few_notes_open_at_once() {
    let t = tempfile::tempdir().unwrap();
    let mut st = app(t.path(), "w");
    let notes = (20..40)
        .map(|n| IdleNote {
            path: path_for(&st.tabs.untitled_dir, n),
            first_line: String::new(),
            modified: std::time::SystemTime::now(),
            workspace: None,
            lost: true,
        })
        .collect();
    st.commands.clear();
    answer(&mut st.core_mut(), IdleAnswer::Open, notes);
    assert_eq!(st.commands.len(), OPEN_AT_ONCE);
}

#[test]
fn a_failed_workspace_save_is_tried_again() {
    let t = tempfile::tempdir().unwrap();
    let one = app(t.path(), "w");
    let mut two = app(t.path(), "w");
    one.store.save(&one.workspace).unwrap();
    let file = one.store.file("w");
    std::fs::write(&file, "{ half").unwrap();
    two.workspace.roots.push(t.path().into());
    two.flush_session();
    assert!(two.session_dirty_at.is_some_and(|t| t > Instant::now()));
    assert_eq!(read(&file), "{ half");
}

#[test]
fn the_save_prompt_remembers_the_extension() {
    let t = tempfile::tempdir().unwrap();
    let mut st = app(t.path(), "w");
    let p = type_note(&mut st, "text");
    let action = crate::dialogs::PromptAction::SaveUntitled {
        path: p,
        dir: t.path().into(),
        after: crate::dialogs::AfterSave::Nothing,
    };
    run(&mut st, Command::PromptSubmit(action, "a.typ".into()));
    assert_eq!(st.config.note_ext, "typ");
    assert_eq!(read(&t.path().join("a.typ")), "text");
}

#[test]
fn b1_a_workspace_file_that_cannot_be_read_at_start_keeps_its_session() {
    let t = tempfile::tempdir().unwrap();
    let mut st = app(t.path(), "w");
    let p = type_note(&mut st, "text");
    st.flush_session();
    let file = st.store.file("w");
    drop(st);
    let good = read(&file);
    #[cfg(unix)]
    {
        mode(&file, 0o000);
        let mut st = app(t.path(), "w");
        mode(&file, 0o644);
        assert!(st.dialogs.current.is_some(), "told");
        st.flush_session();
        assert!(st.store.load("w").unwrap().session.tabs[0].path == p);
    }
    std::fs::write(&file, &good[..good.len() / 2]).unwrap();
    let mut st = app(t.path(), "w");
    assert!(st.dialogs.current.is_some(), "told");
    st.flush_session();
    assert_eq!(read(&file), good[..good.len() / 2]);
    std::fs::write(&file, &good).unwrap();
    st.flush_session();
    assert!(st.store.load("w").unwrap().session.tabs[0].path == p);
    run(&mut st, Command::SwitchWorkspace("w".into()));
    assert!(st.tabs.is_open(&p) && !st.instance.session_elsewhere);
}

fn dirty(st: &mut AppState, p: &Path) {
    std::fs::write(p, "start").unwrap();
    st.docs.open(p).unwrap();
    st.tabs.push_tab(
        p.to_path_buf(),
        iron_sheets_core::config::ViewMode::Source,
        true,
    );
    st.docs.get_mut(p).unwrap().apply_edit(0..0, "mine ");
}

#[test]
fn b2_the_quit_question_names_every_unsaved_note() {
    let t = tempfile::tempdir().unwrap();
    let mut st = app(t.path(), "w");
    st.config.autosave = false;
    let (a, b) = (t.path().join("conflict.md"), t.path().join("plain.md"));
    dirty(&mut st, &a);
    dirty(&mut st, &b);
    external(&a, "theirs");
    assert!(!save_path(&mut st, &a, false));
    run(&mut st, Command::Quit);
    let asked = unsaved(&st).unwrap();
    assert!(
        asked.contains("conflict.md") && asked.contains("plain.md"),
        "{asked}"
    );
}

#[test]
fn r1_a_conflicted_note_does_not_loop_a_switch_or_delete() {
    let t = tempfile::tempdir().unwrap();
    let mut st = app(t.path(), "w");
    st.store.save(&Workspace::new("other")).unwrap();
    let p = t.path().join("conflict.md");
    dirty(&mut st, &p);
    external(&p, "theirs");
    for cmd in [
        Command::SwitchWorkspace("other".into()),
        Command::DeleteWorkspaceConfirmed("w".into()),
    ] {
        run(&mut st, Command::NewTab);
        run(&mut st, cmd);
        let asked = unsaved(&st).unwrap();
        assert!(asked.contains("conflict.md"), "{asked}");
        answer_unsaved(&mut st, true);
        assert!(st.dialogs.current.is_none(), "no second question");
        assert_eq!(st.tabs.active_path(), Some(p.as_path()));
        assert_eq!(st.workspace.name, "w");
    }
    assert_eq!(read(&p), "theirs");
}

#[cfg(unix)]
#[test]
fn r1_a_note_that_cannot_be_saved_can_be_saved_elsewhere_when_quitting() {
    let t = tempfile::tempdir().unwrap();
    let mut st = app(t.path(), "w");
    let dir = t.path().join("closed");
    std::fs::create_dir(&dir).unwrap();
    let p = dir.join("stuck.md");
    dirty(&mut st, &p);
    mode(&dir, 0o555);
    run(&mut st, Command::Quit);
    let asked = unsaved(&st).unwrap_or_default();
    answer_unsaved(&mut st, true);
    let prompted = matches!(st.dialogs.current, Some(Dialog::Prompt { .. }));
    mode(&dir, 0o755);
    assert!(asked.contains("stuck.md"), "{asked}");
    assert!(prompted, "a name for the copy");
}

#[cfg(unix)]
#[test]
fn r2_a_failed_workspace_save_stops_a_switch_and_shows_once_at_quit() {
    let t = tempfile::tempdir().unwrap();
    let mut st = app(t.path(), "w");
    st.store.save(&Workspace::new("other")).unwrap();
    st.flush_session();
    let dir = st.store.file("w").parent().unwrap().to_path_buf();
    type_note(&mut st, "text");
    mode(&dir, 0o555);
    run(&mut st, Command::SwitchWorkspace("other".into()));
    let stopped = st.workspace.name == "w" && st.dialogs.current.take().is_some();
    run(&mut st, Command::Quit);
    let told = !st.quit_ok && st.dialogs.current.take().is_some();
    run(&mut st, Command::QuitNow);
    let quit = st.quit_ok;
    run(&mut st, Command::SwitchWorkspaceUnstored("other".into()));
    mode(&dir, 0o755);
    assert!(stopped, "the switch waits for an answer");
    assert!(told && quit, "shown once, then it quits");
    assert_eq!(st.workspace.name, "other", "forced");
}

#[test]
fn r3_nothing_is_checked_while_the_file_is_being_written() {
    let t = tempfile::tempdir().unwrap();
    let mut st = app(t.path(), "w");
    let p = t.path().join("n.md");
    dirty(&mut st, &p);
    crate::command::save_path_async(&mut st, &p, false);
    assert!(st.docs.is_saving(&p));
    st.docs.verify(&p);
    assert_eq!(st.docs.checks_pending(), 0);
    let t0 = Instant::now();
    while read(&p) != "mine start" {
        assert!(t0.elapsed() < Duration::from_secs(5), "written");
        std::thread::sleep(Duration::from_millis(1));
    }
    external(&p, "theirs");
    while !st.docs.get(&p).unwrap().text.contains("theirs") {
        assert!(t0.elapsed() < Duration::from_secs(5), "checked afterwards");
        crate::command::poll_saves(&mut st);
        let _ = st.docs.poll_reloads(&st.waker);
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn o1_a_discarded_note_waits_for_its_own_write_and_keeps_its_lock() {
    let t = tempfile::tempdir().unwrap();
    let mut st = app(t.path(), "w");
    let p = type_note(&mut st, "text");
    let n = number_of(&st.tabs.untitled_dir, &p).unwrap();
    st.docs.get_mut(&p).unwrap().apply_edit(0..0, "more ");
    crate::command::save_path_async(&mut st, &p, false);
    run(
        &mut st,
        Command::CloseTabByPath {
            path: p.clone(),
            discard: true,
        },
    );
    let mut other = Claims::new(st.dirs.locks(), None);
    assert!(!other.take(n), "still ours while it is written");
    run(&mut st, Command::DropUntitled(p.clone()));
    assert!(
        p.exists() && st.pending_trash == 0,
        "another save ended first"
    );
    let t0 = Instant::now();
    while p.exists() && t0.elapsed() < Duration::from_secs(5) {
        crate::command::poll_saves(&mut st);
        run(&mut st, Command::NextTab);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(!p.exists());
    st.pending_trash += 1;
    crate::command::poll_trash(&mut st);
    let t0 = Instant::now();
    while !other.take(n) {
        assert!(t0.elapsed() < Duration::from_secs(5), "freed on its own");
        crate::command::poll_trash(&mut st);
        run(&mut st, Command::NextTab);
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn o3_no_stray_is_reported_while_a_workspace_cannot_be_read() {
    let t = tempfile::tempdir().unwrap();
    let mut one = app(t.path(), "w");
    let p = type_note(&mut one, "listed in a broken file");
    one.flush_session();
    let store = one.store.clone();
    drop(one);
    std::fs::rename(store.file("w"), store.file("v")).unwrap();
    let good = read(&store.file("v"));
    std::fs::write(store.file("v"), &good[..good.len() / 2]).unwrap();
    assert_eq!(
        super::tests::asked(&super::tests::start(t.path(), 30)),
        None
    );
    std::fs::remove_file(store.file("v")).unwrap();
    assert!(super::tests::asked(&super::tests::start(t.path(), 30)).is_some());
    assert!(p.exists());
}

#[test]
fn o4_a_deleted_workspace_leaves_no_file_without_a_name() {
    let t = tempfile::tempdir().unwrap();
    let mut st = app(t.path(), "w");
    st.workspace.roots.push(t.path().into());
    st.flush_session();
    run(&mut st, Command::DeleteWorkspaceForce("w".into()));
    let dir = st.store.file("w").parent().unwrap().to_path_buf();
    let names: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.contains("empty"))
        .collect();
    assert_eq!(names, Vec::<String>::new());
}

#[test]
fn o5_a_session_that_is_freed_during_the_start_is_ours() {
    let t = tempfile::tempdir().unwrap();
    let mut one = app(t.path(), "w");
    one.instance.stop_showing();
    let h = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(40));
        drop(one.instance);
    });
    let st = app(t.path(), "w");
    h.join().unwrap();
    assert!(!st.instance.session_elsewhere);
}

#[test]
fn b1_a_broken_workspace_file_is_copied_before_the_user_starts_empty() {
    let t = tempfile::tempdir().unwrap();
    let st = app(t.path(), "w");
    st.store.save(&Workspace::new("w")).unwrap();
    let file = st.store.file("w");
    drop(st);
    std::fs::write(&file, "{ half").unwrap();
    let mut st = app(t.path(), "w");
    let p = type_note(&mut st, "typed meanwhile");
    let Some(Dialog::Confirm { alt, .. }) = st.dialogs.current.take() else {
        panic!("a question");
    };
    for c in alt.into_iter().flat_map(|a| a.1) {
        run(&mut st, c);
    }
    assert!(!st.instance.session_elsewhere && st.tabs.is_open(&p));
    st.flush_session();
    assert_eq!(st.store.load("w").unwrap().session.tabs.len(), 1);
    assert_eq!(read(&file.with_extension("json.broken")), "{ half");
}

#[test]
fn n1_a_window_without_the_session_does_not_rename_the_workspace() {
    let t = tempfile::tempdir().unwrap();
    let mut one = app(t.path(), "w");
    let p = type_note(&mut one, "stored");
    one.flush_session();
    let mut two = app(t.path(), "w");
    drop(one);
    let file = two.store.file("w");
    let good = read(&file);
    let rename =
        || Command::PromptSubmit(crate::dialogs::PromptAction::RenameWorkspace, "v".into());
    two.status.msgs.clear();
    run(&mut two, rename());
    two.flush_session();
    assert_eq!(two.workspace.name, "w");
    assert!(said(&two).contains("not kept"), "{}", said(&two));
    drop(two);
    std::fs::write(&file, "{ half").unwrap();
    let mut unread = app(t.path(), "w");
    std::fs::write(&file, &good).unwrap();
    run(&mut unread, rename());
    unread.flush_session();
    assert_eq!(unread.workspace.name, "w");
    let stored = unread.store.load("w").unwrap().session;
    assert_eq!(stored.tabs.len(), 1);
    assert_eq!(stored.tabs[0].path, p);
}

#[test]
fn n2_taking_over_keeps_the_stored_layout_active_tab_and_closed_list() {
    use iron_sheets_core::workspace::{DockLayout, DockNode};
    let t = tempfile::tempdir().unwrap();
    let mut st = app(t.path(), "w");
    let notes: Vec<_> = ["a", "b", "old", "mine"]
        .map(|n| t.path().join(format!("{n}.md")))
        .into();
    for n in &notes {
        std::fs::write(n, "x").unwrap();
    }
    let open = |path: &PathBuf| Command::OpenPath {
        path: path.clone(),
        new_tab: true,
        line: None,
    };
    let show = |st: &mut AppState, p: &PathBuf| {
        st.docs.open(p).unwrap();
        run(st, open(p));
        assert!(st.tabs.is_open(p));
    };
    for n in &notes[..3] {
        show(&mut st, n);
    }
    run(
        &mut st,
        Command::CloseTabByPath {
            path: notes[2].clone(),
            discard: false,
        },
    );
    run(&mut st, open(&notes[1]));
    let ids: Vec<u64> = st.tabs.tabs.iter().map(|t| t.id).collect();
    let mut layout = st.dock_layout.clone().unwrap_or_else(|| DockLayout {
        main: DockNode::Leaf {
            tabs: ids.clone(),
            active: 1,
        },
        windows: Vec::new(),
        geoms: Vec::new(),
        sidebar: None,
        right: None,
        trees: Vec::new(),
    });
    layout.main = DockNode::Leaf {
        tabs: ids,
        active: 1,
    };
    st.dock_layout = Some(layout);
    st.flush_session();
    let file = st.store.file("w");
    let good = read(&file);
    let stored = st.store.load("w").unwrap().session;
    drop(st);
    std::fs::write(&file, "{ half").unwrap();
    let mut st = app(t.path(), "w");
    show(&mut st, &notes[3]);
    std::fs::write(&file, &good).unwrap();
    run(&mut st, Command::SwitchWorkspace("w".into()));
    let names: Vec<_> = st.tabs.tabs.iter().map(|t| t.path.clone()).collect();
    let want: Vec<_> = stored
        .tabs
        .iter()
        .map(|t| t.path.clone())
        .chain([notes[3].clone()])
        .collect();
    assert_eq!(names, want);
    assert_eq!(st.tabs.active_path(), Some(notes[1].as_path()));
    assert!(st.tabs.closed.iter().any(|c| c.path == notes[2]));
    st.flush_session();
    assert_eq!(st.store.load("w").unwrap().session.dock, stored.dock);
}

#[cfg(unix)]
#[test]
fn n3_discarding_notes_does_not_skip_the_question_about_the_workspace() {
    for restart in [false, true] {
        let _serial = crate::restart::SERIAL.lock();
        let t = tempfile::tempdir().unwrap();
        let mut st = app(t.path(), "w");
        st.config.autosave = false;
        st.store.save(&Workspace::new("other")).unwrap();
        dirty(&mut st, &t.path().join("n.md"));
        let dir = st.store.file("w").parent().unwrap().to_path_buf();
        mode(&dir, 0o555);
        run(
            &mut st,
            if restart {
                Command::Restart
            } else {
                Command::SwitchWorkspace("other".into())
            },
        );
        answer_unsaved(&mut st, false);
        let (name, quit) = (st.workspace.name.clone(), st.quit_ok);
        let asked = st.dialogs.current.take();
        let Some(Dialog::Confirm { on_ok, .. }) = asked else {
            mode(&dir, 0o755);
            panic!("asked about the workspace, restart {restart}");
        };
        for c in on_ok {
            run(&mut st, c);
        }
        mode(&dir, 0o755);
        assert_eq!((name.as_str(), quit), ("w", false));
        assert!(st.quit_ok == restart && (st.workspace.name == "other") != restart);
        *crate::restart::RESTART.lock().unwrap() = None;
    }
}

#[cfg(unix)]
#[test]
fn n4_a_cancelled_quit_asks_about_the_workspace_again() {
    let t = tempfile::tempdir().unwrap();
    let mut st = app(t.path(), "w");
    st.flush_session();
    type_note(&mut st, "text");
    st.store.save(&Workspace::new("w")).unwrap();
    let dir = st.store.file("w").parent().unwrap().to_path_buf();
    mode(&dir, 0o555);
    let mut asked = Vec::new();
    for _ in 0..2 {
        run(&mut st, Command::Quit);
        asked.push(st.dialogs.current.take().is_some() && !st.quit_ok);
    }
    mode(&dir, 0o755);
    assert_eq!(asked, [true, true]);
}

#[cfg(unix)]
#[test]
fn a_failed_copy_of_a_broken_workspace_says_so() {
    let t = tempfile::tempdir().unwrap();
    let mut st = app(t.path(), "w");
    st.store.save(&Workspace::new("w")).unwrap();
    let file = st.store.file("w");
    std::fs::write(&file, "{ half").unwrap();
    let dir = file.parent().unwrap().to_path_buf();
    mode(&dir, 0o555);
    run(&mut st, Command::ResetWorkspace("w".into()));
    mode(&dir, 0o755);
    let Some(Dialog::Confirm { message, .. }) = &st.dialogs.current else {
        panic!("told");
    };
    assert!(message.contains("copy"), "{message}");
    assert_eq!(read(&file), "{ half");
}
