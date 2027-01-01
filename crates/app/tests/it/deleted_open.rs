use crate::common::*;
use egui_kittest::kittest::Queryable;
use std::time::Duration;

fn click_label(h: &mut egui_kittest::Harness<'static, Slot>, label: &str) {
    h.get_all_by_label(label)
        .next()
        .expect("label present")
        .click();
    settle(h);
}

fn steps(
    h: &mut egui_kittest::Harness<'static, Slot>,
    mut until: impl FnMut(&mut egui_kittest::Harness<'static, Slot>) -> bool,
) -> bool {
    for _ in wait_frames() {
        std::thread::sleep(Duration::from_millis(50));
        h.step();
        if until(h) {
            return true;
        }
    }
    false
}

#[test]
fn deleted_open_note_shows_cue_and_is_not_recreated_until_save_again() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    click_label(&mut h, "Welcome.md");
    let path = fx.notes().join("Welcome.md");
    std::fs::remove_file(&path).expect("remove");
    let p = path.clone();
    assert!(
        steps(&mut h, |h| h
            .state_mut()
            .app()
            .state
            .docs
            .get(&p)
            .is_some_and(|d| d.deleted)),
        "deletion noticed"
    );
    h.step();
    h.get_by_label("Deleted on disk");
    h.state_mut()
        .app()
        .state
        .docs
        .get_mut(&path)
        .expect("doc")
        .apply_edit(0..0, "typed ");
    for _ in 0..8 {
        std::thread::sleep(Duration::from_millis(60));
        h.step();
    }
    assert!(!path.exists(), "autosave must not recreate a deleted file");
    let s = shot(&mut h, "deleted_open");
    eprintln!("screenshot {}", s.display());
    h.get_by_label("Save again").click();
    let p = path.clone();
    assert!(steps(&mut h, |_| p.exists()), "Save again writes the file");
    assert!(
        std::fs::read_to_string(&path)
            .expect("read")
            .starts_with("typed ")
    );
    assert!(
        steps(&mut h, |h| h
            .state_mut()
            .app()
            .state
            .docs
            .get(&path)
            .is_some_and(|d| !d.deleted)),
        "the save result clears the deleted cue"
    );
}

#[test]
fn changed_clean_note_reloads_and_keeps_the_scroll_offset() {
    let fx = Fx::new();
    let path = fx.notes().join("Long.md");
    let body = |tag: &str| {
        (0..400)
            .map(|i| format!("line {i} {tag}\n"))
            .collect::<String>()
    };
    std::fs::write(&path, body("a")).expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(20));
    h.state_mut()
        .app()
        .state
        .commands
        .push(iron_sheets::command::Command::OpenPath {
            path: path.clone(),
            new_tab: true,
            line: None,
        });
    settle(&mut h);
    h.state_mut()
        .app()
        .state
        .tabs
        .active_tab_mut()
        .expect("tab")
        .editor_scroll
        .force = Some(900.0);
    h.step();
    h.step();
    let before = h
        .state_mut()
        .app()
        .state
        .tabs
        .active_tab()
        .expect("tab")
        .editor_scroll
        .offset;
    assert!(before > 100.0, "scrolled: {before}");
    std::thread::sleep(Duration::from_millis(30));
    std::fs::write(&path, body("b")).expect("write");
    let p = path;
    assert!(
        steps(&mut h, |h| h
            .state_mut()
            .app()
            .state
            .docs
            .get(&p)
            .is_some_and(|d| d.text.contains("line 0 b"))),
        "reloaded"
    );
    h.step();
    let after = h
        .state_mut()
        .app()
        .state
        .tabs
        .active_tab()
        .expect("tab")
        .editor_scroll
        .offset;
    assert_eq!(before, after, "reload keeps the editor scroll offset");
}

fn open_deleted(fx: &Fx, rel: &str) -> (egui_kittest::Harness<'static, Slot>, std::path::PathBuf) {
    let path = fx.notes().join(rel);
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.state_mut()
        .app()
        .state
        .commands
        .push(iron_sheets::command::Command::OpenPath {
            path: path.clone(),
            new_tab: true,
            line: None,
        });
    settle(&mut h);
    std::fs::remove_file(&path).expect("remove");
    let p = path.clone();
    assert!(
        steps(&mut h, |h| h
            .state_mut()
            .app()
            .state
            .docs
            .get(&p)
            .is_some_and(|d| d.deleted)),
        "deletion noticed"
    );
    h.state_mut()
        .app()
        .state
        .docs
        .get_mut(&path)
        .expect("doc")
        .apply_edit(0..0, "typed ");
    (h, path)
}

#[test]
fn closing_a_dirty_deleted_note_asks_instead_of_recreating() {
    let fx = Fx::new();
    let (mut h, path) = open_deleted(&fx, "Welcome.md");
    h.state_mut()
        .app()
        .state
        .commands
        .push(iron_sheets::command::Command::CloseActiveTab);
    settle(&mut h);
    assert!(
        h.state_mut().app().state.dialogs.current.is_some(),
        "Unsaved dialog shown"
    );
    assert!(!path.exists(), "close must not recreate the file");
}

#[test]
fn ctrl_s_recreates_a_deleted_note_and_clears_the_cue() {
    let fx = Fx::new();
    let (mut h, path) = open_deleted(&fx, "Welcome.md");
    h.state_mut()
        .app()
        .state
        .commands
        .push(iron_sheets::command::Command::Save);
    assert!(steps(&mut h, |_| path.exists()), "file recreated");
    assert!(
        steps(&mut h, |h| !h
            .state_mut()
            .app()
            .state
            .docs
            .get(&path)
            .expect("doc")
            .deleted),
        "cue cleared"
    );
}

#[test]
fn save_again_keeps_the_cue_when_the_write_fails() {
    let fx = Fx::new();
    let (mut h, path) = open_deleted(&fx, "Projects/Plan.md");
    std::fs::remove_dir_all(fx.notes().join("Projects")).expect("remove dir");
    h.state_mut()
        .app()
        .state
        .commands
        .push(iron_sheets::command::Command::SaveAgain(path.clone()));
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(50));
        h.step();
    }
    assert!(!path.exists());
    assert!(
        h.state_mut()
            .app()
            .state
            .docs
            .get(&path)
            .expect("doc")
            .deleted,
        "cue stays after a failed write"
    );
}

#[test]
fn a_background_tab_shows_that_its_note_is_not_saved_any_more() {
    let fx = Fx::new();
    let mut opts = fx.opts(vec![fx.notes()]);
    opts.config.autosave = false;
    let mut h = harness(opts);
    let [a, b] = ["Welcome.md", "Ideas.md"].map(|n| fx.notes().join(n));
    for path in [&a, &b] {
        h.state_mut()
            .app()
            .state
            .commands
            .push(iron_sheets::command::Command::OpenPath {
                path: path.clone(),
                new_tab: true,
                line: None,
            });
        settle(&mut h);
    }
    let titles = |h: &egui_kittest::Harness<'static, Slot>| {
        [
            "Welcome.md",
            "Welcome.md (unsaved)",
            "Welcome.md, not saved any more",
        ]
        .map(|l| {
            h.query_by_role_and_label(egui::accesskit::Role::Tab, l)
                .is_some()
        })
    };
    assert_eq!(titles(&h), [true, false, false]);
    let docs = &mut h.state_mut().app().state.docs;
    docs.get_mut(&a).expect("doc").apply_edit(0..0, "mine ");
    h.step();
    assert_eq!(titles(&h), [false, true, false]);
    std::fs::write(&a, "# From the sync client\n").expect("write");
    assert!(
        steps(&mut h, |h| h
            .state_mut()
            .app()
            .state
            .docs
            .get(&a)
            .is_some_and(|d| d.external_change)),
        "the conflict is noticed"
    );
    wait_until(&mut h, "the message with Show", |h| {
        h.query_by_label("Show").is_some()
    });
    for m in &mut h.state_mut().app().state.status.msgs {
        m.until += std::time::Duration::from_secs(120);
    }
    wait_background_idle(&mut h);
    assert_eq!(titles(&h), [false, false, true]);
    let s = shot(&mut h, "not_saved_any_more");
    eprintln!("screenshot {}", s.display());
    h.get_by_label("Show").click();
    settle(&mut h);
    assert_eq!(
        h.state_mut().app().state.tabs.active_path(),
        Some(a.as_path())
    );
    h.get_by_label("Keep mine").click();
    assert!(
        steps(&mut h, |h| titles(h) == [false, true, false]),
        "solved"
    );
}

fn open_all(h: &mut egui_kittest::Harness<'static, Slot>, paths: &[&std::path::Path]) {
    for p in paths {
        let state = &mut h.state_mut().app().state;
        state
            .commands
            .push(iron_sheets::command::Command::OpenPath {
                path: p.to_path_buf(),
                new_tab: true,
                line: None,
            });
        settle(h);
    }
}

#[test]
fn open_notes_follow_a_rename_and_a_moved_folder_outside() {
    let fx = Fx::new();
    let mut opts = fx.opts(vec![fx.notes()]);
    opts.config.autosave = false;
    let mut h = harness(opts);
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(20));
    let [note, plan] = ["Welcome.md", "Projects/Plan.md"].map(|n| fx.notes().join(n));
    open_all(&mut h, &[&plan, &note]);
    let docs = &mut h.state_mut().app().state.docs;
    docs.get_mut(&note).expect("doc").apply_edit(0..0, "typed ");
    let to = [
        fx.notes().join("Start.md"),
        fx.notes().join("Archive/Work/Plan.md"),
    ];
    std::fs::rename(&note, &to[0]).expect("rename outside");
    std::fs::create_dir(fx.notes().join("Archive")).expect("mkdir");
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(50));
        h.step();
    }
    std::fs::rename(fx.notes().join("Projects"), fx.notes().join("Archive/Work"))
        .expect("move outside");
    assert!(
        steps(&mut h, |h| to.iter().all(|p| h
            .state_mut()
            .app()
            .state
            .docs
            .get(p)
            .is_some())),
        "the open notes are followed"
    );
    let state = &mut h.state_mut().app().state;
    assert!(to.iter().all(|p| state.tabs.is_open(p)));
    assert!(!state.tabs.is_open(&note) && !state.tabs.is_open(&plan));
    assert!(state.docs.iter().all(|d| !d.deleted));
    let told: Vec<_> = state
        .status
        .msgs
        .iter()
        .filter(|m| m.error)
        .map(|m| &m.text)
        .collect();
    assert!(told.is_empty(), "nothing is called deleted: {told:?}");
    assert!(state.docs.get(&to[0]).expect("doc").is_dirty());
    state.commands.push(iron_sheets::command::Command::Save);
    let first = to[0].clone();
    assert!(
        steps(&mut h, |_| std::fs::read_to_string(&first)
            .is_ok_and(|t| t.starts_with("typed "))),
        "saved under the new name"
    );
    assert!(!note.exists());
}

#[test]
fn a_rescan_reads_open_notes_again_and_marks_missing_ones() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let [a, b] = ["Welcome.md", "Projects/Plan.md"].map(|n| fx.notes().join(n));
    open_all(&mut h, &[&a, &b]);
    h.state_mut().app().state.watcher = None;
    for (round, text) in ["from git", "from the menu"].into_iter().enumerate() {
        std::thread::sleep(Duration::from_millis(30));
        std::fs::write(&a, text).expect("write");
        if round == 0 {
            std::fs::remove_dir_all(fx.notes().join("Projects")).expect("remove");
            iron_sheets::App::handle_fs(
                &mut h.state_mut().app().state,
                vec![iron_sheets_core::watch::FsEvent::Rescan],
            );
        } else {
            let state = &mut h.state_mut().app().state;
            state.commands.push(iron_sheets::command::Command::Rescan);
        }
        assert!(
            steps(&mut h, |h| {
                let docs = &h.state_mut().app().state.docs;
                docs.get(&a).is_some_and(|d| d.text == text)
                    && docs.get(&b).is_some_and(|d| d.deleted)
            }),
            "round {round}"
        );
    }
}

#[test]
fn a_folder_removed_and_created_again_in_one_batch_keeps_its_notes() {
    use iron_sheets_core::watch::FsEvent;
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.state_mut().app().state.watcher = None;
    let dir = fx.notes().join("Projects");
    let [back, gone] = ["back.md", "gone.md"].map(|n| dir.join(n));
    for p in [&back, &gone] {
        std::fs::write(p, "text\n").expect("write");
    }
    open_all(&mut h, &[&back, &gone]);
    std::fs::remove_dir_all(&dir).expect("remove");
    std::fs::create_dir(&dir).expect("mkdir");
    std::fs::write(&back, "made anew\n").expect("write");
    let state = &mut h.state_mut().app().state;
    state.tabs.recent = vec![back.clone(), gone.clone()];
    state.tabs.closed = vec![gone.clone().into(), back.clone().into()];
    let evs = vec![FsEvent::Removed(gone.clone()), FsEvent::Removed(dir)];
    iron_sheets::App::handle_fs(state, evs);
    let deleted = |p| state.docs.get(p).map(|d| d.deleted);
    assert_eq!((deleted(&back), deleted(&gone)), (Some(false), Some(true)));
    assert!(
        steps(&mut h, |h| h.state_mut().app().state.tabs.closed.len() == 1),
        "the note that is gone leaves the closed tabs"
    );
    let read = |h: &mut egui_kittest::Harness<'static, Slot>| {
        let docs = &h.state_mut().app().state.docs;
        docs.get(&back).is_some_and(|d| d.text == "made anew\n")
    };
    assert!(steps(&mut h, read), "the new content is read");
    let tabs = &h.state_mut().app().state.tabs;
    assert_eq!(tabs.closed[0].path, back);
    assert!(tabs.recent.contains(&back));
}

#[test]
fn a_panic_keeps_the_unsaved_text() {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let fx = Fx::new();
    let mut opts = fx.opts(vec![fx.notes()]);
    opts.config.autosave = false;
    let mut h = harness(opts);
    let path = fx.notes().join("Welcome.md");
    open_all(&mut h, &[&path]);
    let mut app = h.state_mut().app.take().expect("app");
    let doc = app.state.docs.get_mut(&path).expect("doc");
    doc.apply_edit(0..0, "typed ");
    let dir = app.state.tabs.untitled_dir.clone();
    let frame = AssertUnwindSafe(move || {
        let _running = app;
        panic!("broken frame");
    });
    catch_unwind(frame).expect_err("still a panic");
    let told = iron_sheets::app::take_rescued();
    assert!(told.contains("Welcome.md"), "{told}");
    let kept: Vec<_> = std::fs::read_dir(dir).expect("folder").flatten().collect();
    assert_eq!(kept.len(), 1);
    let text = std::fs::read_to_string(kept[0].path()).expect("read");
    assert!(text.starts_with("typed "));
    let on_disk = std::fs::read_to_string(&path).expect("read");
    assert!(!on_disk.starts_with("typed "), "the file is left alone");
}

#[test]
fn typing_without_a_pause_costs_one_write_per_interval() {
    let fx = Fx::new();
    let mut opts = fx.opts(vec![fx.notes()]);
    opts.config.autosave = true;
    opts.config.autosave_delay_ms = 60_000;
    let path = fx.notes().join("Welcome.md");
    std::fs::write(&path, "a line of text\n".repeat(400_000)).expect("write");
    let mut h = harness(opts);
    open_all(&mut h, &[&path]);
    let long_ago = std::time::Instant::now()
        .checked_sub(Duration::from_secs(120))
        .expect("up for two minutes");
    let mut typed = |text: &str| {
        let docs = &mut h.state_mut().app().state.docs;
        let doc = docs.get_mut(&path).expect("doc");
        doc.apply_edit(0..0, text);
        doc.unsaved_since = long_ago;
        h.step();
        h.state_mut().app().state.docs.is_saving(&path)
    };
    assert!(typed("first "), "the limit is over");
    typed("second ");
    let docs = |h: &mut egui_kittest::Harness<'static, Slot>| {
        !h.state_mut().app().state.docs.is_saving(&path)
    };
    assert!(steps(&mut h, docs), "written");
    let on_disk = std::fs::read_to_string(&path).expect("read");
    assert!(on_disk.starts_with("first "), "{}", &on_disk[..20]);
}

#[test]
fn an_end_nobody_asked_for_keeps_the_unsaved_text() {
    let fx = Fx::new();
    for asked in [false, true] {
        let mut opts = fx.opts(vec![fx.notes()]);
        opts.config.autosave = false;
        let mut h = harness(opts);
        let path = fx.notes().join("Welcome.md");
        open_all(&mut h, &[&path]);
        let mut app = h.state_mut().app.take().expect("app");
        let doc = app.state.docs.get_mut(&path).expect("doc");
        doc.apply_edit(0..0, "typed ");
        app.state.quit_ok = asked;
        let dir = app.state.tabs.untitled_dir.clone();
        app.end();
        let kept = std::fs::read_dir(dir).map_or(0, |d| {
            let text = |f: std::fs::DirEntry| std::fs::read_to_string(f.path());
            d.flatten()
                .filter(|f| f.file_name() != "locks")
                .filter_map(|f| text(f).ok())
                .filter(|t| t.starts_with("typed "))
                .count()
        });
        assert_eq!(kept, 1, "asked {asked}: only the end without a question");
    }
}

#[test]
fn a_deleted_note_that_comes_back_unchanged_is_found_again() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let path = fx.notes().join("Welcome.md");
    open_all(&mut h, &[&path]);
    let text = std::fs::read(&path).expect("read");
    let found = |h: &mut egui_kittest::Harness<'static, Slot>| {
        let state = &h.state_mut().app().state;
        state.indexer.index().read().has_file(&path)
    };
    assert!(steps(&mut h, found), "indexed at the start");
    std::fs::remove_file(&path).expect("remove");
    assert!(steps(&mut h, |h| !found(h)), "left the index");
    let gone = std::time::Instant::now();
    while gone.elapsed() < Duration::from_millis(1500) {
        std::thread::sleep(Duration::from_millis(50));
        h.step();
    }
    std::fs::write(&path, text).expect("back");
    assert!(steps(&mut h, found), "in the index again");
}

#[test]
fn closing_and_quitting_name_notes_whose_files_were_deleted() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let paths = ["Welcome.md", "Ideas.md"].map(|n| fx.notes().join(n));
    let math = fx.notes().join("Math.md");
    open_all(&mut h, &[&paths[0], &paths[1], &math]);
    for p in &paths {
        std::fs::remove_file(p).expect("remove");
    }
    let deleted = |h: &mut egui_kittest::Harness<'static, Slot>| {
        let docs = &h.state_mut().app().state.docs;
        paths.iter().all(|p| docs.get(p).is_some_and(|d| d.deleted))
    };
    assert!(steps(&mut h, deleted), "noticed");
    let command = iron_sheets::core::command::Command::CloseAllTabs;
    let st = &mut h.state_mut().app().state;
    st.config.autosave = false;
    let doc = st.docs.get_mut(&math).expect("doc");
    doc.apply_edit(0..0, "typed ");
    let first = st.tabs.find(&paths[0]).expect("tab");
    let again = "Deleted on disk; \"Save\" writes them again:\nIdeas.md\nWelcome.md";
    for (cmd, name, text) in [
        (
            iron_sheets::core::command::Command::CloseTab(first),
            "close_deleted",
            "Welcome.md was deleted on disk. Save it again before closing?".to_string(),
        ),
        (
            iron_sheets::core::command::Command::Quit,
            "quit_deleted",
            format!("You have unsaved changes. Save before quitting?\nMath.md\n{again}"),
        ),
        (
            command,
            "close_all_deleted",
            format!("Save before closing?\n{again}"),
        ),
    ] {
        h.state_mut().app().state.commands.push(cmd);
        settle(&mut h);
        let s = shot(&mut h, name);
        eprintln!("screenshot {}", s.display());
        h.get_by_label(&text);
        h.state_mut().app().state.dialogs.current = None;
        settle(&mut h);
    }
}
