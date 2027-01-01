use crate::common::*;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::command::Command;
use iron_sheets::dialogs::{Dialog, PromptAction};
use iron_sheets::state::AppState;
use std::path::PathBuf;

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn setup() -> (Fx, H) {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes(), fx.journal()]));
    settle(&mut h);
    (fx, h)
}

fn row(h: &H, label: &str) -> egui::Rect {
    h.get_by_role_and_label(Role::TreeItem, label).rect()
}

fn pointer(h: &mut H, pos: Pos2, button: PointerButton, pressed: bool) {
    h.event(Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    });
    h.step();
}

fn right_click(h: &mut H, label: &str) {
    let pos = row(h, label).center();
    h.event(Event::PointerMoved(pos));
    h.step();
    pointer(h, pos, PointerButton::Secondary, true);
    pointer(h, pos, PointerButton::Secondary, false);
    settle(h);
}

fn menu(h: &mut H, label: &str, item: &str) {
    right_click(h, label);
    h.get_by_label_contains(item).click();
    settle(h);
}

fn drag(h: &mut H, from: Pos2, to: Pos2) {
    h.event(Event::PointerMoved(from));
    h.step();
    pointer(h, from, PointerButton::Primary, true);
    for i in 1..=8 {
        h.event(Event::PointerMoved(from + (to - from) * (i as f32 / 8.0)));
        h.step();
    }
    h.step();
}

fn saved_roots(h: &mut H) -> (Vec<PathBuf>, Vec<String>) {
    let s = st(h);
    s.wait_persist_idle();
    let ws = s.store.load("test").expect("workspace saved");
    let labels = (0..ws.roots.len()).map(|i| ws.root_label(i)).collect();
    (ws.roots, labels)
}

fn submit_name(h: &mut H, text: &str) {
    if text.is_empty() {
        h.key_press(Key::Delete);
    } else {
        h.event(Event::Text(text.into()));
    }
    settle(h);
    h.get_by_label("Rename").click();
    settle(h);
}

#[test]
fn rename_via_the_menu_shows_the_label_keeps_the_folder_and_persists() {
    let (fx, mut h) = setup();
    right_click(&mut h, "journal");
    shot(&mut h, "roots_menu");
    h.get_by_label_contains("Rename...").click();
    settle(&mut h);
    shot(&mut h, "roots_rename_prompt");
    submit_name(&mut h, "Diary");
    shot(&mut h, "roots_renamed");
    assert!(h.query_by_label("journal").is_none());
    row(&h, "Diary");
    assert!(fx.journal().is_dir(), "the folder on disk keeps its name");
    assert_eq!(
        saved_roots(&mut h),
        (
            vec![fx.notes(), fx.journal()],
            vec!["notes".into(), "Diary".into()]
        )
    );
    menu(&mut h, "Diary", "Rename...");
    submit_name(&mut h, "");
    row(&h, "journal");
    assert!(st(&mut h).workspace.labels.is_empty(), "empty resets");
}

#[test]
fn f2_on_a_focused_root_row_renames_the_root_not_the_note() {
    let (fx, mut h) = setup();
    st(&mut h).commands.push(Command::OpenPath {
        path: fx.notes().join("Ideas.md"),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    let pos = row(&h, "journal").center();
    h.event(Event::PointerMoved(pos));
    h.step();
    pointer(&mut h, pos, PointerButton::Primary, true);
    pointer(&mut h, pos, PointerButton::Primary, false);
    settle(&mut h);
    h.key_press(Key::F2);
    settle(&mut h);
    shot(&mut h, "roots_f2_prompt");
    assert!(matches!(
        &st(&mut h).dialogs.current,
        Some(Dialog::Prompt { action: PromptAction::RenameRoot { root }, value, .. })
            if *root == fx.journal() && value == "journal"
    ));
}

#[test]
fn move_down_and_up_reorder_the_roots() {
    let (fx, mut h) = setup();
    menu(&mut h, "notes", "Move down");
    shot(&mut h, "roots_moved_down");
    assert_eq!(st(&mut h).workspace.roots, [fx.journal(), fx.notes()]);
    assert!(row(&h, "journal").top() < row(&h, "notes").top());
    assert_eq!(saved_roots(&mut h).0, [fx.journal(), fx.notes()]);
    menu(&mut h, "notes", "Move up");
    assert_eq!(st(&mut h).workspace.roots, [fx.notes(), fx.journal()]);
}

#[test]
fn dragging_a_root_above_another_reorders_and_a_folder_is_no_target() {
    let (fx, mut h) = setup();
    let projects = fx.notes().join("Projects");
    st(&mut h).tree.set_expanded(&fx.notes(), true);
    settle(&mut h);
    let from = row(&h, "journal").center();
    let folder = row(&h, "Projects").center();
    drag(&mut h, from, folder);
    pointer(&mut h, folder, PointerButton::Primary, false);
    settle(&mut h);
    assert_eq!(st(&mut h).workspace.roots, [fx.notes(), fx.journal()]);
    assert!(projects.is_dir() && fx.journal().is_dir());
    let from = row(&h, "journal").center();
    let to = row(&h, "notes").left_top() + egui::vec2(40.0, 3.0);
    drag(&mut h, from, to);
    shot(&mut h, "roots_drag_insertion_line");
    pointer(&mut h, to, PointerButton::Primary, false);
    settle(&mut h);
    shot(&mut h, "roots_dragged");
    assert_eq!(st(&mut h).workspace.roots, [fx.journal(), fx.notes()]);
    assert_eq!(saved_roots(&mut h).0, [fx.journal(), fx.notes()]);
}

#[test]
fn dragging_a_root_to_the_tree_edge_scrolls_the_tree() {
    let fx = Fx::new();
    let roots: Vec<PathBuf> = (0..40)
        .map(|i| {
            let p = fx.home().join(format!("root{i:02}"));
            std::fs::create_dir_all(&p).unwrap();
            p
        })
        .collect();
    let mut h = harness(fx.opts(roots));
    settle(&mut h);
    let from = row(&h, "root01").center();
    let bottom = h
        .query_all_by_role(Role::TreeItem)
        .map(|n| n.rect().bottom())
        .fold(0.0_f32, f32::max);
    let to = egui::pos2(from.x, bottom - 4.0);
    drag(&mut h, from, to);
    for _ in 0..10 {
        h.event(Event::PointerMoved(to));
        h.step();
    }
    let after = h
        .query_by_label("root01")
        .map_or(f32::NEG_INFINITY, |n| n.rect().center().y);
    assert!(
        after < from.y - 20.0,
        "the tree scrolled: {} -> {after}",
        from.y
    );
    pointer(&mut h, to, PointerButton::Primary, false);
    settle(&mut h);
}

#[test]
fn esc_cancels_a_root_drag() {
    let (fx, mut h) = setup();
    let from = row(&h, "journal").center();
    let to = row(&h, "notes").left_top() + egui::vec2(40.0, 3.0);
    drag(&mut h, from, to);
    h.key_press(Key::Escape);
    for _ in 0..3 {
        h.event(Event::PointerMoved(to));
        h.step();
    }
    pointer(&mut h, to, PointerButton::Primary, false);
    settle(&mut h);
    assert_eq!(st(&mut h).workspace.roots, [fx.notes(), fx.journal()]);
}

#[test]
fn set_as_root_folder_is_offered_on_folders_only_and_sends_the_add() {
    let (fx, mut h) = setup();
    let projects = fx.notes().join("Projects");
    st(&mut h).tree.set_expanded(&fx.notes(), true);
    settle(&mut h);
    right_click(&mut h, "notes");
    assert!(h.query_by_label("In this workspace").is_none());
    h.key_press(Key::Escape);
    settle(&mut h);
    right_click(&mut h, "Welcome.md");
    assert!(h.query_by_label("In this workspace").is_none());
    h.key_press(Key::Escape);
    settle(&mut h);
    right_click(&mut h, "Projects");
    h.get_by_label("In this workspace").click();
    settle(&mut h);
    shot(&mut h, "roots_set_as_root_menu");
    leave_clicks_queued(&mut h);
    h.get_by_label("Make it a workspace folder").click();
    h.step();
    assert!(
        st(&mut h)
            .commands
            .iter()
            .any(|c| matches!(c, Command::AddRoot(p) if *p == projects)),
        "the add-root command is sent"
    );
    settle(&mut h);
    assert_eq!(
        st(&mut h).workspace.roots,
        [fx.notes(), fx.journal(), projects]
    );
    let mut copies: Vec<Pos2> = h
        .get_all_by_role_and_label(Role::TreeItem, "Projects")
        .map(|n| n.rect().center())
        .collect();
    copies.sort_by(|a, b| a.y.total_cmp(&b.y));
    assert_eq!(copies.len(), 2, "a folder row and a root row");
    let menu_at = |h: &mut H, pos: Pos2| {
        h.event(Event::PointerMoved(pos));
        h.step();
        pointer(h, pos, PointerButton::Secondary, true);
        pointer(h, pos, PointerButton::Secondary, false);
        settle(h);
        let up = h.query_by_label("Move up").is_some();
        if let Some(n) = h.query_by_label("In this workspace") {
            n.click();
            settle(h);
        }
        let r = (up, h.query_by_label("Make it a workspace folder").is_some());
        h.key_press(Key::Escape);
        settle(h);
        r
    };
    assert_eq!(
        menu_at(&mut h, copies[0]),
        (false, false),
        "the folder copy under notes is a folder, already a root"
    );
    assert_eq!(menu_at(&mut h, copies[1]), (true, false), "the root row");
}

#[test]
fn f2_on_a_focused_file_row_renames_that_file_and_the_menu_says_f2() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    st(&mut h).commands.push(Command::OpenPath {
        path: fx.notes().join("Welcome.md"),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    right_click(&mut h, "Ideas.md");
    let label = h
        .get_by_label_contains("Rename...")
        .accesskit_node()
        .label()
        .unwrap_or_default();
    assert!(label.contains("F2"), "{label}");
    h.key_press(Key::Escape);
    settle(&mut h);
    h.get_by_role_and_label(Role::TreeItem, "Ideas.md").focus();
    settle(&mut h);
    h.key_press(Key::F2);
    settle(&mut h);
    assert!(
        matches!(
            &st(&mut h).dialogs.current,
            Some(Dialog::Prompt { action: PromptAction::Rename { path }, .. })
                if *path == fx.notes().join("Ideas.md")
        ),
        "{:?}",
        st(&mut h).dialogs.current.as_ref().map(|_| ())
    );
}

#[test]
fn f2_in_the_editor_still_renames_the_tabs_file_after_a_tree_row_had_focus() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    st(&mut h).commands.push(Command::OpenPath {
        path: fx.notes().join("Welcome.md"),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    h.get_by_role_and_label(Role::TreeItem, "Ideas.md").focus();
    settle(&mut h);
    h.key_press(Key::Escape);
    settle(&mut h);
    let editor = h.ctx.memory(egui::Memory::focused);
    assert!(editor.is_some(), "Esc hands the focus back to the editor");
    h.key_press(Key::F2);
    settle(&mut h);
    assert!(matches!(
        &st(&mut h).dialogs.current,
        Some(Dialog::Prompt { action: PromptAction::Rename { path }, .. })
            if *path == fx.notes().join("Welcome.md")
    ));
}
