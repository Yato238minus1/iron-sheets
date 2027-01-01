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
    pub spacing: [f32; 3],
    pub wrap_spacing: f32,
    pub vlink: Color32,
}

pub fn spacing_of(c: &AppConfig) -> [f32; 3] {
    [c.line_spacing, c.heading_spacing, c.list_spacing].map(|k| k.clamp(0.5, 3.0))
}

pub fn spacing_for(spacing: [f32; 3], kind: iron_sheets_md::LineKind) -> f32 {
    spacing[0]
        * match kind {
            iron_sheets_md::LineKind::Heading => spacing[1],
            iron_sheets_md::LineKind::List => spacing[2],
            iron_sheets_md::LineKind::Other => 1.0,
        }
}

pub fn stretch_rows(ctx: &egui::Context, secs: &mut [egui::text::LayoutSection], k: f32) {
    if k == 1.0 {
        return;
    }
    ctx.fonts_mut(|f| {
        for s in secs {
            let h = s
                .format
                .line_height
                .unwrap_or_else(|| f.row_height(&s.format.font_id));
            s.format.line_height = Some(h * k);
        }
    });
}

pub fn first_row_height(ctx: &egui::Context, secs: &[egui::text::LayoutSection], k: f32) -> f32 {
    if k == 1.0 {
        return 0.0;
    }
    ctx.fonts_mut(|f| {
        secs.iter()
            .map(|s| {
                s.format
                    .line_height
                    .unwrap_or_else(|| f.row_height(&s.format.font_id))
            })
            .fold(0.0, f32::max)
    }) * k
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
            spacing: [1.0; 3],
            wrap_spacing: 1.0,
            vlink: color32(m.vlink),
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
    pub spacing: [f32; 3],
    pub vlink: Color32,
}

fn is_lilex(id: &str) -> bool {
    cfg!(feature = "font-lilex") && (id.is_empty() || id == "lilex")
}

fn resolve_font(id: &str) -> String {
    if is_lilex(id) { "lilex" } else { id }.to_owned()
}

pub fn font_ligates(c: &AppConfig) -> bool {
    is_lilex(&c.editor_font) || !c.editor_font_file.trim().is_empty()
}

pub fn preview_font_ligates(c: &AppConfig) -> bool {
    if c.preview_same_font {
        font_ligates(c)
    } else {
        is_lilex(&c.preview_font) || !c.preview_font_file.trim().is_empty()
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
            spacing: [1.0; 3],
            vlink: color32(m.vlink),
        }
    }
}

pub const ZOOM_ANIM_MAX_BYTES: usize = 32 * 1024;

type ThemeKey = (bool, u32, u32, u32, bool, u64, u64, u64, u64);

#[derive(Default)]
struct PluginRefresh<'a> {
    theme_gen: u64,
    fonts_gen: u64,
    style_gen: u64,
    fonts: &'a [(String, String, Arc<[u8]>)],
    font_family: Option<&'a str>,
    font_size_delta: Option<f32>,
    line_height_scale: Option<f32>,
    apply_overrides: Option<&'a dyn Fn(&mut ThemeModel)>,
}

#[derive(Debug, Clone)]
pub struct Theme {
    pub generation: u64,
    pub dark: bool,
    pub editor: EditorStyle,
    pub preview: PreviewStyle,
    pub model: ThemeModel,
    pub base_model: ThemeModel,
    pub controls: ControlStyle,
    pub high_contrast: bool,
    pub zoom_instant: bool,
    pub system_animations: bool,
    pub system_contrast: bool,
    animations: bool,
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
            base_model: model.clone(),
            model,
            high_contrast: false,
            zoom_instant: false,
            system_animations: true,
            system_contrast: false,
            animations: true,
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
    pub fn refresh(&mut self, ctx: &egui::Context, config: &AppConfig, settings_gen: u64) {
        self.refresh_inner(ctx, config, settings_gen, PluginRefresh::default());
    }

    #[cfg(feature = "plugins")]
    pub fn refresh_with_plugins(
        &mut self,
        ctx: &egui::Context,
        config: &AppConfig,
        settings_gen: u64,
        host: Option<&iron_sheets_app_core::plugins::PluginHost>,
    ) {
        let (tg, fg, sg, fonts, ff, delta, lh) = match host {
            Some(h) => {
                let fonts: Vec<(String, String, Arc<[u8]>)> = h
                    .fonts()
                    .iter()
                    .map(|f| (f.plugin.clone(), f.id.clone(), f.bytes.clone()))
                    .collect();
                let es = h.editor_style();
                (
                    h.theme_overrides_gen(),
                    h.fonts_gen(),
                    h.editor_style_gen(),
                    fonts,
                    es.font_family.as_deref(),
                    es.font_size_delta,
                    es.line_height_scale,
                )
            }
            None => (0, 0, 0, Vec::new(), None, None, None),
        };
        let apply = |m: &mut ThemeModel| {
            if let Some(h) = host {
                h.apply_theme_overrides(m);
            }
        };
        self.refresh_inner(
            ctx,
            config,
            settings_gen,
            PluginRefresh {
                theme_gen: tg,
                fonts_gen: fg,
                style_gen: sg,
                fonts: &fonts,
                font_family: ff,
                font_size_delta: delta,
                line_height_scale: lh,
                apply_overrides: Some(&apply),
            },
        );
    }

    fn refresh_inner(
        &mut self,
        ctx: &egui::Context,
        config: &AppConfig,
        settings_gen: u64,
        plugin: PluginRefresh<'_>,
    ) {
        let PluginRefresh {
            theme_gen: plugin_theme_gen,
            fonts_gen: plugin_fonts_gen,
            style_gen: plugin_style_gen,
            fonts: plugin_fonts,
            font_family,
            font_size_delta,
            line_height_scale,
            apply_overrides,
        } = plugin;
        let pref = match config.theme {
            ThemePref::System => egui::ThemePreference::System,
            ThemePref::Light => egui::ThemePreference::Light,
            ThemePref::Dark => egui::ThemePreference::Dark,
        };
        if ctx.options(|o| o.theme_preference) != pref {
            ctx.set_theme(pref);
        }
        self.high_contrast = config.high_contrast || self.system_contrast;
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
        let key = (
            dark,
            zoom.to_bits(),
            config.editor_font_size.to_bits(),
            config.preview_font_size.to_bits(),
            self.high_contrast,
            settings_gen,
            plugin_theme_gen,
            plugin_fonts_gen,
            plugin_style_gen,
        );
        let animations = config.animations_on(self.system_animations);
        let motion_changed = animations != self.animations;
        self.animations = animations;
        if self.key != Some(key) || motion_changed {
            let gen_changed = self.key.is_none_or(|k| k.5 != settings_gen);
            let ptheme_changed = self.key.is_none_or(|k| k.6 != plugin_theme_gen);
            let pfonts_changed = self.key.is_none_or(|k| k.7 != plugin_fonts_gen);
            if self.key.is_none_or(|k| k.4 != self.high_contrast)
                || gen_changed
                || ptheme_changed
                || motion_changed
            {
                self.rebuild_styles_with(ctx, config, apply_overrides);
            }
            if gen_changed || pfonts_changed {
                let want = FontChoice::of(config);
                if self.fonts.as_ref() != Some(&want) || pfonts_changed {
                    self.font_errors
                        .extend(install_fonts_with_extra(ctx, &want, plugin_fonts));
                    self.editor_family = FontFamily::Name("editor".into());
                    self.fonts = Some(want);
                }
            }
            self.key = Some(key);
            self.dark = dark;
            let mut m = Self::model_for(config, dark, self.high_contrast);
            self.base_model = m.clone();
            if let Some(apply) = apply_overrides {
                apply(&mut m);
            }
            self.model = m;
            self.controls = ControlStyle::from_model(&self.model.ui);
            self.editor = EditorStyle::from_model(&self.model.editor);
            self.editor.font_id.family = self.editor_family.clone();
            (self.editor.ligatures, self.editor.ligatures_in_code) =
                (config.module_ligatures, config.ligatures_in_code);
            self.editor.font_ligates = font_ligates(config);
            self.preview = PreviewStyle::from_model(&self.model.preview, &self.model.editor);
            self.preview
                .set_ligatures(config, self.editor.font_ligates, &self.editor_family);
            self.preview.soft_breaks = config.preview_soft_breaks;
            self.editor.spacing = spacing_of(config);
            self.preview.spacing = self.editor.spacing;
            if let Some(delta) = font_size_delta {
                self.editor.font_id.size = (self.editor.font_id.size + delta).clamp(6.0, 72.0);
            }
            self.editor.wrap_spacing = if config.wrap_same_spacing {
                self.editor.spacing[0]
            } else {
                config
                    .wrap_line_spacing
                    .clamp(0.5, 3.0)
                    .min(self.editor.spacing[0])
            };
            if let Some(scale) = line_height_scale {
                let s = scale.clamp(0.8, 2.5);
                self.editor.spacing = self.editor.spacing.map(|v| v * s);
                self.editor.wrap_spacing *= s;
            }
            if let Some(ff) = font_family {
                match ff {
                    "monospace" => self.editor.font_id.family = FontFamily::Monospace,
                    "proportional" => self.editor.font_id.family = FontFamily::Proportional,
                    name if !name.is_empty() => {
                        self.editor.font_id.family = FontFamily::Name(name.into());
                    }
                    _ => {}
                }
            }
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

    fn rebuild_styles_with(
        &self,
        ctx: &egui::Context,
        config: &AppConfig,
        apply_overrides: Option<&dyn Fn(&mut ThemeModel)>,
    ) {
        let hc = self.high_contrast;
        let scale = config.ui_font_size.clamp(8.0, 32.0) / 13.0;
        ctx.all_styles_mut(|st| {
            let dark = st.visuals.dark_mode;
            let mut m = Self::model_for(config, dark, hc);
            if let Some(apply) = apply_overrides {
                apply(&mut m);
            }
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
            st.spacing.tooltip_width = 320.0 * scale;
            st.animation_time = crate::anim::duration(self.animations, config.anim_speed);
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
    pub tab_width: u8,
}

impl FontChoice {
    pub fn of(c: &AppConfig) -> FontChoice {
        FontChoice {
            editor: resolve_font(&c.editor_font),
            editor_file: c.editor_font_file.clone(),
            preview: resolve_font(&c.preview_font),
            preview_file: c.preview_font_file.clone(),
            preview_same_font: c.preview_same_font,
            ligatures_in_preview: c.module_ligatures && c.ligatures_in_preview,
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
    let p = &iron_sheets_app_core::settings_model::expand_home(path.trim());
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
    install_fonts_with_extra(ctx, choice, &[])
}

fn install_fonts_with_extra(
    ctx: &egui::Context,
    choice: &FontChoice,
    extra: &[(String, String, Arc<[u8]>)],
) -> Vec<String> {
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
            "../assets/fonts/SymbolFallback-Subset.ttf"
        ))),
    );
    for f in [FontFamily::Proportional, FontFamily::Monospace] {
        defs.families.entry(f).or_default().push("symbols".into());
    }
    crate::icons::add_font(&mut defs);
    defaults_prop.push("symbols".into());
    defaults_mono.push("symbols".into());
    let want_lilex_explicit = (choice.editor == "lilex" && choice.editor_file.trim().is_empty())
        || (!choice.preview_same_font
            && choice.preview == "lilex"
            && choice.preview_file.trim().is_empty());
    let need_lilex = want_lilex_explicit || choice.ligatures_in_preview;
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
    let has = |defs: &egui::FontDefinitions, n: &str| defs.font_data.contains_key(n);
    let with = |first: &[&str], rest: &[String], defs: &egui::FontDefinitions| -> Vec<String> {
        let mut v: Vec<String> = first
            .iter()
            .filter(|n| defs.font_data.contains_key(**n))
            .map(std::string::ToString::to_string)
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
    let ed = if ed_lilex {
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
    for (plugin, id, bytes) in extra {
        let key = format!("plugin:{plugin}/{id}");
        defs.font_data.insert(
            key.clone(),
            Arc::new(egui::FontData::from_owned(bytes.to_vec())),
        );
        let chain = with(&[key.as_str()], &defaults_mono, &defs);
        defs.families.insert(FontFamily::Name(key.into()), chain);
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

pub fn active_row(row: &egui::Response, input: Option<egui::Id>) {
    if let Some(id) = input.filter(|&id| row.ctx.memory(|m| m.has_focus(id))) {
        row.ctx.accesskit_node_builder(id, |b| {
            b.set_active_descendant(row.id.accesskit_id());
        });
    }
}

pub fn tip_label(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.set_max_width(ui.spacing().tooltip_width);
    ui.label(text)
}

pub fn focus_ring(ui: &egui::Ui, rect: egui::Rect, resp: &egui::Response) {
    if resp.has_focus() {
        let sel = ui.visuals().selection.stroke;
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
            .push((name, color));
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
    fn untouched_configs_default_to_lilex_and_the_old_defaults_stay_choosable() {
        let lilex = cfg!(feature = "font-lilex");
        let c = AppConfig::default();
        let f = FontChoice::of(&c);
        let (ed, pv) = if lilex { ("lilex", "lilex") } else { ("", "") };
        assert_eq!((f.editor.as_str(), f.preview.as_str()), (ed, pv));
        assert_eq!((font_ligates(&c), preview_font_ligates(&c)), (lilex, lilex));
        let c = AppConfig {
            editor_font: "hack".into(),
            preview_font: "sans".into(),
            ..Default::default()
        };
        let f = FontChoice::of(&c);
        assert_eq!((f.editor.as_str(), f.preview.as_str()), ("hack", "sans"));
        assert!(!font_ligates(&c) && !preview_font_ligates(&c));
    }

    #[test]
    fn preview_ligature_style_follows_the_module_and_options() {
        let editor = FontFamily::Name("editor".into());
        let mut p = PreviewStyle::from_model(
            &ThemeModel::build(false, false, 14.0, 15.0, true).preview,
            &ThemeModel::build(false, false, 14.0, 15.0, true).editor,
        );
        let mut c = AppConfig {
            preview_font: "sans".into(),
            ..Default::default()
        };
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
            preview_font: "sans".into(),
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
        let mut cfg = AppConfig {
            preview_font: "sans".into(),
            ..Default::default()
        };
        let mut theme = Theme::default();
        let step = |ctx: &egui::Context, theme: &mut Theme, cfg: &AppConfig, settings_gen: u64| {
            ctx.run_ui(egui::RawInput::default(), |ui| {
                theme.refresh(ui.ctx(), cfg, settings_gen);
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
    fn task_boxes_and_typst_symbols_have_a_bundled_glyph_in_every_text_family() {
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
                ctx.fonts_mut(|x| x.has_glyphs(
                    &egui::FontId::new(14.0, f.clone()),
                    "☐☑\u{1D15F}\u{1D13D}\u{2400}\u{2718}\u{20BD}\u{2E3A}\u{5D0}\u{263F}\u{26E2}\u{1F12F}\u{1F728}\u{58F}\u{60B}\u{7FE}\u{9F3}\u{BF9}\u{17DB}\u{1E2FF}\u{2102}\u{2057}\u{3D1}"
                )),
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
