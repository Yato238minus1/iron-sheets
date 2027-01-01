use super::*;
use crate::editor::selection::{Sel, Selections};
use crate::test_support::{activate_tab, state_with};
use std::time::{Duration, Instant};

const NOTE: &str = "intro\nmove me\noutro\n";

fn open(files: &[(&str, &str)], select: &str) -> (tempfile::TempDir, AppState) {
    let (d, mut st) = state_with(files);
    activate_tab(&mut st, "a.md");
    let p = st.vault_path("a.md");
    let text = st.docs.open(&p).expect("open").text.clone();
    let at = text.find(select).expect("selection");
    let tab = st.tabs.active_tab_mut().expect("tab");
    tab.set_sel(Selections::single(at..at + select.len()));
    (d, st)
}

fn run(st: &mut AppState, c: Command) {
    let _ = execute(st, &mut TestPlatform, c);
}

fn text(st: &AppState) -> &str {
    &st.docs.get(&st.vault_path("a.md")).expect("doc").text
}

fn message(st: &AppState) -> String {
    st.status
        .current()
        .map(|m| m.text.clone())
        .unwrap_or_default()
}

fn finish(st: &mut AppState, done: impl Fn(&AppState) -> bool) {
    let start = Instant::now();
    while !done(st) {
        poll_note_jobs(st);
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "the background job did not report: {:?}",
            message(st)
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn submit(st: &mut AppState, name: &str) {
    run(st, Command::ExtractSelection);
    let Some(Dialog::Prompt { action, .. }) = st.dialogs.current.take() else {
        panic!("no prompt: {}", message(st));
    };
    run(st, Command::PromptSubmit(action, name.into()));
}

fn undo(st: &mut AppState) {
    let p = st.vault_path("a.md");
    st.docs.get_mut(&p).expect("doc").undo();
}

#[test]
fn extract_writes_the_note_then_links_it_and_one_undo_restores_the_text() {
    let (_d, mut st) = open(&[("a.md", NOTE)], "move me");
    submit(&mut st, "Moved");
    assert_eq!(
        text(&st),
        NOTE,
        "nothing is removed before the file is there"
    );
    finish(&mut st, |s| !message(s).is_empty());
    let made = std::fs::read_to_string(st.vault_path("Moved.md")).expect("new note");
    assert_eq!(made, "move me");
    assert_eq!(text(&st), "intro\n[[Moved]]\noutro\n");
    undo(&mut st);
    assert_eq!(text(&st), NOTE);
}

#[test]
fn extract_never_overwrites_and_links_the_note_it_made() {
    let (_d, mut st) = open(&[("a.md", NOTE), ("Moved.md", "mine")], "move me");
    submit(&mut st, "Moved.md");
    finish(&mut st, |s| text(s) != NOTE);
    assert_eq!(
        std::fs::read_to_string(st.vault_path("Moved.md")).expect("old"),
        "mine"
    );
    let new = std::fs::read_to_string(st.vault_path("Moved 1.md")).expect("numbered");
    assert_eq!(new, "move me");
    assert_eq!(text(&st), "intro\n[[Moved 1]]\noutro\n");
}

#[test]
fn an_ambiguous_name_links_to_the_new_note() {
    let files = [("a.md", NOTE), ("sub/Moved.md", "other")];
    let (_d, mut st) = open(&files, "move me");
    assert!(st.indexer.wait_idle(Duration::from_secs(60)));
    submit(&mut st, "Moved");
    finish(&mut st, |s| text(s) != NOTE);
    let link = text(&st)
        .split_once("[[")
        .and_then(|(_, r)| r.split_once("]]"))
        .expect("a link")
        .0
        .to_string();
    assert!(st.indexer.wait_idle(Duration::from_secs(60)));
    let from = st.vault_path("a.md");
    let found = st.indexer.index().read().resolve_file(&link, Some(&from));
    assert_eq!(found, Some(st.vault_path("Moved.md")), "[[{link}]]");
}

#[test]
fn a_failed_write_leaves_the_source_and_says_why() {
    let (_d, mut st) = open(&[("a.md", NOTE)], "move me");
    run(&mut st, Command::ExtractSelection);
    let Some(Dialog::Prompt { mut action, .. }) = st.dialogs.current.take() else {
        panic!("no prompt");
    };
    if let PromptAction::Extract { dir, .. } = &mut action {
        *dir = dir.join("gone");
    }
    run(&mut st, Command::PromptSubmit(action, "Moved".into()));
    finish(&mut st, |s| !message(s).is_empty());
    assert!(
        message(&st).starts_with("Cannot create note: "),
        "{}",
        message(&st)
    );
    assert_eq!(text(&st), NOTE);
}

#[test]
fn a_source_changed_or_closed_meanwhile_is_not_replaced() {
    for close in [false, true] {
        let (_d, mut st) = open(&[("a.md", NOTE)], "move me");
        submit(&mut st, "Moved");
        let p = st.vault_path("a.md");
        if close {
            st.tabs.tabs.clear();
            st.tabs.active = None;
        } else {
            st.docs.get_mut(&p).expect("doc").apply_edit(8..9, "X");
        }
        let before = text(&st).to_string();
        finish(&mut st, |s| !message(s).is_empty());
        assert!(
            message(&st).contains("was created, but the selection was not replaced"),
            "{}",
            message(&st)
        );
        assert_eq!(text(&st), before);
        assert!(st.vault_path("Moved.md").is_file());
    }
}

#[test]
fn text_typed_elsewhere_meanwhile_moves_the_replaced_range_along() {
    let (_d, mut st) = open(&[("a.md", NOTE)], "move me");
    submit(&mut st, "Moved");
    let p = st.vault_path("a.md");
    st.docs.get_mut(&p).expect("doc").apply_edit(0..0, "new ");
    finish(&mut st, |s| text(s).contains("[["));
    assert_eq!(text(&st), "new intro\n[[Moved]]\noutro\n");
}

#[test]
fn extract_needs_exactly_one_selection_in_a_writable_note() {
    let (_d, mut st) = open(&[("a.md", NOTE)], "");
    run(&mut st, Command::ExtractSelection);
    assert_eq!(message(&st), "Select the text to extract first");
    assert!(st.dialogs.current.is_none());

    let tab = st.tabs.active_tab_mut().expect("tab");
    tab.set_sel(Selections::new(vec![Sel::new(0, 2), Sel::new(6, 8)], 0));
    run(&mut st, Command::ExtractSelection);
    assert_eq!(message(&st), "Extract needs one selection, not several");
    assert!(st.dialogs.current.is_none());

    let p = st.vault_path("a.md");
    st.docs.get_mut(&p).expect("doc").read_only = true;
    st.tabs
        .active_tab_mut()
        .expect("tab")
        .set_sel(Selections::single(0..5));
    run(&mut st, Command::ExtractSelection);
    assert_eq!(message(&st), "This note is read-only");
    assert!(st.dialogs.current.is_none());
}

#[test]
fn a_name_that_cannot_be_linked_is_refused() {
    for name in ["a#b", "x]]", "n^1", "draft.typ", "a/b"] {
        assert!(link_name_problem(name).is_some(), "{name}");
    }
    for name in ["Moved", "Moved.md", "Release 1.2", ""] {
        assert!(link_name_problem(name).is_none(), "{name}");
    }
    let (_d, mut st) = open(&[("a.md", NOTE)], "move me");
    submit(&mut st, "a#b");
    assert!(
        message(&st).starts_with("Cannot create note: "),
        "{}",
        message(&st)
    );
    assert_eq!(text(&st), NOTE);
    assert!(!st.vault_path("a#b.md").exists());
}

#[cfg(feature = "calendar")]
mod template {
    use super::*;

    const TPL: &str = "\u{feff}# {{title}}\r\n{{date}}\r\n";

    fn pick(st: &mut AppState) {
        let tpl = st.vault_path("Templates/t.md");
        run(st, Command::InsertTemplateFile(tpl));
    }

    #[test]
    fn a_template_replaces_the_selection_as_one_undo_step() {
        let files = [("a.md", NOTE), ("Templates/t.md", TPL)];
        let (_d, mut st) = open(&files, "move me");
        pick(&mut st);
        finish(&mut st, |s| text(s) != NOTE);
        let today = crate::calendar::Ymd::today();
        let day = format!("{:04}-{:02}-{:02}", today.y, today.m, today.d);
        assert_eq!(text(&st), format!("intro\n# a\n{day}\n\noutro\n"));
        undo(&mut st);
        assert_eq!(text(&st), NOTE);
    }

    #[test]
    fn a_template_is_not_inserted_into_a_note_that_moved_on() {
        let files = [("a.md", NOTE), ("Templates/t.md", TPL)];
        for case in ["edited", "caret", "closed", "other tab", "read-only"] {
            let (_d, mut st) = open(&files, "move me");
            pick(&mut st);
            let p = st.vault_path("a.md");
            match case {
                "edited" => {
                    st.docs.get_mut(&p).expect("doc").apply_edit(0..0, "x");
                }
                "caret" => {
                    let tab = st.tabs.active_tab_mut().expect("tab");
                    tab.set_sel(Selections::caret(0));
                }
                "closed" => {
                    st.tabs.tabs.clear();
                    st.tabs.active = None;
                }
                "other tab" => activate_tab(&mut st, "a.md"),
                _ => st.docs.get_mut(&p).expect("doc").read_only = true,
            }
            let before = text(&st).to_string();
            finish(&mut st, |s| !message(s).is_empty() || text(s) != before);
            assert_eq!(
                message(&st),
                "Template not inserted: the note changed or was closed meanwhile",
                "{case}"
            );
            assert_eq!(text(&st), before, "{case}");
        }
    }

    #[test]
    fn a_template_that_cannot_be_read_is_reported_and_nothing_changes() {
        let big = "x".repeat((1 << 20) + 1);
        for (content, want) in [
            (None, "Template: "),
            (Some(big.as_str()), "Template: larger than 1 MiB"),
            (Some(""), "Template: the file is empty"),
            (Some("a\0b"), "Template: not a text file"),
        ] {
            let mut files = vec![("a.md", NOTE)];
            if let Some(c) = content {
                files.push(("Templates/t.md", c));
            }
            let (_d, mut st) = open(&files, "move me");
            pick(&mut st);
            finish(&mut st, |s| !message(s).is_empty());
            assert!(message(&st).starts_with(want), "{}", message(&st));
            assert_eq!(text(&st), NOTE);
        }
    }

    #[test]
    fn the_picker_lists_the_folder_of_the_daily_template() {
        let files = [
            ("a.md", NOTE),
            ("Templates/Meeting.md", "m"),
            ("Templates/deep/No.md", "n"),
            ("t/Day.md", "d"),
            ("t/Week.md", "w"),
        ];
        for (daily, want) in [
            ("", vec!["Meeting"]),
            ("t/Day.md", vec!["Day", "Week"]),
            ("none/x.md", vec![]),
        ] {
            let (_d, mut st) = open(&files, "move me");
            st.config.daily_template = daily.into();
            run(&mut st, Command::InsertTemplate);
            let mut palette = std::mem::take(&mut st.palette);
            palette.refresh(&st);
            let names: Vec<_> = palette.rows().iter().map(|r| r.name.clone()).collect();
            assert_eq!(names, want, "{daily}");
            let empty = palette.status().is_some_and(|s| s.contains("none"));
            assert_eq!(empty, want.is_empty(), "{daily}: {:?}", palette.status());
        }
    }
}
