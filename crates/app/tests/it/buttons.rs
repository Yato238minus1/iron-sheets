use crate::common::*;
use egui::{Event, Modifiers, PointerButton};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::state::AppState;
use iron_sheets_app_core::command::Command;

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn right_click(h: &mut H, pos: egui::Pos2) {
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

fn ready(fx: &Fx) -> H {
    let mut h = harness(fx.opts(vec![fx.notes()]));
    h.set_size(egui::vec2(1100.0, 720.0));
    settle(&mut h);
    st(&mut h).commands.push(Command::OpenPath {
        path: fx.notes().join("Welcome.md"),
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    h
}

#[test]
fn sidebar_corner_button_hides_and_top_left_button_shows_the_sidebar() {
    let fx = Fx::new();
    let mut h = ready(&fx);
    assert!(st(&mut h).config.sidebar_visible);
    assert_eq!(h.query_all_by_label("Hide sidebar").count(), 1);
    let r = h.get_by_label("Hide sidebar").rect();
    let files = h.get_by_label("Files").rect();
    assert!(r.left() > files.right() + 100.0, "{r:?} {files:?}");
    assert!((r.center().y - files.center().y).abs() < 4.0, "{r:?} {files:?}");
    st(&mut h)
        .commands
        .push(Command::SetSidebarView(iron_sheets::state::SidebarView::Search));
    settle(&mut h);
    assert_eq!(h.query_all_by_label("Hide sidebar").count(), 1);
    let s = h.get_by_label("Hide sidebar").rect();
    assert!((s.center() - r.center()).length() < 2.0, "{s:?} {r:?}");
    h.get_by_label("Hide sidebar").click();
    settle(&mut h);
    assert!(!st(&mut h).config.sidebar_visible);
    let _ = shot(&mut h, "buttons_sidebar_closed");
    let r = h.get_by_label("Show sidebar").rect();
    assert!(r.top() < 30.0 && r.left() < 40.0, "{r:?}");
    h.get_by_label("Show sidebar").click();
    settle(&mut h);
    assert!(st(&mut h).config.sidebar_visible);
    let _ = shot(&mut h, "buttons_sidebar_open");
    let pos = h.get_by_label("Hide sidebar").rect().center();
    right_click(&mut h, pos);
    h.get_by_label("Hide button").click();
    settle(&mut h);
    assert!(!st(&mut h).config.status_sidebar_button);
    assert!(h.query_by_label("Hide sidebar").is_none());
}

#[test]
fn hide_a_view_mode_button_and_bring_it_back_in_settings() {
    let fx = Fx::new();
    let mut h = ready(&fx);
    let pos = h
        .get_all_by_label("Split")
        .find(|n| n.rect().top() < 60.0)
        .map(|n| n.rect().center())
        .expect("split button in the tab bar");
    right_click(&mut h, pos);
    let _ = shot(&mut h, "buttons_hide_menu");
    h.get_by_label("Hide button").click();
    settle(&mut h);
    assert!(!st(&mut h).config.toolbar_mode_split);
    assert!(
        h.query_all_by_label("Split")
            .all(|n| n.rect().top() >= 60.0)
    );
    let msg = st(&mut h).status.current().map(|m| m.text.clone());
    assert!(
        msg.as_deref()
            .is_some_and(|m| m.contains("Settings > Toolbars")),
        "{msg:?}"
    );
    let _ = shot(&mut h, "buttons_split_hidden");
    st(&mut h).settings.open = true;
    st(&mut h).settings.search = "Split button".into();
    settle(&mut h);
    h.query_all_by(|n| {
        n.role() == egui::accesskit::Role::CheckBox
            && n.label().is_some_and(|l| l.trim() == "Split button")
    })
    .next()
    .expect("settings row")
    .click();
    settle(&mut h);
    assert!(st(&mut h).config.toolbar_mode_split);
}

#[test]
fn hide_a_sidebar_view_icon() {
    let fx = Fx::new();
    let mut h = ready(&fx);
    let pos = h
        .get_all_by_label("Outline")
        .find(|n| n.rect().top() < 70.0)
        .map(|n| n.rect().center())
        .expect("outline icon in the sidebar header");
    right_click(&mut h, pos);
    h.get_by_label("Hide button").click();
    settle(&mut h);
    assert!(
        st(&mut h)
            .config
            .sidebar_views
            .contains(&"-outline".to_string())
    );
    assert!(
        h.query_all_by_label("Outline")
            .all(|n| n.rect().top() >= 70.0)
    );
}
