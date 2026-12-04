use iron_sheets_core::config::AppConfig;
use iron_sheets_core::themes::ThemeFile;
use std::borrow::Cow;

pub fn effective<'a>(
    c: &'a AppConfig,
    theme: Option<&ThemeFile>,
    snippets: &[ThemeFile],
) -> Cow<'a, AppConfig> {
    if c.professional {
        let d = AppConfig::default();
        let mut e = c.clone();
        e.theme = d.theme;
        e.theme_file = String::new();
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
        (e.colors_dark, e.colors_light) = (d.colors_dark, d.colors_light);
        e.caret_trail = false;
        (e.newtab_quotes, e.newtab_image) = (false, String::new());
        return Cow::Owned(e);
    }
    if theme.is_none() && snippets.is_empty() {
        return Cow::Borrowed(c);
    }
    let mut e = c.clone();
    let forced = theme.filter(|t| !t.both).map(|t| t.dark);
    if let Some(dark) = forced {
        e.theme = if dark {
            iron_sheets_core::config::ThemePref::Dark
        } else {
            iron_sheets_core::config::ThemePref::Light
        };
    }
    for dark in [true, false] {
        let user = if dark {
            &mut e.colors_dark
        } else {
            &mut e.colors_light
        };
        let mine = std::mem::take(user);
        let own = theme.filter(|_| forced.is_none_or(|f| f == dark));
        let layers = own
            .into_iter()
            .chain(snippets)
            .flat_map(|t| t.layers(dark))
            .chain([&mine]);
        *user = crate::theme_model::stack(layers);
    }
    Cow::Owned(e)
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
    use iron_sheets_core::config::ThemePref;

    fn busy() -> AppConfig {
        let mut c = AppConfig {
            theme: ThemePref::Light,
            editor_font_size: 20.0,
            caret_trail: true,
            newtab_image: "a.png".into(),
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
            (d.theme, d.editor_font_size, false, "")
        );
        assert!(e.colors_dark.is_empty() && e.newtab_image.is_empty() && !e.newtab_quotes);
        assert_eq!(c, before);
        c.professional = false;
        assert_eq!(
            effective(&c, None, &[]).editor_font_size,
            20.0,
            "off again: everything is back"
        );
    }

    #[test]
    fn theme_file_sets_base_and_user_overrides_win() {
        let mut c = AppConfig::default();
        c.colors_light.insert("accent".into(), "#111111".into());
        let t = iron_sheets_core::themes::load(
            &iron_sheets_core::paths::AppDirs::at(std::path::Path::new("/nonexistent")),
            "sepia",
        )
        .unwrap();
        let e = effective(&c, Some(&t), &[]);
        assert_eq!(e.theme, ThemePref::Light);
        assert_eq!(e.colors_light["ui_selection"], "#111111");
        assert_eq!(e.colors_light["editor_bg"], "#f4ecd8");
        assert!(e.colors_dark.is_empty());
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
}
