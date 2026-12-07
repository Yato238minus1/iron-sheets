use crate::common::*;
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::core::i18n::{self, Lang};
use iron_sheets::settings::Section;
use iron_sheets::state::AppState;
use std::time::Instant;

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn pick(h: &mut H, row: &str, choice: &str) {
    h.get_by_role_and_label(Role::ComboBox, row).click();
    h.run();
    h.get_by_label(choice).click();
    settle(h);
}

#[test]
fn language_switches_live_in_settings_and_back() {
    i18n::isolate_thread();
    let fx = Fx::new();
    let mut h = harness(fx.opts(vec![fx.notes()]));
    st(&mut h).settings.open = true;
    st(&mut h).settings.section = Section::Appearance;
    st(&mut h).settings.jump = Some("Interface");
    settle(&mut h);
    assert_eq!(i18n::current(), Lang::En, "tests start in English");
    let gen0 = st(&mut h).settings_gen;
    pick(&mut h, "Language", "Deutsch");
    assert_eq!(st(&mut h).config.language, "de");
    assert_eq!(i18n::current(), Lang::De);
    assert!(st(&mut h).settings_gen > gen0, "cached lists rebuild");
    for german in [
        "Sprache",
        "Darstellung",
        "Allgemein",
        "Symbolleisten",
        "Einstellungen durchsuchen",
        "Alles zurücksetzen",
        "Sprache der Oberfläche; Automatisch folgt der Systemsprache",
    ] {
        assert!(h.query_by_label(german).is_some(), "{german} shown");
    }
    assert!(h.query_by_label("Search settings").is_none());
    assert!(
        h.query_by_label("UI-Zoom").is_some() && h.query_by_label("UI zoom").is_none(),
        "settings rows are translated"
    );
    shot(&mut h, "i18n_settings_de");
    pick(&mut h, "Sprache", "English");
    assert_eq!(st(&mut h).config.language, "en");
    assert_eq!(i18n::current(), Lang::En);
    assert!(h.query_by_label("Language").is_some() && h.query_by_label("Appearance").is_some());
    shot(&mut h, "i18n_settings_en");
}

#[test]
fn startup_in_english_and_german() {
    i18n::isolate_thread();
    let fx = Fx::new();
    let mut best = [f64::MAX; 2];
    for _ in 0..5 {
        for (i, lang) in ["en", "de"].into_iter().enumerate() {
            let mut o = fx.opts(vec![fx.notes()]);
            o.config.language = lang.into();
            let t = Instant::now();
            let mut h = harness(o);
            best[i] = best[i].min(t.elapsed().as_secs_f64() * 1e3);
            let want = if lang == "de" { Lang::De } else { Lang::En };
            assert_eq!(i18n::current(), want);
            assert!(
                !st(&mut h).status.msgs.iter().any(|m| m.error),
                "no catalogue error"
            );
        }
    }
    println!(
        "harness startup best of 5: English {:.1} ms, German {:.1} ms",
        best[0], best[1]
    );
}

#[test]
fn palette_and_settings_in_german() {
    i18n::isolate_thread();
    let fx = Fx::new();
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.language = "de".into();
    let mut h = harness(o);
    settle(&mut h);
    assert_eq!(i18n::current(), Lang::De);
    let before = st(&mut h).config.sidebar_visible;
    h.key_press_modifiers(Modifiers::COMMAND, Key::P);
    settle(&mut h);
    h.event(Event::Text("seitenleiste".into()));
    settle(&mut h);
    assert!(
        h.query_by_label("Seitenleiste ein/aus").is_some(),
        "German command title in the palette"
    );
    assert!(h.query_by_label("Toggle sidebar").is_none());
    shot(&mut h, "i18n_palette_de");
    h.key_press(Key::Enter);
    settle(&mut h);
    assert_ne!(
        st(&mut h).config.sidebar_visible,
        before,
        "German query ran"
    );
    st(&mut h).settings.open = true;
    st(&mut h).settings.section = Section::General;
    settle(&mut h);
    shot(&mut h, "i18n_settings_de_full");
    for german in ["Automatisch speichern", "Standard-Ansichtsmodus"] {
        assert!(h.query_by_label(german).is_some(), "{german} shown");
    }
}

#[test]
fn german_ui_shows_in_settings_and_palette() {
    i18n::isolate_thread();
    let fx = Fx::new();
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.language = "de".into();
    let mut h = harness(o);
    assert_eq!(i18n::current(), Lang::De);
    for german in ["Dateien", "Neuer Tab"] {
        assert!(
            h.query_all_by_label(german).next().is_some(),
            "{german} shown"
        );
    }
    st(&mut h).settings.open = true;
    st(&mut h).settings.section = Section::Appearance;
    settle(&mut h);
    for german in ["Einstellungen durchsuchen", "Alles zurücksetzen"] {
        assert!(h.query_by_label(german).is_some(), "{german} shown");
    }
    shot(&mut h, "i18n_de_settings");
    st(&mut h).settings.open = false;
    st(&mut h).commands.push(Command::CommandPalette);
    settle(&mut h);
    assert!(st(&mut h).palette.open);
    assert!(h.query_by_label("Schnellwechsler").is_some());
    shot(&mut h, "i18n_de_palette");
}
