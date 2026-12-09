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
    h.get_by_label("OK").click();
    settle(&mut h);
    assert!(fx.notes().join("Untitled.md").exists(), "an empty name takes the hint");
}

#[test]
fn the_extension_dropdown_picks_adds_and_remembers_an_extension() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    new_note(&mut h);
    h.get_by_role_and_label(Role::ComboBox, "File extension").click();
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
    h.get_by_label("OK").click();
    settle(&mut h);
    assert!(fx.notes().join("Untitled.log").exists());
    assert_eq!(st(&mut h).config.note_ext, "log");

    new_note(&mut h);
    assert_eq!(ext_shown(&h), ".log", "the last extension is preselected");
    h.get_by_role_and_label(Role::ComboBox, "File extension").click();
    settle(&mut h);
    h.get_by_label(".txt").click();
    settle(&mut h);
    assert_eq!(ext_shown(&h), ".txt");
    h.get_by_role_and_label(Role::TextInput, "Name").click();
    settle(&mut h);
    h.event(egui::Event::Text("Todo".into()));
    settle(&mut h);
    h.get_by_label("OK").click();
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
    assert_ne!(after, before, "the old tab is gone, a fresh one replaced it");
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
    st(&mut h).ui.dock.split_off(welcome);
    settle(&mut h);
    assert_eq!(st(&mut h).ui.dock.leaves(), 2, "{:?}", st(&mut h).ui.dock.order());
    shot(&mut h, "newnote_dock_split");
    h.get_by_label("Close New tab").click();
    settle(&mut h);
    assert_eq!(st(&mut h).ui.dock.leaves(), 1, "the emptied pane goes away");
    assert_eq!(blank_ids(&mut h), vec![welcome], "no new tab while one is left");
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
    let lines: String = (0..40).map(|i| format!("Quote {i} - Author {i}\n")).collect();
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
    assert!(first.contains(" - Author "), "{first:?}");
    h.set_size(egui::vec2(700.0, 500.0));
    settle(&mut h);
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
    assert_eq!(shown_quote(&h), first, "switching back shows the tab's quote");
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
    assert!(!h.ctx.text_edit_focused(), "the fresh page has the keyboard");
    h.event(egui::Event::Text("hello".into()));
    settle(&mut h);
    let s = st(&mut h);
    let path = s.tabs.active_path().map(|p| p.to_path_buf()).expect("an untitled note");
    assert!(s.tabs.is_untitled(&path));
    assert_eq!(s.docs.get(&path).map(|d| d.text.clone()).as_deref(), Some("hello"));
    shot(&mut h, "newnote_typed_after_close");
}
