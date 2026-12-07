use crate::common::*;
use egui::{Event, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::command::Command;
use iron_sheets::state::{AppState, SidebarView};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn open_note(h: &mut H, name: &str) {
    let p = st(h).workspace.roots[0].join(name);
    st(h).commands.push(Command::OpenPath {
        path: p,
        new_tab: true,
        line: None,
    });
    settle(h);
}

fn strip_icon(h: &H, label: &str) -> egui::Rect {
    h.query_all_by_label(label)
        .find(|n| n.accesskit_node().role() == egui::Role::Button)
        .map(|n| n.rect())
        .unwrap_or_else(|| panic!("strip icon {label}"))
}

fn panel_tab(h: &H, label: &str) -> Option<egui::Rect> {
    h.query_all_by_label(label)
        .find(|n| n.accesskit_node().role() == egui::Role::Tab)
        .map(|n| n.rect())
}

fn headings(h: &mut H) -> Vec<String> {
    st(h)
        .ui
        .outline
        .model
        .headings()
        .iter()
        .map(|x| x.text.clone())
        .collect()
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
    h.step();
    h.event(Event::PointerButton {
        pos: to,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
    settle(h);
}

fn main_leaf(h: &mut H) -> egui::Rect {
    st(h)
        .ui
        .dock
        .state
        .iter_leaves()
        .find(|(p, _)| p.surface.is_main())
        .map(|(_, l)| l.rect)
        .expect("main leaf")
}

#[test]
fn outline_dragged_into_the_main_dock_follows_the_note_ctrl_b_and_a_restart() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_note(&mut h, "Welcome.md");
    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Outline));
    settle(&mut h);
    assert!(
        panel_tab(&h, "Outline panel").is_none(),
        "one view in the sidebar has no tab bar, as before"
    );
    let from = strip_icon(&h, "Outline");
    let leaf = main_leaf(&mut h);
    drag(
        &mut h,
        from.center(),
        egui::pos2(leaf.right() - 20.0, leaf.center().y),
    );
    let s = st(&mut h);
    assert!(s.ui.dock.in_main(SidebarView::Outline), "outline moved");
    assert!(
        s.ui.dock
            .side
            .find_tab(&SidebarView::Outline.tab_id())
            .is_none(),
        "and left the sidebar"
    );
    assert_eq!(s.ui.dock.leaves(), 2, "a split next to the note");
    assert_eq!(s.ui.dock.side.main_surface().num_tabs(), 0);
    assert_eq!(headings(&mut h), ["Welcome"]);
    shot(&mut h, "sidepane_dock_outline_split");

    open_note(&mut h, "Reading.md");
    assert_eq!(headings(&mut h), ["Reading", "Books", "Papers"]);
    assert!(panel_tab(&h, "Outline panel").is_some());
    shot(&mut h, "sidepane_dock_outline_follows");

    st(&mut h).commands.push(Command::ToggleSidebar);
    settle(&mut h);
    assert!(!st(&mut h).config.sidebar_visible);
    assert!(
        panel_tab(&h, "Outline panel").is_some(),
        "Ctrl+B hides the sidebar, not the docked outline"
    );
    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Outline));
    settle(&mut h);
    assert!(
        !st(&mut h).config.sidebar_visible,
        "focusing a view docked in the main area leaves the sidebar alone"
    );
    shot(&mut h, "sidepane_dock_sidebar_hidden");
    st(&mut h).commands.push(Command::ToggleSidebar);
    settle(&mut h);
    h.state_mut().app().on_quit();
    drop(h);

    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    let s = st(&mut h);
    assert!(s.ui.dock.in_main(SidebarView::Outline), "layout restored");
    assert!(
        s.ui.dock.side.main_surface().num_tabs() > 0,
        "sidebar has a view"
    );
    assert!(panel_tab(&h, "Outline panel").is_some());
    shot(&mut h, "sidepane_dock_restored");

    let o = panel_tab(&h, "Outline panel").expect("outline tab");
    let files = strip_icon(&h, "Files");
    drag(
        &mut h,
        o.left_center() + egui::vec2(8.0, 0.0),
        files.center() + egui::vec2(60.0, 200.0),
    );
    let s = st(&mut h);
    assert!(!s.ui.dock.in_main(SidebarView::Outline), "dragged back");
    assert!(
        s.ui.dock
            .side
            .find_tab(&SidebarView::Outline.tab_id())
            .is_some()
    );
    assert_eq!(s.ui.dock.leaves(), 1);
    assert_eq!(s.ui.dock.side.main_surface().num_tabs(), 2);
    assert!(
        panel_tab(&h, "Files panel").is_some() && panel_tab(&h, "Outline panel").is_some(),
        "two views stack as tabs in the sidebar"
    );
    shot(&mut h, "sidepane_dock_back_in_sidebar");
}

#[test]
fn an_old_session_without_a_sidebar_layout_loads_todays_layout() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    open_note(&mut h, "Welcome.md");
    st(&mut h)
        .ui
        .dock
        .dock_view(SidebarView::Files.tab_id(), false, None);
    settle(&mut h);
    assert!(st(&mut h).ui.dock.in_main(SidebarView::Files));
    h.state_mut().app().on_quit();
    drop(h);
    let store = iron_sheets_core::workspace::WorkspaceStore::new(&fx.dirs());
    let mut ws = store.load("test").expect("saved workspace");
    let dock = ws.session.dock.as_mut().expect("saved dock");
    assert!(dock.sidebar.is_none(), "Files left the sidebar empty");
    dock.main = iron_sheets_core::workspace::DockNode::Leaf {
        tabs: vec![0],
        active: 0,
    };
    store.save(&ws).expect("save");

    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    let s = st(&mut h);
    let view = s.sidebar_view;
    assert!(!s.ui.dock.in_main(SidebarView::Files));
    assert_eq!(
        s.ui.dock
            .side
            .iter_all_tabs()
            .map(|(_, t)| *t)
            .collect::<Vec<_>>(),
        vec![view.tab_id()],
        "one sidebar leaf with the current view"
    );
    shot(&mut h, "sidepane_dock_old_session");
}
