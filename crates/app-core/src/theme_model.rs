use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Rgba(pub [u8; 4]);

impl Rgba {
    pub const BLACK: Rgba = Rgba([0, 0, 0, 255]);
    pub const WHITE: Rgba = Rgba([255, 255, 255, 255]);

    pub const fn rgb(r: u8, g: u8, b: u8) -> Rgba {
        Rgba([r, g, b, 255])
    }
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Rgba {
        Rgba([r, g, b, a])
    }
    pub const fn gray(v: u8) -> Rgba {
        Rgba([v, v, v, 255])
    }
    pub const fn r(self) -> u8 {
        self.0[0]
    }
    pub const fn g(self) -> u8 {
        self.0[1]
    }
    pub const fn b(self) -> u8 {
        self.0[2]
    }
    pub const fn a(self) -> u8 {
        self.0[3]
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct EditorColors {
    pub font_size: f32,
    pub text: Rgba,
    pub heading: Rgba,
    pub emphasis: Rgba,
    pub strong: Rgba,
    pub code: Rgba,
    pub code_bg: Rgba,
    pub link: Rgba,
    pub quote: Rgba,
    pub marker: Rgba,
    pub comment: Rgba,
    pub keyword: Rgba,
    pub string: Rgba,
    pub number: Rgba,
    pub tag: Rgba,
    pub math: Rgba,
    pub selection_bg: Rgba,
    pub line_height: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PreviewColors {
    pub body_size: f32,
    pub text: Rgba,
    pub heading: Rgba,
    pub link: Rgba,
    pub quote_bar: Rgba,
    pub code_bg: Rgba,
    pub rule: Rgba,
    pub table_border: Rgba,
    pub dark: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UiColors {
    pub text: Rgba,
    pub weak_text: Rgba,
    pub strong_text: Rgba,
    pub hyperlink: Rgba,
    pub warn: Rgba,
    pub error: Rgba,
    pub panel_fill: Rgba,
    pub edit_bg: Rgba,
    pub inactive_bg: Rgba,
    pub inactive_text: Rgba,
    pub hovered_bg: Rgba,
    pub hovered_text: Rgba,
    pub selection_bg: Rgba,
    pub focus_ring: Rgba,
    pub focus_ring_width: f32,
    pub separator: Rgba,
}

impl UiColors {
    pub fn stock(dark: bool) -> UiColors {
        if dark {
            UiColors {
                text: Rgba::gray(140),
                weak_text: Rgba::new(140, 140, 140, 153),
                strong_text: Rgba::gray(255),
                hyperlink: Rgba::rgb(90, 170, 255),
                warn: Rgba::rgb(255, 143, 0),
                error: Rgba::rgb(255, 0, 0),
                panel_fill: Rgba::gray(27),
                edit_bg: Rgba::gray(10),
                inactive_bg: Rgba::gray(50),
                inactive_text: Rgba::gray(215),
                hovered_bg: Rgba::gray(64),
                hovered_text: Rgba::gray(245),
                selection_bg: Rgba::rgb(0, 92, 128),
                focus_ring: Rgba::rgb(192, 222, 255),
                focus_ring_width: 1.0,
                separator: Rgba::gray(60),
            }
        } else {
            UiColors {
                text: Rgba::gray(80),
                weak_text: Rgba::new(80, 80, 80, 153),
                strong_text: Rgba::gray(0),
                hyperlink: Rgba::rgb(0, 155, 255),
                warn: Rgba::rgb(255, 100, 0),
                error: Rgba::rgb(255, 0, 0),
                panel_fill: Rgba::gray(248),
                edit_bg: Rgba::gray(255),
                inactive_bg: Rgba::gray(230),
                inactive_text: Rgba::gray(60),
                hovered_bg: Rgba::gray(220),
                hovered_text: Rgba::gray(0),
                selection_bg: Rgba::rgb(144, 209, 255),
                focus_ring: Rgba::rgb(0, 83, 125),
                focus_ring_width: 1.0,
                separator: Rgba::gray(190),
            }
        }
    }

    pub fn adjusted(dark: bool, high_contrast: bool) -> UiColors {
        let g = Rgba::gray;
        let rgb = Rgba::rgb;
        let mut u = UiColors::stock(dark);
        let width = if high_contrast { 2.0 } else { 1.0 };
        if dark {
            let (text, weak) = if high_contrast {
                (g(235), g(205))
            } else {
                (g(180), g(150))
            };
            u.text = text;
            u.weak_text = weak;
            u.inactive_bg = g(36);
            u.hovered_bg = g(46);
            u.selection_bg = rgb(24, 64, 100);
            u.focus_ring = Rgba::WHITE;
            u.focus_ring_width = width;
            u.hyperlink = rgb(110, 180, 255);
            u.error = rgb(255, 100, 100);
        } else if high_contrast {
            u.text = g(10);
            u.weak_text = g(55);
            u.inactive_bg = g(240);
            u.hovered_bg = g(228);
            u.focus_ring = rgb(0, 60, 120);
            u.focus_ring_width = width;
            u.hyperlink = rgb(0, 75, 160);
            u.warn = rgb(150, 75, 0);
            u.error = rgb(180, 0, 0);
        } else {
            let accent = rgb(0x1f, 0x5e, 0x8a);
            u = UiColors {
                text: rgb(0x2f, 0x35, 0x42),
                weak_text: rgb(0x58, 0x61, 0x74),
                strong_text: rgb(0x1b, 0x21, 0x2c),
                hyperlink: accent,
                warn: rgb(0x8a, 0x4f, 0x0a),
                error: rgb(0xa8, 0x2c, 0x2c),
                panel_fill: rgb(0xf5, 0xf6, 0xf8),
                edit_bg: rgb(0xfb, 0xfc, 0xfd),
                inactive_bg: rgb(0xe7, 0xec, 0xf2),
                inactive_text: rgb(0x2f, 0x35, 0x42),
                hovered_bg: rgb(0xdd, 0xe4, 0xee),
                hovered_text: rgb(0x1b, 0x21, 0x2c),
                selection_bg: rgb(0xd5, 0xe3, 0xf3),
                focus_ring: accent,
                focus_ring_width: width,
                separator: rgb(0xd3, 0xda, 0xe4),
            };
        }
        u
    }
}

#[derive(Clone, Copy)]
pub struct Slot {
    get: fn(&ThemeModel) -> Rgba,
    set: fn(&mut ThemeModel, Rgba),
}

#[derive(Clone, Copy)]
pub enum Target {
    Token(Slot),
    Group(&'static [&'static str]),
}

macro_rules! slot {
    ($a:ident . $b:ident) => {
        Target::Token(Slot {
            get: |m| m.$a.$b,
            set: |m, c| m.$a.$b = c,
        })
    };
}

pub struct ThemeKey {
    pub key: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub target: Target,
}

const fn k(key: &'static str, label: &'static str, help: &'static str, target: Target) -> ThemeKey {
    ThemeKey {
        key,
        label,
        help,
        target,
    }
}

pub const THEME_KEYS: &[ThemeKey] = &[
    k(
        "accent",
        "Accent",
        "Selected rows, selection and quote bar",
        Target::Group(&["ui_selection", "editor_selection", "preview_quote_bar"]),
    ),
    k(
        "editor_bg",
        "Editor background",
        "Background of text fields and of the tab strip",
        slot!(ui.edit_bg),
    ),
    k(
        "editor_text",
        "Editor text",
        "Plain text in the editor",
        slot!(editor.text),
    ),
    k(
        "link",
        "Link colour",
        "Links in the editor, the preview and the interface",
        Target::Group(&["ui_link", "editor_link", "preview_link"]),
    ),
    k(
        "heading",
        "Heading colour",
        "Headings in the editor and the preview",
        Target::Group(&["editor_heading", "preview_heading"]),
    ),
    k(
        "emphasis",
        "Emphasis colour",
        "Italic text in the editor",
        slot!(editor.emphasis),
    ),
    k(
        "strong",
        "Strong colour",
        "Bold text in the editor",
        slot!(editor.strong),
    ),
    k(
        "code",
        "Code colour",
        "Inline code and fences in the editor",
        slot!(editor.code),
    ),
    k(
        "quote",
        "Quote colour",
        "Block quotes in the editor",
        slot!(editor.quote),
    ),
    k(
        "marker",
        "Markup colour",
        "Markup punctuation in the editor",
        slot!(editor.marker),
    ),
    k(
        "comment",
        "Comment colour",
        "Comments in the editor",
        slot!(editor.comment),
    ),
    k(
        "keyword",
        "Keyword colour",
        "Keywords in the editor",
        slot!(editor.keyword),
    ),
    k(
        "string",
        "String colour",
        "Strings in the editor",
        slot!(editor.string),
    ),
    k(
        "number",
        "Number colour",
        "Numbers in the editor",
        slot!(editor.number),
    ),
    k("tag", "Tag colour", "Tags in the editor", slot!(editor.tag)),
    k(
        "math",
        "Math colour",
        "Math in the editor",
        slot!(editor.math),
    ),
    k(
        "panel_bg",
        "",
        "Background of panels, windows and menus: the sidebar, the editor and the preview",
        slot!(ui.panel_fill),
    ),
    k("ui_text", "", "Text of the interface", slot!(ui.text)),
    k(
        "ui_text_weak",
        "",
        "Secondary text of the interface (hints, counts)",
        slot!(ui.weak_text),
    ),
    k(
        "ui_text_strong",
        "",
        "Emphasised text of the interface (selected and open rows)",
        slot!(ui.strong_text),
    ),
    k("ui_link", "", "Links in the interface", slot!(ui.hyperlink)),
    k("ui_warn", "", "Warnings", slot!(ui.warn)),
    k("ui_error", "", "Errors", slot!(ui.error)),
    k(
        "ui_button_bg",
        "",
        "Background of buttons",
        slot!(ui.inactive_bg),
    ),
    k(
        "ui_button_text",
        "",
        "Text on buttons and other controls",
        slot!(ui.inactive_text),
    ),
    k(
        "ui_hover_bg",
        "",
        "Background of a hovered button or row",
        slot!(ui.hovered_bg),
    ),
    k(
        "ui_hover_text",
        "",
        "Text of a hovered control",
        slot!(ui.hovered_text),
    ),
    k(
        "ui_selection",
        "",
        "Selected rows and selected text in text fields",
        slot!(ui.selection_bg),
    ),
    k(
        "ui_focus_ring",
        "",
        "Keyboard focus ring",
        slot!(ui.focus_ring),
    ),
    k("ui_separator", "", "Separator lines", slot!(ui.separator)),
    k(
        "editor_heading",
        "",
        "Headings in the editor",
        slot!(editor.heading),
    ),
    k(
        "editor_code_bg",
        "",
        "Background of code in the editor",
        slot!(editor.code_bg),
    ),
    k("editor_link", "", "Links in the editor", slot!(editor.link)),
    k(
        "editor_selection",
        "",
        "Text selection in the editor",
        slot!(editor.selection_bg),
    ),
    k(
        "preview_text",
        "",
        "Body text in the preview",
        slot!(preview.text),
    ),
    k(
        "preview_heading",
        "",
        "Headings in the preview",
        slot!(preview.heading),
    ),
    k(
        "preview_link",
        "",
        "Links in the preview",
        slot!(preview.link),
    ),
    k(
        "preview_quote_bar",
        "",
        "Bar beside block quotes in the preview",
        slot!(preview.quote_bar),
    ),
    k(
        "preview_code_bg",
        "",
        "Background of code blocks in the preview",
        slot!(preview.code_bg),
    ),
    k(
        "preview_rule",
        "",
        "Horizontal rules in the preview",
        slot!(preview.rule),
    ),
    k(
        "preview_table_border",
        "",
        "Table borders in the preview",
        slot!(preview.table_border),
    ),
];

pub fn settings_keys() -> impl Iterator<Item = &'static ThemeKey> {
    THEME_KEYS.iter().filter(|k| !k.label.is_empty())
}

fn theme_key(key: &str) -> Option<&'static ThemeKey> {
    THEME_KEYS.iter().find(|k| k.key == key)
}

pub fn expand(map: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (key, value) in map {
        match theme_key(key).map(|k| k.target) {
            Some(Target::Group(members)) => {
                for m in members.iter().filter(|m| !map.contains_key(**m)) {
                    out.insert(m.to_string(), value.clone());
                }
            }
            _ => {
                out.insert(key.clone(), value.clone());
            }
        }
    }
    out
}

pub fn stack<'a>(
    layers: impl IntoIterator<Item = &'a BTreeMap<String, String>>,
) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for layer in layers {
        out.extend(expand(layer));
    }
    out
}

pub fn parse_hex(s: &str) -> Option<Rgba> {
    let s = s.trim();
    let h = s.strip_prefix('#').unwrap_or(s);
    if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = |i: usize, w: usize| u8::from_str_radix(&h[i..i + w], 16).ok();
    match h.len() {
        3 => Some(Rgba::rgb(n(0, 1)? * 17, n(1, 1)? * 17, n(2, 1)? * 17)),
        6 => Some(Rgba::rgb(n(0, 2)?, n(2, 2)?, n(4, 2)?)),
        8 => Some(Rgba::new(n(0, 2)?, n(2, 2)?, n(4, 2)?, n(6, 2)?)),
        _ => None,
    }
}

pub fn format_hex(c: Rgba) -> String {
    let rgb = format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
    if c.a() == 255 {
        rgb
    } else {
        format!("{rgb}{:02x}", c.a())
    }
}

pub fn problems(map: &BTreeMap<String, String>, at: &str, out: &mut Vec<String>) {
    for (key, value) in map {
        if theme_key(key).is_none() {
            out.push(crate::i18n::fill(
                crate::i18n::tr("unknown key {key}"),
                &[("key", &format!("{at}{key}"))],
            ));
        } else if parse_hex(value).is_none() {
            out.push(crate::i18n::fill(
                crate::i18n::tr("bad colour \"{value}\" for {key}"),
                &[("value", value), ("key", &format!("{at}{key}"))],
            ));
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ThemeModel {
    pub dark: bool,
    pub high_contrast: bool,
    pub ui: UiColors,
    pub editor: EditorColors,
    pub preview: PreviewColors,
}

impl ThemeModel {
    pub fn build(
        dark: bool,
        high_contrast: bool,
        editor_size: f32,
        preview_size: f32,
        adjusted: bool,
    ) -> ThemeModel {
        ThemeModel {
            dark,
            high_contrast,
            ui: if adjusted {
                UiColors::adjusted(dark, high_contrast)
            } else {
                UiColors::stock(dark)
            },
            editor: editor_colors(dark, editor_size),
            preview: preview_colors(dark, preview_size),
        }
    }
}

impl ThemeModel {
    pub fn apply_overrides(&mut self, o: &BTreeMap<String, String>) {
        for (key, value) in expand(o) {
            if let (Some(Target::Token(s)), Some(c)) =
                (theme_key(&key).map(|k| k.target), parse_hex(&value))
            {
                (s.set)(self, c);
            }
        }
    }

    pub fn color_of(&self, key: &str) -> Option<Rgba> {
        match theme_key(key)?.target {
            Target::Token(s) => Some((s.get)(self)),
            Target::Group(members) => self.color_of(members.first()?),
        }
    }
}

pub fn editor_colors(dark: bool, size: f32) -> EditorColors {
    let c = |l: [u8; 3], d: [u8; 3]| {
        let v = if dark { d } else { l };
        Rgba::rgb(v[0], v[1], v[2])
    };
    EditorColors {
        font_size: size,
        text: c([0x2f, 0x35, 0x42], [210, 210, 210]),
        heading: c([0x25, 0x52, 0x82], [110, 170, 240]),
        emphasis: c([0x6d, 0x48, 0x7d], [200, 150, 210]),
        strong: c([0x7d, 0x48, 0x22], [235, 170, 110]),
        code: c([0x8c, 0x38, 0x52], [235, 130, 150]),
        code_bg: c([0xe8, 0xed, 0xf4], [50, 50, 54]),
        link: c([0x1f, 0x5e, 0x8a], [100, 170, 255]),
        quote: c([0x49, 0x66, 0x5a], [150, 180, 150]),
        marker: c([0x76, 0x81, 0x94], [120, 120, 125]),
        comment: c([0x5a, 0x6b, 0x64], [120, 150, 120]),
        keyword: c([0x6b, 0x44, 0x8a], [200, 130, 220]),
        string: c([0x2f, 0x66, 0x44], [130, 200, 140]),
        number: c([0x85, 0x4e, 0x20], [230, 170, 90]),
        tag: c([0x1c, 0x66, 0x69], [100, 200, 200]),
        math: c([0x57, 0x48, 0x8a], [225, 180, 100]),
        selection_bg: c([0xd5, 0xe3, 0xf3], [50, 80, 120]),
        line_height: size * 1.4,
    }
}

pub fn preview_colors(dark: bool, size: f32) -> PreviewColors {
    let c = |l: [u8; 3], d: [u8; 3]| {
        let v = if dark { d } else { l };
        Rgba::rgb(v[0], v[1], v[2])
    };
    PreviewColors {
        body_size: size,
        text: c([0x2f, 0x35, 0x42], [215, 215, 215]),
        heading: c([0x22, 0x2a, 0x38], [240, 240, 240]),
        link: c([0x1f, 0x5e, 0x8a], [100, 170, 255]),
        quote_bar: c([0x9a, 0xb3, 0xcc], [90, 90, 95]),
        code_bg: c([0xeb, 0xef, 0xf5], [45, 45, 50]),
        rule: c([0xd5, 0xdc, 0xe6], [80, 80, 85]),
        table_border: c([0xcf, 0xd7, 0xe3], [80, 80, 85]),
        dark,
    }
}

fn lin(c: u8) -> f64 {
    let c = c as f64 / 255.0;
    if c <= 0.03928 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn luminance(c: Rgba) -> f64 {
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

fn over(fg: Rgba, bg: Rgba) -> Rgba {
    let a = fg.a() as f32 / 255.0;
    let m = |f: u8, b: u8| (f as f32 * a + b as f32 * (1.0 - a)).round() as u8;
    Rgba::rgb(m(fg.r(), bg.r()), m(fg.g(), bg.g()), m(fg.b(), bg.b()))
}

pub fn contrast_ratio(fg: Rgba, bg: Rgba) -> f64 {
    let fg = over(fg, bg);
    let (a, b) = (luminance(fg), luminance(bg));
    let (hi, lo) = if a > b { (a, b) } else { (b, a) };
    (hi + 0.05) / (lo + 0.05)
}

pub fn contrast_pairs(
    dark: bool,
    adjusted: bool,
    high_contrast: bool,
) -> Vec<(String, Rgba, Rgba, f64)> {
    model_pairs(&ThemeModel::build(
        dark,
        high_contrast,
        14.0,
        15.0,
        adjusted,
    ))
}

pub fn contrast_failures(m: &ThemeModel) -> Vec<(String, f64, f64)> {
    model_pairs(m)
        .into_iter()
        .filter_map(|(name, fg, bg, min)| {
            let r = contrast_ratio(fg, bg);
            (r + 1e-9 < min).then_some((name, r, min))
        })
        .collect()
}

fn model_pairs(m: &ThemeModel) -> Vec<(String, Rgba, Rgba, f64)> {
    let (v, e, p) = (&m.ui, &m.editor, &m.preview);
    let panel = v.panel_fill;
    let hover_bg = v.hovered_bg;
    let sel = v.selection_bg;
    let s = |n: &str| n.to_string();
    let mut out = vec![
        (s("ui text on panel"), v.text, panel, 4.5),
        (s("ui weak text on panel"), v.weak_text, panel, 4.5),
        (s("ui strong text on panel"), v.strong_text, panel, 4.5),
        (s("ui link on panel"), v.hyperlink, panel, 4.5),
        (s("ui warning on panel"), v.warn, panel, 4.5),
        (s("ui error on panel"), v.error, panel, 4.5),
        (s("ui text on hovered row"), v.text, hover_bg, 4.5),
        (s("ui weak text on hovered row"), v.weak_text, hover_bg, 4.5),
        (s("ui strong text on selected row"), v.strong_text, sel, 4.5),
        (s("ui link on selected row"), v.hyperlink, sel, 4.5),
        (s("focus ring on panel"), v.focus_ring, panel, 3.0),
        (
            s("button text on button"),
            v.inactive_text,
            v.inactive_bg,
            4.5,
        ),
        (s("hovered button text"), v.hovered_text, v.hovered_bg, 4.5),
        (s("separator on panel"), v.separator, panel, 1.0),
        (s("editor text on selection"), e.text, e.selection_bg, 4.5),
        (s("editor code on code bg"), e.code, e.code_bg, 4.5),
        (s("editor marker on editor pane"), e.marker, panel, 3.0),
        (s("preview text on panel"), p.text, panel, 4.5),
        (s("preview heading on panel"), p.heading, panel, 4.5),
        (s("preview link on panel"), p.link, panel, 4.5),
        (s("preview text on code bg"), p.text, p.code_bg, 4.5),
    ];
    for (n, c) in [
        ("text", e.text),
        ("heading", e.heading),
        ("emphasis", e.emphasis),
        ("strong", e.strong),
        ("link", e.link),
        ("quote", e.quote),
        ("comment", e.comment),
        ("keyword", e.keyword),
        ("string", e.string),
        ("number", e.number),
        ("tag", e.tag),
        ("math", e.math),
    ] {
        out.push((format!("editor {n} on editor pane"), c, panel, 4.5));
    }
    out
}

pub fn contrast_report(adjusted: bool, high_contrast: bool) -> String {
    let mut s = String::new();
    for dark in [false, true] {
        for (name, fg, bg, min) in contrast_pairs(dark, adjusted, high_contrast) {
            let r = contrast_ratio(fg, bg);
            s += &format!(
                "{} {name}: {r:.2} (min {min}){}\n",
                if dark { "dark " } else { "light" },
                if r + 1e-9 < min { "  FAIL" } else { "" }
            );
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contrast_is_wcag_aa() {
        for hc in [false, true] {
            let mut fails = String::new();
            for dark in [false, true] {
                for (name, fg, bg, min) in contrast_pairs(dark, true, hc) {
                    let r = contrast_ratio(fg, bg);
                    if r < min {
                        fails += &format!(
                            "{} {name}: {r:.2} < {min} (hc={hc})\n",
                            if dark { "dark" } else { "light" }
                        );
                    }
                }
            }
            assert!(fails.is_empty(), "contrast below WCAG AA:\n{fails}");
        }
    }

    #[test]
    fn light_text_is_aaa_and_weak_text_aa() {
        let m = ThemeModel::build(false, false, 14.0, 15.0, true);
        let (u, e, p) = (&m.ui, &m.editor, &m.preview);
        assert_eq!(u.panel_fill, Rgba::rgb(0xf5, 0xf6, 0xf8));
        for bg in [u.panel_fill, u.edit_bg] {
            for fg in [u.text, e.text, p.text] {
                assert!(contrast_ratio(fg, bg) >= 7.0, "{fg:?} on {bg:?}");
            }
        }
        for bg in [u.panel_fill, u.edit_bg, u.hovered_bg] {
            assert!(contrast_ratio(u.weak_text, bg) >= 4.5, "weak on {bg:?}");
        }
    }

    #[test]
    fn hex_roundtrip_and_rejects() {
        assert_eq!(parse_hex("#336699"), Some(Rgba::rgb(0x33, 0x66, 0x99)));
        assert_eq!(parse_hex(" AbCdEf "), Some(Rgba::rgb(0xab, 0xcd, 0xef)));
        assert_eq!(format_hex(Rgba::rgb(1, 2, 255)), "#0102ff");
        for bad in ["", "#12345", "#1234567", "#gggggg", "#12345é", "red"] {
            assert_eq!(parse_hex(bad), None, "{bad}");
        }
    }

    #[test]
    fn overrides_go_on_top_and_every_key_is_known() {
        use std::collections::BTreeMap;
        let base = ThemeModel::build(true, true, 14.0, 15.0, true);
        let mut m = base.clone();
        m.apply_overrides(&BTreeMap::new());
        assert_eq!(m, base, "no overrides: nothing changes");
        let mut o = BTreeMap::new();
        for (i, k) in settings_keys().enumerate() {
            o.insert(k.key.to_string(), format_hex(Rgba::rgb(1 + i as u8, 2, 3)));
        }
        o.insert("nonsense".into(), "#ffffff".into());
        o.insert("accent".into(), "not a colour".into());
        m.apply_overrides(&o);
        assert_eq!(m.ui.text, base.ui.text);
        assert_eq!(m.ui.focus_ring_width, base.ui.focus_ring_width);
        assert_eq!(m.ui.edit_bg, Rgba::rgb(2, 2, 3));
        assert_eq!(m.color_of("editor_text"), Some(Rgba::rgb(3, 2, 3)));
        assert_eq!(
            m.ui.selection_bg, base.ui.selection_bg,
            "an invalid value is ignored"
        );
        for k in THEME_KEYS {
            assert!(m.color_of(k.key).is_some(), "{}", k.key);
        }
    }

    fn map(pairs: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn layers_expand_groups_so_a_higher_group_beats_a_lower_specific_key() {
        let s = stack([
            &map(&[("preview_link", "#111")]),
            &map(&[("link", "#222"), ("ui_link", "#333")]),
        ]);
        assert_eq!(
            (s["preview_link"].as_str(), s["ui_link"].as_str()),
            ("#222", "#333")
        );
        assert!(!s.contains_key("link"));
    }

    #[test]
    fn short_long_and_alpha_hex() {
        assert_eq!(parse_hex("#f0a"), Some(Rgba::rgb(0xff, 0, 0xaa)));
        assert_eq!(
            parse_hex("#11223380"),
            Some(Rgba::new(0x11, 0x22, 0x33, 0x80))
        );
        assert_eq!(format_hex(Rgba::new(1, 2, 3, 4)), "#01020304");
        for bad in ["#ff", "#ffff", "#+1+2+3", "#fffé"] {
            assert_eq!(parse_hex(bad), None, "{bad}");
        }
    }

    #[test]
    fn every_token_is_settable_and_specific_keys_win_over_groups() {
        let base = ThemeModel::build(false, false, 14.0, 15.0, true);
        let mut m = base.clone();
        let singles: Vec<(&str, &str)> = THEME_KEYS
            .iter()
            .filter(|k| matches!(k.target, Target::Token(_)))
            .map(|k| (k.key, "#010203"))
            .collect();
        m.apply_overrides(&map(&singles));
        let c = Rgba::rgb(1, 2, 3);
        let (u, e, p) = (&m.ui, &m.editor, &m.preview);
        let all = [
            u.text,
            u.weak_text,
            u.strong_text,
            u.hyperlink,
            u.warn,
            u.error,
            u.panel_fill,
            u.edit_bg,
            u.inactive_bg,
            u.inactive_text,
            u.hovered_bg,
            u.hovered_text,
            u.selection_bg,
            u.focus_ring,
            u.separator,
            e.text,
            e.heading,
            e.emphasis,
            e.strong,
            e.code,
            e.code_bg,
            e.link,
            e.quote,
            e.marker,
            e.comment,
            e.keyword,
            e.string,
            e.number,
            e.tag,
            e.math,
            e.selection_bg,
            p.text,
            p.heading,
            p.link,
            p.quote_bar,
            p.code_bg,
            p.rule,
            p.table_border,
        ];
        assert!(all.iter().all(|x| *x == c), "{all:?}");
        let mut m = base;
        m.apply_overrides(&map(&[("link", "#ff0000"), ("preview_link", "#00ff00")]));
        assert_eq!(
            (m.editor.link, m.preview.link),
            (Rgba::rgb(255, 0, 0), Rgba::rgb(0, 255, 0))
        );
    }

    #[test]
    fn problems_name_unknown_keys_and_bad_values() {
        let mut out = Vec::new();
        problems(
            &map(&[("foo", "#fff"), ("accent", "blue"), ("link", "#123")]),
            "dark.",
            &mut out,
        );
        assert_eq!(
            out,
            [
                "bad colour \"blue\" for dark.accent",
                "unknown key dark.foo"
            ]
        );
    }

    #[test]
    fn docs_list_exactly_the_theme_keys() {
        let docs = include_str!("../../../docs/themes.md");
        let rows: Vec<&str> = docs.lines().filter(|l| l.starts_with("| `")).collect();
        let want: Vec<String> = THEME_KEYS
            .iter()
            .map(|k| format!("| `{}` | {} |", k.key, k.help))
            .collect();
        assert_eq!(
            rows,
            want,
            "paste into docs/themes.md:\n{}",
            want.join("\n")
        );
    }

    #[test]
    fn builtin_themes_meet_contrast() {
        use iron_sheets_core::themes::{BUILTIN, parse};
        for (id, text) in BUILTIN {
            let t = parse(id, text).unwrap();
            let mut out = t.problems.clone();
            problems(&t.colors, "", &mut out);
            assert!(out.is_empty(), "{id}: {out:?}");
            for dark in [true, false] {
                let mut m = ThemeModel::build(dark, false, 14.0, 15.0, true);
                m.apply_overrides(&stack(t.theme_layers(dark)));
                assert!(
                    contrast_failures(&m).is_empty(),
                    "{id} dark={dark}: {:?}",
                    contrast_failures(&m)
                );
            }
        }
        let mut m = ThemeModel::build(true, false, 14.0, 15.0, true);
        m.apply_overrides(&map(&[("editor_bg", "#000"), ("editor_text", "#111")]));
        assert!(
            contrast_failures(&m)
                .iter()
                .any(|f| f.0 == "editor text on editor pane")
        );
    }

    #[test]
    fn ratio_extremes() {
        assert!((contrast_ratio(Rgba::BLACK, Rgba::WHITE) - 21.0).abs() < 1e-6);
        assert!((contrast_ratio(Rgba::WHITE, Rgba::WHITE) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn variants_differ_and_sizes_follow_config() {
        let light = ThemeModel::build(false, false, 14.0, 15.0, true);
        let dark = ThemeModel::build(true, false, 14.0, 15.0, true);
        assert_ne!(light.editor.text, dark.editor.text);
        assert_ne!(light.ui.panel_fill, dark.ui.panel_fill);
        let hc = ThemeModel::build(true, true, 20.0, 18.0, true);
        assert_ne!(hc.ui.text, dark.ui.text);
        assert_eq!(hc.editor.font_size, 20.0);
        assert!((hc.editor.line_height - 28.0).abs() < 1e-4);
        assert_eq!(hc.preview.body_size, 18.0);
        assert!(hc.ui.focus_ring_width > dark.ui.focus_ring_width);
    }
}
