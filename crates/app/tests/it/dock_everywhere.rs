use crate::common::*;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::command::Command;
use iron_sheets::state::{AppState, SidebarView};
use iron_sheets_app_core::layout::{Area, DockOp, Side};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn start(fx: &Fx, notes: &[&str]) -> (H, Vec<u64>) {
    let mut h = harness(fx.opts(vec![fx.notes()]));
    for n in notes {
        let path = fx.notes().join(n);
        st(&mut h).commands.push(Command::OpenPath {
            path,
            new_tab: true,
            line: None,
        });
        settle(&mut h);
    }
    let ids = notes
        .iter()
        .map(|n| {
            let tabs = &st(&mut h).tabs.tabs;
            tabs.iter().find(|t| t.path.ends_with(n)).expect("tab").id
        })
        .collect();
    (h, ids)
}

fn tab(h: &H, label: &str) -> Rect {
    h.query_all_by_role(egui::Role::Tab)
        .find(|n| n.accesskit_node().label().is_some_and(|l| l == label))
        .map_or_else(|| panic!("tab {label}"), |n| n.rect())
}

fn press(h: &mut H, pos: Pos2, pressed: bool) {
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    h.step();
}

fn hold(h: &mut H, from: Pos2, to: Pos2) {
    h.event(Event::PointerMoved(from));
    h.step();
    press(h, from, true);
    for k in 1..=12 {
        h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 12.0)));
        h.step();
    }
    h.step();
}

fn drag(h: &mut H, from: Pos2, to: Pos2) {
    hold(h, from, to);
    press(h, to, false);
    settle(h);
}

fn run(h: &mut H, op: DockOp) {
    st(h).commands.push(Command::Dock(op));
    settle(h);
}

fn group(h: &mut H, tab: u64) -> Vec<u64> {
    let layout = &st(h).ui.dock.layout;
    layout
        .find(tab)
        .map_or_else(Vec::new, |(_, g)| g.tabs().to_vec())
}

#[test]
fn a_note_goes_into_the_sidebar_and_a_view_between_two_notes() {
    let fx = Fx::new();
    let (mut h, ids) = start(&fx, &["Welcome.md", "Ideas.md"]);
    let from = tab(&h, "Ideas.md").center();
    drag(&mut h, from, pos2(100.0, 400.0));
    assert!(in_sidebar(&mut h, ids[1]), "the note is in the sidebar");
    let files = SidebarView::Files.tab_id();
    assert_eq!(
        group(&mut h, files),
        [files, ids[1]],
        "as a tab beside the files"
    );
    shot(&mut h, "dock_note_in_sidebar");
    let from = tab(&h, "Ideas.md").center();
    let to = tab(&h, "Welcome.md").right_center() + egui::vec2(30.0, 0.0);
    drag(&mut h, from, to);
    assert_eq!(group(&mut h, ids[0]), [ids[0], ids[1]], "and back");
    let icon = h
        .query_all_by_label("Outline")
        .find(|n| n.accesskit_node().role() == egui::Role::Button)
        .map(|n| n.rect().center())
        .expect("strip icon");
    let to = tab(&h, "Ideas.md").left_center() + egui::vec2(5.0, 0.0);
    drag(&mut h, icon, to);
    let outline = SidebarView::Outline.tab_id();
    assert_eq!(group(&mut h, ids[0]), [ids[0], outline, ids[1]]);
    shot(&mut h, "dock_view_between_notes");
}

#[test]
fn the_window_edge_opens_the_right_sidebar_and_it_comes_back_after_a_restart() {
    let fx = Fx::new();
    let (mut h, ids) = start(&fx, &["Welcome.md", "Ideas.md"]);
    let outline = SidebarView::Outline.tab_id();
    let width = h.ctx.content_rect().right();
    let from = tab(&h, "Ideas.md").center();
    hold(&mut h, from, pos2(width - 4.0, 400.0));
    shot(&mut h, "dock_right_edge_target");
    press(&mut h, pos2(width - 4.0, 400.0), false);
    settle(&mut h);
    assert_eq!(area_of(&mut h, ids[1]), Some(Area::Right));
    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Outline));
    settle(&mut h);
    run(&mut h, DockOp::To(Area::Right));
    assert_eq!(group(&mut h, outline), [ids[1], outline]);
    shot(&mut h, "dock_right_sidebar");
    h.state_mut().app().on_quit();
    drop(h);

    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    assert_eq!(area_of(&mut h, outline), Some(Area::Right), "restored");
    tab(&h, "Ideas.md");
    run(&mut h, DockOp::ToggleRight);
    assert!(h.query_by_label("Outline panel").is_none(), "hidden");
    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Outline));
    settle(&mut h);
    tab(&h, "Outline panel");
}

#[test]
fn a_tab_moves_between_a_window_and_a_pane() {
    let fx = Fx::new();
    let (mut h, ids) = start(&fx, &["Welcome.md", "Ideas.md", "Reading.md"]);
    let from = tab(&h, "Ideas.md").center();
    drag(&mut h, from, pos2(-60.0, 400.0));
    assert!(in_window(&mut h, ids[1]));
    let w = h.get_by_label("Ideas - iron sheets").rect();
    let grip = pos2(w.center().x, w.top() + 8.0);
    drag(&mut h, grip, grip + egui::vec2(300.0, 250.0));
    let from = tab(&h, "Reading.md").center();
    let to = tab(&h, "Ideas.md").right_center() - egui::vec2(6.0, 0.0);
    drag(&mut h, from, to);
    assert_eq!(group(&mut h, ids[1]), [ids[1], ids[2]], "into the window");
    let from = tab(&h, "Ideas.md").center();
    let to = tab(&h, "Welcome.md").left_center() + egui::vec2(4.0, 0.0);
    drag(&mut h, from, to);
    assert_eq!(group(&mut h, ids[0]), [ids[1], ids[0]], "and out of it");
    assert!(in_window(&mut h, ids[2]));
}

#[test]
fn the_free_bar_space_drags_the_whole_group() {
    let fx = Fx::new();
    let (mut h, ids) = start(&fx, &["Welcome.md", "Ideas.md", "Reading.md"]);
    split_off(st(&mut h), ids[2]);
    settle(&mut h);
    let free = tab(&h, "Ideas.md").right_center() + egui::vec2(30.0, 0.0);
    let right = st(&mut h).ui.dock.group_rect(ids[2]).expect("pane");
    drag(&mut h, free, right.center());
    assert_eq!(group(&mut h, ids[2]), [ids[2], ids[0], ids[1]]);
    assert_eq!(st(&mut h).ui.dock.leaves(), 1);
}

#[test]
fn every_move_works_without_a_mouse() {
    let fx = Fx::new();
    let (mut h, ids) = start(&fx, &["Welcome.md", "Ideas.md"]);
    let active = |h: &mut H| st(h).tabs.active_tab().map(|t| t.id);
    run(&mut h, DockOp::Split(Side::Right));
    assert_eq!(st(&mut h).ui.dock.leaves(), 2);
    run(&mut h, DockOp::FocusStep { forward: false });
    assert_eq!(active(&mut h), Some(ids[0]), "the core follows the focus");
    run(&mut h, DockOp::MoveStep { forward: true });
    assert_eq!(group(&mut h, ids[1]), [ids[1], ids[0]]);
    run(&mut h, DockOp::To(Area::Left));
    assert!(in_sidebar(&mut h, ids[0]));
    run(&mut h, DockOp::NewWindow);
    assert!(in_window(&mut h, ids[0]));
    run(&mut h, DockOp::To(Area::Main));
    assert_eq!(group(&mut h, ids[1]), [ids[1], ids[0]]);
    run(&mut h, DockOp::Split(Side::Bottom));
    run(&mut h, DockOp::Reset);
    assert_eq!(st(&mut h).ui.dock.leaves(), 1);
    assert_eq!(group(&mut h, ids[0]), [ids[1], ids[0]]);
}

#[test]
fn a_tab_moves_along_its_bar_without_a_mouse() {
    let fx = Fx::new();
    let (mut h, ids) = start(&fx, &["Welcome.md", "Ideas.md", "Reading.md"]);
    let [a, b, c] = [ids[0], ids[1], ids[2]];
    let left = DockOp::Shift { forward: false };
    let right = DockOp::Shift { forward: true };
    let steps = [
        (left, [a, c, b], false),
        (left, [c, a, b], false),
        (left, [c, a, b], true),
        (right, [a, c, b], false),
        (right, [a, b, c], false),
        (right, [a, b, c], true),
    ];
    for (i, (op, order, refused)) in steps.into_iter().enumerate() {
        st(&mut h).status.msgs.clear();
        run(&mut h, op);
        assert_eq!(group(&mut h, c), order, "step {i}");
        let said = st(&mut h).status.current();
        let told = said.is_some_and(|m| m.text.starts_with("Nothing to move"));
        assert_eq!(told, refused, "step {i}");
    }
}

#[test]
fn delete_on_a_tab_keeps_the_keyboard_on_the_tabs_and_out_of_the_note() {
    let fx = Fx::new();
    let (mut h, ids) = start(&fx, &["Welcome.md", "Ideas.md", "Reading.md", "Math.md"]);
    let text = |h: &mut H, i: usize| {
        let st = st(h);
        let t = st.tabs.tabs.iter().find(|t| t.id == ids[i]).expect("tab");
        st.docs.get(&t.path).map(|d| d.text.clone())
    };
    st(&mut h).ui.dock.layout.show(ids[1]);
    settle(&mut h);
    h.query_all_by_role(egui::Role::Tab)
        .find(|n| n.accesskit_node().label().is_some_and(|l| l == "Ideas.md"))
        .expect("tab")
        .focus();
    h.step();
    h.step();
    h.key_press(Key::Delete);
    settle(&mut h);
    let before = text(&mut h, 2).expect("the next note is shown");
    h.event(Event::Text("x".into()));
    settle(&mut h);
    assert_eq!(
        text(&mut h, 2),
        Some(before),
        "typing stays out of the note"
    );
    h.key_press(Key::Delete);
    settle(&mut h);
    assert_eq!(
        st(&mut h).ui.dock.layout.note_order(),
        [ids[0], ids[3]],
        "a second Delete closes the next tab"
    );
    h.key_press(Key::Enter);
    settle(&mut h);
    h.event(Event::Text("typed".into()));
    settle(&mut h);
    assert!(text(&mut h, 3).expect("note").contains("typed"), "Enter");
}

#[test]
fn tabs_and_splitters_take_keys() {
    let fx = Fx::new();
    let (mut h, ids) = start(&fx, &["Welcome.md", "Ideas.md", "Reading.md"]);
    let focus = |h: &mut H, label: &str| {
        h.query_all_by_role(egui::Role::Tab)
            .find(|n| n.accesskit_node().label().is_some_and(|l| l == label))
            .expect("tab")
            .focus();
        h.step();
        h.step();
    };
    focus(&mut h, "Welcome.md");
    h.key_press(Key::ArrowRight);
    h.step();
    h.step();
    h.key_press(Key::Enter);
    settle(&mut h);
    assert_eq!(st(&mut h).tabs.active_tab().map(|t| t.id), Some(ids[1]));
    focus(&mut h, "Ideas.md");
    h.key_press(Key::Delete);
    settle(&mut h);
    assert_eq!(st(&mut h).ui.dock.layout.note_order(), [ids[0], ids[2]]);
    run(&mut h, DockOp::Split(Side::Right));
    let seam = |h: &H| h.get_by_label("Resize the panes").rect();
    let before = seam(&h);
    h.get_by_label("Resize the panes").focus();
    h.step();
    h.step();
    h.key_press(Key::ArrowLeft);
    settle(&mut h);
    let after = seam(&h);
    assert!(
        (before.left() - after.left() - 24.0).abs() < 2.0,
        "{before:?} -> {after:?}"
    );
    drag(
        &mut h,
        after.center(),
        after.center() + egui::vec2(100.0, 0.0),
    );
    assert!((seam(&h).left() - after.left() - 100.0).abs() < 3.0);
}

#[test]
fn closing_to_the_right_stays_inside_the_pane() {
    let fx = Fx::new();
    let (mut h, ids) = start(&fx, &["Welcome.md", "Ideas.md", "Reading.md", "Math.md"]);
    st(&mut h).config.sidebar_visible = false;
    run(&mut h, DockOp::Split(Side::Right));
    st(&mut h).commands.push(Command::ActivateTab(2));
    settle(&mut h);
    run(&mut h, DockOp::To(Area::Right));
    assert_eq!(group(&mut h, ids[0]), [ids[0], ids[1]]);
    h.get_by_role_and_label(egui::Role::Tab, "Welcome.md")
        .click_secondary();
    settle(&mut h);
    shot(&mut h, "dock_close_right");
    h.get_by_label("Close tabs to the right").click();
    settle(&mut h);
    let left = st(&mut h).ui.dock.layout.note_order();
    assert!(!left.contains(&ids[1]), "closed: {left:?}");
    for keep in [ids[0], ids[2], ids[3]] {
        assert!(left.contains(&keep), "{keep} stays: {left:?}");
    }
}

#[test]
fn activating_a_note_opens_the_hidden_sidebar_it_lives_in() {
    let fx = Fx::new();
    for area in [Area::Left, Area::Right] {
        let (mut h, ids) = start(&fx, &["Welcome.md", "Ideas.md"]);
        run(&mut h, DockOp::To(area));
        assert_eq!(area_of(&mut h, ids[1]), Some(area));
        st(&mut h).commands.push(Command::ActivateTab(0));
        settle(&mut h);
        let i = st(&mut h).tabs.tabs.iter().position(|t| t.id == ids[0]);
        st(&mut h)
            .commands
            .push(Command::ActivateTab(i.expect("tab")));
        settle(&mut h);
        st(&mut h).config.sidebar_visible = false;
        st(&mut h).config.right_sidebar_visible = false;
        settle(&mut h);
        assert!(!st(&mut h).config.right_sidebar_visible, "stays hidden");
        let path = fx.notes().join("Ideas.md");
        st(&mut h).commands.push(Command::OpenPath {
            path,
            new_tab: false,
            line: None,
        });
        settle(&mut h);
        tab(&h, "Ideas.md");
        let c = &st(&mut h).config;
        assert_eq!(
            (c.sidebar_visible, c.right_sidebar_visible),
            (area == Area::Left, area == Area::Right)
        );
    }
}

#[test]
fn stepping_to_a_pane_takes_the_keyboard_along() {
    let fx = Fx::new();
    let (mut h, ids) = start(&fx, &["Welcome.md"]);
    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Search));
    settle(&mut h);
    st(&mut h).commands.push(Command::ActivateTab(0));
    settle(&mut h);
    st(&mut h).focus_editor = true;
    st(&mut h).ui.dock.layout.show(ids[0]);
    settle(&mut h);
    let text = |h: &mut H| {
        let st = st(h);
        let path = st.tabs.active_path().expect("note").to_path_buf();
        st.docs.get(&path).expect("doc").text.clone()
    };
    let before = text(&mut h);
    run(&mut h, DockOp::FocusStep { forward: true });
    h.event(Event::Text("qqq".into()));
    settle(&mut h);
    assert_eq!(text(&mut h), before, "typed into the search field");
    run(&mut h, DockOp::FocusStep { forward: true });
    h.event(Event::Text("zzz".into()));
    settle(&mut h);
    assert!(text(&mut h).contains("zzz"), "typed into the note");
}

#[cfg(feature = "graph")]
#[test]
fn stepping_to_the_graph_takes_the_keyboard_out_of_the_note() {
    let fx = Fx::new();
    let (mut h, ids) = start(&fx, &["Welcome.md"]);
    st(&mut h)
        .commands
        .push(Command::SetSidebarView(SidebarView::Graph));
    settle(&mut h);
    st(&mut h).focus_sidebar = false;
    st(&mut h).focus_editor = true;
    st(&mut h).ui.dock.layout.show(ids[0]);
    settle(&mut h);
    run(&mut h, DockOp::FocusStep { forward: true });
    h.event(Event::Text("qqq".into()));
    settle(&mut h);
    let s = st(&mut h);
    let path = s.tabs.active_path().expect("note").to_path_buf();
    assert!(!s.docs.get(&path).expect("doc").text.contains("qqq"));
    assert!(!s.focus_sidebar, "the flag was used");
}

#[test]
fn a_restart_keeps_a_hidden_sidebar_hidden() {
    let fx = Fx::new();
    let (mut h, ids) = start(&fx, &["Welcome.md", "Ideas.md"]);
    run(&mut h, DockOp::To(Area::Right));
    st(&mut h).config.right_sidebar_visible = false;
    settle(&mut h);
    let saved = st(&mut h).dock_layout.clone().expect("exported layout");
    st(&mut h).dock_restore = Some(saved);
    settle(&mut h);
    assert_eq!(area_of(&mut h, ids[1]), Some(Area::Right));
    assert!(!st(&mut h).config.right_sidebar_visible);
}

#[test]
fn a_drop_counts_where_the_pointer_was_when_it_leaves_in_the_same_frame() {
    let fx = Fx::new();
    let (mut h, ids) = start(&fx, &["Welcome.md", "Ideas.md"]);
    let from = tab(&h, "Ideas.md").center();
    let to = pos2(100.0, 400.0);
    hold(&mut h, from, to);
    h.input_mut().events.extend([
        Event::PointerButton {
            pos: to,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        },
        Event::PointerGone,
    ]);
    settle(&mut h);
    assert_eq!(area_of(&mut h, ids[1]), Some(Area::Left));
}

#[test]
fn both_sidebars_leave_room_for_the_notes() {
    let fx = Fx::new();
    let (mut h, ids) = start(&fx, &["Welcome.md", "Ideas.md"]);
    run(&mut h, DockOp::To(Area::Right));
    st(&mut h).config.sidebar_width = 600.0;
    for w in [1100.0, 900.0, 600.0] {
        h.set_size(egui::vec2(w, 600.0));
        settle(&mut h);
        let room = st(&mut h).ui.dock.group_rect(ids[0]).expect("pane").width();
        assert!(room >= 280.0, "{room} of {w}");
    }
}
