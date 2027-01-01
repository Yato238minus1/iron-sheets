use super::*;
use crate::command::{autosave_async, execute, poll_copies, poll_saves, poll_trash};
use crate::platform::Platform;
use crate::test_support::state_with;
use iron_sheets_core::config::ViewMode;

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

fn run(st: &mut AppState, c: Command) {
    assert!(execute(st, &mut P, c).is_none());
}

fn queued(st: &mut AppState) {
    for c in std::mem::take(&mut st.commands) {
        run(st, c);
    }
}

fn wait(st: &mut AppState, until: impl Fn(&AppState) -> bool) {
    let t = Instant::now();
    while !until(st) {
        assert!(t.elapsed() < Duration::from_secs(20), "nothing happened");
        queued(st);
        poll(st);
        poll_trash(st);
        poll_saves(st);
        poll_copies(st);
        crate::change_history::poll(st);
        std::thread::sleep(Duration::from_micros(200));
    }
}

fn idle(st: &AppState) -> bool {
    st.commands.is_empty()
        && st.after_saves.is_empty()
        && st.copies.moving == 0
        && !st.copies.relinking()
        && !st.has_pending_trash()
        && st.journal.restoring == 0
}

fn group(st: &AppState, names: &[&str]) -> Command {
    let moves = names.iter().map(|n| {
        let from = st.vault_path("a").join(n);
        (from, st.vault_path("b").join(n))
    });
    Command::MoveMany {
        moves: moves.collect(),
        links: Some(true),
        dnd: true,
    }
}

fn read(st: &AppState, p: &str) -> String {
    std::fs::read_to_string(st.vault_path(p)).unwrap_or_else(|_| "-".into())
}

fn places(st: &AppState, names: &[&str]) -> String {
    let there = |dir: &str, n: &str| st.vault_path(dir).join(n).exists();
    let one = |n: &&str| match (there("a", n), there("b", n)) {
        (true, false) => 'a',
        (false, true) => 'b',
        (true, true) => '2',
        (false, false) => '-',
    };
    names.iter().map(one).collect()
}

const NAMES: [&str; 4] = ["w.md", "x.md", "y.md", "z.md"];

fn four() -> (tempfile::TempDir, AppState) {
    let (t, mut st) = state_with(&[
        ("a/w.md", "w [[a/z]]"),
        ("a/x.md", "x"),
        ("a/y.md", "y"),
        ("a/z.md", "z"),
        ("b/other.md", "other"),
        ("n.md", "[[a/w]] [[a/x]] [[a/y]] [[a/z]]"),
    ]);
    st.config.update_links = UpdateLinks::Always;
    (t, st)
}

#[test]
fn a_group_moves_file_by_file_and_every_step_shows_what_is_on_disk() {
    let (_t, mut st) = four();
    let (y, y2) = (st.vault_path("a/y.md"), st.vault_path("b/y.md"));
    st.docs.open(&y).unwrap();
    st.docs.get_mut(&y).unwrap().apply_edit(0..0, "typed ");
    st.tabs.push_tab(y.clone(), ViewMode::Source, true);
    let c = group(&st, &NAMES);
    run(&mut st, c);
    for (step, left) in [("baaa", 3), ("bbaa", 2), ("bbba", 1)] {
        assert_eq!(places(&st, &NAMES), step);
        let at = if step == "bbba" { &y2 } else { &y };
        assert!(st.docs.get(at).is_some_and(|d| d.text == "typed y"));
        assert!(st.tabs.is_open(at));
        let text = st.copies.progress_text().expect("tells how many are left");
        assert_eq!(text, format!("Moving files… {left} left"));
        assert!(st.notice.is_none(), "not done");
        poll(&mut st);
    }
    assert_eq!(places(&st, &NAMES), "bbbb");
    wait(&mut st, idle);
    assert_eq!(st.copies.progress_text(), None);
    assert_eq!(read(&st, "n.md"), "[[b/w]] [[b/x]] [[b/y]] [[b/z]]");
    let notice = st.notice.take().unwrap();
    assert!(notice.text.starts_with("Moved 4 items"), "{}", notice.text);
    run(&mut st, notice.action.unwrap().1);
    wait(&mut st, idle);
    assert_eq!(places(&st, &NAMES), "aaaa");
    assert_eq!(read(&st, "n.md"), "[[a/w]] [[a/x]] [[a/y]] [[a/z]]");
    assert_eq!(st.docs.get(&y).unwrap().text, "typed y");
}

#[test]
fn a_save_that_starts_between_two_files_never_leaves_a_note_in_two_places() {
    let (_t, mut st) = four();
    let (y, y2) = (st.vault_path("a/y.md"), st.vault_path("b/y.md"));
    st.docs.open(&y).unwrap();
    let c = group(&st, &NAMES);
    run(&mut st, c);
    st.docs.get_mut(&y).unwrap().apply_edit(0..0, "typed ");
    autosave_async(&mut st, &y);
    for _ in 0..5 {
        poll(&mut st);
    }
    assert_eq!(places(&st, &NAMES), "bbaa", "y waits for its save");
    wait(&mut st, idle);
    assert_eq!(places(&st, &NAMES), "bbbb");
    assert_eq!(read(&st, "b/y.md"), "typed y");
    st.docs.get_mut(&y2).unwrap().apply_edit(0..0, "more ");
    autosave_async(&mut st, &y2);
    wait(&mut st, |st| !st.docs.any_saving());
    assert_eq!(places(&st, &NAMES), "bbbb");
    assert_eq!(read(&st, "b/y.md"), "more typed y");
}

#[test]
fn a_name_that_is_taken_meanwhile_is_asked_about_once_after_the_last_file() {
    let (_t, mut st) = four();
    std::fs::write(st.vault_path("b/w.md"), "there").unwrap();
    let c = group(&st, &NAMES);
    run(&mut st, c);
    std::fs::write(st.vault_path("b/z.md"), "new there").unwrap();
    poll_copies(&mut st);
    assert!(st.dialogs.current.is_none(), "asks when it knows all names");
    wait(&mut st, |st| {
        st.dialogs.current.is_some() && st.notice.is_some()
    });
    assert_eq!(places(&st, &NAMES), "2bb2");
    assert_eq!(
        (read(&st, "b/w.md"), read(&st, "b/z.md")),
        ("there".into(), "new there".into())
    );
    let Some(Dialog::Confirm { message, .. }) = &st.dialogs.current else {
        panic!("a question");
    };
    assert!(message.starts_with("2 names already exist"), "{message}");
    let Some(Command::MoveMany { moves, .. }) = st.notice.take().unwrap().action.map(|a| a.1)
    else {
        panic!("undo");
    };
    assert_eq!(moves.len(), 2, "undo names only what moved");
}

#[test]
fn a_workspace_switch_stops_a_group_and_finishes_the_links_of_what_moved() {
    let (_t, mut st) = four();
    let c = group(&st, &NAMES);
    run(&mut st, c);
    poll(&mut st);
    st.runtime_gen += 1;
    wait(&mut st, idle);
    assert_eq!(places(&st, &NAMES), "bbaa");
    assert_eq!(read(&st, "n.md"), "[[b/w]] [[b/x]] [[a/y]] [[a/z]]");
    let told = "Not moved: the workspace changed meanwhile";
    assert!(st.status.msgs.iter().any(|m| m.error && m.text == told));
    assert!(st.notice.take().unwrap().action.is_none());
}

#[test]
fn a_group_leaves_files_alone_that_are_on_their_way_to_the_trash() {
    let (_t, mut st) = four();
    let c = group(&st, &NAMES);
    run(&mut st, c);
    let y = st.vault_path("a/y.md");
    run(&mut st, Command::TrashConfirmed(y.clone()));
    for _ in 0..4 {
        poll(&mut st);
    }
    wait(&mut st, idle);
    assert_eq!(places(&st, &NAMES), "bb-b");
    assert!(st.status.msgs.iter().any(|m| {
        m.error
            && m.text
                .starts_with("Cannot move y.md: a delete is still running there")
    }));
    run(&mut st, Command::RestoreFromTrash(vec![y]));
    wait(&mut st, idle);
    assert_eq!(places(&st, &NAMES), "bbab");
    assert_eq!(read(&st, "n.md"), "[[b/w]] [[b/x]] [[a/y]] [[b/z]]");
}

#[test]
fn nothing_moves_into_a_folder_that_is_on_its_way_to_the_trash() {
    let (_t, mut st) = four();
    let c = group(&st, &NAMES);
    run(&mut st, c);
    let b = st.vault_path("b");
    run(&mut st, Command::TrashConfirmed(b.clone()));
    for _ in 0..4 {
        poll(&mut st);
    }
    wait(&mut st, idle);
    assert_eq!(places(&st, &NAMES), "-aaa");
    run(&mut st, Command::RestoreFromTrash(vec![b]));
    wait(&mut st, idle);
    assert_eq!(places(&st, &NAMES), "baaa");
}

#[test]
fn a_rename_of_a_file_on_its_way_waits_and_a_quit_waits_for_all_files() {
    let (_t, mut st) = four();
    let c = group(&st, &NAMES);
    run(&mut st, c);
    let (z, to) = (st.vault_path("a/z.md"), st.vault_path("a/new.md"));
    mv(&mut st, z, to.clone(), Some(true), false);
    assert_eq!(places(&st, &NAMES), "baaa");
    assert_eq!(st.after_saves.len(), 1);
    st.after_saves.clear();
    run(&mut st, Command::QuitNow);
    assert_eq!(places(&st, &NAMES), "bbbb");
    assert!(st.quit_ok && !to.exists());
    assert_eq!(read(&st, "n.md"), "[[b/w]] [[b/x]] [[b/y]] [[b/z]]");
}

#[test]
fn a_delete_of_many_files_is_one_job_and_a_quit_waits_for_it() {
    let names: Vec<String> = (0..60).map(|i| format!("n{i:02}.md")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(|n| (&**n, "x")).collect();
    let (_t, mut st) = state_with(&files);
    let paths: Vec<PathBuf> = names.iter().map(|n| st.vault_path(n)).collect();
    let all = |st: &mut AppState, from: usize, to: usize| {
        for p in &paths[from..to] {
            run(st, Command::TrashConfirmed(p.clone()));
        }
    };
    all(&mut st, 0, 40);
    assert_eq!(
        st.copies.progress_text().as_deref(),
        Some("Moving to the trash… 40 left")
    );
    let took = |st: &AppState| st.trash_rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let order: Vec<PathBuf> = (0..40).map(|_| took(&st).0).collect();
    assert_eq!(order, paths[..40], "one after the other");
    st.pending_trash = 0;
    st.copies.trashing.clear();
    all(&mut st, 40, 60);
    run(&mut st, Command::QuitNow);
    assert!(st.quit_ok && !st.has_pending_trash());
    assert!(paths.iter().all(|p| !p.exists()));
    let notice = st.notice.take().unwrap();
    assert_eq!(notice.text, "Moved 20 items to trash");
}

fn unsaved_without_file(st: &mut AppState, p: &str) -> PathBuf {
    let p = st.vault_path(p);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, "old").unwrap();
    st.docs.open(&p).unwrap();
    st.docs.get_mut(&p).unwrap().apply_edit(0..0, "typed ");
    st.tabs.push_tab(p.clone(), ViewMode::Source, true);
    std::fs::remove_file(&p).unwrap();
    p
}

fn refused(st: &AppState, name: &str, note: &str) {
    let note = st.workspace.display_path(&st.vault_path(note));
    let text = format!(
        "Cannot move {name}: the open note {note} has unsaved text, save or close it first"
    );
    let msgs: Vec<_> = st.status.msgs.iter().map(|m| m.text.clone()).collect();
    assert!(msgs.contains(&text), "{text} not in {msgs:?}");
}

#[test]
fn a_group_never_moves_a_note_over_unsaved_text() {
    let (_t, mut st) = four();
    let y = st.vault_path("a/y.md");
    st.docs.open(&y).unwrap();
    let there = unsaved_without_file(&mut st, "b/y.md");
    let c = group(&st, &NAMES);
    run(&mut st, c);
    wait(&mut st, idle);
    assert_eq!(places(&st, &NAMES), "bbab");
    assert_eq!(st.docs.get(&there).unwrap().text, "typed old");
    assert_eq!(st.docs.get(&y).unwrap().text, "y");
    assert_eq!(read(&st, "n.md"), "[[b/w]] [[b/x]] [[a/y]] [[b/z]]");
    refused(&st, "y.md", "b/y.md");

    let back = unsaved_without_file(&mut st, "a/x.md");
    let undo = st.notice.take().unwrap().action.unwrap().1;
    run(&mut st, undo);
    wait(&mut st, idle);
    assert_eq!(places(&st, &NAMES), "abaa");
    assert_eq!(st.docs.get(&back).unwrap().text, "typed old");
    refused(&st, "x.md", "a/x.md");
}

#[test]
fn a_move_a_rename_and_their_undo_never_go_over_unsaved_text() {
    for rename in [false, true] {
        let (_t, mut st) = four();
        let (from, to) = match rename {
            true => ("a/y.md", "a/new.md"),
            false => ("a/y.md", "b/y.md"),
        };
        let (y, there) = (st.vault_path(from), unsaved_without_file(&mut st, to));
        st.docs.open(&y).unwrap();
        let go = || match rename {
            true => Command::PromptSubmit(
                crate::dialogs::PromptAction::Rename { path: y.clone() },
                "new".into(),
            ),
            false => Command::Move {
                from: y.clone(),
                to: there.clone(),
                links: None,
                dnd: true,
                over: Over::No,
            },
        };
        run(&mut st, go());
        wait(&mut st, idle);
        assert!(y.exists() && !there.exists());
        assert_eq!(st.docs.get(&there).unwrap().text, "typed old");
        refused(&st, "y.md", to);

        st.docs.remove(&there);
        run(&mut st, go());
        wait(&mut st, idle);
        assert!(there.exists() && !y.exists());
        unsaved_without_file(&mut st, from);
        let undo = st.notice.take().unwrap().action.unwrap().1;
        run(&mut st, undo);
        wait(&mut st, idle);
        assert!(there.exists() && !y.exists());
        assert_eq!(st.docs.get(&y).unwrap().text, "typed old");
    }
}

#[test]
fn a_folder_never_moves_over_unsaved_text_and_neither_over_a_deleted_open_note() {
    let (_t, mut st) = four();
    let there = unsaved_without_file(&mut st, "c/y.md");
    std::fs::remove_dir(st.vault_path("c")).unwrap();
    let (a, c) = (st.vault_path("a"), st.vault_path("c"));
    st.docs.open(&a.join("y.md")).unwrap();
    mv(&mut st, a.clone(), c.clone(), Some(true), false);
    wait(&mut st, idle);
    assert!(a.exists() && !c.exists());
    assert_eq!(st.docs.get(&there).unwrap().text, "typed old");

    let doc = st.docs.get_mut(&there).unwrap();
    doc.mark_saved();
    doc.deleted = true;
    mv(&mut st, a.clone(), c.clone(), Some(true), false);
    wait(&mut st, idle);
    assert!(a.exists() && !c.exists(), "the tab holds the only copy");

    st.tabs.tabs.retain(|t| t.path != there);
    mv(&mut st, a.clone(), c.clone(), Some(true), false);
    wait(&mut st, idle);
    assert!(
        !a.exists() && c.exists(),
        "a saved note without a tab keeps no name"
    );
    assert_eq!(read(&st, "c/y.md"), "y");
}

#[test]
fn a_note_with_unsaved_text_can_change_the_case_of_its_name() {
    let (_t, mut st) = four();
    let y = st.vault_path("a/y.md");
    st.docs.open(&y).unwrap();
    st.docs.get_mut(&y).unwrap().apply_edit(0..0, "typed ");
    let to = st.vault_path("a/Y.md");
    mv(&mut st, y, to.clone(), Some(true), false);
    wait(&mut st, idle);
    assert_eq!(st.docs.get(&to).unwrap().text, "typed y");
    assert_eq!(read(&st, "a/Y.md"), "y");
}

#[test]
fn a_quit_while_a_group_waits_for_a_save_asks_nothing() {
    let (_t, mut st) = four();
    let y = st.vault_path("a/y.md");
    st.docs.open(&y).unwrap();
    let c = group(&st, &NAMES);
    run(&mut st, c);
    st.docs.get_mut(&y).unwrap().apply_edit(0..0, "typed ");
    autosave_async(&mut st, &y);
    poll(&mut st);
    poll(&mut st);
    assert_eq!(places(&st, &NAMES), "bbaa", "y waits for its save");
    run(&mut st, Command::QuitNow);
    assert!(st.dialogs.current.is_none(), "no question");
    assert!(st.quit_ok);
    assert_eq!(places(&st, &NAMES), "bbbb");
    assert_eq!(read(&st, "b/y.md"), "typed y");
}

#[test]
fn replace_still_works_when_the_open_old_note_is_already_seen_as_deleted() {
    let (_t, mut st) = four();
    let (from, to) = (st.vault_path("a/y.md"), st.vault_path("b/other.md"));
    st.docs.open(&to).unwrap();
    let replace = Command::Move {
        from,
        to: to.clone(),
        links: Some(true),
        dnd: true,
        over: Over::Replace,
    };
    run(&mut st, replace);
    let t = Instant::now();
    while to.exists() {
        assert!(t.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(1));
    }
    st.docs.get_mut(&to).unwrap().deleted = true;
    while let Some(left) = crate::command::tell_stuck(&mut st) {
        std::thread::sleep(left);
    }
    wait(&mut st, idle);
    assert_eq!(read(&st, "b/other.md"), "y");
    assert_eq!(read(&st, "a/y.md"), "-");
}

#[test]
fn a_quit_still_asks_when_another_move_waits_for_the_group() {
    let (_t, mut st) = four();
    let y = st.vault_path("a/y.md");
    st.docs.open(&y).unwrap();
    let c = group(&st, &NAMES);
    run(&mut st, c);
    st.docs.get_mut(&y).unwrap().apply_edit(0..0, "typed ");
    autosave_async(&mut st, &y);
    let (n, to) = (st.vault_path("n.md"), st.vault_path("new.md"));
    mv(&mut st, n, to.clone(), Some(true), false);
    run(&mut st, Command::QuitNow);
    assert!(st.dialogs.current.is_some() && !st.quit_ok);
    wait(&mut st, idle);
    assert!(to.exists(), "the waiting move is not lost");
}

fn one(st: &AppState, from: &str, to: &str, over: Over) -> Command {
    Command::Move {
        from: st.vault_path(from),
        to: st.vault_path(to),
        links: Some(true),
        dnd: true,
        over,
    }
}

fn leftovers(st: &AppState) -> usize {
    let names = std::fs::read_dir(st.vault_path("b")).unwrap().flatten();
    names
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .count()
}

#[test]
fn notes_move_to_another_drive_with_their_links_and_unsaved_text_and_back() {
    let (_t, mut st) = four();
    st.copies.other_drive = Some(st.vault_path("b"));
    let (y, y2) = (st.vault_path("a/y.md"), st.vault_path("b/y.md"));
    st.docs.open(&y).unwrap();
    st.docs.get_mut(&y).unwrap().apply_edit(0..0, "typed ");
    st.tabs.push_tab(y.clone(), ViewMode::Source, true);
    let c = group(&st, &NAMES);
    run(&mut st, c);
    assert!(st.writes_running() && st.copies.progress_text().is_some());
    wait(&mut st, idle);
    assert_eq!((places(&st, &NAMES).as_str(), leftovers(&st)), ("bbbb", 0));
    assert_eq!(read(&st, "n.md"), "[[b/w]] [[b/x]] [[b/y]] [[b/z]]");
    assert!(st.tabs.is_open(&y2) && st.docs.get(&y2).unwrap().text == "typed y");
    let undo = st.notice.take().unwrap().action.unwrap().1;
    run(&mut st, undo);
    wait(&mut st, idle);
    assert_eq!(places(&st, &NAMES), "aaaa");
    assert_eq!(read(&st, "n.md"), "[[a/w]] [[a/x]] [[a/y]] [[a/z]]");
    assert_eq!(st.docs.get(&y).unwrap().text, "typed y");

    let c = one(&st, "a/w.md", "b/w.md", Over::No);
    run(&mut st, c);
    wait(&mut st, |st| idle(st) && st.vault_path("b/w.md").exists());
    assert_eq!((places(&st, &NAMES).as_str(), leftovers(&st)), ("baaa", 0));
    assert!(read(&st, "n.md").starts_with("[[b/w]] [[a/x]]"));
}

#[test]
fn a_note_replaces_one_on_another_drive_and_a_folder_moves_whole() {
    let (_t, mut st) = four();
    st.copies.other_drive = Some(st.vault_path("b"));
    std::fs::write(st.vault_path("b/w.md"), "there").unwrap();
    let c = one(&st, "a/w.md", "b/w.md", Over::Replace);
    run(&mut st, c);
    wait(&mut st, |st| idle(st) && !st.vault_path("a/w.md").exists());
    assert_eq!(read(&st, "b/w.md"), "w [[a/z]]");
    let c = one(&st, "a", "b/a", Over::No);
    run(&mut st, c);
    wait(&mut st, |st| idle(st) && !st.vault_path("a").exists());
    let all = ["b/a/x.md", "b/a/y.md", "b/a/z.md"].map(|p| read(&st, p));
    assert_eq!(all, ["x", "y", "z"]);
    assert_eq!(leftovers(&st), 0);
}

#[test]
fn a_note_saved_while_it_is_copied_to_another_drive_stays_where_it_is() {
    let (_t, mut st) = four();
    st.copies.other_drive = Some(st.vault_path("b"));
    let c = one(&st, "a/w.md", "b/w.md", Over::No);
    run(&mut st, c);
    while st.copies.crossing.is_none() {
        queued(&mut st);
        poll(&mut st);
    }
    let t = Instant::now();
    while st.relink_rx.is_empty() {
        assert!(t.elapsed() < Duration::from_secs(20), "the copy is made");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(leftovers(&st), 1);
    std::fs::write(st.vault_path("a/w.md"), "saved meanwhile").unwrap();
    wait(&mut st, idle);
    assert_eq!((places(&st, &NAMES).as_str(), leftovers(&st)), ("aaaa", 0));
    assert_eq!(read(&st, "a/w.md"), "saved meanwhile");
    let m = st.status.current().expect("says why");
    assert!(m.text.contains("changed while"), "{}", m.text);
}
