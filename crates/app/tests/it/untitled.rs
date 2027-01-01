use crate::common::*;
use egui::{Event, Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::command::Command;
use iron_sheets::dialogs::{Dialog, PromptAction};
use iron_sheets::state::AppState;
use std::path::PathBuf;
use std::time::Duration;

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn key_with(h: &mut H, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    settle(h);
}

fn wait_saved(h: &mut H, name: &str) {
    wait_until(h, name, |h| {
        let path = st(h).active_path();
        path.is_some_and(|p| p.ends_with(name) && p.exists())
    });
}

fn type_text(h: &mut H, text: &str) {
    h.event(Event::Text(text.into()));
    settle(h);
}

fn start(fx: &Fx, roots: Vec<PathBuf>, autosave_ms: u32) -> H {
    let mut o = fx.opts(roots);
    o.config.autosave_delay_ms = autosave_ms;
    harness(o)
}

fn autosave(h: &mut H, ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
    settle(h);
    for _ in wait_frames() {
        let s = st(h);
        if s.docs.dirty_paths().is_empty() && !s.active_path().is_some_and(|p| s.docs.is_saving(&p))
        {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
    panic!("autosave did not finish");
}

fn untitled_dir(fx: &Fx) -> PathBuf {
    fx.dirs().untitled_dir()
}

fn untitled_files(fx: &Fx) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(untitled_dir(fx))
        .map(|rd| {
            rd.filter_map(std::result::Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

fn active_text(h: &mut H) -> String {
    let s = st(h);
    s.active_path()
        .and_then(|p| s.docs.get(&p).map(|d| d.text.clone()))
        .unwrap_or_default()
}

fn dialog_is_save_prompt(h: &mut H) -> bool {
    matches!(
        st(h).dialogs.current,
        Some(Dialog::Prompt {
            action: PromptAction::SaveUntitled { .. },
            ..
        })
    )
}

#[test]
fn typing_on_the_fresh_empty_tab_starts_a_focused_untitled_note_and_writes_nothing_before() {
    let fx = Fx::new();
    let mut h = start(&fx, vec![fx.notes()], 400);
    assert_eq!(st(&mut h).tabs.tabs.len(), 1);
    assert!(st(&mut h).tabs.active_is_empty());
    h.get_by_role_and_label(Role::Tab, "New tab");
    assert!(
        h.query_by_role(Role::MultilineTextInput).is_none(),
        "an empty tab has no editor"
    );
    assert!(
        !untitled_dir(&fx).exists(),
        "no folder and no file before there is text"
    );
    h.get_by_label("Start typing to begin an untitled note.");
    h.get_by_role_and_label(Role::Button, "Empty note (start typing)");
    shot(&mut h, "untitled_fresh_start");
    type_text(&mut h, "hello untitled");
    assert_eq!(
        st(&mut h).tabs.tabs.len(),
        1,
        "the empty tab was overwritten"
    );
    h.get_by_role_and_label(Role::Tab, "Untitled-1 (unsaved)");
    assert_eq!(active_text(&mut h), "hello untitled");
    assert!(
        h.query_by_label("Start typing to begin an untitled note.")
            .is_none(),
        "the page goes away with the note"
    );
    assert!(
        !untitled_dir(&fx).join("Untitled-1.md").exists(),
        "autosave has not fired yet"
    );
    type_text(&mut h, "!");
    assert_eq!(
        active_text(&mut h),
        "hello untitled!",
        "the editor took the following keys"
    );
    shot(&mut h, "untitled_typed");
    autosave(&mut h, 450);
    assert_eq!(
        std::fs::read_to_string(untitled_dir(&fx).join("Untitled-1.md")).expect("autosaved file"),
        "hello untitled!"
    );
    assert!(
        !st(&mut h)
            .docs
            .get(&untitled_dir(&fx).join("Untitled-1.md"))
            .expect("doc")
            .is_dirty()
    );
}

#[test]
fn whitespace_alone_does_not_start_a_note_and_the_untitled_button_does() {
    let fx = Fx::new();
    let mut h = start(&fx, vec![fx.notes()], 400);
    type_text(&mut h, "  ");
    assert!(
        st(&mut h).tabs.active_is_empty(),
        "Space alone activates buttons, it does not start a note"
    );
    h.get_by_role_and_label(Role::Button, "Empty note (start typing)")
        .click();
    settle(&mut h);
    assert_eq!(st(&mut h).tabs.tabs.len(), 1);
    h.get_by_role_and_label(Role::Tab, "Untitled-1");
    assert_eq!(active_text(&mut h), "");
    assert!(
        h.get_by_role(Role::MultilineTextInput)
            .accesskit_node()
            .is_focused(),
        "the editor of the new note is focused"
    );
    assert!(untitled_files(&fx).is_empty());
}

#[test]
fn restore_on_reopens_the_previous_tabs_without_an_extra_untitled_note() {
    let fx = Fx::new();
    {
        let mut h = start(&fx, vec![fx.notes()], 50);
        st(&mut h).commands.push(Command::OpenPath {
            path: fx.notes().join("Welcome.md"),
            new_tab: true,
            line: None,
        });
        st(&mut h).commands.push(Command::OpenPath {
            path: fx.notes().join("Ideas.md"),
            new_tab: true,
            line: None,
        });
        settle(&mut h);
        h.state_mut().app().on_quit();
    }
    let mut h = start(&fx, vec![], 50);
    let names: Vec<String> = st(&mut h)
        .tabs
        .tabs
        .iter()
        .map(|t| {
            t.path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
        .collect();
    assert_eq!(names, ["Welcome.md", "Ideas.md"]);
}

#[test]
fn restore_on_brings_back_an_untitled_note_with_its_text() {
    let fx = Fx::new();
    {
        let mut h = start(&fx, vec![fx.notes()], 50);
        type_text(&mut h, "# kept across restarts");
        autosave(&mut h, 120);
        h.state_mut().app().on_quit();
    }
    let mut h = start(&fx, vec![], 50);
    assert_eq!(st(&mut h).tabs.tabs.len(), 1);
    h.get_by_role_and_label(Role::Tab, "Untitled-1");
    assert_eq!(active_text(&mut h), "# kept across restarts");
}

#[test]
fn quit_keeps_untitled_text_without_asking_when_restore_is_on_even_with_autosave_off() {
    let fx = Fx::new();
    {
        let mut o = fx.opts(vec![fx.notes()]);
        o.config.autosave = false;
        let mut h = harness(o);
        type_text(&mut h, "hot exit");
        assert!(!untitled_dir(&fx).join("Untitled-1.md").exists());
        st(&mut h).commands.push(Command::Quit);
        settle(&mut h);
        assert!(
            st(&mut h).dialogs.current.is_none(),
            "no prompt: the note is kept"
        );
        assert_eq!(
            std::fs::read_to_string(untitled_dir(&fx).join("Untitled-1.md"))
                .expect("saved on quit"),
            "hot exit"
        );
        h.state_mut().app().on_quit();
    }
    let mut h = start(&fx, vec![], 50);
    assert_eq!(active_text(&mut h), "hot exit");
}

#[test]
fn restore_off_starts_with_one_empty_tab() {
    let fx = Fx::new();
    {
        let mut h = start(&fx, vec![fx.notes()], 50);
        st(&mut h).commands.push(Command::OpenPath {
            path: fx.notes().join("Welcome.md"),
            new_tab: true,
            line: None,
        });
        settle(&mut h);
        h.state_mut().app().on_quit();
    }
    let mut o = fx.opts(vec![]);
    o.config.restore_session = false;
    let mut h = harness(o);
    assert_eq!(st(&mut h).tabs.tabs.len(), 1);
    assert!(st(&mut h).tabs.active_is_empty());
    h.get_by_role_and_label(Role::Tab, "New tab");
}

#[test]
fn a_missing_untitled_file_of_the_session_restores_as_an_empty_note() {
    let fx = Fx::new();
    {
        let mut h = start(&fx, vec![fx.notes()], 50);
        type_text(&mut h, "gone soon");
        autosave(&mut h, 120);
        h.state_mut().app().on_quit();
    }
    std::fs::remove_file(untitled_dir(&fx).join("Untitled-1.md")).expect("remove");
    let mut h = start(&fx, vec![], 50);
    assert_eq!(st(&mut h).tabs.tabs.len(), 1);
    assert_eq!(active_text(&mut h), "");
}

#[test]
fn opening_a_file_replaces_an_empty_untitled_note_but_not_one_with_text() {
    let fx = Fx::new();
    let mut h = start(&fx, vec![fx.notes()], 50);
    h.get_all_by_label("Welcome.md")
        .next()
        .expect("tree entry")
        .click();
    settle(&mut h);
    assert_eq!(st(&mut h).tabs.tabs.len(), 1, "the empty note was replaced");
    assert!(
        st(&mut h)
            .tabs
            .active_path()
            .is_some_and(|p| p.ends_with("Welcome.md"))
    );
    assert!(
        untitled_files(&fx).is_empty(),
        "nothing was ever written for it"
    );
    key_with(&mut h, Modifiers::COMMAND, Key::T);
    type_text(&mut h, "keep me");
    h.get_all_by_label("Ideas.md")
        .next()
        .expect("tree entry")
        .click();
    settle(&mut h);
    let s = st(&mut h);
    assert_eq!(s.tabs.tabs.len(), 3);
    assert!(
        s.tabs
            .active_path()
            .is_some_and(|p| p.ends_with("Ideas.md"))
    );
    let u = s.tabs.tabs[1].path.clone();
    assert!(s.tabs.is_untitled(&u) && s.docs.get(&u).is_some_and(|d| d.text == "keep me"));
}

#[test]
fn typing_on_a_second_empty_tab_starts_another_untitled_note_with_a_new_number() {
    let fx = Fx::new();
    let mut h = start(&fx, vec![fx.notes()], 50);
    type_text(&mut h, "first");
    autosave(&mut h, 120);
    key_with(&mut h, Modifiers::COMMAND, Key::T);
    assert_eq!(st(&mut h).tabs.tabs.len(), 2);
    assert!(
        st(&mut h).tabs.active_is_empty(),
        "Ctrl+T opens an empty tab"
    );
    h.get_by_role_and_label(Role::Tab, "Untitled-1");
    type_text(&mut h, "second");
    h.get_by_role_and_label(Role::Tab, "Untitled-2 (unsaved)");
    assert_eq!(active_text(&mut h), "second");
    assert_eq!(st(&mut h).tabs.active, Some(1));
}

#[test]
fn files_on_the_command_line_open_without_an_untitled_note() {
    let fx = Fx::new();
    let mut h = start(
        &fx,
        vec![
            fx.notes(),
            fx.notes().join("Welcome.md"),
            fx.notes().join("Ideas.md"),
        ],
        50,
    );
    let names: Vec<String> = st(&mut h)
        .tabs
        .tabs
        .iter()
        .map(|t| {
            t.path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
        .collect();
    assert_eq!(names, ["Welcome.md", "Ideas.md"]);
    assert!(untitled_files(&fx).is_empty());
}

#[test]
fn ctrl_s_asks_for_a_name_and_moves_the_note_into_the_workspace() {
    let fx = Fx::new();
    let mut h = start(&fx, vec![fx.notes()], 50);
    type_text(&mut h, "My new idea\n\nbody");
    autosave(&mut h, 120);
    assert!(untitled_dir(&fx).join("Untitled-1.md").exists());
    key_with(&mut h, Modifiers::COMMAND, Key::S);
    assert!(dialog_is_save_prompt(&mut h));
    shot(&mut h, "untitled_save_as");
    h.get_by_label("Save").click();
    settle(&mut h);
    let target = fx.notes().join("My new idea.md");
    assert_eq!(
        std::fs::read_to_string(&target).expect("saved"),
        "My new idea\n\nbody"
    );
    assert!(untitled_files(&fx).is_empty(), "the app data file is gone");
    let s = st(&mut h);
    assert_eq!(s.tabs.tabs.len(), 1);
    assert_eq!(s.tabs.active_path(), Some(target.as_path()));
    assert!(
        s.docs
            .get(&target)
            .is_some_and(|d| !d.is_dirty() && d.text == "My new idea\n\nbody")
    );
    assert!(s.indexer.wait_idle(Duration::from_secs(30)));
    assert!(
        s.indexer.index().read().by_path(&target).is_some(),
        "indexed like a new note"
    );
    h.get_by_role_and_label(Role::Tab, "My new idea.md");
    type_text(&mut h, "!");
    key_with(&mut h, Modifiers::COMMAND, Key::S);
    assert!(st(&mut h).dialogs.current.is_none());
}

#[test]
fn save_as_never_overwrites_and_reports_the_clash() {
    let fx = Fx::new();
    let mut h = start(&fx, vec![fx.notes()], 50);
    type_text(&mut h, "Welcome");
    key_with(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::S);
    assert!(dialog_is_save_prompt(&mut h), "Ctrl+Shift+S is Save as");
    let before = std::fs::read_to_string(fx.notes().join("Welcome.md")).expect("read");
    wait_background_idle(&mut h);
    h.get_by_label("Save").click();
    wait_until(&mut h, "the clash reported", |h| {
        st(h)
            .status
            .current()
            .is_some_and(|m| m.error && m.text.contains("already exists"))
    });
    assert_eq!(
        std::fs::read_to_string(fx.notes().join("Welcome.md")).expect("read"),
        before
    );
    let s = st(&mut h);
    assert!(
        s.tabs.is_untitled(s.tabs.active_path().expect("active")),
        "the note stays untitled"
    );
}

#[test]
fn save_as_picks_the_target_folder_and_accepts_a_subfolder_path() {
    let fx = Fx::new();
    let mut h = start(&fx, vec![fx.notes(), fx.journal()], 50);
    type_text(&mut h, "journal entry");
    let path = st(&mut h).tabs.tabs[0].path.clone();
    st(&mut h).commands.push(Command::SaveAs {
        path,
        after: iron_sheets::dialogs::AfterSave::Nothing,
    });
    settle(&mut h);
    if let Some(Dialog::Prompt {
        value,
        dir_sel,
        dirs,
        ..
    }) = &mut st(&mut h).dialogs.current
    {
        *dir_sel = dirs
            .iter()
            .position(|(_, p)| *p == fx.journal())
            .expect("journal root listed");
        *value = "Projects2/entry.typ".into();
    } else {
        panic!("no prompt");
    }
    std::fs::create_dir(fx.journal().join("Projects2")).expect("mkdir");
    h.get_by_label("Save").click();
    settle(&mut h);
    let target = fx.journal().join("Projects2").join("entry.typ");
    wait_saved(&mut h, "entry.typ");
    assert_eq!(
        std::fs::read_to_string(&target).expect("saved"),
        "journal entry"
    );
    assert!(st(&mut h).tabs.active_path().is_some_and(|p| p == target));
}

fn open_save_prompt_indexed(fx: &Fx, text: &str) -> H {
    let mut h = start(fx, vec![fx.notes(), fx.journal()], 50);
    for _ in wait_frames() {
        h.step();
        let s = st(&mut h);
        if !s.indexer.partial() && !s.indexer.status().scanning {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    type_text(&mut h, text);
    key_with(&mut h, Modifiers::COMMAND, Key::S);
    assert!(dialog_is_save_prompt(&mut h));
    h
}

#[test]
fn save_as_filters_the_folder_list_to_a_subfolder_and_enter_saves_there() {
    let fx = Fx::new();
    let mut h = open_save_prompt_indexed(&fx, "archived thought");
    h.get_by_label("notes/Projects/Archive");
    h.get_by_role_and_label(Role::Button, "Browse…");
    shot(&mut h, "save_as_folder_list");
    h.get_by_label("Filter folders").click();
    settle(&mut h);
    type_text(&mut h, "Arch");
    let Some(Dialog::Prompt {
        dirs, dir_shown, ..
    }) = &st(&mut h).dialogs.current
    else {
        panic!("no prompt");
    };
    let shown: Vec<&str> = dir_shown.iter().map(|&i| dirs[i].0.as_str()).collect();
    assert_eq!(shown, ["notes/Projects/Archive"]);
    shot(&mut h, "save_as_folder_filtered");
    key_with(&mut h, Modifiers::NONE, Key::Enter);
    let target = fx
        .notes()
        .join("Projects")
        .join("Archive")
        .join("archived thought.md");
    wait_saved(&mut h, "archived thought.md");
    assert_eq!(
        std::fs::read_to_string(&target).expect("saved in the subfolder"),
        "archived thought"
    );
    assert!(st(&mut h).dialogs.current.is_none());
}

#[test]
fn save_as_arrow_keys_pick_a_folder_and_a_filter_without_match_blocks_ok() {
    let fx = Fx::new();
    let mut h = open_save_prompt_indexed(&fx, "keyed");
    h.get_by_label("Filter folders").click();
    settle(&mut h);
    type_text(&mut h, "zzzz");
    h.get_by_label("No folder matches the filter");
    key_with(&mut h, Modifiers::NONE, Key::Enter);
    assert!(dialog_is_save_prompt(&mut h), "nothing to save into");
    h.get_by_label("Filter folders").click();
    settle(&mut h);
    for _ in 0..4 {
        key_with(&mut h, Modifiers::NONE, Key::Backspace);
    }
    type_text(&mut h, "Projects");
    let sel = |h: &mut H| {
        let Some(Dialog::Prompt {
            dirs,
            dir_sel,
            dir_shown,
            ..
        }) = &st(h).dialogs.current
        else {
            panic!("no prompt");
        };
        (
            dir_shown.iter().position(|i| i == dir_sel),
            dirs[*dir_sel].1.clone(),
        )
    };
    assert_eq!(sel(&mut h).0, Some(0), "first match preselected");
    key_with(&mut h, Modifiers::NONE, Key::ArrowDown);
    let (pos, second) = sel(&mut h);
    assert_eq!(pos, Some(1));
    key_with(&mut h, Modifiers::NONE, Key::ArrowUp);
    assert_eq!(sel(&mut h).0, Some(0));
    key_with(&mut h, Modifiers::NONE, Key::ArrowDown);
    key_with(&mut h, Modifiers::NONE, Key::Enter);
    wait_saved(&mut h, "keyed.md");
    assert_eq!(
        std::fs::read_to_string(second.join("keyed.md")).expect("saved"),
        "keyed"
    );
}

#[test]
fn save_as_browse_result_saves_and_closes_the_prompt_or_reports_no_dialog() {
    let fx = Fx::new();
    let mut h = open_save_prompt_indexed(&fx, "browsed");
    let from = st(&mut h).tabs.tabs[0].path.clone();
    let tx = st(&mut h).dialogs.save_tx.clone();
    tx.send(iron_sheets::dialogs::SavePick::Unavailable {
        from: from.clone(),
        after: iron_sheets::dialogs::AfterSave::Nothing,
    })
    .expect("send");
    settle(&mut h);
    assert!(dialog_is_save_prompt(&mut h), "the prompt stays");
    h.get_by_label("No native file dialog available; pick a folder from the list");
    assert!(
        h.query_by_label("Browse…").is_none(),
        "no Browse… once the dialog failed"
    );
    shot(&mut h, "save_as_no_native_dialog");
    let to = fx.journal().join("picked.md");
    tx.send(iron_sheets::dialogs::SavePick::To {
        from,
        to: to.clone(),
        after: iron_sheets::dialogs::AfterSave::Nothing,
    })
    .expect("send");
    let start = std::time::Instant::now();
    while st(&mut h).dialogs.current.is_some() && start.elapsed().as_secs() < 10 {
        settle(&mut h);
    }
    assert!(st(&mut h).dialogs.current.is_none());
    assert_eq!(std::fs::read_to_string(&to).expect("saved"), "browsed");
}

#[test]
fn a_taken_name_from_the_system_dialog_is_refused_and_the_prompt_stays() {
    let fx = Fx::new();
    let mut h = open_save_prompt_indexed(&fx, "my text");
    let taken = fx.notes().join("Welcome.md");
    let before = std::fs::read_to_string(&taken).expect("read");
    let pick = iron_sheets::dialogs::SavePick::To {
        from: st(&mut h).tabs.tabs[0].path.clone(),
        to: taken.clone(),
        after: iron_sheets::dialogs::AfterSave::Nothing,
    };
    st(&mut h).dialogs.save_tx.send(pick).expect("send");
    settle(&mut h);
    assert_eq!(std::fs::read_to_string(&taken).expect("read"), before);
    assert_eq!(active_text(&mut h), "my text");
    assert!(dialog_is_save_prompt(&mut h), "waits for another name");
    let said = st(&mut h).status.current().expect("a message");
    assert!(said.error && said.text.contains("Welcome.md already exists"));
}

#[test]
fn closing_an_untitled_note_with_text_asks_and_discard_deletes_the_file() {
    let fx = Fx::new();
    let mut h = start(&fx, vec![fx.notes()], 50);
    h.get_all_by_label("Welcome.md")
        .next()
        .expect("entry")
        .click();
    settle(&mut h);
    key_with(&mut h, Modifiers::COMMAND, Key::T);
    type_text(&mut h, "scribble");
    autosave(&mut h, 120);
    let file = untitled_dir(&fx).join("Untitled-1.md");
    assert!(file.exists());
    key_with(&mut h, Modifiers::COMMAND, Key::W);
    assert!(
        matches!(st(&mut h).dialogs.current, Some(Dialog::Unsaved { .. })),
        "asks even though autosave wrote it"
    );
    shot(&mut h, "untitled_close_dialog");
    h.get_by_label("Cancel").click();
    settle(&mut h);
    assert_eq!(st(&mut h).tabs.tabs.len(), 2);
    assert!(file.exists());
    key_with(&mut h, Modifiers::COMMAND, Key::W);
    h.get_by_label("Don't save").click();
    settle(&mut h);
    assert_eq!(st(&mut h).tabs.tabs.len(), 1);
    assert!(!file.exists(), "discard deletes the app data file");
    assert!(
        st(&mut h).tabs.closed.is_empty(),
        "not remembered for reopening"
    );
}

#[test]
fn closing_an_untitled_note_with_save_saves_then_closes_it() {
    let fx = Fx::new();
    let mut h = start(&fx, vec![fx.notes()], 50);
    h.get_all_by_label("Welcome.md")
        .next()
        .expect("entry")
        .click();
    settle(&mut h);
    key_with(&mut h, Modifiers::COMMAND, Key::T);
    type_text(&mut h, "worth keeping");
    key_with(&mut h, Modifiers::COMMAND, Key::W);
    wait_background_idle(&mut h);
    h.get_by_label("Save").click();
    wait_until(&mut h, "the save prompt", dialog_is_save_prompt);
    wait_background_idle(&mut h);
    h.get_by_label("Save").click();
    wait_until(&mut h, "the tab closed after saving", |h| {
        st(h).tabs.tabs.len() == 1
    });
    wait_background_idle(&mut h);
    assert_eq!(
        std::fs::read_to_string(fx.notes().join("worth keeping.md")).expect("saved"),
        "worth keeping"
    );
    assert!(untitled_files(&fx).is_empty());
}

#[test]
fn closing_an_empty_untitled_note_asks_nothing_and_leaves_no_file() {
    let fx = Fx::new();
    let mut h = start(&fx, vec![fx.notes()], 50);
    st(&mut h).commands.push(Command::StartUntitled {
        text: String::new(),
    });
    key_with(&mut h, Modifiers::COMMAND, Key::T);
    assert_eq!(st(&mut h).tabs.tabs.len(), 2);
    h.get_by_role_and_label(Role::Tab, "Untitled-1");
    st(&mut h).commands.push(Command::ActivateTab(0));
    settle(&mut h);
    assert_eq!(st(&mut h).tabs.active, Some(0));
    key_with(&mut h, Modifiers::COMMAND, Key::W);
    assert!(st(&mut h).dialogs.current.is_none());
    assert_eq!(st(&mut h).tabs.tabs.len(), 1);
    assert!(st(&mut h).tabs.closed.is_empty());
    assert!(untitled_files(&fx).is_empty());
}

#[test]
fn text_typed_and_deleted_again_leaves_no_file_behind() {
    let fx = Fx::new();
    let mut h = start(&fx, vec![fx.notes()], 50);
    type_text(&mut h, "x");
    autosave(&mut h, 120);
    assert_eq!(untitled_files(&fx), ["Untitled-1.md"]);
    key_with(&mut h, Modifiers::NONE, Key::Backspace);
    autosave(&mut h, 120);
    assert_eq!(active_text(&mut h), "");
    assert!(untitled_files(&fx).is_empty(), "an empty note has no file");
}

#[test]
fn quit_with_restore_off_asks_about_untitled_text_and_discard_deletes_it() {
    let fx = Fx::new();
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.restore_session = false;
    let mut h = harness(o);
    type_text(&mut h, "temporary");
    std::thread::sleep(Duration::from_millis(1200));
    settle(&mut h);
    st(&mut h).commands.push(Command::Quit);
    settle(&mut h);
    assert!(
        matches!(st(&mut h).dialogs.current, Some(Dialog::Unsaved { .. })),
        "autosaved text is still the user's call"
    );
    h.get_by_label("Don't save").click();
    settle(&mut h);
    assert!(st(&mut h).quit_ok);
    assert!(untitled_files(&fx).is_empty());
    h.state_mut().app().on_quit();
    assert!(
        untitled_files(&fx).is_empty(),
        "nothing is written again on exit"
    );
}

#[test]
fn quit_with_restore_off_and_an_empty_note_just_quits() {
    let fx = Fx::new();
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.restore_session = false;
    let mut h = harness(o);
    st(&mut h).commands.push(Command::Quit);
    settle(&mut h);
    assert!(st(&mut h).dialogs.current.is_none());
    assert!(st(&mut h).quit_ok);
}

#[test]
fn without_folders_the_empty_page_keeps_the_workspace_reachable() {
    let fx = Fx::new();
    let mut h = start(&fx, vec![], 400);
    h.get_by_label("Add a folder with your notes");
    assert!(
        h.query_by_label("Start typing to begin an untitled note.")
            .is_none(),
        "no subtitle that repeats the third button"
    );
    let buttons: Vec<String> = h
        .query_all_by_role(Role::Button)
        .filter_map(|n| n.accesskit_node().label())
        .filter(|l| l.starts_with("Add folder") || l.starts_with("Start an untitled"))
        .collect();
    assert_eq!(
        buttons,
        [
            "Add folder...",
            "Add folder...",
            "Add folder by path...",
            "Start an untitled note"
        ],
        "the sidebar's Add folder..., then the empty page's, Add folder first"
    );
    assert!(h.query_by_label("Open note... Ctrl+O").is_none());
    shot(&mut h, "untitled_no_roots");
}

fn prompt_texts(h: &mut H) -> (String, String, String) {
    let Some(Dialog::Prompt {
        title, label, hint, ..
    }) = &st(h).dialogs.current
    else {
        panic!("our own prompt opens, not the system dialog");
    };
    (title.clone(), label.clone(), hint.clone())
}

#[test]
fn saving_an_empty_note_asks_like_new_note_in_the_app_language_even_without_folders() {
    use iron_sheets::core::i18n;
    i18n::isolate_thread();
    for (lang, name, save, cancel) in [
        ("en", "Untitled", "Save", "Cancel"),
        ("de", "Unbenannt", "Speichern", "Abbrechen"),
    ] {
        let fx = Fx::new();
        let mut o = fx.opts(vec![fx.notes()]);
        o.config.language = lang.into();
        let mut h = harness(o);
        st(&mut h).commands.push(Command::NewNote { dir: None });
        settle(&mut h);
        let new_note = prompt_texts(&mut h);
        assert_eq!(new_note.2, name);
        shot(&mut h, &format!("empty_note_create_{lang}"));
        st(&mut h).dialogs.current = None;
        for roots in [true, false] {
            if !roots {
                let root = st(&mut h).workspace.roots[0].clone();
                st(&mut h).commands.push(Command::RemoveRoot(root));
            }
            st(&mut h).commands.push(Command::StartUntitled {
                text: String::new(),
            });
            settle(&mut h);
            st(&mut h).commands.push(Command::Save);
            settle(&mut h);
            assert_eq!(prompt_texts(&mut h), new_note, "{lang}, folders: {roots}");
            for button in [save, cancel] {
                h.get_by_role_and_label(Role::Button, button);
            }
            shot(&mut h, &format!("empty_note_save_{lang}_{roots}"));
            h.get_by_label(cancel).click();
            settle(&mut h);
        }
    }
}

#[test]
fn a_background_untitled_tab_that_failed_to_load_still_closes() {
    let fx = Fx::new();
    {
        let mut h = start(&fx, vec![fx.notes()], 50);
        type_text(&mut h, "text");
        autosave(&mut h, 120);
        st(&mut h).commands.push(Command::OpenPath {
            path: fx.notes().join("Welcome.md"),
            new_tab: true,
            line: None,
        });
        settle(&mut h);
        h.state_mut().app().on_quit();
    }
    let file = untitled_dir(&fx).join("Untitled-1.md");
    std::fs::remove_file(&file).expect("remove");
    std::fs::create_dir(&file).expect("dir in its place");
    let mut h = start(&fx, vec![fx.notes()], 50);
    assert_eq!(st(&mut h).tabs.tabs.len(), 2);
    for _ in 0..20 {
        let Some(i) = st(&mut h).tabs.tabs.iter().position(|t| t.path == file) else {
            return;
        };
        st(&mut h).commands.push(Command::CloseTab(i));
        settle(&mut h);
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("the tab never closed");
}

#[test]
fn the_save_prompt_saves_under_the_shown_name_and_comes_back_from_browse() {
    let fx = Fx::new();
    let mut h = start(&fx, vec![fx.notes()], 50);
    type_text(&mut h, "My plan");
    st(&mut h).commands.push(Command::Save);
    settle(&mut h);
    assert!(dialog_is_save_prompt(&mut h));
    h.get_by_label("Browse…").click();
    settle(&mut h);
    assert!(dialog_is_save_prompt(&mut h), "no system dialog in tests");
    h.get_by_label_contains("No native file dialog available");
    h.get_by_label("Save").click();
    settle(&mut h);
    assert!(st(&mut h).dialogs.current.is_none());
    wait_saved(&mut h, "My plan.md");
    let p = st(&mut h).active_path().expect("a note");
    assert_eq!(std::fs::read_to_string(p).expect("read"), "My plan");
}

#[test]
fn without_folders_ctrl_n_starts_a_note_and_saving_it_offers_its_folder() {
    let fx = Fx::new();
    let mut h = start(&fx, vec![], 400);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::N);
    settle(&mut h);
    assert!(st(&mut h).active_path().is_some(), "Ctrl+N alone starts it");
    type_text(&mut h, "first words");
    assert_eq!(active_text(&mut h), "first words");
    let from = st(&mut h).active_path().expect("untitled note");
    let to = fx.dir.path().join("First.md");
    st(&mut h).commands.push(Command::SaveAsTo {
        from,
        to: to.clone(),
        after: iron_sheets::dialogs::AfterSave::Nothing,
    });
    settle(&mut h);
    wait_saved(&mut h, "First.md");
    settle(&mut h);
    shot(&mut h, "untitled_saved_outside");
    h.get_by_label("Add its folder").click();
    settle(&mut h);
    assert_eq!(st(&mut h).workspace.roots, [fx.dir.path().to_path_buf()]);
}

#[test]
fn go_to_line_opens_by_key_and_by_a_click_on_the_status_bar() {
    let fx = Fx::new();
    let path = fx.notes().join("Long.md");
    std::fs::write(&path, "line\n".repeat(200)).expect("note");
    let mut h = start(&fx, vec![fx.notes()], 400);
    st(&mut h).commands.push(Command::OpenPath {
        path,
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    st(&mut h).focus_editor = true;
    settle(&mut h);
    key_with(&mut h, Modifiers::COMMAND, Key::G);
    type_text(&mut h, "x");
    key_with(&mut h, Modifiers::NONE, Key::Enter);
    h.get_by_label("Type a line number");
    shot(&mut h, "go_to_line");
    key_with(&mut h, Modifiers::COMMAND, Key::A);
    type_text(&mut h, "150");
    key_with(&mut h, Modifiers::NONE, Key::Enter);
    assert!(st(&mut h).dialogs.current.is_none());
    let place = h.get_by_role_and_label(egui::accesskit::Role::Button, "Ln 150, Col 1");
    place.click();
    settle(&mut h);
    type_text(&mut h, "999");
    key_with(&mut h, Modifiers::NONE, Key::Enter);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Ln 201, Col 1");
    type_text(&mut h, "end");
    assert!(active_text(&mut h).ends_with("end"));
}
