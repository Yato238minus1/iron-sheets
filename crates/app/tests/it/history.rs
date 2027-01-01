use crate::common::*;
use egui::Key;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::state::{AppState, SidebarView};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn wait(h: &mut H, what: &str, done: impl Fn(&mut AppState) -> bool) {
    let t0 = Instant::now();
    while !done(st(h)) {
        assert!(t0.elapsed() < Duration::from_secs(10), "timed out: {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    settle(h);
}

fn open(fx: &Fx, name: &str) -> (H, PathBuf) {
    let path = fx.notes().join(name);
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h).commands.push(Command::OpenPath {
        path: path.clone(),
        new_tab: false,
        line: None,
    });
    wait(&mut h, "note open", |s| s.docs.get(&path).is_some());
    wait(&mut h, "undo history loaded", |s| {
        s.docs.undo_loads_pending() == 0
    });
    (h, path)
}

fn edit(h: &mut H, path: &Path, range: std::ops::Range<usize>, insert: &str) {
    st(h).commands.push(Command::ApplyEdit {
        path: path.to_path_buf(),
        range,
        insert: insert.into(),
        select: None,
    });
    settle(h);
}

fn text(h: &mut H, p: &Path) -> String {
    st(h).docs.get(p).expect("doc").text.clone()
}

fn show_history(h: &mut H) {
    st(h)
        .commands
        .push(Command::SetSidebarView(SidebarView::History));
    settle(h);
}

fn row(h: &H, f: impl Fn(&str) -> bool) -> bool {
    h.query_all_by(|n| n.label().is_some_and(|l| f(&l)))
        .next()
        .is_some()
}

#[test]
fn timeline_lists_steps_and_undoes_an_earlier_one_keeping_later_edits() {
    let fx = Fx::new();
    std::fs::write(fx.notes().join("H.md"), "one\ntwo\nthree\n").unwrap();
    let (mut h, p) = open(&fx, "H.md");
    edit(&mut h, &p, 0..3, "ONE");
    edit(&mut h, &p, 8..13, "THREE");
    edit(&mut h, &p, 4..4, "2:");
    assert_eq!(text(&mut h, &p), "ONE\n2:two\nTHREE\n");
    show_history(&mut h);
    assert!(h.query_by_label_contains("History of H.md").is_some());
    assert!(row(&h, |l| l == "Now: the current text"));
    shot(&mut h, "history_timeline");
    h.get_by_label_contains("-\"one\"").click();
    let t0 = Instant::now();
    while h.query_by_label("- one").is_none() {
        assert!(t0.elapsed() < Duration::from_secs(10), "diff rebuilt");
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(h.query_by_label("- one").is_some(), "removed line shown");
    assert!(h.query_by_label("+ ONE").is_some(), "added line shown");
    shot(&mut h, "history_step_diff");
    h.get_by_label("Undo this step").click();
    let q = p.clone();
    wait(&mut h, "planned and applied", move |s| {
        s.docs.get(&q).is_some_and(|d| d.text.starts_with("one"))
    });
    assert_eq!(text(&mut h, &p), "one\n2:two\nTHREE\n", "later edits stay");
    assert!(row(&h, |l| l.contains("Undo of an earlier step")
        && l.contains("+3 -3")));
}

#[test]
fn a_dependent_later_step_asks_before_undoing_both_and_delete_key_runs_it() {
    let fx = Fx::new();
    std::fs::write(fx.notes().join("D.md"), "abc").unwrap();
    let (mut h, p) = open(&fx, "D.md");
    edit(&mut h, &p, 3..3, " hello");
    edit(&mut h, &p, 4..9, "HELLO");
    show_history(&mut h);
    st(&mut h).focus_sidebar = true;
    settle(&mut h);
    for _ in 0..3 {
        h.key_press(Key::ArrowDown);
        h.step();
    }
    h.key_press(Key::Delete);
    settle(&mut h);
    wait(&mut h, "planned", |s| s.dialogs.current.is_some());
    assert!(
        h.query_by_label_contains("Later edits (1) changed the same text")
            .is_some(),
        "confirmation for the dependent step"
    );
    shot(&mut h, "history_conflict_dialog");
    assert_eq!(
        text(&mut h, &p),
        "abc HELLO",
        "nothing applied before the answer"
    );
    h.get_by_label("Undo all of them").click();
    settle(&mut h);
    let q = p.clone();
    wait(&mut h, "planned and applied", move |s| {
        s.docs.get(&q).is_some_and(|d| d.text == "abc")
    });
}

#[test]
fn undo_history_survives_a_restart() {
    let fx = Fx::new();
    std::fs::write(fx.notes().join("R.md"), "start\n").unwrap();
    {
        let (mut h, p) = open(&fx, "R.md");
        edit(&mut h, &p, 5..5, " one");
        edit(&mut h, &p, 9..9, " two");
        st(&mut h).commands.push(Command::Save);
        wait(&mut h, "saved", |s| {
            !s.docs.get(&p).is_some_and(iron_sheets::docs::Doc::is_dirty)
        });
        wait(&mut h, "save finished", |s| !s.docs.is_saving(&p));
    }
    let (mut h, p) = open(&fx, "R.md");
    assert_eq!(text(&mut h, &p), "start one two\n");
    show_history(&mut h);
    assert_eq!(h.query_all_by_label_contains("+4 -0").count(), 2);
    shot(&mut h, "history_after_restart");
    st(&mut h).focus_editor = true;
    settle(&mut h);
    let d = st(&mut h).docs.get_mut(&p).expect("doc");
    d.undo().expect("undo after restart");
    d.undo().expect("undo after restart");
    assert_eq!(d.text, "start\n");
}

#[test]
fn files_view_lists_a_rename_and_enter_renames_it_back() {
    let fx = Fx::new();
    let (a, b) = (fx.notes().join("Old.md"), fx.notes().join("New.md"));
    std::fs::write(&a, "x").unwrap();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h).commands.push(Command::Move {
        from: a.clone(),
        to: b.clone(),
        links: Some(false),
        dnd: false,
        over: iron_sheets::core::sidebar::moves::Over::No,
    });
    wait(&mut h, "renamed", |_| b.exists());
    show_history(&mut h);
    h.get_by_label("File changes").click();
    wait(&mut h, "journal loaded", |s| {
        s.journal.state == iron_sheets_app_core::change_history::LoadState::Ready
    });
    assert!(
        h.query_by_label_contains("· Renamed Old.md to New.md")
            .is_some()
    );
    shot(&mut h, "history_files");
    st(&mut h).focus_sidebar = true;
    settle(&mut h);
    h.key_press(Key::ArrowDown);
    h.step();
    h.key_press(Key::Enter);
    wait(&mut h, "renamed back", |_| a.exists() && !b.exists());
}

#[test]
fn a_journal_read_error_is_shown_with_retry_and_not_retried_every_frame() {
    let fx = Fx::new();
    let hist = fx.dirs().cache.join("history");
    std::fs::create_dir_all(hist.join("journal")).unwrap();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    show_history(&mut h);
    h.get_by_label("File changes").click();
    wait(&mut h, "load failed", |s| {
        matches!(
            s.journal.state,
            iron_sheets_app_core::change_history::LoadState::Failed(_)
        )
    });
    for _ in 0..5 {
        h.step();
    }
    assert!(
        matches!(
            st(&mut h).journal.state,
            iron_sheets_app_core::change_history::LoadState::Failed(_)
        ),
        "stays failed: no reload loop"
    );
    assert!(
        h.query_by_label_contains("Cannot read the file history")
            .is_some()
    );
    shot(&mut h, "history_files_failed");
    std::fs::remove_dir(hist.join("journal")).unwrap();
    h.get_by_label("Retry").click();
    wait(&mut h, "loaded after retry", |s| {
        s.journal.state == iron_sheets_app_core::change_history::LoadState::Ready
    });
    assert!(
        h.query_by_label_contains("No file changes recorded yet")
            .is_some()
    );
}

#[test]
fn the_end_key_shows_the_oldest_step_of_a_long_history() {
    let fx = Fx::new();
    std::fs::write(fx.notes().join("H.md"), "x\n").unwrap();
    let (mut h, p) = open(&fx, "H.md");
    edit(&mut h, &p, 0..0, "the first and longest step\n");
    for _ in 0..80 {
        edit(&mut h, &p, 0..0, "step\n");
    }
    show_history(&mut h);
    st(&mut h).focus_sidebar = true;
    settle(&mut h);
    assert!(!row(&h, |l| l.contains("+27 -0")), "a long list");
    h.key_press(Key::End);
    settle(&mut h);
    let last = h.get_by_label_contains("+27 -0").rect();
    assert!(h.ctx.content_rect().contains_rect(last), "{last}");
}

#[test]
fn the_selected_file_change_stays_selected_when_another_is_added() {
    use iron_sheets_app_core::change_history::FileEvent;
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let record = |h: &mut H, name: &str| {
        let waker = st(h).waker.clone();
        let event = FileEvent::Created(fx.notes().join(name));
        st(h).journal.record(event, &waker);
    };
    show_history(&mut h);
    h.get_by_label("File changes").click();
    wait(&mut h, "journal loaded", |s| {
        s.journal.state == iron_sheets_app_core::change_history::LoadState::Ready
    });
    record(&mut h, "Ideas.md");
    wait(&mut h, "one entry", |s| s.journal.entries().len() == 1);
    st(&mut h).focus_sidebar = true;
    settle(&mut h);
    h.key_press(Key::ArrowDown);
    settle(&mut h);
    record(&mut h, "Math.md");
    wait(&mut h, "two entries", |s| s.journal.entries().len() == 2);
    settle(&mut h);
    h.key_press(Key::Enter);
    wait(&mut h, "a note opens", |s| {
        s.active_path().is_some_and(|p| p.ends_with("Ideas.md"))
    });
}
