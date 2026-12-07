use crate::common::*;
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::state::AppState;
use iron_sheets_core::config::{AppConfig, ProTheme, ThemePref};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn ready(fx: &Fx, f: impl FnOnce(&mut AppConfig)) -> H {
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.theme = ThemePref::Dark;
    o.config.professional = true;
    f(&mut o.config);
    let mut h = harness(o);
    h.set_size(vec2(1100.0, 900.0));
    settle(&mut h);
    h
}

fn dark(h: &H) -> bool {
    h.ctx.global_style().visuals.dark_mode
}

#[test]
fn professional_mode_turns_a_dark_setup_light() {
    let fx = Fx::new();
    let mut h = ready(&fx, |_| {});
    assert!(!dark(&h), "professional mode renders light");
    assert_eq!(
        st(&mut h).config.theme,
        ThemePref::Dark,
        "saved theme untouched"
    );
    let _ = shot(&mut h, "professional_light");
}

#[test]
fn professional_mode_can_leave_the_theme_alone() {
    let fx = Fx::new();
    let mut h = ready(&fx, |c| c.pro_theme = ProTheme::Unchanged);
    assert!(dark(&h), "theme option Unchanged keeps dark");
    let _ = shot(&mut h, "professional_unchanged");
}

#[test]
fn settings_list_the_professional_mode_options() {
    let fx = Fx::new();
    let mut h = ready(&fx, |_| {});
    st(&mut h).settings.open = true;
    st(&mut h).settings.section = iron_sheets::settings::Section::Appearance;
    for _ in 0..10 {
        h.step();
    }
    for label in [
        "Professional theme",
        "Default fonts and sizes",
        "No colour overrides, themes or snippets",
        "No caret trail",
        "No performance overlay",
        "No new-tab image or quotes",
    ] {
        assert!(h.query_by_label_contains(label).is_some(), "{label}");
    }
    let _ = shot(&mut h, "professional_settings");
}
