use crate::common::*;
use egui::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::command::Command;
use iron_sheets::dialogs::Dialog;
use iron_sheets::state::AppState;

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn new_note(h: &mut H) {
    st(h).commands.push(Command::NewNote { dir: None });
    settle(h);
}

fn ext_shown(h: &H) -> String {
    h.get_by_role_and_label(Role::ComboBox, "File extension")
        .accesskit_node()
        .value()
        .unwrap_or_default()
}

#[test]
fn the_new_note_name_starts_empty_with_a_faint_hint_and_an_extension_picker() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    new_note(&mut h);
    assert!(matches!(
        &st(&mut h).dialogs.current,
        Some(Dialog::Prompt { value, hint, .. }) if value.is_empty() && hint == "Untitled"
    ));
    assert_eq!(ext_shown(&h), ".md");
    shot(&mut h, "newnote_hint");

    h.event(egui::Event::Text("Plan".into()));
    settle(&mut h);
    shot(&mut h, "newnote_typed");
    st(&mut h).dialogs.current = None;
    settle(&mut h);

    new_note(&mut h);
    h.get_by_label("Create note").click();
    settle(&mut h);
    assert!(
        fx.notes().join("Untitled.md").exists(),
        "an empty name takes the hint"
    );
}

#[test]
fn the_extension_dropdown_picks_adds_and_remembers_an_extension() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    new_note(&mut h);
    h.get_by_role_and_label(Role::ComboBox, "File extension")
        .click();
    settle(&mut h);
    h.get_by_label(".txt");
    shot(&mut h, "newnote_ext_open");
    h.get_by_label("Other extension").click();
    settle(&mut h);
    h.event(egui::Event::Text("log".into()));
    settle(&mut h);
    h.get_by_label("+").click();
    settle(&mut h);
    assert_eq!(
        st(&mut h).config.note_exts,
        ["md", "typ", "txt", "log"],
        "+ keeps the extension in the list"
    );
    assert_eq!(ext_shown(&h), ".log");
    shot(&mut h, "newnote_ext_added");
    h.get_by_label("Create note").click();
    settle(&mut h);
    assert!(fx.notes().join("Untitled.log").exists());
    assert_eq!(st(&mut h).config.note_ext, "log");

    new_note(&mut h);
    assert_eq!(ext_shown(&h), ".log", "the last extension is preselected");
    h.get_by_role_and_label(Role::ComboBox, "File extension")
        .click();
    settle(&mut h);
    h.get_by_label(".txt").click();
    settle(&mut h);
    assert_eq!(ext_shown(&h), ".txt");
    h.get_by_role_and_label(Role::TextInput, "Name").click();
    settle(&mut h);
    h.event(egui::Event::Text("Todo".into()));
    settle(&mut h);
    h.get_by_label("Create note").click();
    settle(&mut h);
    assert!(fx.notes().join("Todo.txt").exists());
    assert_eq!(st(&mut h).config.note_ext, "txt");
}

fn blank_ids(h: &mut H) -> Vec<u64> {
    st(h).tabs.tabs.iter().map(|t| t.id).collect()
}

#[test]
fn closing_the_last_tab_leaves_one_fresh_new_tab_also_in_a_split_dock() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h).commands.push(Command::CloseAllTabs);
    settle(&mut h);
    let before = blank_ids(&mut h);
    assert_eq!(before.len(), 1);
    h.get_by_label("Close New tab").click();
    settle(&mut h);
    let after = blank_ids(&mut h);
    assert_eq!(after.len(), 1);
    assert_ne!(
        after, before,
        "the old tab is gone, a fresh one replaced it"
    );
    assert!(st(&mut h).tabs.tabs[0].is_blank());
    shot(&mut h, "newnote_last_tab_closed");

    let p = fx.notes().join("Welcome.md");
    st(&mut h).commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    settle(&mut h);
    let welcome = st(&mut h).tabs.active_tab().map_or(0, |t| t.id);
    st(&mut h).commands.push(Command::NewTab);
    settle(&mut h);
    assert_eq!(blank_ids(&mut h).len(), 2);
    split_off(st(&mut h), welcome);
    settle(&mut h);
    assert_eq!(
        st(&mut h).ui.dock.leaves(),
        2,
        "{:?}",
        st(&mut h).ui.dock.layout.note_order()
    );
    shot(&mut h, "newnote_dock_split");
    h.get_by_label("Close New tab").click();
    settle(&mut h);
    assert_eq!(st(&mut h).ui.dock.leaves(), 1, "the emptied pane goes away");
    assert_eq!(
        blank_ids(&mut h),
        vec![welcome],
        "no new tab while one is left"
    );
    h.get_by_label("Close Welcome.md").click();
    settle(&mut h);
    let last = blank_ids(&mut h);
    assert_eq!(last.len(), 1);
    assert!(last[0] != welcome && st(&mut h).tabs.tabs[0].is_blank());
    shot(&mut h, "newnote_dock_last_closed");
}

#[cfg(feature = "quotes")]
fn shown_quote(h: &H) -> String {
    h.query_all_by_role(Role::Label)
        .filter_map(|n| n.accesskit_node().value())
        .find(|l| l.starts_with("Quote "))
        .unwrap_or_default()
}

#[cfg(feature = "quotes")]
#[test]
fn every_new_tab_keeps_its_own_quote() {
    let fx = Fx::new();
    let file = fx.journal().join("quotes.txt");
    let lines: String = (0..40)
        .map(|i| format!("Quote {i} - Author {i}\n"))
        .collect();
    std::fs::write(&file, lines).expect("write");
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.newtab_quotes_file = file.display().to_string();
    let mut h = harness(o);
    st(&mut h).commands.push(Command::CloseAllTabs);
    settle(&mut h);
    let t0 = std::time::Instant::now();
    while shown_quote(&h).is_empty() && t0.elapsed().as_secs() < 10 {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let first = shown_quote(&h);
    assert!(!first.contains("Author"), "{first:?}");
    assert!(
        h.query_all_by_role(Role::Label)
            .filter_map(|n| n.accesskit_node().value())
            .any(|l| l.starts_with("— Author ")),
        "the author is its own line"
    );
    h.set_size(egui::vec2(700.0, 500.0));
    wait_background_idle(&mut h);
    assert_eq!(shown_quote(&h), first, "a resize keeps the quote");
    let mut seen = std::collections::HashSet::new();
    for _ in 0..8 {
        st(&mut h).commands.push(Command::NewTab);
        settle(&mut h);
        seen.insert(shown_quote(&h));
    }
    assert!(seen.len() > 1, "new tabs pick again: {seen:?}");
    st(&mut h).commands.push(Command::ActivateTab(0));
    settle(&mut h);
    assert_eq!(
        shown_quote(&h),
        first,
        "switching back shows the tab's quote"
    );
    shot(&mut h, "newnote_tab_quote");
}

#[test]
fn typing_right_after_closing_the_last_tab_starts_a_note_in_the_fresh_tab() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let p = fx.notes().join("Welcome.md");
    st(&mut h).commands.push(Command::OpenPath {
        path: p,
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    st(&mut h).commands.push(Command::CloseAllTabs);
    settle(&mut h);
    st(&mut h).commands.push(Command::OpenPath {
        path: fx.notes().join("Ideas.md"),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    assert_eq!(blank_ids(&mut h).len(), 1);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::W);
    settle(&mut h);
    assert!(st(&mut h).tabs.active_is_empty());
    assert!(
        !h.ctx.text_edit_focused(),
        "the fresh page has the keyboard"
    );
    h.event(egui::Event::Text("hello".into()));
    settle(&mut h);
    let s = st(&mut h);
    let path = s
        .tabs
        .active_path()
        .map(std::path::Path::to_path_buf)
        .expect("an untitled note");
    assert!(s.tabs.is_untitled(&path));
    assert_eq!(
        s.docs.get(&path).map(|d| d.text.clone()).as_deref(),
        Some("hello")
    );
    shot(&mut h, "newnote_typed_after_close");
}

fn prompt_value(h: &mut H) -> Option<(String, String)> {
    match &st(h).dialogs.current {
        Some(Dialog::Prompt { value, hint, .. }) => Some((value.clone(), hint.clone())),
        _ => None,
    }
}

#[test]
fn a_new_folder_starts_empty_with_a_faint_hint() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h)
        .commands
        .push(Command::NewFolder { parent: None });
    settle(&mut h);
    assert_eq!(
        prompt_value(&mut h),
        Some((String::new(), "New folder".into()))
    );
    shot(&mut h, "naming_new_folder_hint");
    h.get_by_label("Create folder").click();
    settle(&mut h);
    assert!(fx.notes().join("New folder").is_dir());
}

#[test]
fn an_invalid_name_keeps_the_dialog_open_and_marks_the_characters() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    new_note(&mut h);
    h.event(egui::Event::Text("a:b?".into()));
    settle(&mut h);
    h.get_by_label("Not allowed in a name: \":\" \"?\"");
    shot(&mut h, "naming_invalid_marked");
    assert!(
        h.get_by_label("Create note").accesskit_node().is_disabled(),
        "no create while the name is invalid"
    );
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    assert!(prompt_value(&mut h).is_some(), "the dialog stays open");
    assert!(st(&mut h).status.current().is_none(), "no status error");
    h.key_press(egui::Key::Backspace);
    h.key_press(egui::Key::Backspace);
    h.key_press(egui::Key::Backspace);
    settle(&mut h);
    assert!(
        h.query_by_label("Not allowed in a name: \":\" \"?\"")
            .is_none()
    );
    h.get_by_label("Create note").click();
    settle(&mut h);
    assert!(fx.notes().join("a.md").exists());
}

#[test]
fn f2_rename_selects_the_name_offers_the_extension_and_works_twice() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h).commands.push(Command::OpenPath {
        path: fx.notes().join("Ideas.md"),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    wait_background_idle(&mut h);
    for (n, name) in ["First", "Second"].into_iter().enumerate() {
        h.key_press(egui::Key::F2);
        settle(&mut h);
        let old = if n == 0 { "Ideas" } else { "First" };
        assert_eq!(prompt_value(&mut h), Some((old.into(), String::new())));
        assert_eq!(ext_shown(&h), ".md");
        if n == 0 {
            shot(&mut h, "naming_rename");
        }
        h.event(egui::Event::Text(name.into()));
        settle(&mut h);
        h.key_press(egui::Key::Enter);
        let renamed = fx.notes().join(format!("{name}.md"));
        wait_until(&mut h, "rename or link question", |h| {
            match &st(h).dialogs.current {
                Some(Dialog::Confirm { details, .. }) => !details.starts_with("Reading"),
                _ => renamed.exists(),
            }
        });
        if matches!(st(&mut h).dialogs.current, Some(Dialog::Confirm { .. })) {
            h.get_by_role_and_label(Role::Button, "Update").click();
        }
        wait_until(&mut h, "the selected name replaced", |_| renamed.exists());
        wait_background_idle(&mut h);
        assert!(st(&mut h).status.current().is_none_or(|m| !m.error));
    }
}

#[test]
fn the_extension_dropdown_takes_typing_at_once() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    new_note(&mut h);
    h.get_by_role_and_label(Role::ComboBox, "File extension")
        .click();
    settle(&mut h);
    h.event(egui::Event::Text("typ".into()));
    settle(&mut h);
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    assert_eq!(ext_shown(&h), ".typ");
    h.event(egui::Event::Text("Doc".into()));
    settle(&mut h);
    assert_eq!(
        prompt_value(&mut h).map(|v| v.0),
        Some("Doc".into()),
        "the name field has the keyboard again"
    );
}

#[test]
fn rename_changes_the_extension_without_adding_it_to_the_note_list() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    std::fs::write(fx.notes().join("data.csv"), "a,b").expect("write");
    let exts = st(&mut h).config.note_exts.clone();
    st(&mut h).commands.push(Command::OpenPath {
        path: fx.notes().join("Ideas.md"),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    h.key_press(egui::Key::F2);
    settle(&mut h);
    h.get_by_role_and_label(Role::ComboBox, "File extension")
        .click();
    settle(&mut h);
    h.event(egui::Event::Text("txt".into()));
    settle(&mut h);
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    assert_eq!(ext_shown(&h), ".txt");
    shot(&mut h, "r2-rename-other-extension");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Rename")
        .click();
    settle(&mut h);
    wait_background_idle(&mut h);
    if matches!(st(&mut h).dialogs.current, Some(Dialog::Confirm { .. })) {
        h.get_by_role_and_label(Role::Button, "Update").click();
        settle(&mut h);
        wait_background_idle(&mut h);
    }
    assert!(fx.notes().join("Ideas.txt").exists());
    assert_eq!(
        st(&mut h).config.note_exts,
        exts,
        "the note list is unchanged"
    );
    st(&mut h).commands.push(Command::Rename {
        path: fx.notes().join("data.csv"),
    });
    settle(&mut h);
    assert_eq!(ext_shown(&h), ".csv", "any file offers its own extension");
}

#[test]
fn rename_link_dialog_lists_each_change_and_can_remember_the_choice() {
    let fx = Fx::new();
    std::fs::write(fx.notes().join("Old.md"), "x").expect("write");
    std::fs::write(fx.notes().join("Linker.md"), "top\nsee [[Old]] here\n").expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h)
        .indexer
        .wait_idle(std::time::Duration::from_secs(10));
    st(&mut h).commands.push(Command::Rename {
        path: fx.notes().join("Old.md"),
    });
    settle(&mut h);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(egui::Event::Text("New".into()));
    settle(&mut h);
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    wait_background_idle(&mut h);
    h.get_by_label("Update links in 1 note?");
    for _ in wait_frames() {
        let reading = matches!(
            &st(&mut h).dialogs.current,
            Some(Dialog::Confirm { details, .. }) if details == "Reading the notes…"
        );
        if !reading {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        h.step();
    }
    let details = match &st(&mut h).dialogs.current {
        Some(Dialog::Confirm { details, .. }) => details.clone(),
        _ => panic!("link dialog"),
    };
    assert_eq!(
        details,
        "Linker.md\n  2: see [[Old]] here\n  → see [[New]] here"
    );
    shot(&mut h, "r2-rename-link-preview");
    h.get_by_label("Always use this option").click();
    settle(&mut h);
    h.get_by_role_and_label(Role::Button, "Update").click();
    settle(&mut h);
    wait_background_idle(&mut h);
    assert!(fx.notes().join("New.md").exists());
    assert_eq!(
        st(&mut h).config.update_links,
        iron_sheets_core::config::UpdateLinks::Always
    );
}

#[test]
fn new_note_shows_its_folder_on_one_line_that_opens_the_list() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    new_note(&mut h);
    assert!(h.query_by_label("Filter folders").is_none(), "list closed");
    let folder = h.get_by_label_contains("Folder: notes");
    let name = h.get_by_role_and_label(Role::TextInput, "Name");
    assert!(name.rect().top() < folder.rect().top(), "Name comes first");
    folder.click();
    settle(&mut h);
    h.get_by_label("Filter folders");
    shot(&mut h, "newnote_folder_open");
}

#[test]
fn new_folder_names_the_folder_it_goes_into() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h).commands.push(Command::NewFolder {
        parent: Some(fx.notes().join("Projects")),
    });
    settle(&mut h);
    h.get_by_label_contains("In folder: Projects");
}
