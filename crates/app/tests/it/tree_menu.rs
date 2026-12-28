use crate::common::*;
use egui::{Event, Modifiers, PointerButton};
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets_app_core::command::Command;

fn right_click(h: &mut egui_kittest::Harness<'static, Slot>, label: &str) {
    let pos = h.get_by_label(label).rect().center();
    h.event(Event::PointerMoved(pos));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    settle(h);
}

#[test]
fn row_menu_opens_a_file_in_a_new_tab() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: fx.notes().join("Ideas.md"),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    let before = h.state_mut().app().state.tabs.tabs.len();
    right_click(&mut h, "Welcome.md");
    shot(&mut h, "tree_menu_file");
    h.get_by_label("Open in new tab").click();
    settle(&mut h);
    let st = &h.state_mut().app().state;
    assert_eq!(st.tabs.tabs.len(), before + 1);
    assert_eq!(
        st.tabs.active_path(),
        Some(fx.notes().join("Welcome.md").as_path())
    );
}

#[test]
fn row_menu_opens_a_file_to_the_right() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: fx.notes().join("Ideas.md"),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    let reading = fx.notes().join("Reading.md");
    assert!(
        !h.state_mut().app().state.tabs.is_open(&reading),
        "the file has no tab yet, so the open and the placement race"
    );
    right_click(&mut h, "Reading.md");
    h.get_by_label("Open to the right").click();
    settle(&mut h);
    shot(&mut h, "tree_menu_open_right");
    let st = &h.state_mut().app().state;
    let welcome = reading;
    assert_eq!(st.tabs.active_path(), Some(welcome.as_path()));
    let id = |p: &std::path::Path| {
        st.tabs
            .tabs
            .iter()
            .find(|t| t.path == p)
            .map(|t| t.id)
            .expect("tab")
    };
    let layout = &st.ui.dock.layout;
    let (_, right) = layout.find(id(&welcome)).expect("welcome placed");
    let (_, left) = layout
        .find(id(&fx.notes().join("Ideas.md")))
        .expect("ideas placed");
    assert_ne!(left.id, right.id, "two panes side by side");
}

#[test]
fn header_button_collapses_all_folders() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    let projects = fx.notes().join("Projects");
    h.state_mut().app().state.tree.set_expanded(&projects, true);
    settle(&mut h);
    h.get_by_label("Collapse all folders in the file tree")
        .click();
    settle(&mut h);
    let st = &h.state_mut().app().state;
    assert!(!st.tree.is_expanded(&projects));
    assert!(!st.tree.is_expanded(&fx.notes()));
}

#[test]
fn hide_folder_hides_the_row_but_keeps_links_into_it() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    let excludes = h.state_mut().app().state.config.exclude_globs.clone();
    right_click(&mut h, "Projects");
    shot(&mut h, "tree_menu_folder");
    h.get_by_label("In this workspace").click();
    settle(&mut h);
    h.get_by_label("Hide from tree (still indexed)").click();
    settle(&mut h);
    let st = &mut h.state_mut().app().state;
    assert_eq!(st.config.tree_hide_globs, ["/Projects"]);
    assert_eq!(st.config.exclude_globs, excludes);
    assert!(st.indexer.wait_idle(std::time::Duration::from_secs(10)));
    assert!(
        st.indexer
            .index()
            .read()
            .resolve("Projects/Plan", None)
            .is_some(),
        "still indexed"
    );
    assert!(h.query_by_label("Projects").is_none());
    shot(&mut h, "tree_menu_hidden");
}

#[test]
fn exclude_folder_adds_an_exclude_pattern_and_drops_it_from_the_index() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    right_click(&mut h, "Projects");
    h.get_by_label("In this workspace").click();
    settle(&mut h);
    h.get_by_label("Exclude (not indexed or searched)").click();
    settle(&mut h);
    let st = &mut h.state_mut().app().state;
    assert!(st.config.exclude_globs.iter().any(|g| g == "/Projects"));
    assert!(st.config.tree_hide_globs.is_empty());
    assert!(st.indexer.wait_idle(std::time::Duration::from_secs(10)));
    assert!(
        st.indexer
            .index()
            .read()
            .resolve("Projects/Plan", None)
            .is_none(),
        "excluded from the index"
    );
    assert!(h.query_by_label("Projects").is_none());
}

#[test]
fn shown_folder_survives_a_restart() {
    let fx = Fx::new();
    let projects = fx.notes().join("Projects");
    {
        let mut h = harness(fx.opts(vec![fx.notes()]));
        settle(&mut h);
        h.state_mut()
            .app()
            .state
            .tree
            .set_focus(Some(projects.clone()));
        settle(&mut h);
        h.state_mut().app().state.flush_session();
    }
    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    assert_eq!(
        h.state_mut().app().state.tree.focus(),
        Some(projects.as_path())
    );
    shot(&mut h, "tree_menu_focus_restored");
    std::fs::remove_dir_all(&projects).expect("rm");
    h.state_mut().app().state.flush_session();
    drop(h);
    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    assert_eq!(h.state_mut().app().state.tree.focus(), None, "gone folder");
}

#[test]
fn labels_drop_hidden_extensions_and_elide_at_three_quarters() {
    let fx = Fx::new();
    std::fs::write(
        fx.notes()
            .join("a-very-long-note-name-that-cannot-fit-into-the-tree-0123456789.md"),
        "# Long\n",
    )
    .expect("write");
    std::fs::write(fx.notes().join("picture.png"), b"").expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    h.get_by_label("Welcome.md");
    shot(&mut h, "tree_menu_labels");
}

#[test]
fn row_menu_offers_open_in_default_app() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    right_click(&mut h, "Welcome.md");
    assert!(h.query_by_label("Open in default app").is_some());
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    right_click(&mut h, "Projects");
    assert!(h.query_by_label("Open in default app").is_some());
}

#[test]
fn delete_key_trashes_the_clicked_row_but_not_while_editing() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    h.get_by_label("Projects").click();
    settle(&mut h);
    h.key_press(egui::Key::Delete);
    settle(&mut h);
    shot(&mut h, "tree_delete_key");
    assert!(
        h.state_mut().app().state.dialogs.current.is_some(),
        "the trash confirmation opens"
    );
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(h.state_mut().app().state.dialogs.current.is_none());
    assert!(fx.notes().join("Projects").is_dir());
    h.get_by_label("Projects").click();
    settle(&mut h);
    for _ in 0..3 {
        h.key_press(egui::Key::ArrowDown);
        settle(&mut h);
    }
    h.key_press(egui::Key::Delete);
    settle(&mut h);
    shot(&mut h, "tree_delete_key_file");
    assert!(
        h.query_by_label_contains("Move \"Reading.md\" to the trash")
            .is_some(),
        "the row reached with the arrow keys"
    );
    h.key_press(egui::Key::Escape);
    settle(&mut h);

    h.state_mut().app().state.commands.push(Command::OpenPath {
        path: fx.notes().join("Ideas.md"),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    h.state_mut().app().state.focus_editor = true;
    settle(&mut h);
    h.key_press(egui::Key::Delete);
    settle(&mut h);
    assert!(
        h.state_mut().app().state.dialogs.current.is_none(),
        "Delete in the editor edits text"
    );
}

#[test]
fn collapse_all_in_a_shown_folder_keeps_the_whole_tree_expansion() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    let projects = fx.notes().join("Projects");
    let archive = projects.join("Archive");
    {
        let st = &mut h.state_mut().app().state;
        st.tree.set_expanded(&projects, true);
        st.tree.set_expanded(&archive, true);
        st.tree.set_focus(Some(projects.clone()));
    }
    settle(&mut h);
    h.get_by_label("Old.md");
    h.get_by_label("Collapse all folders in the file tree")
        .click();
    settle(&mut h);
    shot(&mut h, "tree_focus_collapsed");
    assert!(h.query_by_label("Old.md").is_none(), "Archive collapsed");
    assert!(
        h.query_by_label("Plan.md").is_some(),
        "shown folder stays open"
    );
    h.get_by_label("Show the whole tree (Esc)").click();
    settle(&mut h);
    shot(&mut h, "tree_focus_left");
    let st = &h.state_mut().app().state;
    assert!(st.tree.is_expanded(&projects));
    assert!(st.tree.is_expanded(&archive));
    h.get_by_label("Old.md");
}

#[test]
fn folder_indent_follows_the_setting() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    let projects = fx.notes().join("Projects");
    h.state_mut().app().state.tree.set_expanded(&projects, true);
    h.state_mut()
        .app()
        .state
        .tree
        .set_expanded(&projects.join("Archive"), true);
    settle(&mut h);
    shot(&mut h, "tree_indent_default");
    h.state_mut().app().state.config.tree_indent = 32;
    settle(&mut h);
    shot(&mut h, "tree_indent_32");
}

fn menu_buttons(h: &egui_kittest::Harness<'static, Slot>) -> Vec<String> {
    let mut b: Vec<(f32, String)> = h
        .query_all_by_role(egui::accesskit::Role::Button)
        .filter(|n| n.rect().left() > 30.0)
        .filter_map(|n| Some((n.rect().top(), n.accesskit_node().label()?)))
        .collect();
    b.sort_by(|x, y| x.0.total_cmp(&y.0));
    b.into_iter().map(|x| x.1).collect()
}

#[test]
fn row_menus_put_delete_last_with_its_key_and_group_the_rest() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes(), fx.journal()]));
    settle(&mut h);
    right_click(&mut h, "Welcome.md");
    let file = menu_buttons(&h);
    let last = file.last().cloned().unwrap_or_default();
    assert!(last.starts_with("Move to trash"), "delete last: {file:?}");
    assert!(last.contains("Del"), "shortcut shown: {file:?}");
    assert!(
        file.iter().any(|l| l == "Copy as") && !file.iter().any(|l| l == "Copy path"),
        "copy variants sit in a submenu: {file:?}"
    );
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    right_click(&mut h, "journal");
    let root = menu_buttons(&h);
    assert_eq!(
        root.last().map(String::as_str),
        Some("Remove from workspace (files stay on disk)"),
        "{root:?}"
    );
    shot(&mut h, "tree_menu_root_after");
}

fn shift_f10(h: &mut egui_kittest::Harness<'static, Slot>) {
    h.key_press_modifiers(Modifiers::SHIFT, egui::Key::F10);
    settle(h);
}

#[test]
fn the_keyboard_opens_a_row_menu_and_escape_returns_to_the_row() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    h.get_by_label("Reading.md").focus();
    settle(&mut h);
    let row = h
        .ctx
        .memory(egui::Memory::focused)
        .expect("the row has the focus");
    shift_f10(&mut h);
    shot(&mut h, "tree_menu_by_key");
    assert!(
        h.get_by_label("Open in new tab")
            .accesskit_node()
            .is_focused(),
        "the first entry is selected"
    );
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(h.query_by_label("Open in new tab").is_none());
    assert_eq!(h.ctx.memory(egui::Memory::focused), Some(row));
    h.key_press(egui::Key::Menu);
    settle(&mut h);
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    let st = &h.state_mut().app().state;
    assert_eq!(
        st.tabs.active_path(),
        Some(fx.notes().join("Reading.md").as_path())
    );
}

#[test]
fn the_keyboard_opens_the_editor_menu_at_the_caret_and_the_editor_gets_the_keys_back() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    let path = fx.notes().join("Ideas.md");
    h.state_mut().app().state.commands.push(Command::OpenPath {
        path,
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    h.state_mut().app().state.focus_editor = true;
    settle(&mut h);
    let editor = h.ctx.memory(egui::Memory::focused).expect("the editor");
    shift_f10(&mut h);
    shot(&mut h, "editor_menu_by_key");
    h.get_by_label_contains("Select all");
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    assert!(h.query_by_label_contains("Select all").is_none());
    assert_eq!(h.ctx.memory(egui::Memory::focused), Some(editor));
}

#[test]
fn move_to_folder_picks_the_folder_by_typing_its_name() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    right_click(&mut h, "Reading.md");
    h.get_by_label("Move to folder...").click();
    settle(&mut h);
    h.event(Event::Text("proj".into()));
    settle(&mut h);
    shot(&mut h, "move_to_folder");
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    for _ in wait_frames() {
        if fx.notes().join("Projects/Reading.md").exists() {
            break;
        }
        settle(&mut h);
        if h.query_by_label("Update links").is_some() {
            h.get_by_label("Update links").click();
        }
    }
    assert!(fx.notes().join("Projects/Reading.md").exists());
    assert!(!fx.notes().join("Reading.md").exists());
}

#[test]
fn escape_from_a_dialog_of_a_menu_opened_by_key_returns_to_where_the_menu_was_opened() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    settle(&mut h);
    let pick = |h: &mut egui_kittest::Harness<'static, Slot>, entry: &str| {
        h.get_by_label_contains(entry).focus();
        settle(h);
        h.key_press(egui::Key::Enter);
        settle(h);
        assert!(h.state_mut().app().state.dialogs.current.is_some());
        h.key_press(egui::Key::Escape);
        settle(h);
        assert!(h.state_mut().app().state.dialogs.current.is_none());
    };
    for entry in ["Rename...", "Move to folder...", "Move to trash"] {
        h.get_by_label("Reading.md").focus();
        settle(&mut h);
        shift_f10(&mut h);
        pick(&mut h, entry);
        assert!(h.get_by_label("Reading.md").is_focused(), "{entry}");
    }
    h.get_by_label("Workspace").focus();
    settle(&mut h);
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    pick(&mut h, "New workspace");
    assert!(h.get_by_label("Workspace").is_focused(), "the menu bar");
}
