use crate::config::AppConfig;
use serde_json::Value;

pub type Overrides = serde_json::Map<String, Value>;

pub const REV_KEYS: [&str; 2] = ["excludes_rev", "themes_rev"];

pub const RUNTIME_KEYS: &[&str] = &[
    "last_workspace",
    "window",
    "settings_window",
    "collab_window",
    "panel_windows",
    "sidebar_visible",
    "sidebar_width",
    "right_sidebar_visible",
    "right_sidebar_width",
    "palette_recent",
    "web_recent",
    "update_checked",
    "collab_seed",
    "collab_closed",
    "collab_hidden_roots",
    "excludes_rev",
    "themes_rev",
];

pub const WORKSPACE_KEYS: &[&str] = &[
    "theme",
    "theme_file",
    "snippets",
    "colors_dark",
    "colors_light",
    "professional",
    "pro_theme",
    "pro_fonts",
    "pro_colors",
    "pro_effects",
    "pro_overlay",
    "pro_newtab",
    "high_contrast",
    "ui_zoom",
    "ui_font_size",
    "newtab_quotes",
    "newtab_quotes_file",
    "newtab_quote",
    "newtab_images",
    "newtab_image_pick",
    "newtab_random_note",
    "newtab_recent",
    "newtab_buttons",
    "animations",
    "follow_system_animations",
    "anim_speed",
    "anim_menus",
    "anim_slide",
    "anim_tree",
    "anim_zoom",
    "anim_caret",
    "anim_search_hit",
    "caret_glide_ms",
    "caret_trail",
    "caret_trail_ms",
    "caret_trail_opacity",
    "caret_trail_width",
    "editor_font_size",
    "line_spacing",
    "heading_spacing",
    "list_spacing",
    "wrap_same_spacing",
    "wrap_line_spacing",
    "editor_font",
    "editor_font_file",
    "editor_wrap",
    "editor_readable_width",
    "source_code_bg",
    "tab_width",
    "tab_spaces",
    "show_line_numbers",
    "indent_guides",
    "minimap",
    "minimap_width",
    "minimap_zoom",
    "minimap_blocks",
    "end_space",
    "top_space",
    "typewriter",
    "typewriter_height",
    "embed_edit_depth",
    "embed_in_source",
    "auto_close_brackets",
    "completion_on_type",
    "completion_arrow_keys",
    "math_autocomplete",
    "middle_click_paste",
    "table_dblclick_source",
    "highlight_limit_kb",
    "highlight_big_partial",
    "preview_font_size",
    "preview_same_font",
    "preview_show_caret",
    "preview_full_width",
    "preview_soft_breaks",
    "embed_mode",
    "page_preview",
    "embed_max_depth",
    "embed_max_rows",
    "page_embed_width",
    "page_embed_height",
    "preview_font",
    "preview_font_file",
    "math_in_markdown",
    "render_mermaid",
    "trust_remote",
    "render_d2",
    "d2_autoplay",
    "d2_speed",
    "d2_layout",
    "d2_theme",
    "d2_dark_theme",
    "d2_sketch",
    "mermaid_render",
    "md_preview_engine",
    "typst_embed",
    "math_syntax",
    "math_empty_syntax",
    "math_lenient_inline",
    "math_badge_block",
    "math_badge_inline",
    "math_badge_auto_only",
    "math_badge_source",
    "symbol_insert_mode",
    "update_links",
    "attachment_mode",
    "drop_external",
    "name_conflict",
    "attachment_subfolder",
    "attachment_folder",
    "tree_follow_active",
    "show_hidden_files",
    "hide_os_hidden_files",
    "show_other_files",
    "folder_notes",
    "folder_note_hide",
    "tree_highlight_link",
    "tree_hover_link",
    "tree_folder_tips",
    "tree_hide_exts",
    "tree_ellipsis_pct",
    "tree_indent",
    "note_exts",
    "exclude_globs",
    "tree_hide_globs",
    "quick_open_folders",
];

const LEGACY_KEYS: [&str; 1] = ["reduce_motion"];

pub const MAX_IMPORT_BYTES: u64 = 1 << 20;

pub fn workspace_key(k: &str) -> bool {
    WORKSPACE_KEYS.contains(&k)
}

impl AppConfig {
    pub fn to_map(&self) -> serde_json::Result<Overrides> {
        serde_json::from_slice(&serde_json::to_vec(self)?)
    }

    pub fn diff(&self, base: &AppConfig) -> serde_json::Result<Overrides> {
        let base = base.to_map()?;
        let mut m = self.to_map()?;
        m.retain(|k, v| base.get(k) != Some(v));
        Ok(m)
    }

    pub fn stored(&self) -> serde_json::Result<Overrides> {
        let def = AppConfig::default().to_map()?;
        let mut m = self.to_map()?;
        m.retain(|k, v| REV_KEYS.contains(&k.as_str()) || def.get(k) != Some(v));
        Ok(m)
    }

    pub fn with_overrides(
        &self,
        o: &Overrides,
        allowed: impl Fn(&str) -> bool,
    ) -> (AppConfig, Vec<String>) {
        if o.is_empty() {
            return (self.clone(), Vec::new());
        }
        let Ok(mut good) = self.to_map() else {
            return (self.clone(), o.keys().cloned().collect());
        };
        let mut bad = Vec::new();
        let mut keys = Vec::new();
        for (k, v) in o {
            if allowed(k) && (good.contains_key(k) || LEGACY_KEYS.contains(&k.as_str())) {
                good.insert(k.clone(), v.clone());
                keys.push(k);
            } else {
                bad.push(k.clone());
            }
        }
        if let Ok(c) = serde_json::from_value(Value::Object(good.clone())) {
            return (c, bad);
        }
        let Ok(mut good) = self.to_map() else {
            return (self.clone(), o.keys().cloned().collect());
        };
        for k in keys {
            let old = good.insert(k.clone(), o[k].clone());
            if serde_json::from_value::<AppConfig>(Value::Object(good.clone())).is_err() {
                if let Some(old) = old {
                    good.insert(k.clone(), old);
                }
                bad.push(k.clone());
            }
        }
        let c = serde_json::from_value(Value::Object(good)).unwrap_or_else(|_| self.clone());
        (c, bad)
    }

    pub fn route(&self, global: &mut AppConfig, o: &mut Overrides, to_workspace: bool) -> bool {
        let before = o.len();
        o.retain(|k, _| workspace_key(k));
        if o.is_empty() && !to_workspace {
            if global != self {
                *global = self.clone();
            }
            return o.len() != before;
        }
        let (Ok(new), Ok(mut g)) = (self.to_map(), global.to_map()) else {
            return o.len() != before;
        };
        let mut changed = o.len() != before;
        let mut g_changed = false;
        for (k, v) in new {
            if o.get(&k).or(g.get(&k)) == Some(&v) {
                continue;
            }
            if workspace_key(&k) && (to_workspace || o.contains_key(&k)) {
                o.insert(k, v);
                changed = true;
            } else {
                g.insert(k, v);
                g_changed = true;
            }
        }
        if g_changed && let Ok(c) = serde_json::from_value(Value::Object(g)) {
            *global = c;
        }
        changed
    }

    pub fn unpin(&mut self, global: &AppConfig, o: &mut Overrides, keys: &[String]) {
        for k in keys {
            o.remove(k);
        }
        let (Ok(mut e), Ok(g)) = (self.to_map(), global.to_map()) else {
            return;
        };
        for k in keys {
            if let Some(v) = g.get(k) {
                e.insert(k.clone(), v.clone());
            }
        }
        if let Ok(c) = serde_json::from_value(Value::Object(e)) {
            *self = c;
        }
    }
}

pub fn export(global: &AppConfig, workspace: &Overrides) -> serde_json::Result<Vec<u8>> {
    let mut g = global.diff(&AppConfig::default())?;
    g.retain(|k, _| !RUNTIME_KEYS.contains(&k.as_str()));
    let mut out = Overrides::new();
    out.insert("global".into(), Value::Object(g));
    if !workspace.is_empty() {
        out.insert("workspace".into(), Value::Object(workspace.clone()));
    }
    serde_json::to_vec_pretty(&out)
}

#[derive(Debug)]
pub struct SettingsFile {
    pub global: Overrides,
    pub workspace: Option<Value>,
}

pub fn parse(bytes: &[u8]) -> Result<SettingsFile, String> {
    let Ok(Value::Object(mut file)) = serde_json::from_slice::<Value>(bytes) else {
        return Err("not a settings file (JSON object expected)".into());
    };
    let workspace = file.remove("workspace");
    let mut global = match file.remove("global") {
        Some(Value::Object(mut g)) => {
            for k in REV_KEYS {
                g.entry(k).or_insert(Value::from(1));
            }
            g
        }
        Some(_) => return Err("\"global\" is not an object".into()),
        None => {
            let known = AppConfig::default().to_map().map_err(|e| e.to_string())?;
            if workspace.is_none() && !file.keys().any(|k| known.contains_key(k)) {
                return Err("not a settings file (it has no setting)".into());
            }
            file
        }
    };
    global.retain(|k, _| REV_KEYS.contains(&k.as_str()) || !RUNTIME_KEYS.contains(&k.as_str()));
    Ok(SettingsFile { global, workspace })
}

pub fn read_file(path: &std::path::Path) -> Result<SettingsFile, String> {
    let len = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if len > MAX_IMPORT_BYTES {
        return Err(format!("the file has {len} bytes, more than 1 MB"));
    }
    parse(&std::fs::read(path).map_err(|e| e.to_string())?)
}

pub struct Imported {
    pub global: AppConfig,
    pub workspace: Option<Overrides>,
    pub ignored: Vec<String>,
}

pub fn import(file: SettingsFile, current: &AppConfig) -> Imported {
    let base = AppConfig {
        excludes_rev: 0,
        themes_rev: 0,
        ..Default::default()
    };
    let (mut global, mut ignored) = base.with_overrides(&file.global, |_| true);
    global.migrate(AppConfig::builtin_theme);
    if let (Ok(mut g), Ok(cur)) = (global.to_map(), current.to_map()) {
        for k in RUNTIME_KEYS.iter().filter(|k| !REV_KEYS.contains(k)) {
            if let Some(v) = cur.get(*k) {
                g.insert((*k).to_string(), v.clone());
            }
        }
        if let Ok(c) = serde_json::from_value(Value::Object(g)) {
            global = c;
        }
    }
    let workspace = match file.workspace {
        None => None,
        Some(Value::Object(mut w)) => {
            let (_, bad) = global.with_overrides(&w, workspace_key);
            w.retain(|k, _| !bad.contains(k));
            ignored.extend(bad.into_iter().map(|k| format!("workspace.{k}")));
            Some(w)
        }
        Some(_) => {
            ignored.push("workspace".into());
            None
        }
    };
    Imported {
        global,
        workspace,
        ignored,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::AppDirs;
    use serde_json::json;

    fn import(bytes: &[u8], current: &AppConfig) -> Result<Imported, String> {
        Ok(super::import(parse(bytes)?, current))
    }

    fn map(v: Value) -> Overrides {
        match v {
            Value::Object(m) => m,
            _ => unreachable!(),
        }
    }

    #[test]
    fn every_spacing_setting_is_per_workspace() {
        for k in [
            "line_spacing",
            "heading_spacing",
            "list_spacing",
            "wrap_same_spacing",
            "wrap_line_spacing",
        ] {
            assert!(workspace_key(k), "{k}");
        }
    }

    #[test]
    fn save_writes_only_changed_keys_and_the_migration_revisions() {
        let t = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(t.path());
        let c = AppConfig {
            editor_font_size: 17.0,
            show_line_numbers: true,
            ..Default::default()
        };
        c.save(&dirs).unwrap();
        let on_disk: Overrides =
            serde_json::from_slice(&std::fs::read(AppConfig::file(&dirs)).unwrap()).unwrap();
        let mut keys: Vec<_> = on_disk.keys().map(String::as_str).collect();
        keys.sort();
        assert_eq!(
            keys,
            [
                "editor_font_size",
                "excludes_rev",
                "show_line_numbers",
                "themes_rev"
            ]
        );
        assert_eq!(AppConfig::load(&dirs), c);
    }

    #[test]
    fn a_fresh_config_round_trips_without_rerunning_migrations() {
        let t = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(t.path());
        AppConfig::default().save(&dirs).unwrap();
        assert_eq!(AppConfig::load(&dirs), AppConfig::default());
        let cleared = AppConfig {
            exclude_globs: Vec::new(),
            ..Default::default()
        };
        cleared.save(&dirs).unwrap();
        assert!(AppConfig::load(&dirs).exclude_globs.is_empty());
    }

    #[test]
    fn an_old_full_config_loads_identically_and_is_rewritten_as_a_diff() {
        let t = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(t.path());
        std::fs::create_dir_all(&dirs.config).unwrap();
        let old = AppConfig {
            ui_zoom: 1.25,
            tab_width: 3,
            ..Default::default()
        };
        let full = serde_json::to_vec_pretty(&old).unwrap();
        std::fs::write(AppConfig::file(&dirs), &full).unwrap();
        let loaded = AppConfig::load(&dirs);
        assert_eq!(loaded, old);
        loaded.save(&dirs).unwrap();
        let on_disk: Overrides =
            serde_json::from_slice(&std::fs::read(AppConfig::file(&dirs)).unwrap()).unwrap();
        assert_eq!(on_disk.len(), 4, "{on_disk:?}");
        assert_eq!(AppConfig::load(&dirs), old);
    }

    #[test]
    fn overrides_apply_on_top_and_bad_or_foreign_keys_are_reported() {
        let g = AppConfig::default();
        let o = map(json!({
            "show_line_numbers": true,
            "editor_font_size": "big",
            "window": {"width": 1.0, "height": 1.0},
            "nonsense": 1
        }));
        let (c, mut bad) = g.with_overrides(&o, workspace_key);
        bad.sort();
        assert!(c.show_line_numbers);
        assert_eq!(c.editor_font_size, g.editor_font_size);
        assert_eq!(c.window, None);
        assert_eq!(bad, ["editor_font_size", "nonsense", "window"]);
    }

    #[test]
    fn route_sends_changes_to_the_workspace_only_when_asked_or_already_overridden() {
        let mut g = AppConfig::default();
        let mut o = Overrides::new();
        let mut e = g.clone();
        e.show_line_numbers = true;
        assert!(e.route(&mut g, &mut o, true));
        assert!(!g.show_line_numbers);
        assert_eq!(o.get("show_line_numbers"), Some(&json!(true)));

        e.sidebar_width = 400.0;
        e.editor_wrap = !e.editor_wrap;
        e.route(&mut g, &mut o, true);
        assert_eq!(g.sidebar_width, 400.0, "not a workspace key");
        assert!(o.contains_key("editor_wrap"));

        e.show_line_numbers = false;
        e.tab_width = 5;
        e.route(&mut g, &mut o, false);
        assert_eq!(g.tab_width, 5);
        assert_eq!(
            o.get("show_line_numbers"),
            Some(&json!(false)),
            "an override equal to the global value stays pinned"
        );
        assert_eq!(e.with_overrides(&o, workspace_key).0, e);
        assert_eq!(g.with_overrides(&o, workspace_key).0, e);
    }

    #[test]
    fn a_foreign_key_in_the_workspace_file_never_captures_changes() {
        let mut g = AppConfig::default();
        let mut o = map(json!({"sidebar_width": 100.0, "show_line_numbers": true}));
        let (mut e, bad) = g.with_overrides(&o, workspace_key);
        assert_eq!(bad, ["sidebar_width"]);
        e.sidebar_width = 400.0;
        e.route(&mut g, &mut o, false);
        assert_eq!(g.sidebar_width, 400.0);
        assert!(!o.contains_key("sidebar_width"));
        assert!(o.contains_key("show_line_numbers"));
    }

    #[test]
    fn a_file_without_any_setting_is_not_imported() {
        for other in ["{}", r#"{"name": "x", "version": "1.0.0"}"#] {
            assert!(parse(other.as_bytes()).is_err(), "{other}");
        }
        for ours in [
            r#"{"tab_width": 3}"#,
            r#"{"global": {}}"#,
            r#"{"workspace": {}}"#,
        ] {
            assert!(parse(ours.as_bytes()).is_ok(), "{ours}");
        }
    }

    #[test]
    fn import_of_a_plain_config_drops_runtime_keys_silently_and_runs_migrations() {
        let current = AppConfig::default();
        let plain = serde_json::to_vec(&AppConfig {
            window: Some(Default::default()),
            sidebar_width: 400.0,
            last_workspace: Some("w".into()),
            tab_width: 5,
            ..Default::default()
        })
        .unwrap();
        let imp = import(&plain, &current).unwrap();
        assert!(imp.ignored.is_empty(), "{:?}", imp.ignored);
        assert_eq!(imp.global.tab_width, 5);
        assert_eq!(imp.global.sidebar_width, current.sidebar_width);

        let imp = import(
            br#"{"global": {"reduce_motion": true, "editor_engine": "weird", "newtab_image": "a.png", "exclude_globs": []}}"#,
            &current,
        )
        .unwrap();
        assert!(imp.ignored.is_empty(), "{:?}", imp.ignored);
        assert!(!imp.global.animations);
        assert_eq!(imp.global.editor_engine, "auto");
        assert_eq!(imp.global.newtab_images, ["a.png"]);
        assert!(imp.global.newtab_image.is_empty());
        assert!(
            imp.global.exclude_globs.is_empty(),
            "an exported empty list stays empty"
        );
    }

    #[test]
    fn a_file_over_one_megabyte_is_rejected() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("big.json");
        let mut big = b"{\"global\": {}, \"pad\": \"".to_vec();
        big.resize(MAX_IMPORT_BYTES as usize + 10, b'x');
        big.extend_from_slice(b"\"}");
        std::fs::write(&p, &big).unwrap();
        assert!(read_file(&p).unwrap_err().contains("1 MB"));
        std::fs::write(&p, br#"{"global": {"tab_width": 3}}"#).unwrap();
        assert_eq!(read_file(&p).unwrap().global["tab_width"], json!(3));
    }

    #[test]
    fn unpin_restores_the_global_value_of_the_row_keys() {
        let g = AppConfig::default();
        let mut o = map(json!({"show_line_numbers": true, "minimap": true}));
        let (mut e, _) = g.with_overrides(&o, workspace_key);
        e.unpin(&g, &mut o, &["show_line_numbers".to_string()]);
        assert_eq!(e.show_line_numbers, g.show_line_numbers);
        assert!(e.minimap);
        assert_eq!(o, map(json!({"minimap": true})));
    }

    #[test]
    fn export_import_round_trip_and_bad_keys_are_reported() {
        let g = AppConfig {
            ui_zoom: 1.5,
            window: Some(Default::default()),
            keybindings: [("file.save".to_string(), vec!["Ctrl+Q".to_string()])].into(),
            ..Default::default()
        };
        let w = map(json!({"show_line_numbers": true}));
        let bytes = export(&g, &w).unwrap();
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(!text.contains("window"), "{text}");
        let current = AppConfig {
            sidebar_width: 333.0,
            tab_width: 7,
            ..Default::default()
        };
        let imp = import(&bytes, &current).unwrap();
        assert!(imp.ignored.is_empty(), "{:?}", imp.ignored);
        assert_eq!(imp.global.ui_zoom, 1.5);
        assert_eq!(imp.global.keybindings, g.keybindings);
        assert_eq!(imp.global.sidebar_width, 333.0, "runtime state is kept");
        assert_eq!(
            imp.global.tab_width,
            AppConfig::default().tab_width,
            "import replaces the settings"
        );
        assert_eq!(imp.global.window, None);
        assert_eq!(imp.workspace, Some(w));

        let imp = import(
            br#"{"global": {"autosave": "yes", "ui_zoom": 2.0, "bogus": 1}, "workspace": {"window": 1, "minimap": true}}"#,
            &current,
        )
        .unwrap();
        assert_eq!(imp.global.ui_zoom, 2.0);
        let mut ign = imp.ignored.clone();
        ign.sort();
        assert_eq!(ign, ["autosave", "bogus", "workspace.window"]);
        assert_eq!(imp.workspace, Some(map(json!({"minimap": true}))));

        let plain = import(br#"{"tab_width": 5}"#, &current).unwrap();
        assert_eq!(plain.global.tab_width, 5, "a plain config.json imports too");
        assert!(import(b"[1]", &current).is_err());
        assert!(import(b"not json", &current).is_err());
    }

    #[test]
    #[ignore]
    fn bench_route_and_merge() {
        let mut g = AppConfig::default();
        let mut o = map(json!({"show_line_numbers": true, "ui_zoom": 1.2}));
        let mut e = g.with_overrides(&o, workspace_key).0;
        let n = 2000;
        let t = std::time::Instant::now();
        for i in 0..n {
            e.editor_font_size = 12.0 + (i % 8) as f32;
            std::hint::black_box(e.route(&mut g, &mut o, false));
        }
        let route = t.elapsed().as_secs_f64() * 1e6 / f64::from(n);
        let t = std::time::Instant::now();
        for _ in 0..n {
            std::hint::black_box(g.with_overrides(&o, workspace_key));
        }
        let merge = t.elapsed().as_secs_f64() * 1e6 / f64::from(n);
        let mut empty = Overrides::new();
        let t = std::time::Instant::now();
        for i in 0..n {
            e.editor_font_size = 12.0 + (i % 8) as f32;
            std::hint::black_box(e.route(&mut g, &mut empty, false));
        }
        let fast = t.elapsed().as_secs_f64() * 1e6 / f64::from(n);
        println!("route {route:.1} us, merge {merge:.1} us, route without overrides {fast:.1} us");
    }
}
