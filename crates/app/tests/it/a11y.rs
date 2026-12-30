use crate::common::*;
use egui::accesskit::Role;
use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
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
