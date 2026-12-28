use crate::common::*;
use egui::{Event, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::command::Command;
use iron_sheets::state::{AppState, SidebarView};
use iron_sheets_app_core::layout::{Area, DockOp};
use iron_sheets_core::workspace::TreeView;
use std::path::PathBuf;

type H = Harness<'static, Slot>;

const TREE: u64 = SidebarView::TREE_BASE;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn strip_icon(h: &H, label: &str) -> egui::Rect {
    h.query_all_by_label(label)
        .find(|n| n.accesskit_node().role() == egui::Role::Button)
        .map_or_else(|| panic!("strip icon {label}"), |n| n.rect())
}

fn drag(h: &mut H, from: Pos2, to: Pos2) {
    h.event(Event::PointerMoved(from));
    h.step();
    h.event(Event::PointerButton {
        pos: from,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.step();
    for k in 1..=12 {
        h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 12.0)));
        h.step();
    }
    h.event(Event::PointerButton {
        pos: to,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
    settle(h);
}

fn click_at(h: &mut H, pos: Pos2, button: PointerButton) {
    h.event(Event::PointerMoved(pos));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    settle(h);
}

fn label_in(h: &H, label: &str, area: egui::Rect) -> Pos2 {
    h.query_all_by_label(label)
        .map(|n| n.rect())
        .find(|r| area.contains(r.center()))
        .unwrap_or_else(|| panic!("{label} inside {area:?}"))
        .center()
}

fn rect_of(h: &mut H, tab: u64) -> egui::Rect {
    st(h).ui.dock.group_rect(tab).expect("drawn")
}

fn saved(h: &mut H, id: u64) -> Option<TreeView> {
    st(h)
        .dock_layout
        .as_ref()
        .and_then(|l| l.trees.iter().find(|t| t.id == id).cloned())
}

fn files_view(fx: &Fx) -> H {
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Files));
    settle(&mut h);
    h
}

#[test]
fn dragging_the_files_button_into_the_main_area_opens_a_second_tree_and_keeps_the_first() {
    let fx = Fx::new();
    let mut h = files_view(&fx);
    let from = strip_icon(&h, "Files").center();
    let to = h.ctx.content_rect().center() + egui::vec2(150.0, 0.0);
    drag(&mut h, from, to);
    assert_eq!(
        area_of(&mut h, TREE),
        Some(Area::Main),
        "a copy in the main area"
    );
    assert!(
        in_sidebar(&mut h, SidebarView::Files.tab_id()),
        "the sidebar keeps its tree"
    );
    let projects = fx.notes().join("Projects");
    let r = rect_of(&mut h, TREE);
    let at = label_in(&h, "Projects", r);
    click_at(&mut h, at, PointerButton::Primary);
    assert!(
        saved(&mut h, TREE).is_some_and(|t| t.expanded.contains(&projects)),
        "the copy opened Projects"
    );
    assert!(
        !st(&mut h).tree.is_expanded(&projects),
        "the sidebar tree did not"
    );
    let r = rect_of(&mut h, TREE);
    label_in(&h, "Plan.md", r);
    shot(&mut h, "tree_instances_two_states");
}

#[test]
fn another_tree_opens_below_and_tree_commands_go_to_the_tree_used_last() {
    let fx = Fx::new();
    let mut h = files_view(&fx);
    st(&mut h).commands.push(Command::Dock(DockOp::AnotherTree));
    settle(&mut h);
    assert!(in_sidebar(&mut h, TREE), "the copy joins the sidebar");
    let (base, copy) = (
        rect_of(&mut h, SidebarView::Files.tab_id()),
        rect_of(&mut h, TREE),
    );
    assert!(copy.top() >= base.bottom() - 1.0, "below the first tree");

    let at = label_in(&h, "Ideas.md", copy);
    click_at(&mut h, at, PointerButton::Secondary);
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    let old = fx.notes().join("Projects/Archive/Old.md");
    let archive = fx.notes().join("Projects/Archive");
    st(&mut h).commands.push(Command::RevealInTree(old));
    settle(&mut h);
    assert!(
        saved(&mut h, TREE).is_some_and(|t| t.expanded.contains(&archive)),
        "the tree used last reveals"
    );
    assert!(!st(&mut h).tree.is_expanded(&archive), "the other does not");

    let projects = fx.notes().join("Projects");
    st(&mut h)
        .commands
        .push(Command::ShowOnlyFolder(projects.clone()));
    settle(&mut h);
    assert_eq!(
        saved(&mut h, TREE).map(|t| t.focus),
        Some(vec![projects.clone()])
    );
    assert!(st(&mut h).tree.focuses().is_empty());
    assert!(
        h.query_all_by_label("Show the whole tree (Esc)").count() == 1,
        "only the copy has the header to go back"
    );
    shot(&mut h, "tree_instances_show_only_in_the_copy");

    let base = rect_of(&mut h, SidebarView::Files.tab_id());
    let at = label_in(&h, "Ideas.md", base);
    click_at(&mut h, at, PointerButton::Secondary);
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    let journal: PathBuf = fx.notes().join("Projects/Archive");
    st(&mut h)
        .commands
        .push(Command::ShowOnlyFolder(journal.clone()));
    settle(&mut h);
    assert_eq!(st(&mut h).tree.focuses(), [journal]);
    assert_eq!(
        saved(&mut h, TREE).map(|t| t.focus),
        Some(vec![projects]),
        "the copy keeps its own"
    );

    let copy = rect_of(&mut h, TREE);
    h.query_all_by_label("Archive")
        .find(|n| copy.contains(n.rect().center()))
        .expect("a row of the copy")
        .focus();
    settle(&mut h);
    let notes = fx.notes();
    st(&mut h)
        .commands
        .push(Command::ShowOnlyFolder(notes.clone()));
    settle(&mut h);
    assert_eq!(
        saved(&mut h, TREE).map(|t| t.focus),
        Some(vec![notes]),
        "keyboard focus in the copy makes it the tree used last"
    );

    let tab = h
        .query_all_by_label("File tree 2")
        .find(|n| n.accesskit_node().role() == egui::Role::Tab)
        .map(|n| n.rect().center())
        .expect("copy tab");
    click_at(&mut h, tab, PointerButton::Secondary);
    h.get_by_label("Close").click();
    settle(&mut h);
    assert_eq!(area_of(&mut h, TREE), None);
    assert!(saved(&mut h, TREE).is_none(), "its state is dropped");
}

#[test]
fn a_reveal_into_a_tree_in_a_hidden_sidebar_shows_the_sidebar() {
    let fx = Fx::new();
    let mut h = files_view(&fx);
    st(&mut h).commands.push(Command::Dock(DockOp::AnotherTree));
    settle(&mut h);
    let copy = rect_of(&mut h, TREE);
    let at = label_in(&h, "Ideas.md", copy);
    click_at(&mut h, at, PointerButton::Secondary);
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    st(&mut h).config.sidebar_visible = false;
    settle(&mut h);
    let archive = fx.notes().join("Projects/Archive");
    st(&mut h)
        .commands
        .push(Command::RevealInTree(archive.join("Old.md")));
    settle(&mut h);
    assert!(st(&mut h).config.sidebar_visible, "the sidebar opens again");
    assert!(
        saved(&mut h, TREE).is_some_and(|t| t.expanded.contains(&archive)),
        "the copy revealed it"
    );
    let copy = rect_of(&mut h, TREE);
    label_in(&h, "Old.md", copy);
    let focused = h
        .ctx
        .memory(egui::Memory::focused)
        .and_then(|id| h.ctx.read_response(id));
    assert!(
        focused.is_some_and(|r| copy.contains(r.rect.center())),
        "the keyboard lands in the copy"
    );
}

#[test]
fn focus_sidebar_goes_to_the_tree_used_last() {
    let fx = Fx::new();
    let mut h = files_view(&fx);
    st(&mut h).commands.push(Command::Dock(DockOp::AnotherTree));
    settle(&mut h);
    let focused_in = |h: &H, area: egui::Rect| {
        let f = h.ctx.memory(egui::Memory::focused);
        f.and_then(|f| h.ctx.read_response(f))
            .is_some_and(|r| area.contains(r.rect.center()))
    };
    let base = SidebarView::Files.tab_id();
    for tree in [TREE, base] {
        let area = rect_of(&mut h, tree);
        let at = label_in(&h, "Ideas.md", area);
        click_at(&mut h, at, PointerButton::Primary);
        st(&mut h).focus_editor = true;
        settle(&mut h);
        assert!(!focused_in(&h, area));
        st(&mut h).commands.push(Command::FocusSidebar);
        settle(&mut h);
        let area = rect_of(&mut h, tree);
        assert!(focused_in(&h, area), "tree {tree}");
    }
}
