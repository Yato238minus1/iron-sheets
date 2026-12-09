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
    settle(&mut h);
    h.get_by_label("View").click();
    settle(&mut h);
    for g in ["Sidebar", "Editor mode", "Dark mode", "Zoom", "Preview font"] {
        h.get_by_label(g);
    }
    assert!(
        h.query_by_label("Zoom in").is_none(),
        "grouped entries are inside their submenu"
    );
    h.get_by_label_contains("Toggle line wrap");
    let _ = shot(&mut h, "view_menu");
    h.get_by_label("Sidebar").click();
    settle(&mut h);
    let files = h.get_by_label_contains("Show files");
    assert_eq!(
        files.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True),
        "Files is the current view"
    );
    assert_ne!(
        h.get_by_label_contains("Show search")
            .accesskit_node()
            .toggled(),
        Some(egui::accesskit::Toggled::True)
    );
    let _ = shot(&mut h, "viewmenu_sidebar");
    h.get_by_label_contains("Show search").click();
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
        h.query_by_label_contains("Cycle view mode").is_some(),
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
    let item = h.get_by_label_contains("Toggle preview full width");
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
