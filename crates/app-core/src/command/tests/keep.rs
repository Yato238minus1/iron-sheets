use super::*;

fn run(state: &mut AppState, cmd: Command) {
    let _ = execute(state, &mut TestPlatform, cmd);
}

fn two_notes(autosave: bool) -> (tempfile::TempDir, AppState, [PathBuf; 2]) {
    let (d, mut state) = crate::test_support::state_with(&[("a.md", "one"), ("b.md", "two")]);
    state.config.autosave = autosave;
    let ab = ["a.md", "b.md"].map(|n| state.vault_path(n));
    open_and_wait(&mut state, &ab[0]);
    (d, state, ab)
}

fn typed(state: &mut AppState, p: &Path, text: &str) {
    assert!(state.docs.get_mut(p).unwrap().apply_edit(0..0, text));
}

fn delete_outside(state: &mut AppState, p: &Path) {
    std::fs::remove_file(p).unwrap();
    state.docs.verify(p);
    wait_reloads(state);
    assert!(state.docs.get(p).unwrap().deleted);
    while let Some(wait) = tell_stuck(state) {
        std::thread::sleep(wait);
    }
}

#[test]
fn a_note_left_while_unsaved_leaves_the_memory_once_it_is_written() {
    for autosave in [true, false] {
        let (_d, mut state, [a, b]) = two_notes(autosave);
        typed(&mut state, &a, "new ");
        if autosave {
            open_and_wait(&mut state, &b);
        } else {
            state.tabs.tabs[0].path.clone_from(&b);
            release_doc(&mut state.core_mut(), &a);
            assert!(state.docs.get(&a).is_some_and(crate::docs::Doc::is_dirty));
            run(&mut state, Command::SaveAll);
        }
        wait_saves(&mut state, &a);
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "new one");
        assert!(state.docs.get(&a).is_none(), "autosave {autosave}");
        open_and_wait(&mut state, &a);
        assert_eq!(doc_text(&state, &a), "new one");
    }
}

#[test]
fn a_note_that_is_opened_again_before_its_write_ends_stays() {
    let (_d, mut state, [a, b]) = two_notes(true);
    typed(&mut state, &a, "new ");
    open_and_wait(&mut state, &b);
    run(&mut state, Command::HistoryBack);
    assert_eq!(state.tabs.active_path(), Some(a.as_path()));
    wait_saves(&mut state, &a);
    assert_eq!(doc_text(&state, &a), "new one");
}

#[test]
fn closing_a_note_whose_file_was_deleted_asks_and_saves_it_again() {
    let (_d, mut state, [a, _]) = two_notes(true);
    delete_outside(&mut state, &a);
    run(&mut state, Command::CloseActiveTab);
    let Some(Dialog::Unsaved { message, save, .. }) = state.dialogs.current.take() else {
        panic!("the only copy is not dropped without a question");
    };
    assert!(message.contains("a.md") && message.contains("deleted"));
    state.commands.extend(save);
    run_queued(&mut state);
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "one");
    assert!(!state.tabs.is_open(&a));
}

fn question(state: &mut AppState) -> Option<(String, Vec<Command>, Vec<Command>)> {
    match state.dialogs.current.take() {
        Some(Dialog::Unsaved {
            message,
            save,
            discard,
        }) => Some((message, save, discard)),
        _ => None,
    }
}

fn answer(state: &mut AppState, commands: Vec<Command>) {
    for c in commands {
        run(state, c);
    }
    frames(state, |s| {
        !s.docs.any_saving() && s.commands.is_empty() && s.after_saves.is_empty()
    });
}

#[test]
fn a_deleted_note_is_kept_when_its_tab_shows_another_and_named_at_quit() {
    let (_d, mut state, [a, b]) = two_notes(true);
    delete_outside(&mut state, &a);
    open_and_wait(&mut state, &b);
    poll_saves(&mut state);
    assert!(state.dialogs.current.is_none(), "kept, so nothing to ask");
    run(&mut state, Command::HistoryBack);
    assert_eq!(state.tabs.active_path(), Some(a.as_path()));
    assert_eq!(doc_text(&state, &a), "one");
    run(&mut state, Command::HistoryForward);
    run(&mut state, Command::Quit);
    run_queued(&mut state);
    assert!(!state.quit_ok);
    let (message, save, _) = question(&mut state).expect("asks");
    assert!(message.contains("Deleted on disk; \"Save\" writes them again:\na.md"));
    answer(&mut state, save);
    frames(&mut state, |s| s.quit_ok);
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "one");
}

#[test]
fn quitting_right_after_the_deletion_asks_and_a_file_that_is_back_asks_nothing() {
    for back in [false, true] {
        let (_d, mut state, [a, _]) = two_notes(true);
        std::fs::remove_file(&a).unwrap();
        state.docs.get_mut(&a).unwrap().deleted = true;
        if back {
            std::fs::write(&a, "one").unwrap();
        }
        run(&mut state, Command::Quit);
        run_queued(&mut state);
        assert_eq!(state.quit_ok, back);
        assert_eq!(question(&mut state).is_none(), back);
    }
}

#[test]
fn switching_and_deleting_a_workspace_ask_once_for_deleted_notes_and_write_them() {
    for cmd in [
        Command::SwitchWorkspace("Default".into()),
        Command::DeleteWorkspaceConfirmed("test".into()),
    ] {
        let (_d, mut state, [a, _]) = two_notes(true);
        delete_outside(&mut state, &a);
        run(&mut state, cmd);
        assert_eq!(state.workspace.name, "test");
        let (message, save, _) = question(&mut state).expect("asks");
        assert!(message.contains("writes them again:\na.md"), "{message}");
        answer(&mut state, save);
        assert!(question(&mut state).is_none(), "one question");
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "one");
        assert_eq!(state.workspace.name, "Default");
    }
}

#[test]
fn a_deleted_note_whose_save_failed_or_that_had_a_conflict_is_still_asked_about() {
    for conflict in [false, true] {
        for cmd in [Command::Quit, Command::SwitchWorkspace("Default".into())] {
            let (_d, mut state, [a, _]) = two_notes(true);
            delete_outside(&mut state, &a);
            let doc = state.docs.get_mut(&a).unwrap();
            match conflict {
                true => doc.external_change = true,
                false => doc.save_error = Some("no folder".into()),
            }
            assert!(!doc.is_dirty(), "typed text was undone");
            run(&mut state, cmd);
            run_queued(&mut state);
            assert!(!state.quit_ok && state.workspace.name == "test");
            let (message, _, _) = question(&mut state).expect("asks");
            assert!(message.contains("writes them again:\na.md"), "{message}");
        }
    }
}

#[test]
fn save_all_and_duplicate_leave_a_deleted_note_deleted() {
    let (_d, mut state, [a, b]) = two_notes(true);
    delete_outside(&mut state, &a);
    state.docs.open(&b).unwrap();
    typed(&mut state, &b, "new ");
    run(&mut state, Command::SaveAll);
    wait_saves(&mut state, &b);
    assert_eq!(std::fs::read_to_string(&b).unwrap(), "new two");
    assert!(!a.exists(), "nobody named it");
    run(&mut state, Command::Duplicate(a.clone()));
    frames(&mut state, |s| !s.has_pending_copies());
    assert!(!a.exists(), "a copy does not bring the original back");
}

#[test]
fn close_all_asks_once_for_all_deleted_notes() {
    for (keep, one_stays) in [(true, false), (false, false), (true, true)] {
        let (_d, mut state, ab) = two_notes(true);
        let new_tab = Command::OpenPath {
            path: ab[1].clone(),
            new_tab: true,
            line: None,
        };
        state.docs.open(&ab[1]).unwrap();
        run(&mut state, new_tab);
        for p in &ab {
            delete_outside(&mut state, p);
        }
        run(
            &mut state,
            if one_stays {
                Command::CloseOtherTabs(0)
            } else {
                Command::CloseAllTabs
            },
        );
        let (message, save, discard) = question(&mut state).expect("asks");
        assert_eq!(message.contains("a.md"), !one_stays, "{message}");
        assert!(message.contains("b.md"), "{message}");
        answer(&mut state, if keep { save } else { discard });
        assert!(question(&mut state).is_none(), "one question for all");
        assert_eq!(ab[1].exists(), keep);
        assert_eq!(ab[0].exists(), keep && !one_stays);
        assert_eq!(state.tabs.is_open(&ab[0]), one_stays);
        assert!(!state.tabs.is_open(&ab[1]));
        assert_eq!(state.docs.len(), usize::from(one_stays));
    }
}

#[test]
fn a_deleted_note_no_tab_shows_blocks_no_name() {
    for way in ["rename", "save as", "outside", "new"] {
        let (_d, mut state, [a, b]) = two_notes(true);
        delete_outside(&mut state, &a);
        state.indexer.file_changed(a.clone());
        assert!(state.indexer.wait_idle(std::time::Duration::from_secs(20)));
        open_and_wait(&mut state, &b);
        assert!(state.docs.get(&a).is_some());
        match way {
            "rename" => {
                let rename = Command::Move {
                    from: b,
                    to: a.clone(),
                    links: Some(false),
                    dnd: false,
                    over: crate::sidebar::moves::Over::No,
                };
                run(&mut state, rename);
            }
            "save as" => {
                let to = Command::SaveAsTo {
                    from: b,
                    to: a.clone(),
                    after: AfterSave::Nothing,
                };
                run(&mut state, to);
            }
            "outside" => {
                std::fs::rename(&b, &a).unwrap();
                let removed = iron_sheets_core::watch::FsEvent::Removed(b);
                let changed = iron_sheets_core::watch::FsEvent::Changed(a.clone());
                crate::change_history::on_fs(&mut state, &[removed, changed]);
                let t = std::time::Instant::now();
                while !state.tabs.is_open(&a) && t.elapsed().as_secs() < 5 {
                    crate::change_history::poll(&mut state);
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
            }
            _ => {
                std::fs::write(&a, "two").unwrap();
                open_and_wait(&mut state, &a);
            }
        }
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "two", "{way}");
        assert_eq!(state.tabs.active_path(), Some(a.as_path()), "{way}");
        assert_eq!(doc_text(&state, &a), "two", "{way}");
    }
}

#[test]
fn a_deleted_note_whose_file_comes_back_is_an_ordinary_note_again() {
    for text in ["one", "from another branch"] {
        let (_d, mut state, [a, _]) = two_notes(true);
        delete_outside(&mut state, &a);
        std::fs::write(&a, text).unwrap();
        state.docs.verify(&a);
        wait_reloads(&mut state);
        let d = state.docs.get(&a).unwrap();
        assert!(!d.is_dirty() && !d.is_stuck(), "{text}");
        assert_eq!(d.text, text);
    }
}

#[test]
fn a_change_outside_that_is_taken_back_ends_the_conflict() {
    let (_d, mut state, [a, _]) = two_notes(true);
    typed(&mut state, &a, "mine ");
    for (text, conflict) in [("theirs", true), ("one", false)] {
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&a, text).unwrap();
        state.docs.verify(&a);
        wait_reloads(&mut state);
        assert_eq!(state.docs.get(&a).unwrap().external_change, conflict);
    }
}

#[test]
fn an_untitled_note_no_tab_shows_is_not_dropped_at_quit() {
    let (_d, mut state) = crate::test_support::state_with(&[]);
    (state.config.autosave, state.config.restore_session) = (false, false);
    state.tabs.ensure_one();
    assert!(state.start_untitled("draft"));
    let p = state.tabs.active_path().unwrap().to_path_buf();
    run(&mut state, Command::HistoryBack);
    assert!(!state.tabs.is_open(&p));
    run(&mut state, Command::Quit);
    run_queued(&mut state);
    let asked = state.dialogs.current.is_some();
    let kept = std::fs::read_to_string(&p).is_ok_and(|t| t == "draft");
    assert!(asked || kept);
}

#[test]
fn a_new_untitled_note_never_starts_in_the_text_of_a_hidden_one() {
    let (_d, mut state) = crate::test_support::state_with(&[]);
    state.config.autosave = false;
    state.tabs.ensure_one();
    assert!(state.start_untitled("draft"));
    let p = state.tabs.active_path().unwrap().to_path_buf();
    run(&mut state, Command::HistoryBack);
    crate::instances::sync_claims(&mut state.core_mut());
    assert!(state.start_untitled("new"));
    let new = state.tabs.active_path().unwrap().to_path_buf();
    assert_eq!(doc_text(&state, &new), "new");
    assert_eq!(doc_text(&state, &p), "draft");
}

#[test]
fn an_untitled_note_whose_file_vanished_is_written_again() {
    let (_d, mut state) = crate::test_support::state_with(&[]);
    assert!(state.start_untitled("draft"));
    let p = state.tabs.active_path().unwrap().to_path_buf();
    save_path(&mut state, &p, false);
    std::fs::remove_file(&p).unwrap();
    state.docs.verify(&p);
    wait_reloads(&mut state);
    save_all_async(&mut state);
    wait_saves(&mut state, &p);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "draft");
}

#[test]
fn a_picture_renamed_to_a_note_is_not_shown_empty_and_overwritten() {
    let (_d, mut state) = crate::test_support::state_with(&[]);
    let (pic, note) = (state.vault_path("a.png"), state.vault_path("a.md"));
    std::fs::write(&pic, "a note with a wrong name").unwrap();
    open_and_wait(&mut state, &pic);
    let rename = Command::Move {
        from: pic,
        to: note.clone(),
        links: Some(false),
        dnd: false,
        over: crate::sidebar::moves::Over::No,
    };
    run(&mut state, rename);
    assert!(note.exists());
    open_and_wait(&mut state, &note);
    assert_eq!(doc_text(&state, &note), "a note with a wrong name");
}

#[test]
fn unsaved_text_of_a_note_renamed_to_a_picture_is_still_written() {
    let (_d, mut state, [a, _]) = two_notes(true);
    typed(&mut state, &a, "new ");
    let pic = state.vault_path("a.png");
    let rename = Command::Move {
        from: a,
        to: pic.clone(),
        links: Some(false),
        dnd: false,
        over: crate::sidebar::moves::Over::No,
    };
    run(&mut state, rename);
    save_all_async(&mut state);
    wait_saves(&mut state, &pic);
    assert_eq!(std::fs::read_to_string(&pic).unwrap(), "new one");
    assert!(state.docs.dirty_paths().is_empty());
}

#[test]
fn save_all_writes_in_the_background_and_a_failure_is_still_told() {
    let (_d, mut state, [a, _b]) = two_notes(false);
    typed(&mut state, &a, "new ");
    std::fs::write(&a, "theirs").unwrap();
    run(&mut state, Command::SaveAll);
    assert!(state.docs.any_saving());
    wait_saves(&mut state, &a);
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "theirs");
    assert!(state.docs.get(&a).unwrap().is_dirty());
    assert!(state.status.msgs.iter().any(|m| m.error));
}

#[test]
fn closing_one_copy_of_an_unsaved_note_closes_that_copy_without_a_question() {
    for others in [false, true] {
        let (_d, mut state, [a, b]) = two_notes(false);
        for p in [&b, &a] {
            let view = state.tabs.tabs[0].view;
            state.tabs.push_tab(p.clone(), view, true);
        }
        assert_eq!(state.tabs.tabs.len(), 3);
        typed(&mut state, &a, "new ");
        if others {
            super::super::tabs::close_tabs(&mut state.core_mut(), |j| j == 2);
        } else {
            let _ = execute(&mut state, &mut TestPlatform, Command::CloseTab(2));
        }
        assert!(state.dialogs.current.is_none(), "others: {others}");
        let open: Vec<_> = state.tabs.tabs.iter().map(|t| t.path.clone()).collect();
        assert_eq!(open, [a.clone(), b], "others: {others}");
        assert!(state.docs.get(&a).unwrap().is_dirty());
        let _ = execute(&mut state, &mut TestPlatform, Command::CloseTab(0));
        assert!(state.dialogs.current.is_some(), "the last copy asks");
    }
}
