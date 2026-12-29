use super::*;
use crate::state::AppState;
use crate::test_support::state_with;
use std::time::{Duration, Instant};

struct P;

impl Platform for P {
    fn waker(&self) -> Arc<dyn Waker> {
        Arc::new(crate::test_support::NoopWaker)
    }
    fn set_title(&mut self, _: &str) {}
    fn clipboard_set(&mut self, _: &str) {}
    fn toggle_fullscreen(&mut self) {}
    fn close_window(&mut self) {}
}

fn pump(st: &mut AppState, until: impl Fn(&AppState) -> bool) {
    let t = Instant::now();
    loop {
        crate::command::poll_saves(st);
        crate::sidebar::moves::poll(st);
        poll_copies(st);
        crate::change_history::poll(st);
        let _ = st.docs.poll_reloads(&st.waker.clone());
        for c in std::mem::take(&mut st.commands) {
            assert!(execute(st, &mut P, c).is_none());
        }
        if until(st) {
            return;
        }
        assert!(t.elapsed() < Duration::from_secs(10), "nothing happened");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn run(st: &mut AppState, c: Command) {
    st.commands.push(c);
    let idle = |st: &AppState| {
        st.commands.is_empty()
            && st.after_saves.is_empty()
            && !st.has_pending_copies()
            && st.copies.moving == 0
            && st.docs.reloading() == 0
    };
    pump(st, idle);
    pump(st, idle);
}

fn drag(st: &AppState, from: &str, to: &str) -> Command {
    Command::Move {
        from: st.vault_path(from),
        to: st.vault_path(to),
        links: None,
        dnd: true,
        over: Over::No,
    }
}

fn rename(st: &mut AppState, from: &str, name: &str) {
    st.notice = None;
    let action = PromptAction::Rename {
        path: st.vault_path(from),
    };
    run(st, Command::PromptSubmit(action, name.into()));
}

fn undo(st: &mut AppState) {
    let (_, undo) = st.notice.take().and_then(|n| n.action).expect("undo");
    run(st, undo);
    pump(st, |st| st.journal.restoring == 0);
}

fn copy(st: &AppState, paths: Vec<PathBuf>, dir: &str, how: CopyHow) -> Command {
    Command::CopyInto {
        dir: st.vault_path(dir),
        paths,
        how,
    }
}

fn press(st: &mut AppState, label: &str, always: bool) {
    let Some(Dialog::Confirm {
        ok_label,
        on_ok,
        alt,
        dont_ask,
        link,
        ..
    }) = st.dialogs.current.take()
    else {
        panic!("no question");
    };
    let (_, ok_remember, mut alts) = dont_ask.unwrap_or_default();
    alts.resize(alt.len(), Vec::new());
    let mut buttons = vec![(ok_label, on_ok, ok_remember)];
    buttons.extend(alt.into_iter().zip(alts).map(|((l, c), r)| (l, c, r)));
    buttons.extend(link.map(|(l, c)| (l, c, Vec::new())));
    let labels: Vec<String> = buttons.iter().map(|b| b.0.clone()).collect();
    let (_, cmds, remember) = buttons
        .into_iter()
        .find(|b| b.0 == label)
        .unwrap_or_else(|| panic!("{label} not in {labels:?}"));
    st.commands.extend(cmds);
    if always {
        st.commands.extend(remember);
    }
}

fn labels(st: &AppState) -> Vec<String> {
    match &st.dialogs.current {
        Some(Dialog::Confirm { ok_label, alt, .. }) => std::iter::once(ok_label.clone())
            .chain(alt.iter().map(|a| a.0.clone()))
            .collect(),
        _ => Vec::new(),
    }
}

fn read(st: &AppState, rel: &str) -> String {
    std::fs::read_to_string(st.vault_path(rel)).unwrap_or_else(|_| "-".into())
}

fn asked(st: &AppState) -> bool {
    st.dialogs.current.is_some()
}

#[test]
fn a_move_onto_a_taken_name_asks_and_can_keep_both() {
    let (_t, mut st) = state_with(&[("a.md", "new"), ("d/a.md", "old")]);
    let c = drag(&st, "a.md", "d/a.md");
    run(&mut st, c);
    assert_eq!(labels(&st), ["Keep both", "Replace", "Rename"]);
    assert_eq!(
        (read(&st, "a.md"), read(&st, "d/a.md")),
        ("new".into(), "old".into())
    );
    st.dialogs.current = None;
    pump(&mut st, |_| true);
    assert!(!asked(&st), "cancel drops the move");
    assert_eq!(read(&st, "a.md"), "new");
    let c = drag(&st, "a.md", "d/a.md");
    run(&mut st, c);
    press(&mut st, "Keep both", true);
    pump(&mut st, |st| st.notice.is_some());
    assert_eq!(
        (read(&st, "d/a.md"), read(&st, "d/a (2).md")),
        ("old".into(), "new".into())
    );
    assert_eq!(st.config.name_conflict, NameConflict::Keep);
    std::fs::write(st.vault_path("a.md"), "third").unwrap();
    st.notice = None;
    let c = drag(&st, "a.md", "d/a.md");
    st.commands.push(c);
    pump(&mut st, |st| st.notice.is_some());
    assert!(!asked(&st), "the choice was remembered");
    assert_eq!(read(&st, "d/a (3).md"), "third");
}

#[test]
fn a_rename_onto_a_taken_name_asks_like_a_drag_and_can_be_undone() {
    let (_t, mut st) = state_with(&[("a.md", "new"), ("b.md", "old"), ("x.md", "[n](a.md)")]);
    st.config.update_links = iron_sheets_core::config::UpdateLinks::Always;
    let files = |st: &AppState| ["a.md", "b.md", "b (2).md", "x.md"].map(|n| read(st, n));
    let before = ["new", "old", "-", "[n](a.md)"];
    rename(&mut st, "a.md", "b");
    assert_eq!(labels(&st), ["Keep both", "Replace", "Rename"]);
    assert_eq!(files(&st), before);
    press(&mut st, "Keep both", false);
    pump(&mut st, |st| st.notice.is_some());
    assert_eq!(files(&st), ["-", "old", "new", "[n](b%20%282%29.md)"]);
    let told = st.notice.as_ref().map(|n| n.text.clone());
    assert_eq!(
        told.as_deref(),
        Some("Renamed a.md to b (2).md. Updated 1 link in 1 note")
    );
    let indexed = |st: &AppState| assert!(st.indexer.wait_idle(Duration::from_secs(10)));
    indexed(&st);
    undo(&mut st);
    pump(&mut st, |st| st.notice.is_some());
    assert_eq!(files(&st), before);
    indexed(&st);
    rename(&mut st, "a.md", "b");
    press(&mut st, "Replace", false);
    pump(&mut st, |st| st.notice.is_some());
    assert_eq!(files(&st), ["-", "new", "-", "[n](b.md)"]);
    indexed(&st);
    undo(&mut st);
    pump(&mut st, |st| files(st) == before);
}

#[test]
fn a_rename_and_its_undo_ask_even_when_an_answer_is_remembered() {
    let (_t, mut st) = state_with(&[("a.md", "new"), ("b.md", "old")]);
    st.config.name_conflict = NameConflict::Replace;
    rename(&mut st, "a.md", "b");
    assert_eq!(labels(&st), ["Keep both", "Replace", "Rename"]);
    let Some(Dialog::Confirm { dont_ask, .. }) = st.dialogs.current.take() else {
        panic!("asks");
    };
    assert!(dont_ask.is_none(), "nothing to remember here");
    assert_eq!(
        (read(&st, "a.md"), read(&st, "b.md")),
        ("new".into(), "old".into())
    );
    rename(&mut st, "a.md", "c");
    std::fs::write(st.vault_path("a.md"), "made meanwhile").unwrap();
    undo(&mut st);
    assert!(asked(&st));
    assert_eq!(read(&st, "a.md"), "made meanwhile");
}

#[test]
fn a_rename_that_only_changes_the_case_asks_nothing() {
    let (_t, mut st) = state_with(&[("a.md", "one")]);
    rename(&mut st, "a.md", "A");
    assert!(!asked(&st));
    let names: Vec<_> = std::fs::read_dir(st.vault_path(""))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .filter(|n| n.to_string_lossy().ends_with(".md"))
        .collect();
    assert_eq!(names, ["A.md"]);
    assert_eq!(read(&st, "A.md"), "one");
    #[cfg(unix)]
    {
        std::fs::hard_link(st.vault_path("A.md"), st.vault_path("same.md")).unwrap();
        rename(&mut st, "A.md", "same");
        assert!(
            st.status.current().is_some_and(|m| m.error),
            "not swallowed"
        );
    }
}

#[test]
fn a_replacing_move_trashes_the_old_file_and_undo_brings_both_back() {
    let (_t, mut st) = state_with(&[
        ("a.md", "new"),
        ("d/a.md", "old"),
        ("x.md", "[n](a.md) [o](d/a.md)"),
        ("y.md", "[o](d/a.md)"),
    ]);
    st.config.update_links = iron_sheets_core::config::UpdateLinks::Always;
    crate::test_support::activate_tab(&mut st, "d/a.md");
    let to = st.vault_path("d/a.md");
    st.docs.open(&to).unwrap();
    let c = drag(&st, "a.md", "d/a.md");
    run(&mut st, c);
    press(&mut st, "Replace", false);
    pump(&mut st, |st| {
        st.notice.is_some() && st.docs.reloading() == 0
    });
    assert_eq!(
        (read(&st, "a.md"), read(&st, "d/a.md")),
        ("-".into(), "new".into())
    );
    assert_eq!(read(&st, "x.md"), "[n](d/a.md) [o](d/a.md)");
    assert_eq!(
        st.docs.get(&to).unwrap().text,
        "new",
        "the open tab follows"
    );
    assert!(st.tabs.is_open(&to));
    let events: Vec<_> = st
        .journal
        .entries()
        .iter()
        .map(|e| e.event.clone())
        .collect();
    use crate::change_history::FileEvent;
    assert_eq!(
        events,
        [
            FileEvent::Trashed(to.clone()),
            FileEvent::Renamed(st.vault_path("a.md"), to.clone())
        ]
    );
    for p in ["x.md", "y.md"] {
        st.indexer.file_changed(st.vault_path(p));
    }
    assert!(st.indexer.wait_idle(Duration::from_secs(10)));
    let (_, undo) = st.notice.take().and_then(|n| n.action).expect("undo");
    st.commands.push(undo);
    pump(&mut st, |st| read(st, "d/a.md") == "old");
    assert_eq!(
        (read(&st, "a.md"), read(&st, "d/a.md")),
        ("new".into(), "old".into())
    );
    assert_eq!(
        read(&st, "y.md"),
        "[o](d/a.md)",
        "a link to the old file stays"
    );
}

#[test]
fn a_replace_never_drops_unsaved_edits_and_failures_leave_both_files() {
    let (_t, mut st) = state_with(&[("a.md", "new"), ("d/a.md", "old")]);
    let to = st.vault_path("d/a.md");
    st.docs.open(&to).unwrap();
    st.docs.get_mut(&to).unwrap().apply_edit(0..0, "typed ");
    let c = drag(&st, "a.md", "d/a.md");
    run(&mut st, c);
    press(&mut st, "Replace", false);
    pump(&mut st, |st| st.status.current().is_some_and(|m| m.error));
    assert_eq!(
        (read(&st, "a.md"), read(&st, "d/a.md")),
        ("new".into(), "old".into())
    );
    assert_eq!(st.docs.get(&to).unwrap().text, "typed old");
    let c = copy(&st, vec![st.vault_path("a.md")], "d", CopyHow::Drop);
    run(&mut st, c);
    press(&mut st, "Replace", false);
    pump(&mut st, |st| {
        st.commands.is_empty() && !st.has_pending_copies()
    });
    assert_eq!(read(&st, "d/a.md"), "old");
    assert_eq!(st.docs.get(&to).unwrap().text, "typed old");
}

#[cfg(unix)]
#[test]
fn a_replacing_move_that_fails_after_the_trash_step_restores_the_old_file() {
    use std::os::unix::fs::PermissionsExt;
    let (_t, mut st) = state_with(&[("s/a.md", "new"), ("d/a.md", "old")]);
    let mode = |st: &AppState, m| {
        let p = std::fs::Permissions::from_mode(m);
        std::fs::set_permissions(st.vault_path("s"), p).unwrap();
    };
    mode(&st, 0o555);
    let c = drag(&st, "s/a.md", "d/a.md");
    run(&mut st, c);
    press(&mut st, "Replace", false);
    pump(&mut st, |st| {
        st.journal
            .entries()
            .iter()
            .any(|e| matches!(e.event, crate::change_history::FileEvent::Restored(_)))
    });
    mode(&st, 0o755);
    assert_eq!(
        (read(&st, "s/a.md"), read(&st, "d/a.md")),
        ("new".into(), "old".into())
    );
}

#[test]
fn edits_typed_while_a_replacing_copy_runs_are_kept() {
    let (_t, mut st) = state_with(&[("a.md", "new"), ("d/a.md", "old")]);
    let to = st.vault_path("d/a.md");
    st.docs.open(&to).unwrap();
    let c = copy(&st, vec![st.vault_path("a.md")], "d", CopyHow::Replace);
    assert!(execute(&mut st, &mut P, c).is_none());
    st.docs.get_mut(&to).unwrap().apply_edit(0..0, "typed ");
    pump(&mut st, |st| {
        !st.has_pending_copies() && st.docs.reloading() == 0
    });
    assert_eq!(read(&st, "d/a.md"), "new");
    assert_eq!(st.docs.get(&to).unwrap().text, "typed old");
}

#[test]
fn a_dirty_note_moved_over_another_keeps_its_edits() {
    let (_t, mut st) = state_with(&[("a.md", "new"), ("d/a.md", "old")]);
    let (from, to) = (st.vault_path("a.md"), st.vault_path("d/a.md"));
    st.docs.open(&to).unwrap();
    st.docs.open(&from).unwrap();
    st.docs.get_mut(&from).unwrap().apply_edit(0..0, "typed ");
    let c = drag(&st, "a.md", "d/a.md");
    run(&mut st, c);
    press(&mut st, "Replace", false);
    pump(&mut st, |st| {
        st.notice.is_some() && st.docs.reloading() == 0
    });
    let d = st.docs.get(&to).unwrap();
    assert_eq!(d.text, "typed new");
    assert!(d.is_dirty() && !d.external_change && st.docs.get(&from).is_none());
    std::fs::remove_file(&to).unwrap();
    iron_sheets_core::ops::restore_from_trash(&to).unwrap();
    assert_eq!(read(&st, "d/a.md"), "old", "it was in the trash");
}

#[test]
fn dropping_a_file_onto_itself_does_nothing_and_pasting_there_duplicates_it() {
    let (_t, mut st) = state_with(&[("d/a.md", "one")]);
    let a = st.vault_path("d/a.md");
    let c = copy(&st, vec![a.clone()], "d", CopyHow::Drop);
    run(&mut st, c);
    let c = drag(&st, "d/a.md", "d/a.md");
    run(&mut st, c);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(st.vault_path("d"), st.vault_path("same")).unwrap();
        let c = drag(&st, "d/a.md", "same/a.md");
        run(&mut st, c);
    }
    assert!(!asked(&st));
    assert_eq!(std::fs::read_dir(st.vault_path("d")).unwrap().count(), 1);
    st.config.name_conflict = NameConflict::Replace;
    let c = copy(&st, vec![a], "d", CopyHow::Paste);
    run(&mut st, c);
    assert!(!asked(&st));
    assert_eq!(
        (read(&st, "d/a.md"), read(&st, "d/a (2).md")),
        ("one".into(), "one".into())
    );
}

#[test]
fn several_taken_names_are_asked_once_or_one_by_one() {
    let (t, mut st) = state_with(&[("d/a.md", "a"), ("d/b.md", "b"), ("d/sub/x.md", "x")]);
    let out = t.path().join("out");
    std::fs::create_dir_all(out.join("sub")).unwrap();
    for n in ["a.md", "b.md", "c.md"] {
        std::fs::write(out.join(n), "new").unwrap();
    }
    let all = ["a.md", "sub", "b.md", "c.md"].map(|n| out.join(n));
    let c = copy(&st, all.to_vec(), "d", CopyHow::Drop);
    run(&mut st, c);
    assert_eq!(read(&st, "d/c.md"), "new", "a free name needs no question");
    press(&mut st, "Decide for each one", false);
    pump(&mut st, asked);
    press(&mut st, "Replace", false);
    pump(&mut st, |st| read(st, "d/a.md") == "new" && asked(st));
    assert_eq!(read(&st, "d/b.md"), "b");
    press(&mut st, "Rename", false);
    pump(&mut st, asked);
    let Some(Dialog::Prompt {
        value, ext, action, ..
    }) = st.dialogs.current.take()
    else {
        panic!("the naming popup");
    };
    assert_eq!(value, "b (2)");
    assert_eq!(ext.map(|e| e.list[e.sel].clone()), Some("md".into()));
    st.commands
        .push(Command::PromptSubmit(action.clone(), "a.md".into()));
    pump(&mut st, asked);
    assert_eq!(
        labels(&st),
        ["Keep both", "Rename"],
        "the folder is asked apart"
    );
    press(&mut st, "Keep both", false);
    pump(&mut st, |st| {
        st.vault_path("d/sub (2)").is_dir() && asked(st)
    });
    assert!(st.vault_path("d/sub/x.md").exists(), "no merge of folders");
    assert_eq!(labels(&st).len(), 3, "the new name is taken as well");
    st.dialogs.current = None;
    st.commands
        .push(Command::PromptSubmit(action, "z.md".into()));
    pump(&mut st, |st| read(st, "d/z.md") == "new");
    let a = st.vault_path("d/a.md");
    std::fs::remove_file(&a).unwrap();
    iron_sheets_core::ops::restore_from_trash(&a).unwrap();
    assert_eq!(
        read(&st, "d/a.md"),
        "a",
        "the replaced file was in the trash"
    );
}

#[test]
fn a_remembered_replace_still_asks_for_folders_and_spares_the_same_drop() {
    let (t, mut st) = state_with(&[("d/sub/x.md", "x"), ("e/keep.md", "")]);
    st.config.name_conflict = NameConflict::Replace;
    let out = t.path().join("out");
    for (dir, n) in [("1", "one"), ("2", "two")] {
        std::fs::create_dir_all(out.join(dir)).unwrap();
        std::fs::write(out.join(dir).join("n.md"), n).unwrap();
    }
    std::fs::create_dir_all(out.join("sub")).unwrap();
    let c = copy(
        &st,
        vec![out.join("1/n.md"), out.join("2/n.md")],
        "e",
        CopyHow::Drop,
    );
    run(&mut st, c);
    assert_eq!(
        (read(&st, "e/n.md"), read(&st, "e/n (2).md")),
        ("one".into(), "two".into())
    );
    let c = copy(&st, vec![out.join("sub")], "d", CopyHow::Drop);
    run(&mut st, c);
    assert_eq!(labels(&st), ["Keep both", "Rename"]);
}

#[test]
fn always_answers_the_questions_that_already_wait() {
    let (_t, mut st) = state_with(&[
        ("a.md", "new a"),
        ("b.md", "new b"),
        ("d/a.md", "a"),
        ("e/b.md", "b"),
    ]);
    let two = [drag(&st, "a.md", "d/a.md"), drag(&st, "b.md", "e/b.md")];
    st.commands.extend(two);
    pump(&mut st, |_| true);
    pump(&mut st, asked);
    press(&mut st, "Keep both", true);
    pump(&mut st, |st| {
        assert!(!asked(st), "asked again");
        read(st, "e/b (2).md") == "new b"
    });
    assert_eq!(read(&st, "d/a (2).md"), "new a");
}

#[test]
fn a_cancelled_link_question_leaves_no_replace_behind() {
    let (_t, mut st) = state_with(&[("a.md", "new"), ("d/a.md", "old"), ("x.md", "[n](a.md)")]);
    let c = drag(&st, "a.md", "d/a.md");
    run(&mut st, c);
    press(&mut st, "Replace", false);
    pump(&mut st, asked);
    st.dialogs.current = None;
    let Command::Move { from, to, .. } = drag(&st, "a.md", "d/a.md") else {
        unreachable!()
    };
    run(
        &mut st,
        Command::Move {
            from,
            to,
            links: Some(true),
            dnd: true,
            over: Over::No,
        },
    );
    assert_eq!(labels(&st), ["Keep both", "Replace", "Rename"]);
    assert_eq!(read(&st, "d/a.md"), "old");
}

fn large(files: &[(&str, &str)]) -> (tempfile::TempDir, AppState) {
    let many: Vec<String> = (0..1001).map(|i| format!("many/{i}.md")).collect();
    let mut all = files.to_vec();
    all.extend(many.iter().map(|n| (n.as_str(), "")));
    state_with(&all)
}

#[test]
fn two_replacing_moves_never_use_a_plan_from_before_the_other() {
    let (_t, mut st) = state_with(&[
        ("a/x.md", "[[a/y]]"),
        ("a/y.md", "[[a/x]]"),
        ("b/x.md", "old"),
        ("b/y.md", "old"),
    ]);
    st.config.update_links = iron_sheets_core::config::UpdateLinks::Always;
    let c = tree_drag(&st, &["a/x.md", "a/y.md"], "b");
    st.commands.extend(c);
    pump(&mut st, asked);
    press(&mut st, "Replace", false);
    while !st.commands.is_empty() {
        for c in std::mem::take(&mut st.commands) {
            assert!(execute(&mut st, &mut P, c).is_none());
        }
    }
    let first = st.relink_rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let late = st.relink_rx.recv_timeout(Duration::from_millis(200)).ok();
    let _ = st.relink_tx.send(first);
    let left = |st: &AppState| {
        let there = |p: &&str| st.vault_path(p).exists();
        ["a/x.md", "a/y.md"].iter().filter(|p| there(p)).count()
    };
    if let Some(late) = late {
        pump(&mut st, |st| {
            left(st) == 1 && !st.copies.relinking() && !st.copies.index_behind
        });
        let _ = st.relink_tx.send(late);
    }
    pump(&mut st, |st| {
        left(st) == 0 && !st.copies.relinking() && st.copies.moving == 0
    });
    assert_eq!(
        (read(&st, "b/x.md"), read(&st, "b/y.md")),
        ("[[b/y]]".into(), "[[b/x]]".into())
    );
}

#[test]
fn a_large_workspace_checks_the_name_again_before_the_move() {
    let (_t, mut st) = large(&[("1/n.md", "one"), ("2/n.md", "two"), ("e/x.md", "")]);
    let two = [drag(&st, "1/n.md", "e/n.md"), drag(&st, "2/n.md", "e/n.md")];
    st.commands.extend(two);
    pump(&mut st, asked);
    assert_eq!(labels(&st), ["Keep both", "Replace", "Rename"]);
    press(&mut st, "Keep both", false);
    pump(&mut st, |st| read(st, "e/n (2).md") != "-");
    let mut got = [read(&st, "e/n.md"), read(&st, "e/n (2).md")];
    got.sort();
    assert_eq!(got, ["one", "two"]);

    st.config.name_conflict = NameConflict::Keep;
    for n in ["1/n.md", "2/n.md"] {
        std::fs::write(st.vault_path(n), n).unwrap();
    }
    let two = [drag(&st, "1/n.md", "e/n.md"), drag(&st, "2/n.md", "e/n.md")];
    st.commands.extend(two);
    pump(&mut st, |st| {
        read(st, "e/n (3).md") != "-" && read(st, "e/n (4).md") != "-"
    });
}

fn tree_drag(st: &AppState, from: &[&str], dir: &str) -> Vec<Command> {
    let paths: Vec<PathBuf> = from.iter().map(|p| st.vault_path(p)).collect();
    let items = paths.iter().map(|p| {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap();
        (p.as_path(), name)
    });
    crate::sidebar::moves::drop_moves(items, &st.vault_path(dir), None)
}

fn contents(st: &AppState, dir: &str) -> Vec<String> {
    let mut all: Vec<String> = std::fs::read_dir(st.vault_path(dir))
        .unwrap()
        .flatten()
        .map(|e| std::fs::read_to_string(e.path()).unwrap())
        .collect();
    all.sort();
    all
}

#[test]
fn files_of_one_drag_never_replace_each_other() {
    for old in [false, true] {
        for big in [false, true] {
            let mut files = vec![("1/n.md", "one"), ("2/N.md", "two"), ("3/n.md", "three")];
            files.push(if old {
                ("e/n.md", "old")
            } else {
                ("f/n.md", "")
            });
            let (_t, mut st) = if big {
                large(&files)
            } else {
                state_with(&files)
            };
            std::fs::create_dir_all(st.vault_path("e")).unwrap();
            st.config.name_conflict = NameConflict::Replace;
            let c = tree_drag(&st, &["1/n.md", "2/N.md", "3/n.md"], "e");
            st.commands.extend(c);
            pump(&mut st, |st| {
                ["1/n.md", "2/N.md", "3/n.md"]
                    .iter()
                    .all(|p| !st.vault_path(p).exists())
            });
            assert_eq!(contents(&st, "e"), ["one", "three", "two"], "{old} {big}");
        }
    }
}

#[test]
fn a_dragged_file_that_is_already_there_is_not_replaced_by_its_sibling() {
    let (_t, mut st) = state_with(&[("e/n.md", "here"), ("1/n.md", "one")]);
    st.config.name_conflict = NameConflict::Replace;
    let c = tree_drag(&st, &["e/n.md", "1/n.md"], "e");
    st.commands.extend(c);
    pump(&mut st, |st| !st.vault_path("1/n.md").exists());
    assert_eq!(read(&st, "e/n.md"), "here");
    assert_eq!(read(&st, "e/n (2).md"), "one");
}

#[test]
fn quitting_waits_for_a_running_copy() {
    let (_t, mut st) = state_with(&[("a.md", "new"), ("d/a.md", "old")]);
    let c = copy(&st, vec![st.vault_path("a.md")], "d", CopyHow::Replace);
    assert!(execute(&mut st, &mut P, c).is_none());
    assert!(st.has_pending_copies());
    assert!(execute(&mut st, &mut P, Command::QuitNow).is_none());
    assert!(st.quit_ok && !st.has_pending_copies());
    assert_eq!(contents(&st, "d"), ["new"]);
}

#[test]
fn a_note_replaced_in_another_window_counts_as_changed_there() {
    let (_t, mut st) = state_with(&[("a.md", "new"), ("d/a.md", "old")]);
    let (_o, mut other) = state_with(&[]);
    let to = st.vault_path("d/a.md");
    let same = std::time::SystemTime::now() - Duration::from_secs(60);
    for p in [&to, &st.vault_path("a.md")] {
        let f = std::fs::File::options().append(true).open(p).unwrap();
        f.set_modified(same).unwrap();
    }
    other.docs.open(&to).unwrap();
    other.docs.get_mut(&to).unwrap().apply_edit(0..0, "typed ");
    st.config.name_conflict = NameConflict::Replace;
    let c = drag(&st, "a.md", "d/a.md");
    st.commands.push(c);
    pump(&mut st, |st| read(st, "d/a.md") == "new");
    autosave_async(&mut other, &to);
    let t = Instant::now();
    while !other.docs.get(&to).unwrap().external_change {
        assert!(t.elapsed() < Duration::from_secs(10));
        save::poll_saves(&mut other);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(read(&st, "d/a.md"), "new", "not saved over");
    assert_eq!(other.docs.get(&to).unwrap().text, "typed old");
}

#[cfg(feature = "collab")]
#[test]
fn a_note_that_is_shared_right_now_is_not_replaced() {
    let (_t, mut st) = state_with(&[("a.md", "new"), ("d/a.md", "old")]);
    let to = st.vault_path("d/a.md");
    st.docs.open(&to).unwrap();
    st.docs.get_mut(&to).unwrap().share().expect("share");
    st.config.name_conflict = NameConflict::Replace;
    let c = drag(&st, "a.md", "d/a.md");
    st.commands.push(c);
    pump(&mut st, |st| st.status.current().is_some_and(|m| m.error));
    let text = st.status.current().unwrap().text.clone();
    assert!(text.contains("shared"), "{text}");
    assert_eq!(
        (read(&st, "a.md"), read(&st, "d/a.md")),
        ("new".into(), "old".into())
    );
    assert!(st.docs.get(&to).unwrap().is_shared());
}

fn rename_during_a_scan(
    files: &[(&str, &str)],
    moves: &[(&str, &str)],
) -> (tempfile::TempDir, AppState) {
    let (t, mut st) = state_with(files);
    st.config.update_links = iron_sheets_core::config::UpdateLinks::Ask;
    let index = st.indexer.index();
    let stuck = index.read();
    st.indexer.rescan();
    for (i, (from, to)) in moves.iter().enumerate() {
        let c = drag(&st, from, to);
        st.commands.push(c);
        pump(&mut st, |st| st.after_saves.len() == i + 1);
    }
    drop(stuck);
    (t, st)
}

const TWO_LINKED: &[(&str, &str)] = &[
    ("a.md", "A"),
    ("b.md", "B"),
    ("la.md", "[[a]]"),
    ("lb.md", "[[b]]"),
];

#[test]
fn two_moves_that_waited_for_the_scan_ask_one_after_the_other() {
    let moves = [("a.md", "a2.md"), ("b.md", "b2.md")];
    let (_t, mut st) = rename_during_a_scan(TWO_LINKED, &moves);
    for (note, new, link) in [("la.md", "a2.md", "[[a2]]"), ("lb.md", "b2.md", "[[b2]]")] {
        pump(&mut st, |st| st.dialogs.current.is_some());
        assert_eq!(labels(&st), ["Update", "Don't update"]);
        assert_eq!(read(&st, new), "-", "asked first");
        press(&mut st, "Update", false);
        pump(&mut st, |st| read(st, note) == link);
        assert_ne!(read(&st, new), "-");
    }
    pump(&mut st, |st| {
        st.after_saves.is_empty() && !st.copies.relinking()
    });
    assert!(st.dialogs.current.is_none());
}

#[test]
fn a_move_that_waited_asks_after_the_dialog_that_was_opened_meanwhile() {
    let (_t, mut st) = rename_during_a_scan(TWO_LINKED, &[("a.md", "a2.md")]);
    assert!(execute(&mut st, &mut P, Command::NewNote { dir: None }).is_none());
    let typed = |st: &AppState| matches!(&st.dialogs.current, Some(Dialog::Prompt { value, .. }) if value == "typed");
    match &mut st.dialogs.current {
        Some(Dialog::Prompt { value, .. }) => *value = "typed".into(),
        _ => panic!("no prompt"),
    }
    assert!(st.indexer.wait_idle(Duration::from_secs(10)));
    let since = Instant::now();
    pump(&mut st, |st| {
        assert!(typed(st), "the dialog keeps its place and its text");
        since.elapsed() > Duration::from_millis(100)
    });
    assert_eq!(read(&st, "a2.md"), "-");
    st.dialogs.current = None;
    pump(&mut st, |st| st.dialogs.current.is_some());
    press(&mut st, "Update", false);
    pump(&mut st, |st| read(st, "la.md") == "[[a2]]");
}

#[test]
fn a_move_that_waits_again_leaves_the_preview_of_the_open_question() {
    let (_t, mut st) = state_with(TWO_LINKED);
    st.config.update_links = iron_sheets_core::config::UpdateLinks::Ask;
    let [a, b] = [("a.md", "a2.md"), ("b.md", "b2.md")].map(|(from, to)| drag(&st, from, to));
    assert!(execute(&mut st, &mut P, a).is_none());
    assert_eq!(labels(&st), ["Update", "Don't update"]);
    st.copies.moving += 1;
    assert!(execute(&mut st, &mut P, b).is_none());
    st.copies.moving -= 1;
    pump(
        &mut st,
        |st| matches!(&st.dialogs.current, Some(Dialog::Confirm { details, .. }) if details.contains("[[a2]]")),
    );
}

#[test]
fn a_move_that_waits_goes_before_a_newer_one() {
    let files = [("a.md", "A"), ("c.md", "C")];
    let (_t, mut st) = rename_during_a_scan(&files, &[("a.md", "b.md"), ("c.md", "a.md")]);
    pump(&mut st, |st| {
        assert!(st.copies.clashes.is_empty() && st.dialogs.current.is_none());
        read(st, "a.md") == "C"
    });
    assert_eq!(read(&st, "b.md"), "A");
}

#[test]
fn quitting_asks_at_once_when_only_a_move_waits_and_names_it() {
    let (_t, mut st) = state_with(TWO_LINKED);
    let index = st.indexer.index();
    let stuck = index.read();
    st.indexer.rescan();
    let c = drag(&st, "a.md", "a2.md");
    st.commands.push(c);
    pump(&mut st, |st| !st.after_saves.is_empty());
    let t = Instant::now();
    assert!(execute(&mut st, &mut P, Command::Quit).is_none());
    assert!(
        t.elapsed() < Duration::from_millis(500),
        "nothing to wait for"
    );
    match &st.dialogs.current {
        Some(Dialog::Confirm { message, .. }) => assert!(message.contains("a.md"), "{message}"),
        _ => panic!("no question"),
    }
    drop(stuck);
}
