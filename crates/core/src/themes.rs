use crate::paths::AppDirs;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ThemeFile {
    pub id: String,
    pub name: String,
    pub dark: bool,
    pub both: bool,
    pub glow: bool,
    pub glow_color: Option<String>,
    pub colors: BTreeMap<String, String>,
    pub colors_dark: BTreeMap<String, String>,
    pub colors_light: BTreeMap<String, String>,
    pub derived: BTreeMap<String, String>,
    pub problems: Vec<String>,
}

static NONE: BTreeMap<String, String> = BTreeMap::new();

impl ThemeFile {
    pub fn theme_layers(&self, dark: bool) -> [&BTreeMap<String, String>; 2] {
        if !self.both && dark != self.dark {
            return [&self.derived, &NONE];
        }
        self.layers(dark)
    }

    pub fn layers(&self, dark: bool) -> [&BTreeMap<String, String>; 2] {
        let variant = if dark {
            &self.colors_dark
        } else {
            &self.colors_light
        };
        [&self.colors, variant]
    }
}

#[derive(Deserialize)]
struct Raw {
    name: Option<String>,
    base: Option<String>,
    #[serde(default)]
    glow: bool,
    glow_color: Option<String>,
    #[serde(default)]
    colors: toml::Table,
}

fn put(
    map: &mut BTreeMap<String, String>,
    problems: &mut Vec<String>,
    key: String,
    v: toml::Value,
    at: &str,
) {
    match v {
        toml::Value::String(s) => {
            map.insert(key, s);
        }
        _ => problems.push(format!("{at}{key} is not a string")),
    }
}

pub const BUILTIN: [(&str, &str); 4] = [
    (
        "high-contrast-dark",
        "name = \"High contrast dark\"\nbase = \"dark\"\n\n[colors]\naccent = \"#173f72\"\neditor_bg = \"#000000\"\npanel_bg = \"#000000\"\neditor_text = \"#ffffff\"\nlink = \"#6cb6ff\"\nheading = \"#ffd866\"\nemphasis = \"#ff9de2\"\nstrong = \"#ffb86c\"\ncode = \"#ff8fa3\"\nquote = \"#b8e0b8\"\nmarker = \"#a0a0a0\"\ncomment = \"#a8d8a8\"\nkeyword = \"#e0a0ff\"\nstring = \"#9fe8a8\"\nnumber = \"#ffc070\"\ntag = \"#80e8e8\"\nmath = \"#ffd080\"\n",
    ),
    (
        "sepia",
        "name = \"Sepia\"\nbase = \"light\"\n\n[colors]\naccent = \"#e0c890\"\neditor_bg = \"#f4ecd8\"\npanel_bg = \"#f4ecd8\"\neditor_text = \"#3b2f20\"\nlink = \"#0b4a8f\"\nheading = \"#7a3e00\"\nemphasis = \"#7a3a6a\"\nstrong = \"#8a3b00\"\ncode = \"#9a2a44\"\nquote = \"#4f6a4f\"\nmarker = \"#7a6f60\"\ncomment = \"#4f6a4f\"\nkeyword = \"#8a2a8a\"\nstring = \"#1a6a2a\"\nnumber = \"#9a4a00\"\ntag = \"#006a6a\"\nmath = \"#7a4a00\"\n",
    ),
    (
        "fjord",
        r##"name = "Fjord"
base = "dark"

[colors]
panel_bg = "#262b35"
editor_bg = "#1f232b"
ui_text = "#c9d1dc"
ui_text_weak = "#b0bac8"
ui_text_strong = "#eef2f7"
ui_link = "#8ec5e8"
ui_warn = "#e6b673"
ui_error = "#f08c8c"
ui_button_bg = "#343b48"
ui_button_text = "#dde3ea"
ui_hover_bg = "#3d4554"
ui_hover_text = "#f4f7fa"
ui_selection = "#2f4f6f"
ui_focus_ring = "#a8d4f0"
ui_separator = "#3a414e"
editor_text = "#d8dee9"
editor_heading = "#88c0d0"
emphasis = "#c9a8d8"
strong = "#e8b88a"
code = "#e89aa8"
editor_code_bg = "#2b313c"
editor_link = "#8ec5e8"
quote = "#a9c49a"
marker = "#7d8796"
comment = "#93a88a"
keyword = "#c4a0e0"
string = "#a9d49a"
number = "#e8c07d"
tag = "#7fd0c8"
math = "#e8c890"
editor_selection = "#3a5677"
preview_text = "#d4dae4"
preview_heading = "#eef2f7"
preview_link = "#8ec5e8"
preview_quote_bar = "#4f6a8a"
preview_code_bg = "#2b313c"
preview_rule = "#4a5262"
preview_table_border = "#4a5262"
"##,
    ),
    (
        "rose",
        r##"name = "Rosé"
base = "dark"
glow = true
glow_color = "#7300ff"

[colors.dark]
panel_bg = "#000000"
editor_bg = "#000000"
ui_text = "#D4AF37"
ui_text_weak = "#b89635"
ui_text_strong = "#f5d76e"
ui_link = "#b575ff"
ui_warn = "#f0be4a"
ui_error = "#ff7890"
ui_button_bg = "#160d26"
ui_button_text = "#e6c65a"
ui_hover_bg = "#1c1230"
ui_hover_text = "#fff0a8"
ui_selection = "#240052"
ui_focus_ring = "#7300ff"
ui_separator = "#7300ff"
editor_text = "#D4AF37"
editor_heading = "#f5d76e"
emphasis = "#be88ff"
strong = "#ffe484"
code = "#e6c86e"
editor_code_bg = "#0e0818"
editor_link = "#b575ff"
quote = "#b59642"
marker = "#7300ff"
comment = "#9e8340"
keyword = "#b87aff"
string = "#e5c158"
number = "#c99cff"
tag = "#c28eff"
math = "#be88ff"
editor_selection = "#240052"
preview_text = "#D4AF37"
preview_heading = "#f5d76e"
preview_link = "#b575ff"
preview_quote_bar = "#7300ff"
preview_code_bg = "#0e0818"
preview_rule = "#7300ff"
preview_table_border = "#4a1a8a"

[colors.light]
panel_bg = "#faf7ef"
editor_bg = "#faf7ef"
ui_text = "#5c4508"
ui_text_weak = "#6b520f"
ui_text_strong = "#3b2a00"
ui_link = "#5200b8"
ui_warn = "#855200"
ui_error = "#a81430"
ui_button_bg = "#efe9db"
ui_button_text = "#5c4508"
ui_hover_bg = "#ede5d2"
ui_hover_text = "#3b2a00"
ui_selection = "#ddd0f2"
ui_focus_ring = "#7300ff"
ui_separator = "#7300ff"
editor_text = "#5c4508"
editor_heading = "#7a5800"
emphasis = "#5200b8"
strong = "#3b2a00"
code = "#6e4e08"
editor_code_bg = "#f2ede0"
editor_link = "#5200b8"
quote = "#695012"
marker = "#7300ff"
comment = "#735a1a"
keyword = "#5e00cc"
string = "#61490a"
number = "#4a009e"
tag = "#5200b8"
math = "#5e00cc"
editor_selection = "#ddd0f2"
preview_text = "#5c4508"
preview_heading = "#3b2a00"
preview_link = "#5200b8"
preview_quote_bar = "#7300ff"
preview_code_bg = "#f2ede0"
preview_rule = "#7300ff"
preview_table_border = "#c5b3e6"
"##,
    ),
];

pub fn themes_dir(dirs: &AppDirs) -> PathBuf {
    dirs.config.join("themes")
}

pub fn parse(id: &str, text: &str) -> Result<ThemeFile, String> {
    let raw: Raw = toml::from_str(text).map_err(|e| {
        format!(
            "{id}.toml: {}",
            e.to_string().lines().next().unwrap_or("invalid")
        )
    })?;
    let dark = match raw.base.as_deref().unwrap_or("dark") {
        "dark" => true,
        "light" => false,
        other => {
            return Err(format!(
                "{id}.toml: base must be \"dark\" or \"light\", not \"{other}\""
            ));
        }
    };
    let mut t = ThemeFile {
        id: id.to_string(),
        name: raw.name.unwrap_or_else(|| id.to_string()),
        dark,
        glow: raw.glow,
        glow_color: raw.glow_color,
        ..ThemeFile::default()
    };
    let mut seen = [false; 2];
    for (k, v) in raw.colors {
        match (k.as_str(), v) {
            (variant @ ("dark" | "light"), toml::Value::Table(tab)) => {
                let is_dark = variant == "dark";
                seen[usize::from(is_dark)] = true;
                let at = format!("{variant}.");
                let map = if is_dark {
                    &mut t.colors_dark
                } else {
                    &mut t.colors_light
                };
                for (k2, v2) in tab {
                    put(map, &mut t.problems, k2, v2, &at);
                }
            }
            (_, v) => put(&mut t.colors, &mut t.problems, k, v, ""),
        }
    }
    t.both = seen == [true, true];
    if !t.both {
        let [common, own] = t.layers(t.dark);
        let derived = common
            .iter()
            .chain(own)
            .map(|(k, v)| {
                let bg = k == "accent" || k.ends_with("_bg") || k.ends_with("selection");
                let flipped = flip_lightness(v, !t.dark, bg);
                (k.clone(), flipped.unwrap_or_else(|| v.clone()))
            })
            .collect();
        t.derived = derived;
    }
    if !t.both && seen[usize::from(!t.dark)] {
        let (other, base) = if t.dark {
            ("light", "dark")
        } else {
            ("dark", "light")
        };
        t.problems
            .push(format!("[colors.{other}] is ignored: base is {base}"));
    }
    Ok(t)
}

const FLIP_GAMMA: f32 = 1.2;

pub fn flip_lightness(hex: &str, to_dark: bool, bg: bool) -> Option<String> {
    let h = hex.trim();
    let h = h.strip_prefix('#').unwrap_or(h);
    if !h.is_ascii() || !matches!(h.len(), 3 | 6 | 8) {
        return None;
    }
    let wide: String = if h.len() == 3 {
        h.chars().flat_map(|c| [c, c]).collect()
    } else {
        h.to_string()
    };
    let byte = |i: usize| u8::from_str_radix(wide.get(i..i + 2)?, 16).ok();
    let [r, g, b] = [byte(0)?, byte(2)?, byte(4)?].map(|v| f32::from(v) / 255.0);
    let alpha = if wide.len() == 8 { Some(byte(6)?) } else { None };
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    let d = max - min;
    let (hue, sat) = if d == 0.0 {
        (0.0, 0.0)
    } else {
        let s = d / (1.0 - (2.0 * l - 1.0).abs());
        let h = if max == r {
            ((g - b) / d).rem_euclid(6.0)
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        (h * 60.0, s)
    };
    let l = if to_dark != bg {
        1.0 - l.powf(FLIP_GAMMA)
    } else {
        (1.0 - l).powf(FLIP_GAMMA)
    };
    let c = (1.0 - (2.0 * l - 1.0).abs()) * sat;
    let x = c * (1.0 - ((hue / 60.0).rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match (hue / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let to = |v: f32| ((v + m).clamp(0.0, 1.0) * 255.0).round() as u8;
    let mut out = format!("#{:02x}{:02x}{:02x}", to(r), to(g), to(b));
    if let Some(a) = alpha {
        out.push_str(&format!("{a:02x}"));
    }
    Some(out)
}

fn read(dir: PathBuf, id: &str) -> Option<Result<ThemeFile, String>> {
    let plain = !id.is_empty() && !id.contains(['/', '\\']) && id != "." && id != "..";
    if !plain {
        return None;
    }
    match std::fs::read_to_string(dir.join(format!("{id}.toml"))) {
        Ok(text) => Some(parse(id, &text)),
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Some(Err(format!("{id}.toml: {e}"))),
        Err(_) => None,
    }
}

pub fn load(dirs: &AppDirs, id: &str) -> Result<ThemeFile, String> {
    if let Some(r) = read(themes_dir(dirs), id) {
        return r;
    }
    match BUILTIN.iter().find(|(b, _)| *b == id) {
        Some((b, text)) => parse(b, text),
        None => Err(format!("theme \"{id}\" not found")),
    }
}

pub fn snippets_dir(dirs: &AppDirs) -> PathBuf {
    dirs.config.join("snippets")
}

pub fn load_snippet(dirs: &AppDirs, id: &str) -> Result<ThemeFile, String> {
    read(snippets_dir(dirs), id).unwrap_or_else(|| Err(format!("snippet \"{id}\" not found")))
}

fn toml_files(dir: PathBuf) -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let id = p.file_stem()?.to_str()?.to_string();
            (p.extension()? == "toml").then_some((id, p))
        })
        .collect();
    out.sort();
    out
}

pub fn list_snippets(dirs: &AppDirs) -> Vec<String> {
    toml_files(snippets_dir(dirs))
        .into_iter()
        .map(|(id, _)| id)
        .collect()
}

pub fn list(dirs: &AppDirs) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = BUILTIN
        .iter()
        .filter_map(|(id, t)| parse(id, t).ok())
        .map(|t| (t.id, t.name))
        .collect();
    for (id, p) in toml_files(themes_dir(dirs)) {
        let name = std::fs::read_to_string(&p)
            .ok()
            .and_then(|t| parse(&id, &t).ok())
            .map_or_else(|| id.clone(), |t| t.name);
        match out.iter_mut().find(|(i, _)| *i == id) {
            Some(slot) => slot.1 = name,
            None => out.push((id, name)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_base_name_and_colors() {
        let t = parse(
            "x",
            "name = \"X\"\nbase = \"light\"\n[colors]\naccent = \"#112233\"\n",
        )
        .unwrap();
        assert!(!t.dark);
        assert_eq!(
            (t.name.as_str(), t.colors["accent"].as_str()),
            ("X", "#112233")
        );
        let d = parse("y", "").unwrap();
        assert!(
            d.dark && d.name == "y" && d.colors.is_empty(),
            "everything is optional"
        );
    }

    #[test]
    fn errors_name_file_and_line() {
        let e = parse("bad", "name = \"x\"\nbase = = 1\n").unwrap_err();
        assert!(e.starts_with("bad.toml: ") && e.contains("line 2"), "{e}");
        assert!(
            parse("b", "base = \"blue\"")
                .unwrap_err()
                .contains("base must be")
        );
    }

    #[test]
    fn builtins_parse_and_files_win_and_list() {
        for (id, t) in BUILTIN {
            assert!(parse(id, t).is_ok(), "{id}");
        }
        let tmp = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(tmp.path());
        assert_eq!(load(&dirs, "sepia").unwrap().name, "Sepia");
        assert!(load(&dirs, "nope").is_err() && load(&dirs, "../x").is_err());
        std::fs::create_dir_all(themes_dir(&dirs)).unwrap();
        std::fs::write(themes_dir(&dirs).join("sepia.toml"), "name = \"My sepia\"").unwrap();
        std::fs::write(themes_dir(&dirs).join("mine.toml"), "base = \"light\"").unwrap();
        std::fs::write(themes_dir(&dirs).join("broken.toml"), "= =").unwrap();
        std::fs::write(themes_dir(&dirs).join("readme.txt"), "x").unwrap();
        assert_eq!(load(&dirs, "sepia").unwrap().name, "My sepia");
        let ids: Vec<_> = list(&dirs).into_iter().map(|(i, _)| i).collect();
        assert_eq!(
            ids,
            ["high-contrast-dark", "sepia", "fjord", "rose", "broken", "mine"]
        );
    }

    #[test]
    fn rose_theme_parses_with_glow_and_gold_purple_palette() {
        let tmp = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(tmp.path());
        let rose = load(&dirs, "rose").expect("rose theme loads");
        assert_eq!(rose.name, "Rosé");
        assert!(rose.dark && rose.both && rose.glow);
        assert_eq!(rose.glow_color.as_deref(), Some("#7300ff"));
        assert_eq!(rose.colors_dark.get("editor_bg").map(String::as_str), Some("#000000"));
        assert_eq!(rose.colors_dark.get("editor_text").map(String::as_str), Some("#D4AF37"));
        assert_eq!(rose.colors_dark.get("ui_focus_ring").map(String::as_str), Some("#7300ff"));
        assert!(rose.problems.is_empty(), "{:?}", rose.problems);
    }

    #[test]
    fn variants_stack_on_common_colors_and_both_tables_follow_the_preference() {
        let t = parse(
            "p",
            "[colors]\nlink = \"#111111\"\nheading = \"#222222\"\n[colors.dark]\nlink = \"#333333\"\n[colors.light]\nbad = 3\n",
        )
        .unwrap();
        assert!(t.both);
        let [common, dark] = t.layers(true);
        assert_eq!(
            (common["link"].as_str(), dark["link"].as_str()),
            ("#111111", "#333333")
        );
        assert!(t.layers(false)[1].is_empty());
        assert_eq!(t.problems, ["light.bad is not a string"]);
        let one = parse("o", "[colors]\nx = 1\n[colors.dark]\nlink = \"#333333\"\n").unwrap();
        assert!(!one.both && one.problems == ["x is not a string"]);
        let off = parse("l", "base = \"light\"\n[colors.dark]\nlink = \"#333333\"\n").unwrap();
        assert_eq!(off.problems, ["[colors.dark] is ignored: base is light"]);
    }

    #[test]
    fn flip_lightness_keeps_hue_and_alpha() {
        let f = |h: &str, to_dark| flip_lightness(h, to_dark, false);
        assert_eq!(f("#ffffff", true).as_deref(), Some("#000000"));
        assert_eq!(f("#000", false).as_deref(), Some("#ffffff"));
        assert_eq!(f("#80808040", true).as_deref(), Some("#8f8f8f40"));
        assert_eq!(f("#80808040", false).as_deref(), Some("#6e6e6e40"));
        assert_eq!(f("#f4ecd8", true).as_deref(), Some("#2e250d"));
        assert_eq!(
            flip_lightness("#f4ecd8", true, true).as_deref(),
            Some("#191307")
        );
        assert_eq!(f("ffffff", true).as_deref(), Some("#000000"));
        assert_eq!(f("blue", true), None);
        assert_eq!(f("#12345", true), None);
    }

    #[test]
    fn a_one_variant_theme_derives_the_other_variant() {
        let t = parse(
            "s",
            "base = \"light\"\n[colors]\neditor_bg = \"#ffffff\"\nx = \"warm\"\n[colors.light]\nlink = \"#000000\"\n",
        )
        .unwrap();
        assert!(!t.both && !t.dark);
        assert_eq!(t.theme_layers(false)[1]["link"], "#000000");
        assert_eq!(t.layers(true)[0]["editor_bg"], "#ffffff", "snippets never derive");
        let [derived, rest] = t.theme_layers(true);
        assert!(rest.is_empty());
        assert_eq!(
            (
                derived["editor_bg"].as_str(),
                derived["link"].as_str(),
                derived["x"].as_str()
            ),
            ("#000000", "#ffffff", "warm")
        );
        let both = parse("b", "[colors.dark]\nlink = \"#111111\"\n[colors.light]\nlink = \"#eeeeee\"\n")
            .unwrap();
        assert!(both.derived.is_empty() && both.theme_layers(false)[1]["link"] == "#eeeeee");
    }

    #[test]
    fn snippets_load_by_id_and_list_sorted() {
        let tmp = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(tmp.path());
        assert!(list_snippets(&dirs).is_empty(), "no folder: empty");
        std::fs::create_dir_all(snippets_dir(&dirs)).unwrap();
        std::fs::write(
            snippets_dir(&dirs).join("b.toml"),
            "[colors]\nlink = \"#010203\"",
        )
        .unwrap();
        std::fs::write(snippets_dir(&dirs).join("a.toml"), "").unwrap();
        std::fs::write(snippets_dir(&dirs).join("c.txt"), "").unwrap();
        assert_eq!(list_snippets(&dirs), ["a", "b"]);
        assert_eq!(load_snippet(&dirs, "b").unwrap().colors["link"], "#010203");
        assert!(
            load_snippet(&dirs, "sepia")
                .unwrap_err()
                .contains("not found")
        );
        assert!(load_snippet(&dirs, "../b").is_err());
    }
}
