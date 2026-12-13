use crate::theme_model::{EditorColors, PreviewColors, Rgba, ThemeModel, UiColors};
pub use crate::theme_model::{contrast_pairs, contrast_ratio, contrast_report};
use egui::{Color32, FontFamily, FontId};
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_core::config::{AppConfig, ThemePref};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub mod tokens {
    pub const RADIUS: f32 = 4.0;
    pub const TAB_TITLE_EM: f32 = 13.0;
    pub const STATUS_GAP: f32 = 12.0;
}

#[derive(Debug, Clone, Copy)]
pub struct ControlStyle {
    pub seg_fill: Color32,
    pub frame: egui::Stroke,
    pub on_stroke: egui::Stroke,
    pub on_text: Color32,
    pub hover_fill: Color32,
    pub seg_hover_fill: Color32,
}

impl ControlStyle {
    pub fn from_model(u: &UiColors) -> ControlStyle {
        ControlStyle {
            seg_fill: color32(u.selection_bg),
            frame: egui::Stroke::new(1.0, color32(u.separator)),
            on_stroke: egui::Stroke::new(1.5, color32(u.hyperlink)),
            on_text: color32(u.strong_text),
            hover_fill: color32(u.hovered_bg),
            seg_hover_fill: color32(u.selection_bg).lerp_to_gamma(color32(u.hovered_text), 0.18),
        }
    }
}

pub const SMALL_TEXT_PT: f32 = 11.0;

pub fn color32(c: Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), c.a())
}

#[derive(Debug, Clone, PartialEq)]
pub struct EditorStyle {
    pub font_id: FontId,
    pub text: Color32,
    pub heading: Color32,
    pub emphasis: Color32,
    pub strong: Color32,
    pub code: Color32,
    pub code_bg: Color32,
    pub link: Color32,
    pub quote: Color32,
    pub marker: Color32,
    pub comment: Color32,
    pub keyword: Color32,
    pub string: Color32,
    pub number: Color32,
    pub tag: Color32,
    pub math: Color32,
    pub selection_bg: Color32,
    pub line_height: f32,
    pub ligatures: bool,
    pub ligatures_in_code: bool,
    pub font_ligates: bool,
    pub glow_color: Option<Color32>,
    pub typewriter_lig_family: Option<FontFamily>,
    pub color_glow: Option<f32>,
}

impl EditorStyle {
    pub fn from_model(m: &EditorColors) -> EditorStyle {
        EditorStyle {
            font_id: FontId::new(m.font_size, FontFamily::Monospace),
            text: color32(m.text),
            heading: color32(m.heading),
            emphasis: color32(m.emphasis),
            strong: color32(m.strong),
            code: color32(m.code),
            code_bg: color32(m.code_bg),
            link: color32(m.link),
            quote: color32(m.quote),
            marker: color32(m.marker),
            comment: color32(m.comment),
            keyword: color32(m.keyword),
            string: color32(m.string),
            number: color32(m.number),
            tag: color32(m.tag),
            math: color32(m.math),
            selection_bg: color32(m.selection_bg),
            line_height: m.line_height,
            ligatures: true,
            ligatures_in_code: false,
            font_ligates: false,
            glow_color: None,
            typewriter_lig_family: None,
            color_glow: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewLigatureMode {
    Off,
    Native,
    LilexRuns,
    Unicode,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PreviewStyle {
    pub body_size: f32,
    pub text: Color32,
    pub heading: Color32,
    pub link: Color32,
    pub quote_bar: Color32,
    pub code_bg: Color32,
    pub rule: Color32,
    pub table_border: Color32,
    pub dark: bool,
    pub syn: [Color32; 6],
    pub ligatures: PreviewLigatureMode,
    pub split_prose: bool,
    pub code_family: FontFamily,
    pub split_code: bool,
    pub soft_breaks: bool,
    pub color_glow: Option<f32>,
}

pub fn font_ligates(c: &AppConfig) -> bool {
    (cfg!(feature = "font-lilex") && c.editor_font == "lilex")
        || !c.editor_font_file.trim().is_empty()
}

pub fn preview_font_ligates(c: &AppConfig) -> bool {
    if c.preview_same_font {
        font_ligates(c)
    } else {
        (cfg!(feature = "font-lilex") && c.preview_font == "lilex")
            || !c.preview_font_file.trim().is_empty()
    }
}

impl PreviewStyle {
    pub fn set_ligatures(&mut self, c: &AppConfig, font_ligates: bool, editor: &FontFamily) {
        let on = c.module_ligatures && c.ligatures_in_preview;
        let pv_ligates = preview_font_ligates(c);
        self.ligatures = if !on {
            PreviewLigatureMode::Off
        } else if pv_ligates {
            PreviewLigatureMode::Native
        } else if cfg!(feature = "font-lilex") {
            PreviewLigatureMode::LilexRuns
        } else {
            PreviewLigatureMode::Unicode
        };
        self.split_prose = pv_ligates && !on;
        self.code_family = editor.clone();
        self.split_code = font_ligates && !(c.module_ligatures && c.ligatures_in_code);
    }

    pub fn code_color(&self, c: iron_sheets_app_core::services::CodeClass) -> Color32 {
        self.syn[c as usize]
    }

    pub fn from_model(m: &PreviewColors, e: &EditorColors) -> PreviewStyle {
        PreviewStyle {
            syn: [e.comment, e.string, e.number, e.keyword, e.link, e.tag].map(color32),
            body_size: m.body_size,
            text: color32(m.text),
            heading: color32(m.heading),
            link: color32(m.link),
            quote_bar: color32(m.quote_bar),
            code_bg: color32(m.code_bg),
            rule: color32(m.rule),
            table_border: color32(m.table_border),
            dark: m.dark,
            ligatures: PreviewLigatureMode::Off,
            split_prose: false,
            code_family: FontFamily::Monospace,
            split_code: false,
            soft_breaks: true,
            color_glow: None,
        }
    }
}

pub const ZOOM_ANIM_MAX_BYTES: usize = 32 * 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ThemeVisualOverrides {
    pub theme_glow: Option<Color32>,
    pub typewriter_font: bool,
    pub typewriter_ligatures: Option<bool>,
    pub color_glow: Option<f32>,
}

type ThemeKey = (
    bool,
    u32,
    u32,
    u32,
    bool,
    u64,
    Option<Color32>,
    bool,
    Option<bool>,
    Option<u32>,
);

#[derive(Debug, Clone)]
pub struct Theme {
    pub generation: u64,
    pub dark: bool,
    pub editor: EditorStyle,
    pub preview: PreviewStyle,
    pub model: ThemeModel,
    pub controls: ControlStyle,
    pub high_contrast: bool,
    pub accent_glow: Option<Color32>,
    pub zoom_instant: bool,
    zoom_to: f32,
    zoom_jump: bool,
    key: Option<ThemeKey>,
    fonts: Option<FontChoice>,
    editor_family: FontFamily,
    pub font_errors: Vec<String>,
    probe: Option<std::sync::Arc<egui::Galley>>,
}

impl Default for Theme {
    fn default() -> Self {
        let model = ThemeModel::build(false, false, 14.0, 15.0, true);
        Theme {
            generation: 0,
            dark: false,
            editor: EditorStyle::from_model(&model.editor),
            preview: PreviewStyle::from_model(&model.preview, &model.editor),
            controls: ControlStyle::from_model(&model.ui),
            model,
            high_contrast: false,
            accent_glow: None,
            zoom_instant: false,
            zoom_to: 1.0,
            zoom_jump: false,
            key: None,
            fonts: None,
            editor_family: FontFamily::Monospace,
            font_errors: Vec::new(),
            probe: None,
        }
    }
}

impl Theme {
    pub fn refresh(
        &mut self,
        ctx: &egui::Context,
        config: &AppConfig,
        settings_gen: u64,
        overrides: ThemeVisualOverrides,
    ) {
        let pref = match config.theme {
            ThemePref::System => egui::ThemePreference::System,
            ThemePref::Light => egui::ThemePreference::Light,
            ThemePref::Dark => egui::ThemePreference::Dark,
        };
        if ctx.options(|o| o.theme_preference) != pref {
            ctx.set_theme(pref);
        }
        self.high_contrast = config.high_contrast;
        let target = config.ui_zoom.clamp(0.5, 3.0);
        if target != self.zoom_to {
            self.zoom_to = target;
            self.zoom_jump = self.zoom_instant;
        }
        let time = if crate::anim::enabled(crate::anim::Group::Zoom) && !self.zoom_jump {
            ctx.global_style().animation_time
        } else {
            0.0
        };
        let zoom =
            ctx.animate_value_with_time(egui::Id::NULL.with("iron_sheets_ui_zoom"), target, time);
        if (ctx.zoom_factor() - zoom).abs() > 1e-4 {
            ctx.set_zoom_factor(zoom);
        }
        let dark = ctx.global_style().visuals.dark_mode;
        let glow_active = overrides.theme_glow.filter(|_| dark);
        let key = (
            dark,
            zoom.to_bits(),
            config.editor_font_size.to_bits(),
            config.preview_font_size.to_bits(),
            self.high_contrast,
            settings_gen,
            glow_active,
            overrides.typewriter_font,
            overrides.typewriter_ligatures,
            overrides.color_glow.map(f32::to_bits),
        );
        if self.key != Some(key) {
            let gen_changed = self.key.is_none_or(|k| k.5 != settings_gen);
            if self.key.is_none_or(|k| k.4 != self.high_contrast) || gen_changed {
                self.rebuild_styles(ctx, config);
            }
            let tw_lig = overrides.typewriter_ligatures.unwrap_or(config.module_ligatures);
            let mut want = FontChoice::of(config);
            want.typewriter_font = cfg!(feature = "plugins") && overrides.typewriter_font;
            want.typewriter_ligatures = want.typewriter_font && tw_lig;
            if self.fonts.as_ref() != Some(&want) {
                self.font_errors.extend(install_fonts(ctx, &want));
                self.editor_family = FontFamily::Name("editor".into());
                self.fonts = Some(want);
            }
            self.key = Some(key);
            self.dark = dark;
            self.accent_glow = glow_active;
            self.model = Self::model_for(config, dark, self.high_contrast);
            self.controls = ControlStyle::from_model(&self.model.ui);
            self.editor = EditorStyle::from_model(&self.model.editor);
            self.editor.font_id.family = self.editor_family.clone();
            if overrides.typewriter_font && cfg!(feature = "plugins") {
                self.editor.ligatures = tw_lig;
                self.editor.ligatures_in_code = config.ligatures_in_code;
                self.editor.font_ligates = false;
                self.editor.typewriter_lig_family =
                    (tw_lig && cfg!(feature = "font-lilex"))
                        .then(|| FontFamily::Name("typewriter-lig".into()));
            } else {
                (self.editor.ligatures, self.editor.ligatures_in_code) =
                    (config.module_ligatures, config.ligatures_in_code);
                self.editor.font_ligates = font_ligates(config);
                self.editor.typewriter_lig_family = None;
            }
            self.editor.glow_color = glow_active;
            self.editor.color_glow = overrides.color_glow;
            self.preview = PreviewStyle::from_model(&self.model.preview, &self.model.editor);
            self.preview
                .set_ligatures(config, self.editor.font_ligates, &self.editor_family);
            self.preview.soft_breaks = config.preview_soft_breaks;
            self.preview.color_glow = overrides.color_glow;
            self.generation += 1;
        }
        let probe = ctx.fonts_mut(|f| {
            f.layout_no_wrap("m".into(), egui::FontId::proportional(12.0), Color32::WHITE)
        });
        if self
            .probe
            .as_ref()
            .is_some_and(|old| !std::sync::Arc::ptr_eq(old, &probe))
        {
            self.generation += 1;
        }
        self.probe = Some(probe);
    }

    pub fn fonts_installed(&mut self, choice: FontChoice, errors: Vec<String>) {
        self.editor_family = FontFamily::Name("editor".into());
        self.fonts = Some(choice);
        self.font_errors.extend(errors);
    }

    pub fn model_for(config: &AppConfig, dark: bool, high_contrast: bool) -> ThemeModel {
        let mut m = ThemeModel::build(
            dark,
            high_contrast,
            config.editor_font_size.clamp(6.0, 60.0),
            config.preview_font_size.clamp(6.0, 60.0),
            true,
        );
        m.apply_overrides(if dark {
            &config.colors_dark
        } else {
            &config.colors_light
        });
        m
    }

    fn rebuild_styles(&self, ctx: &egui::Context, config: &AppConfig) {
        let hc = self.high_contrast;
        let scale = config.ui_font_size.clamp(8.0, 32.0) / 13.0;
        ctx.all_styles_mut(|st| {
            let dark = st.visuals.dark_mode;
            let m = Self::model_for(config, dark, hc);
            st.visuals = if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            };
            apply_ui_colors(&mut st.visuals, &m.ui);
            st.text_styles = egui::style::default_text_styles();
            if let Some(f) = st.text_styles.get_mut(&egui::TextStyle::Small) {
                f.size = SMALL_TEXT_PT;
            }
            if (scale - 1.0).abs() > 1e-3 {
                for f in st.text_styles.values_mut() {
                    f.size *= scale;
                }
            }
            st.animation_time = crate::anim::duration(config.animations, config.anim_speed);
        });
        crate::anim::set_groups(config);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FontChoice {
    pub editor: String,
    pub editor_file: String,
    pub preview: String,
    pub preview_file: String,
    pub preview_same_font: bool,
    pub ligatures_in_preview: bool,
    pub typewriter_font: bool,
    pub typewriter_ligatures: bool,
    pub tab_width: u8,
}

impl FontChoice {
    pub fn of(c: &AppConfig) -> FontChoice {
        FontChoice {
            editor: c.editor_font.clone(),
            editor_file: c.editor_font_file.clone(),
            preview: c.preview_font.clone(),
            preview_file: c.preview_font_file.clone(),
            preview_same_font: c.preview_same_font,
            ligatures_in_preview: c.module_ligatures && c.ligatures_in_preview,
            typewriter_font: false,
            typewriter_ligatures: false,
            tab_width: c.tab_width,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Families {
    pub mono_bold: FontFamily,
    pub mono_italic: FontFamily,
    pub mono_bold_italic: FontFamily,
    pub preview: FontFamily,
    pub preview_bold: FontFamily,
    pub preview_italic: FontFamily,
    pub preview_bold_italic: FontFamily,
    pub ligature: FontFamily,
    pub ligature_bold: FontFamily,
    pub ligature_italic: FontFamily,
    pub ligature_bold_italic: FontFamily,
    pub math: FontFamily,
}

pub fn families() -> Families {
    let n = |s: &str| FontFamily::Name(s.into());
    Families {
        mono_bold: n("mono-bold"),
        mono_italic: n("mono-italic"),
        mono_bold_italic: n("mono-bold-italic"),
        preview: n("preview"),
        preview_bold: n("preview-bold"),
        preview_italic: n("preview-italic"),
        preview_bold_italic: n("preview-bold-italic"),
        ligature: n("ligature"),
        ligature_bold: n("ligature-bold"),
        ligature_italic: n("ligature-italic"),
        ligature_bold_italic: n("ligature-bold-italic"),
        math: n("math"),
    }
}

static PREVIEW_ITALIC: AtomicBool = AtomicBool::new(false);
static MONO_ITALIC: AtomicBool = AtomicBool::new(false);

pub fn has_italic_face(mono: bool) -> bool {
    if mono { &MONO_ITALIC } else { &PREVIEW_ITALIC }.load(Ordering::Relaxed)
}

const MAX_FONT_FILE: u64 = 64 * 1024 * 1024;

fn font_err(p: &std::path::Path, why: &str) -> String {
    fill(
        tr("Cannot use font file {path}: {error}"),
        &[("path", &p.display().to_string()), ("error", why)],
    )
}

pub fn load_font_file(path: &str) -> Result<Arc<egui::FontData>, String> {
    let p = std::path::Path::new(path.trim());
    let meta = std::fs::metadata(p).map_err(|e| font_err(p, &e.to_string()))?;
    if !meta.is_file() || meta.len() > MAX_FONT_FILE {
        return Err(font_err(p, tr("not a file, or larger than 64 MB")));
    }
    let bytes = std::fs::read(p).map_err(|e| font_err(p, &e.to_string()))?;
    if !matches!(
        bytes.get(..4),
        Some([0, 1, 0, 0] | b"OTTO" | b"true" | b"ttcf")
    ) {
        return Err(font_err(p, tr("not a TTF or OTF font")));
    }
    Ok(Arc::new(egui::FontData::from_owned(bytes)))
}

pub fn install_fonts(ctx: &egui::Context, choice: &FontChoice) -> Vec<String> {
    let mut errors = Vec::new();
    let mut defs = egui::FontDefinitions::default();
    let defaults = |f: FontFamily| defs.families.get(&f).cloned().unwrap_or_default();
    let (mut defaults_prop, mut defaults_mono) = (
        defaults(FontFamily::Proportional),
        defaults(FontFamily::Monospace),
    );
    #[cfg(feature = "typst")]
    {
        if let Some(&bytes) = iron_sheets_typst::EMBEDDED_FONTS.first() {
            defs.font_data.insert(
                "math".to_string(),
                Arc::new(egui::FontData::from_static(bytes)),
            );
            defaults_prop.push("math".into());
            defaults_mono.push("math".into());
        }
    }
    defs.font_data.insert(
        "symbols".to_string(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../assets/fonts/NotoSansSymbols2-Subset.ttf"
        ))),
    );
    for f in [FontFamily::Proportional, FontFamily::Monospace] {
        defs.families.entry(f).or_default().push("symbols".into());
    }
    defaults_prop.push("symbols".into());
    defaults_mono.push("symbols".into());
    let want_lilex_explicit = (choice.editor == "lilex" && choice.editor_file.trim().is_empty())
        || (!choice.preview_same_font
            && choice.preview == "lilex"
            && choice.preview_file.trim().is_empty());
    let need_lilex = want_lilex_explicit
        || choice.ligatures_in_preview
        || (choice.typewriter_font && choice.typewriter_ligatures);
    if need_lilex {
        #[cfg(feature = "font-lilex")]
        for (name, bytes) in [
            (
                "lilex",
                &include_bytes!("../assets/fonts/Lilex-Regular.otf")[..],
            ),
            (
                "lilex-bold",
                &include_bytes!("../assets/fonts/Lilex-Bold.otf")[..],
            ),
            (
                "lilex-italic",
                &include_bytes!("../assets/fonts/Lilex-Italic.otf")[..],
            ),
            (
                "lilex-bold-italic",
                &include_bytes!("../assets/fonts/Lilex-BoldItalic.otf")[..],
            ),
        ] {
            defs.font_data.insert(
                name.to_string(),
                Arc::new(egui::FontData::from_static(bytes)),
            );
        }
        #[cfg(not(feature = "font-lilex"))]
        if want_lilex_explicit {
            errors.push(
                tr("Lilex is not built into this binary (feature font-lilex); using Hack").into(),
            );
        }
    }
    #[cfg(feature = "plugins")]
    if choice.typewriter_font {
        for (name, bytes) in [
            (
                "courier-prime",
                &include_bytes!("../assets/fonts/CourierPrime-Regular.ttf")[..],
            ),
            (
                "courier-prime-bold",
                &include_bytes!("../assets/fonts/CourierPrime-Bold.ttf")[..],
            ),
            (
                "courier-prime-italic",
                &include_bytes!("../assets/fonts/CourierPrime-Italic.ttf")[..],
            ),
            (
                "courier-prime-bold-italic",
                &include_bytes!("../assets/fonts/CourierPrime-BoldItalic.ttf")[..],
            ),
        ] {
            defs.font_data.insert(
                name.to_string(),
                Arc::new(egui::FontData::from_static(bytes)),
            );
        }
        if choice.typewriter_ligatures
            && let Some(lilex) = defs.font_data.get("lilex").cloned()
        {
            let mut scaled = (*lilex).clone();
            scaled.tweak.scale = 0.87;
            scaled.tweak.y_offset_factor = 0.04;
            defs.font_data
                .insert("lilex-tw-lig".to_string(), Arc::new(scaled));
        }
    }
    let has = |defs: &egui::FontDefinitions, n: &str| defs.font_data.contains_key(n);
    let with = |first: &[&str], rest: &[String], defs: &egui::FontDefinitions| -> Vec<String> {
        let mut v: Vec<String> = first
            .iter()
            .filter(|n| defs.font_data.contains_key(**n))
            .map(|n| n.to_string())
            .collect();
        for n in rest {
            if !v.contains(n) {
                v.push(n.clone());
            }
        }
        v
    };
    let mut custom = |defs: &mut egui::FontDefinitions, name: &str, path: &str| -> bool {
        if path.trim().is_empty() {
            return false;
        }
        match load_font_file(path) {
            Ok(d) => {
                defs.font_data.insert(name.to_string(), d);
                true
            }
            Err(e) => {
                errors.push(e);
                false
            }
        }
    };
    let ed_custom = custom(&mut defs, "editor-custom", &choice.editor_file);
    let ed_first: &[&str] = if ed_custom {
        &["editor-custom"]
    } else {
        match choice.editor.as_str() {
            "sans" => &["Ubuntu-Light"],
            "lilex" => &["lilex"],
            _ => &["Hack"],
        }
    };
    let ed_typewriter =
        cfg!(feature = "plugins") && choice.typewriter_font && has(&defs, "courier-prime");
    let ed_lilex = !ed_custom && choice.editor == "lilex" && has(&defs, "lilex");
    let faces = |plain: &[&str],
                 bold: &str,
                 italic: &str,
                 bold_italic: &str,
                 defs: &egui::FontDefinitions,
                 rest: &[String]| {
        [
            with(plain, rest, defs),
            with(&[bold], &with(plain, rest, defs), defs),
            with(&[italic], &with(plain, rest, defs), defs),
            with(&[bold_italic], &with(plain, rest, defs), defs),
        ]
    };
    let ed = if ed_typewriter {
        faces(
            &["courier-prime"],
            "courier-prime-bold",
            "courier-prime-italic",
            "courier-prime-bold-italic",
            &defs,
            &defaults_mono,
        )
    } else if ed_lilex {
        faces(
            ed_first,
            "lilex-bold",
            "lilex-italic",
            "lilex-bold-italic",
            &defs,
            &defaults_mono,
        )
    } else {
        faces(ed_first, "-", "-", "-", &defs, &defaults_mono)
    };
    MONO_ITALIC.store(ed[2].first() != ed[0].first(), Ordering::Relaxed);
    for (name, list) in ["editor", "mono-bold", "mono-italic", "mono-bold-italic"]
        .into_iter()
        .zip(ed.iter().cloned())
    {
        defs.families.insert(FontFamily::Name(name.into()), list);
    }
    let pv_custom =
        !choice.preview_same_font && custom(&mut defs, "preview-custom", &choice.preview_file);
    let pv = if choice.preview_same_font {
        ed
    } else if pv_custom {
        faces(&["preview-custom"], "-", "-", "-", &defs, &defaults_prop)
    } else {
        match choice.preview.as_str() {
            "lilex" if has(&defs, "lilex") => faces(
                &["lilex"],
                "lilex-bold",
                "lilex-italic",
                "lilex-bold-italic",
                &defs,
                &defaults_mono,
            ),
            "mono" => faces(&["Hack"], "-", "-", "-", &defs, &defaults_mono),
            _ => faces(&["Ubuntu-Light"], "-", "-", "-", &defs, &defaults_prop),
        }
    };
    PREVIEW_ITALIC.store(pv[2].first() != pv[0].first(), Ordering::Relaxed);
    for (name, list) in [
        "preview",
        "preview-bold",
        "preview-italic",
        "preview-bold-italic",
    ]
    .into_iter()
    .zip(pv)
    {
        defs.families.insert(FontFamily::Name(name.into()), list);
    }
    let lig = faces(
        &["lilex"],
        "lilex-bold",
        "lilex-italic",
        "lilex-bold-italic",
        &defs,
        &defaults_prop,
    );
    for (name, list) in [
        "ligature",
        "ligature-bold",
        "ligature-italic",
        "ligature-bold-italic",
    ]
    .into_iter()
    .zip(lig)
    {
        defs.families.insert(FontFamily::Name(name.into()), list);
    }
    let math = with(&["math"], &defaults_prop, &defs);
    defs.families.insert(FontFamily::Name("math".into()), math);
    if has(&defs, "lilex-tw-lig") {
        let tw_lig = with(&["lilex-tw-lig"], &defaults_mono, &defs);
        defs.families
            .insert(FontFamily::Name("typewriter-lig".into()), tw_lig);
    }
    for d in defs.font_data.values_mut() {
        let t = f32::from(choice.tab_width.clamp(1, 8));
        if d.tweak.tab_size != t {
            Arc::make_mut(d).tweak.tab_size = t;
        }
    }
    ctx.set_fonts(defs);
    errors
}

pub fn adjust_visuals(v: &mut egui::Visuals, high_contrast: bool) {
    apply_ui_colors(v, &UiColors::adjusted(v.dark_mode, high_contrast));
}

pub fn apply_ui_colors(v: &mut egui::Visuals, u: &UiColors) {
    v.widgets.noninteractive.fg_stroke.color = color32(u.text);
    v.weak_text_color = Some(color32(u.weak_text));
    v.widgets.inactive.weak_bg_fill = color32(u.inactive_bg);
    v.widgets.hovered.weak_bg_fill = color32(u.hovered_bg);
    v.selection.bg_fill = color32(u.selection_bg);
    v.selection.stroke = egui::Stroke::new(u.focus_ring_width, color32(u.focus_ring));
    v.hyperlink_color = color32(u.hyperlink);
    v.warn_fg_color = color32(u.warn);
    v.error_fg_color = color32(u.error);
    v.extreme_bg_color = color32(u.edit_bg);
    v.panel_fill = color32(u.panel_fill);
    v.window_fill = color32(u.panel_fill);
    v.widgets.active.fg_stroke.color = color32(u.strong_text);
    v.widgets.inactive.fg_stroke.color = color32(u.inactive_text);
    v.widgets.hovered.fg_stroke.color = color32(u.hovered_text);
    v.widgets.noninteractive.bg_stroke.color = color32(u.separator);
    v.window_stroke.color = color32(u.separator);
    v.widgets.noninteractive.bg_fill = color32(u.panel_fill);
    v.widgets.noninteractive.weak_bg_fill = color32(u.panel_fill);
    v.text_cursor.stroke.color = color32(u.focus_ring);
    if !v.dark_mode {
        v.widgets.inactive.bg_fill = color32(u.inactive_bg);
        v.widgets.hovered.bg_fill = color32(u.hovered_bg);
        v.widgets.open.weak_bg_fill = color32(u.hovered_bg);
        v.widgets.open.bg_fill = color32(u.hovered_bg);
        v.widgets.open.fg_stroke.color = color32(u.hovered_text);
        v.code.bg_color = color32(u.inactive_bg);
    }
}

pub fn chrome_fill(v: &egui::Visuals, high_contrast: bool) -> Color32 {
    if v.dark_mode || high_contrast {
        v.panel_fill
    } else {
        v.panel_fill.lerp_to_gamma(v.text_color(), 0.036)
    }
}

pub fn tab_bar_fill(v: &egui::Visuals, high_contrast: bool) -> Color32 {
    let luma = |c: Color32| {
        let [r, g, b, _] = c.to_srgba_unmultiplied();
        2126 * u32::from(r) + 7152 * u32::from(g) + 722 * u32::from(b)
    };
    if v.dark_mode || high_contrast || luma(v.extreme_bg_color) < luma(v.panel_fill) {
        v.extreme_bg_color
    } else {
        v.panel_fill.lerp_to_gamma(v.text_color(), 0.062)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Normal,
    Dim,
    Active,
}

pub fn row_text_color(v: &egui::Visuals, kind: RowKind, hovered: bool) -> Color32 {
    match (kind, hovered) {
        (RowKind::Active, _) => v.strong_text_color(),
        (RowKind::Normal, false) => v.text_color(),
        (RowKind::Normal, true) => v.strong_text_color(),
        (RowKind::Dim, false) => v.weak_text_color(),
        (RowKind::Dim, true) => v.text_color(),
    }
}

pub fn selected_bg(v: &egui::Visuals) -> Color32 {
    v.selection.bg_fill
}

pub fn git_green(v: &egui::Visuals) -> Color32 {
    if v.dark_mode {
        Color32::from_rgb(90, 185, 115)
    } else {
        Color32::from_rgb(35, 138, 70)
    }
}

pub fn name_field(resp: &egui::Response, name: &str) {
    resp.ctx
        .accesskit_node_builder(resp.id, |b| b.set_label(name));
}

static UI_GLOW_X100: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn set_ui_glow(intensity: Option<f32>) {
    let val = intensity
        .filter(|i| *i > 0.0 && i.is_finite())
        .map_or(0, |i| (i.clamp(0.1, 2.0) * 100.0).round() as u32);
    UI_GLOW_X100.store(val, Ordering::Relaxed);
}

pub fn ui_glow_intensity() -> Option<f32> {
    let v = UI_GLOW_X100.load(Ordering::Relaxed);
    (v > 0).then(|| v as f32 / 100.0)
}

pub fn focus_ring(ui: &egui::Ui, rect: egui::Rect, resp: &egui::Response) {
    if resp.has_focus() {
        let sel = ui.visuals().selection.stroke;
        if let Some(intensity) = ui_glow_intensity() {
            for (exp, width, alpha) in [
                (1.5, 4.0, 0.20 * intensity),
                (3.5, 6.0, 0.08 * intensity),
            ] {
                ui.painter().rect_stroke(
                    rect.expand(exp),
                    tokens::RADIUS + exp,
                    egui::Stroke::new(width, sel.color.gamma_multiply(alpha.min(0.45))),
                    egui::StrokeKind::Outside,
                );
            }
        }
        ui.painter().rect_stroke(
            rect.shrink(1.0),
            tokens::RADIUS,
            egui::Stroke::new((sel.width + 1.0).max(2.0), sel.color),
            egui::StrokeKind::Inside,
        );
    }
}

static RECORD_ROWS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_row_recording(on: bool) {
    RECORD_ROWS.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn row_recording() -> bool {
    RECORD_ROWS.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn record_row(ctx: &egui::Context, key: &'static str, name: String, color: Color32) {
    if !row_recording() {
        return;
    }
    let id = egui::Id::NULL.with(("ux_rows", key));
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<(String, Color32)>>(id)
            .push((name, color))
    });
}

pub fn record_row_with(
    ctx: &egui::Context,
    key: &'static str,
    name: impl FnOnce() -> String,
    color: Color32,
) {
    if row_recording() {
        record_row(ctx, key, name(), color);
    }
}

pub fn clear_rows(ctx: &egui::Context, key: &'static str) {
    if !row_recording() {
        return;
    }
    let id = egui::Id::NULL.with(("ux_rows", key));
    ctx.data_mut(|d| d.insert_temp::<Vec<(String, Color32)>>(id, Vec::new()));
}

pub fn recorded_rows(ctx: &egui::Context, key: &'static str) -> Vec<(String, Color32)> {
    ctx.data(|d| d.get_temp(egui::Id::NULL.with(("ux_rows", key))))
        .unwrap_or_default()
}

pub fn callout_color(group: u8) -> Color32 {
    match group {
        1 => Color32::from_rgb(0, 191, 188),
        2 => Color32::from_rgb(8, 185, 78),
        3 => Color32::from_rgb(236, 117, 0),
        4 => Color32::from_rgb(233, 49, 71),
        5 => Color32::from_rgb(120, 82, 238),
        6 => Color32::from_rgb(158, 158, 158),
        _ => Color32::from_rgb(8, 109, 221),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_ligature_style_follows_the_module_and_options() {
        let editor = FontFamily::Name("editor".into());
        let mut p = PreviewStyle::from_model(
            &ThemeModel::build(false, false, 14.0, 15.0, true).preview,
            &ThemeModel::build(false, false, 14.0, 15.0, true).editor,
        );
        let mut c = AppConfig::default();
        p.set_ligatures(&c, true, &editor);
        let expected_prose = if cfg!(feature = "font-lilex") {
            PreviewLigatureMode::LilexRuns
        } else {
            PreviewLigatureMode::Unicode
        };
        assert!(
            p.ligatures == expected_prose
                && !p.split_prose
                && p.code_family == editor
                && p.split_code,
            "default: ligatures in prose, code in the editor font, literal"
        );
        c.ligatures_in_code = true;
        p.set_ligatures(&c, true, &editor);
        assert!(p.code_family == editor && !p.split_code);
        p.set_ligatures(&c, false, &editor);
        assert!(
            p.code_family == editor && !p.split_code,
            "a font that cannot ligate needs nothing"
        );
        c.module_ligatures = false;
        p.set_ligatures(&c, true, &editor);
        assert!(
            p.ligatures == PreviewLigatureMode::Off && p.code_family == editor && p.split_code,
            "module off: nothing"
        );
        c = AppConfig {
            ligatures_in_preview: false,
            ..Default::default()
        };
        p.set_ligatures(&c, true, &editor);
        assert_eq!(p.ligatures, PreviewLigatureMode::Off);
        if cfg!(feature = "font-lilex") {
            c = AppConfig {
                preview_font: "lilex".into(),
                ..Default::default()
            };
            p.set_ligatures(&c, false, &editor);
            assert_eq!(p.ligatures, PreviewLigatureMode::Native);
            assert!(!p.split_prose);
            c.ligatures_in_preview = false;
            p.set_ligatures(&c, false, &editor);
            assert_eq!(p.ligatures, PreviewLigatureMode::Off);
            assert!(p.split_prose);
        }
    }

    fn rgba(c: Color32) -> Rgba {
        let [r, g, b, a] = c.to_srgba_unmultiplied();
        Rgba::new(r, g, b, a)
    }

    #[test]
    fn stock_model_matches_egui_visuals() {
        for dark in [false, true] {
            let v = if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            };
            let u = UiColors::stock(dark);
            assert_eq!(rgba(v.text_color()), u.text);
            assert_eq!(rgba(v.weak_text_color()), u.weak_text);
            assert_eq!(rgba(v.strong_text_color()), u.strong_text);
            assert_eq!(rgba(v.hyperlink_color), u.hyperlink);
            assert_eq!(rgba(v.warn_fg_color), u.warn);
            assert_eq!(rgba(v.error_fg_color), u.error);
            assert_eq!(rgba(v.panel_fill), u.panel_fill);
            assert_eq!(rgba(v.extreme_bg_color), u.edit_bg);
            assert_eq!(rgba(v.widgets.inactive.weak_bg_fill), u.inactive_bg);
            assert_eq!(rgba(v.widgets.inactive.text_color()), u.inactive_text);
            assert_eq!(rgba(v.widgets.hovered.weak_bg_fill), u.hovered_bg);
            assert_eq!(rgba(v.widgets.hovered.text_color()), u.hovered_text);
            assert_eq!(rgba(v.selection.bg_fill), u.selection_bg);
            assert_eq!(rgba(v.selection.stroke.color), u.focus_ring);
            assert_eq!(v.selection.stroke.width, u.focus_ring_width);
            assert_eq!(rgba(v.widgets.noninteractive.bg_stroke.color), u.separator);
            let mut w = v.clone();
            apply_ui_colors(&mut w, &u);
            let v = egui::Visuals {
                weak_text_color: Some(color32(u.weak_text)),
                ..v
            };
            assert_eq!(w, v, "the stock model leaves egui's visuals as they are");
            let mut themed = u.clone();
            themed.panel_fill = Rgba::rgb(1, 2, 3);
            themed.separator = Rgba::rgb(4, 5, 6);
            apply_ui_colors(&mut w, &themed);
            assert_eq!(rgba(w.panel_fill), themed.panel_fill);
            assert_eq!(rgba(w.window_fill), themed.panel_fill);
            assert_eq!(
                rgba(w.widgets.noninteractive.bg_stroke.color),
                themed.separator
            );
        }
    }

    #[test]
    fn light_chrome_and_tab_bar_recede_behind_panel() {
        let luma = |c: Color32| {
            let [r, g, b, _] = c.to_srgba_unmultiplied();
            2126 * u32::from(r) + 7152 * u32::from(g) + 722 * u32::from(b)
        };
        let mut light = egui::Visuals::light();
        adjust_visuals(&mut light, false);
        let chrome = chrome_fill(&light, false);
        let bar = tab_bar_fill(&light, false);
        assert!(luma(bar) < luma(chrome) && luma(chrome) < luma(light.panel_fill));
        assert_eq!(chrome_fill(&light, true), light.panel_fill);
        assert_eq!(tab_bar_fill(&light, true), light.extreme_bg_color);

        let mut dark = egui::Visuals::dark();
        adjust_visuals(&mut dark, false);
        assert_eq!(chrome_fill(&dark, false), dark.panel_fill);
        assert_eq!(tab_bar_fill(&dark, false), dark.extreme_bg_color);
    }

    #[test]
    fn adjusted_visuals_match_model() {
        for dark in [false, true] {
            for hc in [false, true] {
                let mut v = if dark {
                    egui::Visuals::dark()
                } else {
                    egui::Visuals::light()
                };
                adjust_visuals(&mut v, hc);
                let u = UiColors::adjusted(dark, hc);
                assert_eq!(rgba(v.text_color()), u.text);
                assert_eq!(rgba(v.weak_text_color()), u.weak_text);
                assert_eq!(rgba(v.selection.bg_fill), u.selection_bg);
                assert_eq!(rgba(v.hyperlink_color), u.hyperlink);
                assert_eq!(v.selection.stroke.width, u.focus_ring_width);
                assert_eq!(rgba(v.panel_fill), u.panel_fill);
            }
        }
    }

    #[test]
    fn styles_follow_model() {
        let t = Theme::default();
        assert_eq!(t.editor.text, color32(t.model.editor.text));
        assert_eq!(t.editor.font_id.size, 14.0);
        assert_eq!(t.preview.body_size, 15.0);
    }

    #[test]
    fn active_row_is_strong_and_hover_brightens() {
        for dark in [false, true] {
            let mut v = if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            };
            adjust_visuals(&mut v, false);
            assert_eq!(
                row_text_color(&v, RowKind::Active, false),
                v.strong_text_color()
            );
            assert_ne!(
                row_text_color(&v, RowKind::Normal, false),
                v.strong_text_color()
            );
            assert_eq!(
                row_text_color(&v, RowKind::Normal, true),
                v.strong_text_color()
            );
            assert!(
                contrast_ratio(
                    rgba(row_text_color(&v, RowKind::Dim, true)),
                    rgba(v.panel_fill)
                ) > contrast_ratio(
                    rgba(row_text_color(&v, RowKind::Dim, false)),
                    rgba(v.panel_fill)
                ) - 0.01
                    || !dark
            );
        }
    }

    #[test]
    fn preview_same_font_reuses_editor_families_and_reinstalls() {
        let ctx = egui::Context::default();
        let mut cfg = AppConfig::default();
        let mut theme = Theme::default();
        let step = |ctx: &egui::Context, theme: &mut Theme, cfg: &AppConfig, settings_gen: u64| {
            ctx.run_ui(egui::RawInput::default(), |ui| {
                theme.refresh(ui.ctx(), cfg, settings_gen, ThemeVisualOverrides::default());
            })
            .textures_delta
            .clear();
        };
        step(&ctx, &mut theme, &cfg, 0);
        let ed_list = |ctx: &egui::Context, name: &str| {
            ctx.fonts(|f| {
                f.definitions()
                    .families
                    .get(&FontFamily::Name(name.into()))
                    .cloned()
            })
        };
        let ed = ed_list(&ctx, "editor").unwrap();
        let pv_off = ed_list(&ctx, "preview").unwrap();
        assert_ne!(pv_off, ed);

        cfg.preview_same_font = true;
        step(&ctx, &mut theme, &cfg, 1);
        for (ed_name, pv_name) in [
            ("editor", "preview"),
            ("mono-bold", "preview-bold"),
            ("mono-italic", "preview-italic"),
            ("mono-bold-italic", "preview-bold-italic"),
        ] {
            assert_eq!(ed_list(&ctx, pv_name), ed_list(&ctx, ed_name), "{pv_name}");
        }

        cfg.preview_same_font = false;
        step(&ctx, &mut theme, &cfg, 2);
        assert_eq!(ed_list(&ctx, "preview").unwrap(), pv_off);
    }

    #[test]
    fn task_boxes_have_a_bundled_glyph_in_every_text_family() {
        let ctx = egui::Context::default();
        let cfg = AppConfig::default();
        let mut theme = Theme::default();
        ctx.run_ui(egui::RawInput::default(), |ui| {
            theme.refresh(ui.ctx(), &cfg, 0);
        })
        .textures_delta
        .clear();
        for f in [
            FontFamily::Proportional,
            FontFamily::Monospace,
            FontFamily::Name("editor".into()),
            FontFamily::Name("mono-bold".into()),
            FontFamily::Name("mono-bold-italic".into()),
            FontFamily::Name("preview".into()),
            FontFamily::Name("preview-bold".into()),
        ] {
            assert!(
                ctx.fonts_mut(|x| x.has_glyphs(&egui::FontId::new(14.0, f.clone()), "☐☑")),
                "{f:?}"
            );
        }
    }

    #[test]
    #[ignore]
    fn report() {
        eprintln!("{}", contrast_report(true, false));
    }
}
