use crate::common::*;
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use iron_sheets::command::Command;
use iron_sheets::state::AppState;
use iron_sheets::theme_model::Rgba;
use iron_sheets_core::config::ThemePref;
use iron_sheets_core::themes::{snippets_dir, themes_dir};
use std::time::{Duration, Instant};

type H = Harness<'static, Slot>;

fn st(h: &mut H) -> &mut AppState {
    &mut h.state_mut().app().state
}

fn ready(fx: &Fx, f: impl FnOnce(&mut iron_sheets_core::config::AppConfig)) -> H {
    let mut o = fx.opts(vec![fx.notes()]);
    o.config.theme = ThemePref::Dark;
    f(&mut o.config);
    let mut h = harness(o);
    h.set_size(vec2(1000.0, 640.0));
    settle(&mut h);
    h
}

fn change(h: &mut H, f: impl FnOnce(&mut iron_sheets_core::config::AppConfig)) {
    let s = st(h);
    f(&mut s.config);
    s.touch_config();
    iron_sheets::settings_model::apply(s, false);
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        h.step();
        let s = st(h);
        let theme = s.settings.theme.as_ref().map_or("", |t| t.id.as_str());
        let snippets: Vec<&str> = s.settings.snippets.iter().map(|t| t.id.as_str()).collect();
        if (theme == s.config.theme_file && snippets == s.config.snippets) || Instant::now() > end {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    for _ in 0..3 {
        h.step();
    }
}

fn editor_bg(h: &mut H) -> Rgba {
    st(h).ui.theme.model.ui.edit_bg
}

fn wait_for_bg(h: &mut H, want: Rgba) {
    let end = Instant::now() + Duration::from_secs(10);
    while editor_bg(h) != want && Instant::now() < end {
        h.step();
        std::thread::sleep(Duration::from_millis(25));
    }
    h.step();
    assert_eq!(editor_bg(h), want);
}

const DUO: &str = r##"name = "Duo"
[colors]
link = "#ff66cc"
[colors.dark]
panel_bg = "#1d2a1d"
editor_bg = "#102010"
editor_text = "#e0ffe0"
ui_text = "#d0f0d0"
[colors.light]
panel_bg = "#efe6ff"
editor_bg = "#fffaf0"
editor_text = "#201030"
ui_text = "#302040"
"##;

#[test]
fn two_variant_theme_snippet_and_hot_reload() {
    let fx = Fx::new();
    let dirs = fx.dirs();
    std::fs::create_dir_all(themes_dir(&dirs)).expect("dir");
    std::fs::create_dir_all(snippets_dir(&dirs)).expect("dir");
    std::fs::write(themes_dir(&dirs).join("duo.toml"), DUO).expect("write");
    let warm = snippets_dir(&dirs).join("warm.toml");
    std::fs::write(&warm, "[colors.dark]\neditor_bg = \"#2a1a10\"\n").expect("write");
    let mut h = ready(&fx, |_| {});
    st(&mut h).commands.push(Command::OpenPath {
        path: fx.notes().join("Welcome.md"),
        new_tab: true,
        line: None,
    });
    settle(&mut h);
    assert!(
        !st(&mut h).settings.theme_live.watching(),
        "nothing chosen: no watcher"
    );
    let _ = shot(&mut h, "themes_0_default");

    change(&mut h, |c| c.theme_file = "duo".into());
    assert_eq!(editor_bg(&mut h), Rgba::rgb(0x10, 0x20, 0x10));
    let m = st(&mut h).ui.theme.model.clone();
    assert_eq!(m.ui.panel_fill, Rgba::rgb(0x1d, 0x2a, 0x1d));
    assert_eq!(m.preview.link, Rgba::rgb(0xff, 0x66, 0xcc));
    assert!(st(&mut h).settings.theme_live.watching());
    let _ = shot(&mut h, "themes_1_duo_dark");

    change(&mut h, |c| c.theme = ThemePref::Light);
    assert_eq!(editor_bg(&mut h), Rgba::rgb(0xff, 0xfa, 0xf0));
    assert!(
        !st(&mut h).ui.theme.dark,
        "both variants: the preference decides"
    );
    let _ = shot(&mut h, "themes_2_duo_light");

    change(&mut h, |c| {
        c.theme = ThemePref::Dark;
        c.snippets = vec!["warm".into()];
    });
    assert_eq!(editor_bg(&mut h), Rgba::rgb(0x2a, 0x1a, 0x10));
    let _ = shot(&mut h, "themes_3_snippet");

    std::fs::write(
        &warm,
        "[colors.dark]\neditor_bg = \"#3a2a50\"\nbogus = \"#fff\"\n",
    )
    .expect("write");
    wait_for_bg(&mut h, Rgba::rgb(0x3a, 0x2a, 0x50));
    let msgs: Vec<String> = st(&mut h)
        .status
        .msgs
        .iter()
        .map(|m| m.text.clone())
        .collect();
    assert_eq!(
        msgs.iter()
            .filter(|m| *m == "Snippet warm: unknown key dark.bogus")
            .count(),
        1,
        "{msgs:?}"
    );
    let _ = shot(&mut h, "themes_4_hot_reload");

    st(&mut h).settings.theme_live = Default::default();
    std::fs::write(&warm, "[colors.dark]\neditor_bg = \"#402020\"\n").expect("write");
    st(&mut h).commands.push(Command::ReloadThemes);
    wait_for_bg(&mut h, Rgba::rgb(0x40, 0x20, 0x20));
    let _ = shot(&mut h, "themes_5_reload_command");
}

#[test]
fn theme_rebuild_and_startup_timing() {
    let fx = Fx::new();
    let mut h = ready(&fx, |c| c.theme_file = "sepia".into());
    let ctx = h.ctx.clone();
    let n = 40;
    let t = Instant::now();
    for _ in 0..n {
        let s = st(&mut h);
        s.settings_gen += 1;
        let eff = s.ui.eff.get(
            &s.config,
            s.settings.theme.as_ref(),
            &s.settings.snippets,
            (s.config_gen, s.settings_gen),
        );
        s.ui.theme.refresh(
            &ctx,
            eff,
            s.settings_gen,
            iron_sheets_ui_egui::theme::ThemeVisualOverrides::default(),
        );
    }
    eprintln!(
        "THEME rebuild (sepia): {:.3} ms",
        t.elapsed().as_secs_f64() * 1000.0 / n as f64
    );
    let mut best = Duration::MAX;
    for _ in 0..5 {
        let fx = Fx::new();
        let o = fx.opts(vec![fx.notes()]);
        let t = Instant::now();
        let mut h = harness(o);
        h.step();
        best = best.min(t.elapsed());
    }
    eprintln!(
        "STARTUP no theme (harness + settle): best {:.1} ms",
        best.as_secs_f64() * 1000.0
    );
}

#[test]
fn every_theme_has_a_light_and_a_dark_variant() {
    let cases = [
        ("", ThemePref::Light, None),
        ("", ThemePref::Dark, None),
        ("sepia", ThemePref::Light, Some(Rgba::rgb(0xf4, 0xec, 0xd8))),
        ("sepia", ThemePref::Dark, Some(Rgba::rgb(0x19, 0x13, 0x07))),
        ("fjord", ThemePref::Dark, Some(Rgba::rgb(0x1f, 0x23, 0x2b))),
        ("fjord", ThemePref::Light, None),
    ];
    for (id, mode, bg) in cases {
        let fx = Fx::new();
        let mut h = ready(&fx, |c| {
            c.theme_file = id.into();
            c.theme = mode;
        });
        st(&mut h).commands.push(Command::OpenPath {
            path: fx.notes().join("Welcome.md"),
            new_tab: true,
            line: None,
        });
        settle(&mut h);
        let dark = mode == ThemePref::Dark;
        assert_eq!(st(&mut h).ui.theme.dark, dark, "{id} {mode:?}");
        let got = editor_bg(&mut h);
        if let Some(want) = bg {
            assert_eq!(got, want, "{id} {mode:?}");
        }
        let lum = u32::from(got.r()) + u32::from(got.g()) + u32::from(got.b());
        assert_eq!(lum < 3 * 128, dark, "{id} {mode:?}: background {got:?}");
        let name = if id.is_empty() { "default" } else { id };
        let _ = shot(&mut h, &format!("theme_{name}_{}", if dark { "dark" } else { "light" }));
    }
}

#[test]
fn settings_split_theme_and_dark_mode_and_commands_keep_the_theme() {
    let fx = Fx::new();
    let mut h = ready(&fx, |c| c.theme_file = "sepia".into());
    assert!(st(&mut h).ui.theme.dark, "sepia follows the dark mode");
    st(&mut h).settings.open = true;
    st(&mut h).settings.section = iron_sheets::settings_model::Section::Appearance;
    settle(&mut h);
    h.get_by_label("Theme");
    h.get_by_label("Dark mode");
    let _ = shot(&mut h, "settings_theme_and_dark_mode");
    st(&mut h).settings.open = false;
    st(&mut h)
        .commands
        .push(Command::SetTheme(ThemePref::Light));
    settle(&mut h);
    assert_eq!(st(&mut h).config.theme_file, "sepia", "the mode keeps the theme");
    assert!(!st(&mut h).ui.theme.dark);
    assert_eq!(editor_bg(&mut h), Rgba::rgb(0xf4, 0xec, 0xd8));
}

#[test]
fn rose_external_theme_has_midnight_plum_bg_and_purple_glow() {
    let fx = Fx::new();
    let themes_dir = fx.dirs().config.join("themes");
    std::fs::create_dir_all(&themes_dir).expect("themes dir");
    std::fs::write(
        themes_dir.join("rose.toml"),
        r##"name = "Rosé"
base = "dark"
glow = true
glow_color = "#7300ff"

[colors.dark]
panel_bg = "#110d1a"
editor_bg = "#110d1a"
ui_text = "#ebe4f0"
ui_text_weak = "#a69bb5"
ui_text_strong = "#f5d76e"
ui_link = "#cfa6ff"
ui_warn = "#f0be4a"
ui_error = "#ff7890"
ui_button_bg = "#1c152b"
ui_button_text = "#ebe4f0"
ui_hover_bg = "#251c38"
ui_hover_text = "#fff5d6"
ui_selection = "#2b1452"
ui_focus_ring = "#8824ff"
ui_separator = "#5a1ec9"
editor_text = "#ebe4f0"
editor_heading = "#f5d76e"
emphasis = "#d7b8ff"
strong = "#ffe484"
code = "#e8c97a"
editor_code_bg = "#1a1328"
editor_link = "#cfa6ff"
quote = "#b8aec7"
marker = "#b47aff"
comment = "#8b80a0"
keyword = "#c99eff"
string = "#e6c56e"
number = "#dcbdff"
tag = "#d8b8ff"
math = "#d4b0ff"
editor_selection = "#2b1452"
preview_text = "#ebe4f0"
preview_heading = "#f5d76e"
preview_link = "#cfa6ff"
preview_quote_bar = "#7300ff"
preview_code_bg = "#1a1328"
preview_rule = "#7300ff"
preview_table_border = "#442478"

[colors.light]
panel_bg = "#faf7fc"
editor_bg = "#faf7fc"
ui_text = "#231b2e"
ui_text_weak = "#5c506b"
ui_text_strong = "#5c4100"
ui_link = "#5c00cc"
ui_warn = "#855200"
ui_error = "#a81430"
ui_button_bg = "#efe8f6"
ui_button_text = "#231b2e"
ui_hover_bg = "#e7ddf2"
ui_hover_text = "#191124"
ui_selection = "#e5d8f7"
ui_focus_ring = "#7300ff"
ui_separator = "#9566e0"
editor_text = "#231b2e"
editor_heading = "#785400"
emphasis = "#5a12b8"
strong = "#4d3600"
code = "#6b4c08"
editor_code_bg = "#f1ebf7"
editor_link = "#5c00cc"
quote = "#524761"
marker = "#7300ff"
comment = "#6b607a"
keyword = "#6400db"
string = "#6e4f00"
number = "#4e00ad"
tag = "#5c00cc"
math = "#6400db"
editor_selection = "#e5d8f7"
preview_text = "#231b2e"
preview_heading = "#785400"
preview_link = "#5c00cc"
preview_quote_bar = "#7300ff"
preview_code_bg = "#f1ebf7"
preview_rule = "#7300ff"
preview_table_border = "#cbb8eb"
"##,
    )
    .expect("write rose.toml");
    let note = fx.notes().join("Rose.md");
    std::fs::write(
        &note,
        "# Rosé Theme\n\nBody text with [[WikiLink]], **bold**, *italic*, `code`, and #tag.\n\n```rust\nlet x = 42;\n```\n",
    )
    .expect("write note");
    let mut h = ready(&fx, |c| {
        c.theme_file = "rose".into();
        c.theme = ThemePref::Dark;
    });
    st(&mut h).commands.push(Command::OpenPath {
        path: note,
        new_tab: true,
        line: None,
    });
    settle(&mut h);
    assert_eq!(editor_bg(&mut h), Rgba::rgb(0x11, 0x0d, 0x1a));
    let s = st(&mut h);
    assert_eq!(s.ui.theme.accent_glow, Some(egui::Color32::from_rgb(0x73, 0x00, 0xff)));
    assert_eq!(s.ui.theme.editor.glow_color, Some(egui::Color32::from_rgb(0x73, 0x00, 0xff)));
    let tf = s.settings.theme.as_ref().expect("loaded rose theme");
    assert!(tf.problems.is_empty(), "problems: {:?}", tf.problems);
    let failures = iron_sheets::theme_model::contrast_failures(&s.ui.theme.model);
    assert!(failures.is_empty(), "dark contrast issues: {failures:?}");
    let _ = shot(&mut h, "theme_rose_external");
}
