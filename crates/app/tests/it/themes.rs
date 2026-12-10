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
        s.ui.theme.refresh(&ctx, eff, s.settings_gen, None);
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
        ("rose", ThemePref::Dark, Some(Rgba::rgb(0x00, 0x00, 0x00))),
        ("rose", ThemePref::Light, Some(Rgba::rgb(0xfa, 0xf7, 0xef))),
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
fn rose_theme_dark_mode_has_black_bg_gold_text_and_purple_glow() {
    let fx = Fx::new();
    let rich = fx.notes().join("RoseShowcase.md");
    std::fs::write(
        &rich,
        "# Rosé Theme Showcase\n\n\
         Main prose gleams in **gold** while [[Welcome]] links and *emphasis* radiate royal purple.\n\n\
         - Item with #royal-purple tag and inline `code_sample()`\n\
         - Check [[Ideas]] or [[Math]] for more links\n\n\
         > Quote block with neon violet bar\n",
    )
    .expect("write");

    let mut h = ready(&fx, |c| {
        c.theme = ThemePref::Dark;
        c.theme_file = "rose".into();
        c.animations = false;
    });
    st(&mut h).commands.push(Command::OpenPath {
        path: rich,
        new_tab: true,
        line: None,
    });
    settle(&mut h);
    if let Some(t) = st(&mut h).tabs.active_tab_mut() {
        t.view = iron_sheets_core::config::ViewMode::Source;
        t.pending_cursor = Some(48..48);
    }
    settle(&mut h);

    let bg = editor_bg(&mut h);
    assert_eq!(bg, Rgba::rgb(0x00, 0x00, 0x00));
    let theme = &st(&mut h).ui.theme;
    assert_eq!(theme.editor.text, egui::Color32::from_rgb(0xD4, 0xAF, 0x37));
    assert_eq!(theme.accent_glow, Some(egui::Color32::from_rgb(0x73, 0x00, 0xff)));
    assert_eq!(theme.editor.glow_color, Some(egui::Color32::from_rgb(0x73, 0x00, 0xff)));
    assert_eq!(theme.editor.marker, egui::Color32::from_rgb(0xb4, 0x7a, 0xff));

    let shot_path = shot(&mut h, "theme_rose");
    assert!(shot_path.exists());
}
