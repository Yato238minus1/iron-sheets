use crate::common::*;
use egui::accesskit::{
    Action, ActionData, ActionRequest, Live, Role, TextPosition, TextSelection, Toggled, TreeId,
};
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::command::Command;
use iron_sheets_core::config::ViewMode;
use std::time::Duration;

type H = Harness<'static, Slot>;

fn open(fx: &Fx, name: &str, text: &str) -> H {
    std::fs::write(fx.notes().join(name), text).expect("write note");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.state_mut()
        .app()
        .state
        .indexer
        .wait_idle(Duration::from_secs(10));
    h.get_all_by_label(name)
        .next()
        .expect("file in tree")
        .click();
    settle(&mut h);
    h
}

fn focused(h: &H) -> (Role, String) {
    let f = h
        .query_all(egui_kittest::kittest::By::new().predicate(|n| n.is_focused() && !n.is_hidden()))
        .next()
        .expect("something has the focus");
    let n = f.accesskit_node();
    (n.role(), n.label().unwrap_or_default())
}

fn press(h: &mut H, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    settle(h);
}

#[test]
fn palette_arrows_move_the_screen_reader_to_the_selected_row() {
    let fx = Fx::new();
    let mut h = open(&fx, "A.md", "text\n");
    press(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    let (role, first) = focused(&h);
    assert_eq!(role, Role::ListBoxOption, "{first}");
    press(&mut h, Modifiers::NONE, Key::ArrowDown);
    let (role, second) = focused(&h);
    assert_eq!(role, Role::ListBoxOption);
    assert_ne!(first, second);
}

#[test]
fn completion_popup_selection_is_announced_from_the_editor() {
    let fx = Fx::new();
    let mut h = open(&fx, "T.md", "");
    h.get_by_role(Role::MultilineTextInput).type_text("[[Id");
    settle(&mut h);
    assert_eq!(focused(&h).1.trim(), "Ideas");
    press(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(focused(&h).0, Role::MultilineTextInput);
}

fn editor_doc(h: &mut H, name: &str) -> (String, std::ops::Range<usize>) {
    let state = &mut h.state_mut().app().state;
    let tab = state.tabs.active_tab().expect("tab");
    let sel = tab.sel.primary();
    let range = sel.anchor..sel.head;
    let path = tab.path.clone();
    assert!(path.ends_with(name));
    (state.docs.get(&path).expect("doc").text.clone(), range)
}

fn runs(h: &H) -> Vec<(egui::accesskit::NodeId, String)> {
    h.get_by_role(Role::MultilineTextInput)
        .accesskit_node()
        .children()
        .filter(|n| n.role() == Role::TextRun)
        .map(|n| (n.locate().0, n.value().unwrap_or_default()))
        .collect()
}

fn ask(h: &mut H, action: Action, target: egui::accesskit::NodeId, data: Option<ActionData>) {
    h.input_mut()
        .events
        .push(egui::Event::AccessKitActionRequest(ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: target,
            data,
        }));
    settle(h);
}

fn select(
    h: &mut H,
    anchor: (egui::accesskit::NodeId, usize),
    focus: (egui::accesskit::NodeId, usize),
) {
    let editor = h
        .get_by_role(Role::MultilineTextInput)
        .accesskit_node()
        .locate()
        .0;
    let at = |(node, character_index)| TextPosition {
        node,
        character_index,
    };
    let data = ActionData::SetTextSelection(TextSelection {
        anchor: at(anchor),
        focus: at(focus),
    });
    ask(h, Action::SetTextSelection, editor, Some(data));
}

#[test]
fn a_screen_reader_can_move_the_caret_and_select() {
    let fx = Fx::new();
    let long = "word ".repeat(80);
    let text = format!("# Üb\n\n{long}\nlast line\n");
    let mut h = open(&fx, "S.md", &text);
    let r = runs(&h);
    let last = r
        .iter()
        .find(|(_, v)| v == "last line\n")
        .expect("last run")
        .0;
    let wrapped = r
        .iter()
        .filter(|(_, v)| v.starts_with("word"))
        .nth(1)
        .expect("wrapped")
        .0;

    select(&mut h, (last, 0), (last, 4));
    let (t, sel) = editor_doc(&mut h, "S.md");
    assert_eq!(&t[sel], "last");

    let before = editor_doc(&mut h, "S.md").1;
    select(&mut h, (last, 500), (last, 500));
    select(&mut h, (egui::accesskit::NodeId(7), 0), (last, 0));
    assert_eq!(editor_doc(&mut h, "S.md").1, before);

    let row = r
        .iter()
        .find(|(id, _)| *id == wrapped)
        .expect("row")
        .1
        .clone();
    select(&mut h, (wrapped, 0), (wrapped, 4));
    let (t, sel) = editor_doc(&mut h, "S.md");
    assert!(sel.start > t.find("word").expect("first word"), "{sel:?}");
    assert!(row.starts_with(&t[sel]));
}

#[test]
fn a_screen_reader_can_scroll_a_text_run_into_view() {
    let fx = Fx::new();
    let text: String = (0..300).map(|i| format!("line {i}\n")).collect();
    let mut h = open(&fx, "L.txt", &text);
    let offset = |h: &mut H| {
        let state = &mut h.state_mut().app().state;
        state.tabs.active_tab().expect("tab").editor_scroll.offset
    };
    let caret = editor_doc(&mut h, "L.txt").1;
    for _ in 0..2 {
        let below = runs(&h).pop().expect("runs").0;
        ask(&mut h, Action::ScrollIntoView, below, None);
    }
    assert!(offset(&mut h) > 0.0);
    assert_eq!(editor_doc(&mut h, "L.txt").1, caret);
}

#[test]
fn f6_moves_the_keyboard_between_the_sidebar_and_the_note() {
    let fx = Fx::new();
    let mut h = open(&fx, "A.md", "text\n");
    let in_editor = |h: &H| focused(h).0 == Role::MultilineTextInput;
    assert!(in_editor(&h));
    for (m, what) in [(Modifiers::NONE, "F6"), (Modifiers::SHIFT, "Shift+F6")] {
        press(&mut h, m, Key::F6);
        assert_eq!(focused(&h).0, Role::TreeItem, "{what} reaches the sidebar");
        press(&mut h, m, Key::F6);
        assert!(in_editor(&h), "{what} leaves the sidebar");
    }
    press(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::E);
    assert_eq!(focused(&h).0, Role::TreeItem);
    press(&mut h, Modifiers::NONE, Key::F6);
    assert!(in_editor(&h), "also when another command moved there");
    press(&mut h, Modifiers::COMMAND, Key::B);
    press(&mut h, Modifiers::NONE, Key::F6);
    assert!(
        !h.state_mut().app().state.config.sidebar_visible,
        "a hidden sidebar stays hidden"
    );
    assert!(in_editor(&h));
}

fn open_preview(fx: &Fx, name: &str, text: &str) -> H {
    let mut h = open(fx, name, text);
    h.state_mut()
        .app()
        .state
        .commands
        .push(Command::SetViewMode(ViewMode::Preview));
    settle(&mut h);
    wait_background_idle(&mut h);
    h
}

fn active(h: &mut H) -> String {
    let tab = h.state_mut().app().state.tabs.active_tab().expect("tab");
    tab.path
        .file_name()
        .expect("name")
        .to_string_lossy()
        .into_owned()
}

#[test]
fn messages_are_live_regions_and_progress_is_not() {
    let fx = Fx::new();
    let mut h = open(&fx, "A.md", "text\n");
    let live = |h: &H, text: &str| {
        h.get_all(egui_kittest::kittest::By::new().predicate(|n| {
            n.value().as_deref() == Some(text) || n.label().as_deref() == Some(text)
        }))
        .next()
        .expect("shown")
        .accesskit_node()
        .live()
    };
    h.state_mut().app().state.status.info("Note saved");
    settle(&mut h);
    assert_eq!(live(&h, "Note saved"), Live::Polite);
    h.state_mut().app().state.status.error("no room");
    settle(&mut h);
    assert_eq!(live(&h, "Error: no room"), Live::Assertive);
    let long = "long message ".repeat(30);
    h.state_mut().app().state.status.info(long.clone());
    settle(&mut h);
    assert_eq!(live(&h, &long), Live::Polite);
    h.state_mut().app().state.notify("Moved A.md", None, 30);
    settle(&mut h);
    assert_eq!(live(&h, "Moved A.md"), Live::Polite);
    h.state_mut().app().state.status.msgs.clear();
    h.state_mut().app().state.journal.restoring = 1;
    h.step();
    assert_eq!(live(&h, "Restoring from the trash…"), Live::Off);
}

#[test]
fn preview_task_boxes_have_a_name_and_a_state() {
    let fx = Fx::new();
    let h = open_preview(&fx, "K.md", "- [ ] buy milk\n- [x] pay rent\n");
    for (name, want) in [("buy milk", Toggled::False), ("pay rent", Toggled::True)] {
        let n = h.get_by_role_and_label(Role::CheckBox, name);
        assert_eq!(n.accesskit_node().toggled(), Some(want), "{name}");
    }
}

#[test]
fn preview_links_are_reached_by_tab_in_reading_order_and_opened_by_enter() {
    let fx = Fx::new();
    let long = "wrapping words ".repeat(20);
    let text = format!(
        "[[Ideas]] then [**bold** and plain](https://example.com)\n\n[{long}](https://example.org)\n\n{}[far away](https://example.net)\n",
        "filler\n\n".repeat(80)
    );
    let mut h = open_preview(&fx, "K.md", &text);
    let links = |h: &H| -> Vec<String> {
        h.query_all_by_role(Role::Link)
            .map(|n| n.accesskit_node().label().unwrap_or_default())
            .collect()
    };
    assert_eq!(links(&h), ["Ideas", "bold and plain", long.trim()]);
    let mut seen = Vec::new();
    for _ in 0..80 {
        press(&mut h, Modifiers::NONE, Key::Tab);
        let (role, name) = focused(&h);
        if role == Role::Link {
            if seen.contains(&name) {
                break;
            }
            seen.push(name);
        }
    }
    assert_eq!(seen, ["Ideas", "bold and plain", long.trim()]);
    shot(&mut h, "a11y_link_focus");
    for _ in 0..80 {
        if focused(&h) == (Role::Link, "Ideas".to_string()) {
            break;
        }
        press(&mut h, Modifiers::NONE, Key::Tab);
    }
    press(&mut h, Modifiers::NONE, Key::Enter);
    wait_background_idle(&mut h);
    assert_eq!(active(&mut h), "Ideas.md");
}

#[test]
fn a_screen_reader_can_activate_a_preview_link() {
    let fx = Fx::new();
    let mut h = open_preview(&fx, "K.md", "[[Ideas]]\n");
    let link = h
        .get_by_role_and_label(Role::Link, "Ideas")
        .accesskit_node()
        .locate()
        .0;
    ask(&mut h, Action::Click, link, None);
    wait_background_idle(&mut h);
    assert_eq!(active(&mut h), "Ideas.md");
}

#[test]
fn tab_reaches_the_tabs_before_the_view_buttons_to_their_right() {
    let fx = Fx::new();
    let mut h = open_preview(&fx, "K.md", "text\n");
    let mut order = Vec::new();
    for _ in 0..80 {
        press(&mut h, Modifiers::NONE, Key::Tab);
        order.push(focused(&h));
    }
    let start = order
        .iter()
        .position(|f| f.1 == "New tab")
        .expect("the new tab button");
    let after: Vec<&str> = order[start + 1..]
        .iter()
        .take(3)
        .map(|f| f.1.as_str())
        .collect();
    assert_eq!(after, ["K.md", "Close K.md", "Source"], "{order:?}");
}
