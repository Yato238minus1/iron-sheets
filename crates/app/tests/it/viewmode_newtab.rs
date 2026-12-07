use crate::common::*;
use egui::{Event, Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::state::AppState;
use iron_sheets_core::config::{AppConfig, ViewMode};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn start(fx: &Fx, f: impl FnOnce(&mut AppConfig)) -> H {
    let mut o = fx.opts(vec![fx.notes()]);
    f(&mut o.config);
    harness(o)
}

fn view(h: &mut H) -> Option<ViewMode> {
    st(h).tabs.active_tab().map(|t| t.view)
}

#[test]
fn ctrl_e_skips_view_modes_whose_button_is_hidden() {
    let fx = Fx::new();
    let mut h = start(&fx, |c| {
        c.default_view = ViewMode::Source;
        c.toolbar_mode_live = false;
        c.toolbar_mode_preview = false;
    });
    let path = fx.notes().join("Welcome.md");
    st(&mut h).commands.push(Command::OpenPath {
        path,
        new_tab: false,
        line: None,
    });
    settle(&mut h);
    assert_eq!(view(&mut h), Some(ViewMode::Source));
    h.key_press_modifiers(Modifiers::COMMAND, Key::E);
    settle(&mut h);
    assert_eq!(view(&mut h), Some(ViewMode::Split), "Live is skipped");
    shot(&mut h, "viewmode_cycle_skips_hidden_split");
    h.key_press_modifiers(Modifiers::COMMAND, Key::E);
    settle(&mut h);
    assert_eq!(view(&mut h), Some(ViewMode::Source), "Preview is skipped");
}

#[test]
fn typing_into_an_empty_tab_with_default_preview_keeps_an_editor() {
    let fx = Fx::new();
    let mut h = start(&fx, |c| c.default_view = ViewMode::Preview);
    h.event(Event::Text("h".into()));
    settle(&mut h);
    h.event(Event::Text("ello".into()));
    settle(&mut h);
    assert_eq!(view(&mut h), Some(ViewMode::Live));
    let s = st(&mut h);
    let text = s
        .active_path()
        .and_then(|p| s.docs.get(&p).map(|d| d.text.clone()));
    assert_eq!(text.as_deref(), Some("hello"));
    shot(&mut h, "viewmode_untitled_default_preview");
}

#[test]
fn the_empty_tab_offers_a_random_note_unless_turned_off() {
    let fx = Fx::new();
    let mut h = start(&fx, |_| {});
    assert!(
        st(&mut h)
            .indexer
            .wait_idle(std::time::Duration::from_secs(20))
    );
    shot(&mut h, "newtab_random_note_row");
    h.get_by_role_and_label(Role::Button, "Open random note")
        .click();
    settle(&mut h);
    let p = st(&mut h).active_path().expect("a note opened");
    assert!(p.starts_with(fx.notes()), "{p:?}");

    let fx = Fx::new();
    let h = start(&fx, |c| c.newtab_random_note = false);
    assert!(
        h.query_by_role_and_label(Role::Button, "Open random note")
            .is_none()
    );
}
