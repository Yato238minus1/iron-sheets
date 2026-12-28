use crate::common::*;
use egui::vec2;
use egui_kittest::kittest::{NodeT, Queryable};
use iron_sheets::state::AppState;

type H = egui_kittest::Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

#[test]
fn view_menu_has_submenus_and_marks_the_current_choice() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.set_size(vec2(1100.0, 720.0));
    wait_background_idle(&mut h);
    h.get_by_label("View").click();
    settle(&mut h);
    for g in ["Sidebar", "Editor mode", "Panes", "Appearance", "Zoom"] {
        h.get_by_label(g);
    }
    assert!(
        h.query_by_label("Zoom in").is_none(),
        "grouped entries are inside their submenu"
    );
    h.get_by_label("Line wrap");
    let _ = shot(&mut h, "view_menu");
    h.get_by_label("Sidebar").click();
    settle(&mut h);
    let files = h.get_by_role_and_label(egui::accesskit::Role::RadioButton, "Files");
    assert_eq!(
        files.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True),
        "Files is the current view"
    );
    fn search(h: &H) -> egui_kittest::Node<'_> {
        h.query_all_by_role(egui::accesskit::Role::RadioButton)
            .find(|n| n.accesskit_node().label().as_deref() == Some("Search"))
            .expect("Search row")
    }
    assert_ne!(
        search(&h).accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True)
    );
    let _ = shot(&mut h, "viewmenu_sidebar");
    search(&h).click();
    settle(&mut h);
    assert_eq!(
        st(&mut h).sidebar_view,
        iron_sheets::state::SidebarView::Search
    );
    h.get_by_label("View").click();
    settle(&mut h);
    h.get_by_label("Editor mode").click();
    settle(&mut h);
    assert!(
        h.query_by_label("Next view mode").is_some(),
        "the Editor mode submenu offers cycling"
    );
}

#[test]
fn preview_full_width_from_the_view_menu_and_the_context_menu() {
    let fx = Fx::new();
    let p = fx.notes().join("Wide.md");
    std::fs::write(
        &p,
        format!(
            "{}\n",
            "A long paragraph that fills the column. ".repeat(60)
        ),
    )
    .expect("write");
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.set_size(vec2(1600.0, 720.0));
    st(&mut h).config.sidebar_visible = false;
    st(&mut h)
        .commands
        .push(iron_sheets::command::Command::OpenPath {
            path: p,
            new_tab: true,
            line: None,
        });
    st(&mut h)
        .commands
        .push(iron_sheets::command::Command::SetViewMode(
            iron_sheets_core::config::ViewMode::Preview,
        ));
    settle(&mut h);
    let width = |h: &mut H| {
        h.state_mut()
            .app()
            .state
            .ui
            .md_preview
            .block_rects
            .first()
            .map(|(_, r)| *r)
            .expect("block painted")
    };
    let narrow = width(&mut h);
    h.get_by_label("View").click();
    settle(&mut h);
    h.get_by_label("Editor mode").click();
    settle(&mut h);
    let item = h.get_by_label("Preview full width");
    assert_ne!(
        item.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True),
        "off by default"
    );
    item.click();
    settle(&mut h);
    assert!(st(&mut h).config.preview_full_width);
    let wide = width(&mut h);
    let _ = shot(&mut h, "viewmenu_preview_full_width");
    assert!(
        wide.width() > narrow.width() + 300.0,
        "full width is wider: {narrow:?} vs {wide:?}"
    );
    let at = wide.center();
    h.hover_at(at);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    settle(&mut h);
    let _ = shot(&mut h, "preview_ctx_full_width");
    let item = h.get_by_label("Full width");
    assert_eq!(
        item.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True),
        "on"
    );
    item.click();
    settle(&mut h);
    assert!(!st(&mut h).config.preview_full_width);
    assert!(
        (width(&mut h).width() - narrow.width()).abs() < 1.0,
        "back to the column"
    );
}

#[test]
fn compact_toolbar_button_does_not_clash_with_the_view_menu() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h)
        .commands
        .push(iron_sheets::command::Command::OpenPath {
            path: fx.notes().join("Welcome.md"),
            new_tab: true,
            line: None,
        });
    h.set_size(vec2(500.0, 400.0));
    for _ in 0..30 {
        h.step();
    }
    settle(&mut h);
    assert_eq!(
        h.query_all_by_label("View").count(),
        1,
        "the menu bar menu only"
    );
    h.get_by_label("Mode").hover();
    for _ in 0..4 {
        h.step();
    }
    assert!(
        h.query_by_label_contains("View mode (Ctrl+E)").is_some(),
        "the Mode tooltip mentions Ctrl+E"
    );
}

#[test]
fn edit_menu_select_all_and_undo_reach_the_editor() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.set_size(vec2(1100.0, 720.0));
    let path = fx.notes().join("Welcome.md");
    st(&mut h)
        .commands
        .push(iron_sheets_app_core::command::Command::OpenPath {
            path: path.clone(),
            new_tab: false,
            line: None,
        });
    settle(&mut h);
    st(&mut h).tabs.active_tab_mut().expect("tab").view =
        iron_sheets_core::config::ViewMode::Source;
    settle(&mut h);
    let len = st(&mut h).docs.get(&path).expect("doc").text.len();
    h.get_by_label("Edit").click();
    settle(&mut h);
    h.get_by_label_contains("Select all").click();
    settle(&mut h);
    let sel = st(&mut h)
        .tabs
        .active_tab()
        .and_then(|t| t.cursor.clone())
        .expect("cursor");
    assert_eq!((sel.start.min(sel.end), sel.start.max(sel.end)), (0, len));
    h.event(egui::Event::Text("x".into()));
    settle(&mut h);
    assert_eq!(st(&mut h).docs.get(&path).expect("doc").text, "x");
    h.get_by_label("Edit").click();
    settle(&mut h);
    h.get_by_label_contains("Undo").click();
    settle(&mut h);
    assert_eq!(st(&mut h).docs.get(&path).expect("doc").text.len(), len);
}

fn open_welcome_with_find(h: &mut H, fx: &Fx) -> std::path::PathBuf {
    h.set_size(vec2(1100.0, 720.0));
    let path = fx.notes().join("Welcome.md");
    st(h)
        .commands
        .push(iron_sheets_app_core::command::Command::OpenPath {
            path: path.clone(),
            new_tab: false,
            line: None,
        });
    settle(h);
    st(h).tabs.active_tab_mut().expect("tab").view = iron_sheets_core::config::ViewMode::Source;
    settle(h);
    st(h)
        .commands
        .push(iron_sheets_app_core::command::Command::FindInNote);
    settle(h);
    h.get_by_label("Find in note").type_text("wel");
    settle(h);
    path
}

fn edit_menu(h: &mut H, row: &str) {
    h.get_by_label("Edit").click();
    settle(h);
    h.get_by_label_contains(row).click();
    settle(h);
}

#[test]
fn edit_menu_acts_on_the_focused_find_field_not_the_note() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let path = open_welcome_with_find(&mut h, &fx);
    let before = st(&mut h).docs.get(&path).expect("doc").text.clone();
    edit_menu(&mut h, "Select all");
    h.event(egui::Event::Text("x".into()));
    settle(&mut h);
    assert_eq!(st(&mut h).docs.get(&path).expect("doc").text, before);
    assert_eq!(h.get_by_label("Find in note").value().as_deref(), Some("x"));
}

#[test]
fn edit_menu_cut_copy_paste_use_the_focused_find_field() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    let path = open_welcome_with_find(&mut h, &fx);
    let before = st(&mut h).docs.get(&path).expect("doc").text.clone();
    let copied_after = |h: &mut H, row: &str| {
        h.get_by_label("Edit").click();
        settle(h);
        h.get_by_label_contains(row).click();
        let mut out = None;
        for _ in 0..8 {
            h.step();
            out = out.or_else(|| {
                h.output()
                    .platform_output
                    .commands
                    .iter()
                    .find_map(|c| match c {
                        egui::OutputCommand::CopyText(t) => Some(t.clone()),
                        _ => None,
                    })
            });
        }
        settle(h);
        out
    };
    edit_menu(&mut h, "Select all");
    assert_eq!(copied_after(&mut h, "Copy Ctrl+C").as_deref(), Some("wel"));
    assert_eq!(copied_after(&mut h, "Cut").as_deref(), Some("wel"));
    assert_eq!(h.get_by_label("Find in note").value().as_deref(), Some(""));
    edit_menu(&mut h, "Paste");
    h.event(egui::Event::Paste("abc".into()));
    settle(&mut h);
    assert_eq!(
        h.get_by_label("Find in note").value().as_deref(),
        Some("abc")
    );
    assert_eq!(st(&mut h).docs.get(&path).expect("doc").text, before);
}

#[test]
fn edit_rows_are_disabled_without_an_editor() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.set_size(vec2(1100.0, 720.0));
    let path = fx.notes().join("Welcome.md");
    st(&mut h)
        .commands
        .push(iron_sheets_app_core::command::Command::OpenPath {
            path,
            new_tab: false,
            line: None,
        });
    settle(&mut h);
    st(&mut h).tabs.active_tab_mut().expect("tab").view =
        iron_sheets_core::config::ViewMode::Preview;
    settle(&mut h);
    h.get_by_label("Edit").click();
    settle(&mut h);
    for row in ["Undo", "Cut", "Paste", "Select all"] {
        assert!(
            h.get_by_label_contains(row).accesskit_node().is_disabled(),
            "{row}"
        );
    }
}

#[test]
fn a_short_submenu_row_names_its_full_command_title_on_hover() {
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.set_size(vec2(1100.0, 720.0));
    st(&mut h)
        .commands
        .push(iron_sheets_app_core::command::Command::OpenPath {
            path: fx.notes().join("Welcome.md"),
            new_tab: false,
            line: None,
        });
    settle(&mut h);
    h.get_by_label("File").click();
    settle(&mut h);
    h.get_by_label("Export").click();
    settle(&mut h);
    assert!(
        h.query_by_label("Export PDF...").is_none(),
        "only the tooltip names it"
    );
    let row = h.get_by_label_contains("PDF...").rect();
    h.get_by_label_contains("PDF...").hover();
    for _ in 0..4 {
        h.step();
    }
    shot(&mut h, "menu_submenu_full_title");
    let tip = h.get_by_label("Export PDF...").rect();
    assert!(
        tip.top() >= row.top(),
        "below the hovered row: {tip:?} {row:?}"
    );
}
