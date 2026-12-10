use iron_sheets_core::config::{AppConfig, ProTheme, ThemePref};
use iron_sheets_core::themes::ThemeFile;
use std::borrow::Cow;

pub fn effective<'a>(
    c: &'a AppConfig,
    theme: Option<&ThemeFile>,
    snippets: &[ThemeFile],
) -> Cow<'a, AppConfig> {
    let strip = c.professional && c.pro_colors;
    let (theme, snippets) = if strip {
        (None, &[][..])
    } else {
        (theme, snippets)
    };
    if !c.professional && theme.is_none() && snippets.is_empty() {
        return Cow::Borrowed(c);
    }
    let mut e = c.clone();
    if theme.is_some() || !snippets.is_empty() {
        stack(&mut e, theme, snippets);
    }
    if !c.professional {
        return Cow::Owned(e);
    }
    let d = AppConfig::default();
    match c.pro_theme {
        ProTheme::Light => e.theme = ThemePref::Light,
        ProTheme::System => e.theme = ThemePref::System,
        ProTheme::Unchanged => {}
    }
    if c.pro_colors {
        e.theme_file = String::new();
        (e.colors_dark, e.colors_light) = (d.colors_dark, d.colors_light);
    }
    if c.pro_fonts {
        (e.editor_font_size, e.preview_font_size, e.ui_font_size) =
            (d.editor_font_size, d.preview_font_size, d.ui_font_size);
        (
            e.editor_font,
            e.preview_font,
            e.editor_font_file,
            e.preview_font_file,
        ) = (
            d.editor_font,
            d.preview_font,
            d.editor_font_file,
            d.preview_font_file,
        );
    }
    if c.pro_effects {
        e.caret_trail = false;
    }
    if c.pro_newtab {
        (e.newtab_quotes, e.newtab_images) = (false, Vec::new());
    }
    if c.pro_larp {
        e.module_larp = false;
    }
    Cow::Owned(e)
}

fn stack(e: &mut AppConfig, theme: Option<&ThemeFile>, snippets: &[ThemeFile]) {
    for dark in [true, false] {
        let user = if dark {
            &mut e.colors_dark
        } else {
            &mut e.colors_light
        };
        let mine = std::mem::take(user);
        let layers = theme
            .into_iter()
            .flat_map(|t| t.theme_layers(dark))
            .chain(snippets.iter().flat_map(|t| t.layers(dark)))
            .chain([&mine]);
        *user = crate::theme_model::stack(layers);
    }
}

#[derive(Default)]
pub struct EffCache {
    key: (u64, u64),
    cfg: Option<AppConfig>,
}

impl EffCache {
    pub fn get<'a>(
        &'a mut self,
        c: &'a AppConfig,
        theme: Option<&ThemeFile>,
        snippets: &[ThemeFile],
        key: (u64, u64),
    ) -> &'a AppConfig {
        if !c.professional && theme.is_none() && snippets.is_empty() {
            return c;
        }
        if self.cfg.is_none() || self.key != key {
            self.cfg = Some(effective(c, theme, snippets).into_owned());
            self.key = key;
        }
        self.cfg.as_ref().unwrap_or(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn busy() -> AppConfig {
        let mut c = AppConfig {
            theme: ThemePref::Light,
            editor_font_size: 20.0,
            caret_trail: true,
            newtab_images: vec!["a.png".into()],
            editor_font: "hack".into(),
            ..Default::default()
        };
        c.colors_dark.insert("accent".into(), "#010203".into());
        c
    }

    #[test]
    fn professional_ignores_customisations_and_leaves_the_stored_config_alone() {
        let mut c = busy();
        assert!(
            matches!(effective(&c, None, &[]), Cow::Borrowed(_)),
            "off: no copy"
        );
        c.professional = true;
        let before = c.clone();
        let e = effective(&c, None, &[]);
        let d = AppConfig::default();
        assert_eq!(
            (
                e.theme,
                e.editor_font_size,
                e.caret_trail,
                e.editor_font.as_str()
            ),
            (ThemePref::Light, d.editor_font_size, false, "")
        );
        assert!(e.colors_dark.is_empty() && e.newtab_images.is_empty() && !e.newtab_quotes);
        assert_eq!(c, before);
        c.professional = false;
        assert_eq!(
            effective(&c, None, &[]).editor_font_size,
            20.0,
            "off again: everything is back"
        );
    }

    #[test]
    fn a_one_variant_theme_keeps_the_dark_mode_and_user_overrides_win() {
        let mut c = AppConfig {
            theme: ThemePref::Dark,
            ..Default::default()
        };
        c.colors_light.insert("accent".into(), "#111111".into());
        let t = iron_sheets_core::themes::load(
            &iron_sheets_core::paths::AppDirs::at(std::path::Path::new("/nonexistent")),
            "sepia",
        )
        .unwrap();
        let e = effective(&c, Some(&t), &[]);
        assert_eq!(e.theme, ThemePref::Dark, "the theme never forces a mode");
        assert_eq!(e.colors_light["ui_selection"], "#111111");
        assert_eq!(e.colors_light["editor_bg"], "#f4ecd8");
        assert_eq!(e.colors_dark["editor_bg"], "#191307", "derived dark variant");
    }

    fn file(text: &str) -> ThemeFile {
        iron_sheets_core::themes::parse("t", text).unwrap()
    }

    #[test]
    fn snippets_stack_between_theme_and_user_and_two_variant_themes_follow_the_preference() {
        let mut c = AppConfig {
            theme: ThemePref::System,
            ..Default::default()
        };
        c.colors_dark.insert("code".into(), "#000003".into());
        let t = file(
            "[colors]\ncode = \"#000001\"\ntag = \"#000001\"\npreview_link = \"#000001\"\n[colors.dark]\nmath = \"#000001\"\nlink = \"#000004\"\n[colors.light]\n",
        );
        let a = file("[colors]\ncode = \"#000002\"\ntag = \"#000002\"\nnumber = \"#00000a\"\n");
        let b = file("[colors.light]\nnumber = \"#00000b\"\n");
        let e = effective(&c, Some(&t), &[a.clone(), b.clone()]);
        assert_eq!(
            e.theme,
            ThemePref::System,
            "both variants: the preference stays"
        );
        let d = &e.colors_dark;
        assert_eq!(
            [&d["code"], &d["tag"], &d["math"], &d["number"]],
            ["#000003", "#000002", "#000001", "#00000a"]
        );
        assert_eq!(
            d["preview_link"], "#000004",
            "a variant table is a layer above [colors]"
        );
        assert_eq!(e.colors_light["number"], "#00000b");
        assert!(!e.colors_light.contains_key("math"));
        let d = AppConfig::default();
        let only = effective(&d, None, &[b]);
        assert_eq!(only.theme, d.theme, "snippets never force a variant");
        c.professional = true;
        assert!(effective(&c, Some(&t), &[a]).colors_dark.is_empty());
    }

    #[test]
    fn professional_theme_choice() {
        let mut c = busy();
        c.theme = ThemePref::Dark;
        c.professional = true;
        assert_eq!(effective(&c, None, &[]).theme, ThemePref::Light);
        c.pro_theme = ProTheme::System;
        assert_eq!(effective(&c, None, &[]).theme, ThemePref::System);
        c.pro_theme = ProTheme::Unchanged;
        assert_eq!(effective(&c, None, &[]).theme, ThemePref::Dark);
    }

    #[test]
    fn each_professional_aspect_can_be_left_alone() {
        let mut c = busy();
        c.professional = true;
        c.newtab_quotes = true;
        c.pro_fonts = false;
        let e = effective(&c, None, &[]);
        assert_eq!((e.editor_font_size, e.editor_font.as_str()), (20.0, "hack"));
        assert!(e.colors_dark.is_empty() && !e.caret_trail);
        c.pro_fonts = true;
        c.pro_colors = false;
        let e = effective(&c, None, &[]);
        assert_eq!(e.colors_dark["accent"], "#010203");
        assert_eq!(e.editor_font_size, AppConfig::default().editor_font_size);
        c.pro_colors = true;
        c.pro_effects = false;
        assert!(effective(&c, None, &[]).caret_trail);
        c.pro_effects = true;
        c.pro_newtab = false;
        let e = effective(&c, None, &[]);
        assert!(e.newtab_quotes && e.newtab_images == ["a.png"]);
    }

    #[test]
    fn professional_mode_turns_larp_mode_off_without_modifying_config() {
        let mut c = AppConfig {
            module_larp: true,
            professional: true,
            ..Default::default()
        };
        let e = effective(&c, None, &[]);
        assert!(!e.module_larp && !e.larp_active());
        assert!(c.module_larp, "stored config stays untouched");

        c.pro_larp = false;
        let e = effective(&c, None, &[]);
        assert!(e.module_larp && e.larp_active());
    }

    #[test]
    fn professional_keeps_theme_files_when_colours_are_left_alone() {
        let mut c = AppConfig {
            professional: true,
            pro_colors: false,
            pro_theme: ProTheme::Unchanged,
            theme_file: "t".into(),
            ..Default::default()
        };
        let t = file("[colors]\ncode = \"#000001\"\n");
        let e = effective(&c, Some(&t), &[]);
        assert_eq!(e.colors_dark["code"], "#000001");
        assert_eq!((e.theme, e.theme_file.as_str()), (ThemePref::System, "t"));
        c.pro_theme = ProTheme::Light;
        assert_eq!(effective(&c, Some(&t), &[]).theme, ThemePref::Light);
        c.pro_colors = true;
        assert!(effective(&c, Some(&t), &[]).colors_dark.is_empty());
    }
}
