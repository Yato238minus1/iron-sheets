use crate::paths::AppDirs;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemePref {
    #[default]
    System,
    Light,
    Dark,
}

impl ChoiceId for ThemePref {
    fn id(&self) -> &str {
        match self {
            ThemePref::System => "",
            ThemePref::Light => "light",
            ThemePref::Dark => "dark",
        }
    }
    fn set_id(&mut self, id: &str) {
        *self = match id {
            "light" => ThemePref::Light,
            "dark" => ThemePref::Dark,
            _ => ThemePref::System,
        };
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ViewMode {
    Source,
    #[default]
    Split,
    Preview,
    Live,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MathSyntax {
    #[default]
    Auto,
    Typst,
    Latex,
}

pub trait ChoiceId {
    fn id(&self) -> &str;
    fn set_id(&mut self, id: &str);
}

impl ChoiceId for String {
    fn id(&self) -> &str {
        self
    }
    fn set_id(&mut self, id: &str) {
        id.clone_into(self);
    }
}

macro_rules! choice {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $v:ident = $s:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
        #[serde(from = "String", into = "&'static str")]
        pub enum $name {
            #[default]
            $($(#[$vm])* $v),+
        }

        impl $name {
            pub fn as_str(self) -> &'static str {
                match self { $($name::$v => $s),+ }
            }
        }

        impl From<String> for $name {
            fn from(s: String) -> Self {
                match s.as_str() { $($s => $name::$v,)+ _ => $name::default() }
            }
        }

        impl From<$name> for &'static str {
            fn from(v: $name) -> Self {
                v.as_str()
            }
        }

        impl ChoiceId for $name {
            fn id(&self) -> &str {
                self.as_str()
            }
            fn set_id(&mut self, id: &str) {
                *self = id.to_owned().into();
            }
        }
    };
}

choice!(
    ProTheme { Light = "", System = "system", Unchanged = "keep" }
);
choice!(
    EmbedMode { Inline = "", Collapsed = "collapsed", Link = "link" }
);
choice!(
    PagePreview { WithCtrl = "", Always = "always", Off = "off" }
);
choice!(
    UpdateLinks { Ask = "", Always = "always", Never = "never" }
);
choice!(
    MermaidRender { WhileTyping = "", OnSave = "save" }
);
choice!(
    D2ProgramUse { Never = "", Unsupported = "unsupported", Always = "always" }
);
choice!(
    #[derive(Hash)]
    D2Layout { Elk = "", Dagre = "dagre", Tala = "tala" }
);
choice!(
    MdPreviewEngine { Builtin = "", Typst = "typst" }
);
choice!(
    TypstEmbed { Pages = "", Source = "source" }
);
choice!(
    SymbolInsertMode {
        Auto = "auto",
        Name = "name",
        SymName = "sym",
        Character = "char",
    }
);
choice!(
    VlinkWords { Whole = "", Start = "start", Any = "any" }
);
choice!(
    AttachmentMode { Subfolder = "", Same = "same", Root = "root", Folder = "folder" }
);
choice!(
    DropExternal { Ask = "", Copy = "copy", Link = "link" }
);
choice!(
    NameConflict { Ask = "", Keep = "keep", Replace = "replace", Rename = "rename" }
);
choice!(
    TreeHoverLink { Both = "", Source = "source", Preview = "preview", Off = "off" }
);
choice!(
    SyncAlign { Top = "top", Caret = "caret", Bottom = "bottom" }
);
choice!(
    MathFallback { Latex = "latex", Typst = "typst" }
);
choice!(
    SourceCodeBg { Text = "", Line = "line" }
);
choice!(
    UpdateMode { Notify = "", Off = "off", Auto = "auto" }
);
choice!(
    SearchEngine {
        Brave = "",
        DuckDuckGo = "duckduckgo",
        Google = "google",
        Startpage = "startpage",
        Custom = "custom",
    }
);

impl SearchEngine {
    pub fn template(self, custom: &str) -> &str {
        match self {
            SearchEngine::Brave => "https://search.brave.com/search?q=%s",
            SearchEngine::DuckDuckGo => "https://duckduckgo.com/?q=%s",
            SearchEngine::Google => "https://www.google.com/search?q=%s",
            SearchEngine::Startpage => "https://www.startpage.com/do/search?q=%s",
            SearchEngine::Custom => custom.trim(),
        }
    }
}

pub const NEWTAB_BUTTONS: &[&str] = &[
    "file.new_note",
    "file.new_untitled",
    "file.quick_open",
    "file.random_note",
    "edit.palette",
    "web.new",
];

choice!(
    WeekStart { Auto = "", Monday = "monday", Sunday = "sunday" }
);

choice!(
    UntitledView { Live = "live", Source = "source", Split = "split" }
);

choice!(
    UntitledUnit { Starts = "starts", Days = "days" }
);

impl UntitledView {
    pub fn view(self) -> ViewMode {
        match self {
            UntitledView::Live => ViewMode::Live,
            UntitledView::Source => ViewMode::Source,
            UntitledView::Split => ViewMode::Split,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowGeom {
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
    pub fullscreen: bool,
}

impl Default for WindowGeom {
    fn default() -> Self {
        WindowGeom {
            width: 1200.0,
            height: 800.0,
            maximized: false,
            fullscreen: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AuxWindowGeom {
    pub width: f32,
    pub height: f32,
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub open: bool,
}

impl Default for AuxWindowGeom {
    fn default() -> Self {
        AuxWindowGeom {
            width: 760.0,
            height: 560.0,
            x: None,
            y: None,
            open: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

const PLACE_SLACK: f32 = 16.0;
const PLACE_MARGIN: f32 = 32.0;

impl AuxWindowGeom {
    pub fn place(&self, main: Option<ScreenRect>, monitor: Option<(f32, f32)>) -> AuxWindowGeom {
        let base = AuxWindowGeom::default();
        let ok = |v: f32| v.is_finite() && v > 0.0;
        let mut g = AuxWindowGeom {
            width: if ok(self.width) {
                self.width
            } else {
                base.width
            },
            height: if ok(self.height) {
                self.height
            } else {
                base.height
            },
            ..*self
        };
        let Some(m) = main.filter(|m| m.x.is_finite() && m.y.is_finite() && ok(m.w) && ok(m.h))
        else {
            (g.x, g.y) = (None, None);
            return g;
        };
        let (sw, sh) = monitor
            .filter(|&(w, h)| ok(w) && ok(h))
            .map_or((m.w, m.h), |(w, h)| (w.max(m.w), h.max(m.h)));
        g.width = g.width.min(sw);
        g.height = g.height.min(sh);
        let fits = |lo: f32, len: f32, at: f32, size: f32, span: f32| {
            at >= lo + len - span - PLACE_SLACK && at + size <= lo + span + PLACE_SLACK
        };
        let near = |lo: f32, len: f32, at: f32, size: f32| {
            at < lo + len + PLACE_MARGIN && at + size > lo - PLACE_MARGIN
        };
        let keep = g.x.zip(g.y).is_some_and(|(x, y)| {
            fits(m.x, m.w, x, g.width, sw)
                && fits(m.y, m.h, y, g.height, sh)
                && near(m.x, m.w, x, g.width)
                && near(m.y, m.h, y, g.height)
        });
        if !keep {
            g.x = Some((m.x + (m.w - g.width) / 2.0).max(m.x));
            g.y = Some((m.y + (m.h - g.height) / 2.0).max(m.y));
        }
        g
    }

    pub fn moved_from(&self, old: &AuxWindowGeom) -> bool {
        let far = |a: f32, b: f32| (a - b).abs() > 0.5;
        let far_opt = |a: Option<f32>, b: Option<f32>| match (a, b) {
            (Some(a), Some(b)) => far(a, b),
            (a, b) => a.is_some() != b.is_some(),
        };
        far(self.width, old.width)
            || far(self.height, old.height)
            || far_opt(self.x, old.x)
            || far_opt(self.y, old.y)
    }
}

pub const DEFAULT_EXCLUDES: [&str; 2] = ["node_modules", "__pycache__"];

fn default_spell_dirs() -> Vec<String> {
    if cfg!(unix) {
        [
            "~/.config/hunspell",
            "/usr/share/hunspell",
            "/usr/share/myspell",
        ]
        .map(String::from)
        .to_vec()
    } else {
        Vec::new()
    }
}

fn no_excludes_rev() -> u32 {
    0
}

fn no_themes_rev() -> u32 {
    0
}

fn default_typewriter_height() -> f32 {
    0.5
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub last_workspace: Option<String>,
    pub theme: ThemePref,
    pub ui_zoom: f32,
    pub scroll_speed: f32,
    pub editor_font_size: f32,
    pub preview_font_size: f32,
    pub autosave: bool,
    pub autosave_delay_ms: u32,
    pub sync_scroll: bool,
    #[serde(default)]
    pub sync_align: SyncAlign,
    pub preview_full_width: bool,
    pub preview_show_caret: bool,
    pub preview_soft_breaks: bool,
    pub embed_mode: EmbedMode,
    pub page_preview: PagePreview,
    pub embed_max_depth: u32,
    pub embed_edit_depth: u32,
    pub embed_in_source: bool,
    pub embed_max_rows: u32,
    pub page_embed_width: u32,
    pub page_embed_height: u32,
    pub default_view: ViewMode,
    pub sidebar_visible: bool,
    pub sidebar_width: f32,
    pub right_sidebar_visible: bool,
    pub right_sidebar_width: f32,
    pub sidebar_views: Vec<String>,
    pub window: Option<WindowGeom>,
    pub show_hidden_files: bool,
    pub hide_os_hidden_files: bool,
    pub typst_system_fonts: bool,
    pub keybindings: BTreeMap<String, Vec<String>>,
    pub restore_session: bool,
    pub update_links: UpdateLinks,
    pub editor_wrap: bool,
    pub editor_readable_width: bool,
    pub source_code_bg: SourceCodeBg,
    pub show_line_numbers: bool,
    pub indent_guides: bool,
    pub minimap: bool,
    pub minimap_width: f32,
    pub minimap_blocks: bool,
    pub minimap_zoom: f32,
    pub end_space: f32,
    pub top_space: f32,
    pub typewriter: bool,
    #[serde(default = "default_typewriter_height")]
    pub typewriter_height: f32,
    pub auto_close_brackets: bool,
    pub keep_undo_history: bool,
    pub completion_on_type: bool,
    pub completion_arrow_keys: bool,
    pub math_autocomplete: bool,
    pub middle_click_paste: bool,
    pub table_dblclick_source: bool,
    pub highlight_limit_kb: u32,
    pub highlight_big_partial: bool,
    pub math_in_markdown: bool,
    pub render_mermaid: bool,
    pub render_d2: bool,
    pub d2_autoplay: bool,
    pub d2_speed: f32,
    pub d2_layout: D2Layout,
    pub d2_theme: String,
    pub d2_dark_theme: String,
    pub d2_sketch: bool,
    pub d2_program: D2ProgramUse,
    pub d2_program_path: String,
    pub mermaid_render: MermaidRender,
    pub md_preview_engine: MdPreviewEngine,
    pub typst_embed: TypstEmbed,
    pub module_kanban: bool,
    pub module_codehl: bool,
    pub module_git: bool,
    pub module_calendar: bool,
    pub module_spell: bool,
    pub module_collab: bool,
    pub module_graph: bool,
    pub module_terminal: bool,
    pub module_webview: bool,
    pub module_excalidraw: bool,
    pub module_pdf: bool,
    pub module_office: bool,
    pub module_svg: bool,
    pub spell_dirs: Vec<String>,
    pub spell_langs_off: Vec<String>,
    pub spell_quotes: bool,
    pub spell_quote_callouts: bool,
    pub spell_join_formatted: bool,
    pub daily_folder: String,
    pub daily_format: String,
    pub daily_template: String,
    pub daily_root: String,
    pub tab_width: u8,
    pub tab_spaces: bool,
    pub math_syntax: MathSyntax,
    pub math_empty_syntax: MathFallback,
    pub math_lenient_inline: bool,
    pub math_badge_block: bool,
    pub math_badge_inline: bool,
    pub math_badge_auto_only: bool,
    pub math_badge_source: bool,
    pub show_other_files: bool,
    pub folder_notes: bool,
    pub folder_note_hide: bool,
    pub tree_highlight_link: bool,
    pub tree_hide_exts: Vec<String>,
    pub tree_ellipsis_pct: u32,
    pub tree_indent: u32,
    pub exclude_globs: Vec<String>,
    pub tree_hide_globs: Vec<String>,
    pub quick_open_folders: bool,
    #[serde(default = "no_excludes_rev")]
    pub excludes_rev: u32,
    pub links_new_tab: bool,
    pub mouse_nav_buttons: bool,
    pub web_links_in_tab: bool,
    pub trust_remote: bool,
    pub trusted_folders: Vec<String>,
    pub web_recent: Vec<String>,
    pub web_search: SearchEngine,
    pub web_search_url: String,
    pub terminal_shell: String,
    pub confirm_trash: bool,
    pub keep_tab_on_delete: bool,
    pub symbol_insert_mode: SymbolInsertMode,
    pub high_contrast: bool,
    pub custom_title_bar: bool,
    pub launcher_entry: bool,
    pub settings_window: Option<AuxWindowGeom>,
    pub collab_window: Option<AuxWindowGeom>,
    pub panel_windows: std::collections::BTreeMap<String, AuxWindowGeom>,
    pub status_counts: bool,
    pub status_position: bool,
    pub status_badge: bool,
    pub status_notes: bool,
    pub status_workspace: bool,
    pub toolbar_view_buttons: bool,
    pub unfocused_keep_mode: bool,
    pub split_each_half: bool,
    pub toolbar_mode_source: bool,
    pub toolbar_mode_live: bool,
    pub toolbar_mode_split: bool,
    pub toolbar_mode_preview: bool,
    pub toolbar_sync_button: bool,
    pub toolbar_new_tab: bool,
    pub toolbar_nav_buttons: bool,
    pub status_sidebar_button: bool,
    pub editor_font: String,
    pub preview_font: String,
    pub preview_same_font: bool,
    pub editor_font_file: String,
    pub preview_font_file: String,
    pub module_inline_html: bool,
    pub module_live: bool,
    pub palette_recent: Vec<String>,
    #[serde(alias = "ligatures")]
    pub module_ligatures: bool,
    pub ligatures_in_code: bool,
    pub ligatures_in_preview: bool,
    pub attachment_mode: AttachmentMode,
    pub attachment_subfolder: String,
    pub attachment_folder: String,
    pub drop_external: DropExternal,
    pub name_conflict: NameConflict,
    pub confirm_drop_folder: bool,
    pub confirm_plugin_replace: bool,
    pub tree_follow_active: bool,
    pub tree_hover_link: TreeHoverLink,
    pub ui_font_size: f32,
    pub animations: bool,
    pub follow_system_animations: bool,
    pub anim_speed: f32,
    pub anim_menus: bool,
    pub anim_collapse: bool,
    pub anim_slide: bool,
    pub anim_tree: bool,
    pub anim_hover: bool,
    pub anim_zoom: bool,
    pub anim_caret: bool,
    pub anim_search_hit: bool,
    pub caret_glide_ms: u32,
    pub caret_trail: bool,
    pub caret_trail_ms: u32,
    pub caret_trail_opacity: f32,
    pub caret_trail_width: f32,
    #[serde(skip_serializing)]
    pub reduce_motion: bool,
    pub colors_dark: BTreeMap<String, String>,
    pub colors_light: BTreeMap<String, String>,
    pub theme_file: String,
    #[serde(default = "no_themes_rev")]
    pub themes_rev: u32,
    pub snippets: Vec<String>,
    pub professional: bool,
    pub pro_theme: ProTheme,
    pub pro_fonts: bool,
    pub pro_colors: bool,
    pub pro_effects: bool,
    pub pro_overlay: bool,
    pub pro_newtab: bool,
    pub newtab_quotes: bool,
    pub newtab_quotes_file: String,
    pub newtab_image: String,
    pub newtab_images: Vec<String>,
    pub note_exts: Vec<String>,
    pub note_ext: String,
    pub editor_engine: String,
    pub git_name: String,
    pub git_email: String,
    pub collab_name: String,
    pub collab_color: String,
    pub collab_caret_anim: bool,
    pub collab_seed: u64,
    pub collab_on_end: String,
    pub collab_closed: Vec<String>,
    pub collab_hidden_roots: Vec<String>,
    pub collab_preview_carets: bool,
    pub collab_scrollbar_marks: bool,
    pub language: String,
    pub module_plugins: bool,
    pub plugins: BTreeMap<String, PluginGrant>,
    pub module_vlinks: bool,
    pub vlinks_case_sensitive: bool,
    pub vlinks_words: VlinkWords,
    pub vlinks_self_links: bool,
    pub vlinks_headings: bool,
    pub vlinks_min_len: u32,
    pub vlinks_exclude: Vec<String>,
    pub vlinks_folders: Vec<String>,
    pub vlinks_exclude_folders: Vec<String>,
    pub cycle_skips_hidden: bool,
    pub untitled_view: UntitledView,
    pub untitled_keep: u32,
    pub untitled_keep_unit: UntitledUnit,
    pub newtab_random_note: bool,
    pub newtab_recent: u32,
    pub update_mode: UpdateMode,
    pub update_checked: u64,
    pub find_regex: bool,
    pub search_regex: bool,
    pub graph_groups: Vec<String>,
    pub graph_orphans: bool,
    pub graph_attachments: bool,
    pub graph_tag_colors: bool,
    pub graph_tag_gravity: bool,
    pub graph_local: bool,
    pub graph_depth: u32,
    pub graph_animate: bool,
    pub line_spacing: f32,
    pub heading_spacing: f32,
    pub list_spacing: f32,
    pub wrap_same_spacing: bool,
    pub wrap_line_spacing: f32,
    pub calendar_week_start: WeekStart,
    pub calendar_subfolders: bool,
    pub tree_folder_tips: bool,
    pub newtab_quote: String,
    pub newtab_image_pick: String,
    pub newtab_buttons: Vec<String>,
    pub calendar_language: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PluginGrant {
    pub enabled: bool,
    pub read: bool,
    pub write: bool,
    pub visual: bool,
    pub theme: bool,
    pub input: bool,
    pub network: bool,
    pub network_domains: Vec<String>,
}

pub fn remote_trusted(
    all: bool,
    folders: &[String],
    shared: &std::path::Path,
    p: &std::path::Path,
) -> bool {
    !by_others(shared, p) && (all || trusted_by(folders, p).is_some())
}

pub fn by_others(shared: &std::path::Path, p: &std::path::Path) -> bool {
    trusted_by(&[shared.to_string_lossy().into_owned()], p).is_some()
}

pub fn trusted_by<'a>(folders: &'a [String], p: &std::path::Path) -> Option<&'a str> {
    let p = crate::index::lexical(p);
    let p = p.to_string_lossy();
    folders
        .iter()
        .find(|f| trusted_folder_matches(f, &p, cfg!(windows)))
        .map(String::as_str)
}

pub fn trusted_folder_matches(entry: &str, path: &str, windows: bool) -> bool {
    let norm = |s: &str| {
        let s = s.trim();
        let s = s.strip_prefix(r"\\?\").unwrap_or(s);
        if windows {
            s.replace('\\', "/").to_lowercase()
        } else {
            s.to_string()
        }
    };
    let (e, p) = (norm(entry), norm(path));
    let b = e.as_bytes();
    let absolute = if windows {
        e.starts_with("//") || (b.len() >= 3 && b[0].is_ascii_alphabetic() && &b[1..3] == b":/")
    } else {
        e.starts_with('/')
    };
    let e = e.trim_end_matches('/');
    absolute
        && p.strip_prefix(e)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

impl AppConfig {
    pub fn animations_on(&self, system: bool) -> bool {
        self.animations && (system || !self.follow_system_animations)
    }

    pub fn remote_trusted(&self, dirs: &AppDirs, note: &std::path::Path) -> bool {
        remote_trusted(
            self.trust_remote,
            &self.trusted_folders,
            &dirs.shared_dir(),
            note,
        )
    }

    pub fn view_allowed(&self, kind: crate::FileKind, m: ViewMode) -> bool {
        m != ViewMode::Live || (self.module_live && kind == crate::FileKind::Markdown)
    }

    pub fn view_for(&self, kind: crate::FileKind, m: ViewMode) -> ViewMode {
        if self.view_allowed(kind, m) {
            m
        } else if !self.toolbar_mode_source && self.toolbar_mode_split {
            ViewMode::Split
        } else {
            ViewMode::Source
        }
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        AppConfig {
            last_workspace: None,
            theme: ThemePref::System,
            ui_zoom: 1.0,
            scroll_speed: 1.0,
            editor_font_size: 14.0,
            preview_font_size: 15.0,
            autosave: true,
            autosave_delay_ms: 1000,
            sync_scroll: true,
            sync_align: SyncAlign::default(),
            preview_show_caret: false,
            preview_full_width: false,
            preview_soft_breaks: true,
            embed_mode: EmbedMode::default(),
            page_preview: PagePreview::default(),
            embed_max_depth: 2,
            embed_edit_depth: 2,
            embed_in_source: true,
            embed_max_rows: 40,
            page_embed_width: 100,
            page_embed_height: 0,
            default_view: ViewMode::Split,
            sidebar_visible: true,
            sidebar_width: 260.0,
            right_sidebar_visible: true,
            right_sidebar_width: 260.0,
            sidebar_views: Vec::new(),
            window: None,
            show_hidden_files: false,
            hide_os_hidden_files: true,
            typst_system_fonts: true,
            keybindings: BTreeMap::new(),
            restore_session: true,
            update_links: UpdateLinks::default(),
            editor_wrap: true,
            editor_readable_width: false,
            source_code_bg: SourceCodeBg::Text,
            show_line_numbers: false,
            indent_guides: false,
            minimap: false,
            minimap_width: 80.0,
            minimap_blocks: true,
            minimap_zoom: 1.0,
            end_space: 0.0,
            top_space: 0.0,
            typewriter: false,
            typewriter_height: default_typewriter_height(),
            auto_close_brackets: true,
            keep_undo_history: true,
            completion_on_type: true,
            completion_arrow_keys: true,
            math_autocomplete: true,
            middle_click_paste: false,
            table_dblclick_source: false,
            highlight_limit_kb: 300,
            highlight_big_partial: true,
            math_in_markdown: true,
            render_mermaid: true,
            render_d2: true,
            d2_autoplay: false,
            d2_speed: 1.0,
            d2_layout: D2Layout::default(),
            d2_theme: String::new(),
            d2_dark_theme: String::new(),
            d2_sketch: false,
            d2_program: D2ProgramUse::default(),
            d2_program_path: String::new(),
            mermaid_render: MermaidRender::default(),
            md_preview_engine: MdPreviewEngine::default(),
            typst_embed: TypstEmbed::default(),
            module_kanban: true,
            module_codehl: true,
            module_git: true,
            module_calendar: true,
            module_spell: false,
            module_collab: true,
            module_graph: true,
            module_terminal: true,
            module_webview: true,
            module_excalidraw: true,
            module_pdf: true,
            module_office: true,
            module_svg: true,
            spell_dirs: default_spell_dirs(),
            spell_langs_off: Vec::new(),
            spell_quotes: false,
            spell_quote_callouts: false,
            spell_join_formatted: true,
            daily_folder: "Daily".into(),
            daily_format: "YYYY-MM-DD".into(),
            daily_template: String::new(),
            daily_root: String::new(),
            tab_width: 2,
            tab_spaces: true,
            math_syntax: MathSyntax::Auto,
            math_empty_syntax: MathFallback::Latex,
            math_lenient_inline: false,
            math_badge_block: false,
            math_badge_inline: false,
            math_badge_auto_only: true,
            math_badge_source: false,
            show_other_files: true,
            folder_notes: true,
            folder_note_hide: true,
            tree_highlight_link: false,
            tree_hide_exts: vec!["md".into()],
            tree_ellipsis_pct: 75,
            tree_indent: 14,
            exclude_globs: DEFAULT_EXCLUDES
                .iter()
                .map(std::string::ToString::to_string)
                .collect(),
            tree_hide_globs: Vec::new(),
            quick_open_folders: true,
            excludes_rev: 1,
            links_new_tab: false,
            mouse_nav_buttons: true,
            web_links_in_tab: false,
            trust_remote: false,
            trusted_folders: Vec::new(),
            web_recent: Vec::new(),
            web_search: SearchEngine::default(),
            web_search_url: String::new(),
            terminal_shell: String::new(),
            confirm_trash: true,
            keep_tab_on_delete: true,
            symbol_insert_mode: SymbolInsertMode::default(),
            high_contrast: false,
            custom_title_bar: false,
            launcher_entry: false,
            settings_window: None,
            collab_window: None,
            panel_windows: Default::default(),
            status_counts: true,
            status_position: true,
            status_badge: true,
            status_notes: true,
            status_workspace: true,
            toolbar_view_buttons: true,
            unfocused_keep_mode: false,
            split_each_half: false,
            toolbar_mode_source: true,
            toolbar_mode_live: true,
            toolbar_mode_split: true,
            toolbar_mode_preview: true,
            toolbar_sync_button: true,
            toolbar_new_tab: true,
            toolbar_nav_buttons: true,
            status_sidebar_button: true,
            editor_font: String::new(),
            preview_font: String::new(),
            preview_same_font: false,
            editor_font_file: String::new(),
            preview_font_file: String::new(),
            module_inline_html: true,
            module_live: true,
            palette_recent: Vec::new(),
            module_ligatures: true,
            ligatures_in_code: false,
            ligatures_in_preview: true,
            attachment_mode: AttachmentMode::default(),
            attachment_subfolder: "assets".into(),
            attachment_folder: String::new(),
            drop_external: DropExternal::default(),
            name_conflict: NameConflict::default(),
            confirm_drop_folder: true,
            confirm_plugin_replace: true,
            tree_follow_active: false,
            tree_hover_link: TreeHoverLink::default(),
            ui_font_size: 13.0,
            animations: true,
            follow_system_animations: true,
            anim_speed: 1.0,
            anim_menus: true,
            anim_collapse: true,
            anim_slide: true,
            anim_tree: true,
            anim_hover: true,
            anim_zoom: true,
            anim_caret: true,
            anim_search_hit: true,
            caret_glide_ms: 45,
            caret_trail: true,
            caret_trail_ms: 110,
            caret_trail_opacity: 0.5,
            caret_trail_width: 0.3,
            reduce_motion: false,
            colors_dark: BTreeMap::new(),
            colors_light: BTreeMap::new(),
            theme_file: String::new(),
            themes_rev: 1,
            snippets: Vec::new(),
            professional: false,
            pro_theme: ProTheme::Light,
            pro_fonts: true,
            pro_colors: true,
            pro_effects: true,
            pro_overlay: true,
            pro_newtab: true,
            newtab_quotes: true,
            newtab_quotes_file: String::new(),
            newtab_image: String::new(),
            newtab_images: Vec::new(),
            note_exts: vec!["md".into(), "typ".into(), "txt".into()],
            note_ext: "md".into(),
            editor_engine: "auto".into(),
            git_name: String::new(),
            git_email: String::new(),
            collab_name: String::new(),
            collab_color: String::new(),
            collab_caret_anim: true,
            collab_seed: 0,
            collab_on_end: String::new(),
            collab_hidden_roots: Vec::new(),
            collab_closed: Vec::new(),
            collab_preview_carets: true,
            collab_scrollbar_marks: false,
            language: String::new(),
            module_plugins: true,
            plugins: BTreeMap::new(),
            module_vlinks: false,
            vlinks_case_sensitive: false,
            vlinks_words: VlinkWords::default(),
            vlinks_self_links: false,
            vlinks_headings: false,
            vlinks_min_len: 2,
            vlinks_exclude: Vec::new(),
            vlinks_folders: Vec::new(),
            vlinks_exclude_folders: Vec::new(),
            cycle_skips_hidden: true,
            untitled_view: UntitledView::Live,
            untitled_keep: 30,
            untitled_keep_unit: UntitledUnit::Starts,
            newtab_random_note: true,
            newtab_recent: 5,
            update_mode: UpdateMode::Notify,
            update_checked: 0,
            find_regex: false,
            search_regex: false,
            graph_groups: Vec::new(),
            graph_orphans: true,
            graph_attachments: false,
            graph_tag_colors: true,
            graph_tag_gravity: false,
            graph_local: false,
            graph_depth: 1,
            graph_animate: true,
            line_spacing: 1.0,
            heading_spacing: 1.0,
            list_spacing: 1.0,
            wrap_same_spacing: true,
            wrap_line_spacing: 1.0,
            calendar_week_start: WeekStart::Auto,
            calendar_subfolders: false,
            tree_folder_tips: false,
            newtab_quote: String::new(),
            newtab_image_pick: String::new(),
            newtab_buttons: NEWTAB_BUTTONS.iter().map(ToString::to_string).collect(),
            calendar_language: String::new(),
        }
    }
}

impl AppConfig {
    pub fn file(dirs: &AppDirs) -> PathBuf {
        dirs.config.join("config.json")
    }

    pub fn load(dirs: &AppDirs) -> Self {
        Self::load_checked(dirs).0
    }

    pub fn load_checked(dirs: &AppDirs) -> (Self, Option<String>) {
        let (c, _, note) = Self::load_with_base(dirs);
        (c, note)
    }

    pub fn load_with_base(dirs: &AppDirs) -> (Self, ConfigBase, Option<String>) {
        let file = Self::file(dirs);
        let bytes = match std::fs::read(&file) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return (Self::default(), ConfigBase::default(), None);
            }
            Err(e) => {
                return (
                    Self::default(),
                    ConfigBase::default(),
                    Some(format!(
                        "Cannot read {}: {e}; using default settings",
                        file.display()
                    )),
                );
            }
        };
        let (c, note) = Self::from_json_with(&bytes, &file.display().to_string(), |id| {
            crate::themes::load(dirs, id).ok()
        });
        let base = ConfigBase {
            mine: c.clone(),
            loaded: Some(bytes),
        };
        (c, base, note)
    }

    pub fn from_json(bytes: &[u8], what: &str) -> (Self, Option<String>) {
        Self::from_json_with(bytes, what, Self::builtin_theme)
    }

    fn from_json_with(
        bytes: &[u8],
        what: &str,
        theme: impl Fn(&str) -> Option<crate::themes::ThemeFile>,
    ) -> (Self, Option<String>) {
        let (mut c, note) = Self::parse_json(bytes, what);
        c.migrate(theme);
        (c, note)
    }

    pub(crate) fn migrate(&mut self, theme: impl Fn(&str) -> Option<crate::themes::ThemeFile>) {
        let c = self;
        if c.themes_rev == 0 {
            let loaded = Some(c.theme_file.as_str())
                .filter(|id| !id.is_empty())
                .map(&theme);
            if let Some(Some(t)) = &loaded
                && !t.both
            {
                c.theme = if t.dark {
                    ThemePref::Dark
                } else {
                    ThemePref::Light
                };
            }
            if !matches!(loaded, Some(None)) {
                c.themes_rev = 1;
            }
        }
        c.animations &= !std::mem::take(&mut c.reduce_motion);
        if !matches!(c.editor_engine.as_str(), "own" | "legacy") {
            c.editor_engine = "auto".into();
        }
        if c.excludes_rev == 0 {
            if c.exclude_globs.is_empty() {
                c.exclude_globs = Self::default().exclude_globs;
            }
            c.excludes_rev = 1;
        }
        for id in c.newtab_buttons.iter_mut().chain(&mut c.palette_recent) {
            if let Some(rest) = id.strip_prefix("setting:Re-render Mermaid diagrams") {
                *id = format!("setting:Re-render diagrams{rest}");
            }
            for (from, to) in [
                ("Default fonts and sizes", "Use default fonts and sizes"),
                (
                    "No colour overrides, themes or snippets",
                    "Ignore colour overrides, themes and snippets",
                ),
                ("No caret trail", "Hide the caret trail"),
                ("Toolbar: view mode buttons", "View mode buttons"),
                ("Toolbar: sync button", "Sync button"),
                ("Toolbar: new tab button", "New tab button"),
                (
                    "Toolbar: back and forward buttons",
                    "Back and forward buttons",
                ),
                ("Toolbar: sidebar button", "Sidebar button"),
                (
                    "Ctrl+E skips hidden view buttons",
                    "Cycling skips hidden view modes",
                ),
                (
                    "Untitled notes when the default view is Preview",
                    "View for untitled notes",
                ),
                ("No performance overlay", "Hide the performance overlay"),
                (
                    "No new-tab image or quotes",
                    "Hide new-tab images and quotes",
                ),
            ] {
                if let Some(rest) = id
                    .strip_prefix("setting:")
                    .and_then(|r| r.strip_prefix(from))
                    .filter(|r| r.is_empty() || r.starts_with('='))
                {
                    *id = format!("setting:{to}{rest}");
                }
            }
            match id.as_str() {
                "setting:Editor font=" => *id = "setting:Editor font=hack".into(),
                "setting:Preview font=" => *id = "setting:Preview font=sans".into(),
                "settings.page:Typst" => *id = "settings.page:Math & Typst".into(),
                _ => {}
            }
        }
        let old = std::mem::take(&mut c.newtab_image);
        if !old.trim().is_empty() && !c.newtab_images.contains(&old) {
            c.newtab_images.push(old);
        }
    }

    pub(crate) fn builtin_theme(id: &str) -> Option<crate::themes::ThemeFile> {
        let (id, text) = crate::themes::BUILTIN.iter().find(|(b, _)| *b == id)?;
        crate::themes::parse(id, text).ok()
    }

    fn parse_json(bytes: &[u8], what: &str) -> (Self, Option<String>) {
        if let Ok(c) = serde_json::from_slice::<AppConfig>(bytes) {
            return (c, None);
        }
        let Ok(serde_json::Value::Object(map)) = serde_json::from_slice::<serde_json::Value>(bytes)
        else {
            return (
                Self::default(),
                Some(format!("{what} is not valid JSON; using default settings")),
            );
        };
        let mut good = serde_json::Map::new();
        let mut bad = Vec::new();
        for (k, v) in map {
            let mut probe = good.clone();
            probe.insert(k.clone(), v.clone());
            if serde_json::from_value::<AppConfig>(serde_json::Value::Object(probe)).is_ok() {
                good.insert(k, v);
            } else {
                bad.push(k);
            }
        }
        let c = serde_json::from_value(serde_json::Value::Object(good)).unwrap_or_default();
        (
            c,
            Some(format!(
                "Ignored invalid settings in {what}: {}",
                bad.join(", ")
            )),
        )
    }

    pub fn save(&self, dirs: &AppDirs) -> io::Result<()> {
        let json = self
            .stored()
            .and_then(|m| serde_json::to_vec_pretty(&m))
            .map_err(io::Error::other)?;
        std::fs::create_dir_all(&dirs.config)?;
        crate::textio::atomic_write(&Self::file(dirs), &json)
    }
}

#[derive(Default)]
pub struct ConfigBase {
    mine: AppConfig,
    loaded: Option<Vec<u8>>,
}

fn json_object(bytes: &[u8]) -> Option<crate::overrides::Overrides> {
    serde_json::from_slice(bytes).ok()
}

impl AppConfig {
    pub fn save_merged(&self, dirs: &AppDirs, base: &mut ConfigBase) -> io::Result<()> {
        let mine = self.stored().map_err(io::Error::other)?;
        crate::instance::locked(&dirs.write_lock(), || {
            let disk: Option<crate::overrides::Overrides> =
                crate::merge::read_stored(&Self::file(dirs), true)?;
            let out = match &disk {
                None => mine,
                Some(d) => {
                    let old = base.mine.stored().map_err(io::Error::other)?;
                    let mut out = crate::merge::merge_maps(&old, &mine, d);
                    if let Some(first) = base.loaded.as_deref().and_then(json_object) {
                        let same =
                            |k: &String| old.get(k) == mine.get(k) && first.get(k) == d.get(k);
                        out.retain(|k, _| !same(k) || mine.contains_key(k));
                        out.extend(
                            mine.iter()
                                .filter(|(k, _)| same(k))
                                .map(|(k, v)| (k.clone(), v.clone())),
                        );
                    }
                    let whole = serde_json::Value::Object(out.clone());
                    if serde_json::from_value::<AppConfig>(whole).is_ok() {
                        out
                    } else {
                        mine
                    }
                }
            };
            if disk.as_ref() != Some(&out) {
                let json = serde_json::to_vec_pretty(&out).map_err(io::Error::other)?;
                std::fs::create_dir_all(&dirs.config)?;
                crate::textio::atomic_write(&Self::file(dirs), &json)?;
            }
            *base = ConfigBase {
                mine: self.clone(),
                loaded: None,
            };
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_linked_config_file_stays_a_link() {
        let t = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(t.path());
        std::fs::create_dir_all(&dirs.config).unwrap();
        let (file, real) = (AppConfig::file(&dirs), t.path().join("dotfile.json"));
        std::os::unix::fs::symlink(&real, &file).unwrap();
        let (mut c, mut base, _) = AppConfig::load_with_base(&dirs);
        for _ in 0..2 {
            c.tab_width += 1;
            c.save_merged(&dirs, &mut base).unwrap();
            assert!(file.is_symlink() && real.is_file());
            assert_eq!(AppConfig::load(&dirs).tab_width, c.tab_width);
        }
    }

    #[test]
    fn two_programs_on_one_config_file_keep_each_others_changes() {
        let t = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(t.path());
        let start = AppConfig {
            trusted_folders: vec!["/a".into(), "/b".into()],
            ..AppConfig::default()
        };
        start.save(&dirs).unwrap();
        let (mut one, mut one_base, _) = AppConfig::load_with_base(&dirs);
        let (mut two, mut two_base, _) = AppConfig::load_with_base(&dirs);
        one.editor_font_size = 21.0;
        one.trusted_folders = vec!["/a".into(), "/b".into(), "/one".into()];
        one.save_merged(&dirs, &mut one_base).unwrap();
        two.show_line_numbers = !two.show_line_numbers;
        two.trusted_folders = vec!["/b".into(), "/two".into()];
        two.save_merged(&dirs, &mut two_base).unwrap();
        one.tab_width += 1;
        one.save_merged(&dirs, &mut one_base).unwrap();
        two.save_merged(&dirs, &mut two_base).unwrap();
        let end = AppConfig::load(&dirs);
        assert_eq!(end.editor_font_size, 21.0);
        assert_eq!(end.show_line_numbers, two.show_line_numbers);
        assert_eq!(end.tab_width, one.tab_width);
        assert_eq!(
            end.trusted_folders,
            ["/b", "/two", "/one"],
            "/a stays removed"
        );
    }

    #[test]
    fn a_settings_file_that_cannot_be_read_is_kept() {
        let t = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(t.path());
        std::fs::create_dir_all(&dirs.config).unwrap();
        let file = AppConfig::file(&dirs);
        std::fs::write(&file, "{ half").unwrap();
        let c = AppConfig {
            tab_width: 7,
            ..AppConfig::default()
        };
        c.save_merged(&dirs, &mut ConfigBase::default()).unwrap();
        let aside = file.with_extension("json.broken");
        assert_eq!(std::fs::read_to_string(aside).unwrap(), "{ half");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |m| std::fs::set_permissions(&file, std::fs::Permissions::from_mode(m));
            mode(0o000).unwrap();
            let failed = c.save_merged(&dirs, &mut ConfigBase::default()).is_err();
            mode(0o644).unwrap();
            assert!(failed);
        }
        assert_eq!(AppConfig::load(&dirs).tab_width, 7);
    }

    #[test]
    fn a_setting_goes_back_to_its_default_and_a_broken_or_missing_file_is_replaced() {
        let t = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(t.path());
        std::fs::create_dir_all(&dirs.config).unwrap();
        let file = AppConfig::file(&dirs);
        std::fs::write(&file, r#"{"tab_width": 7, "editor_wrap": "maybe"}"#).unwrap();
        let (mut c, mut base, note) = AppConfig::load_with_base(&dirs);
        assert!(note.is_some());
        c.tab_width = AppConfig::default().tab_width;
        c.save_merged(&dirs, &mut base).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(
            !text.contains("tab_width") && !text.contains("maybe"),
            "{text}"
        );
        for broken in [Some("{"), None] {
            match broken {
                Some(b) => std::fs::write(&file, b).unwrap(),
                None => std::fs::remove_file(&file).unwrap(),
            }
            c.editor_font_size += 1.0;
            c.save_merged(&dirs, &mut base).unwrap();
            assert_eq!(AppConfig::load_checked(&dirs), (c.clone(), None));
        }
    }

    #[test]
    fn trusted_folder_entries_are_normalised_and_fail_safe() {
        let m = trusted_folder_matches;
        assert!(m("/home/a/web", "/home/a/web/n.md", false));
        assert!(m(" /home/a/web/ ", "/home/a/web/n.md", false));
        assert!(!m("/home/a/we", "/home/a/web/n.md", false));
        assert!(
            !m("web", "/home/a/web/n.md", false),
            "relative entries match nothing"
        );
        assert!(!m("", "/home/a/web/n.md", false));
        assert!(
            !m("/HOME/a/web", "/home/a/web/n.md", false),
            "case counts on Linux"
        );
        assert!(m(r"C:\Notes\Web", r"c:\notes\web\n.md", true));
        assert!(m(r"\\?\C:\Notes", r"C:\Notes\a.md", true));
        assert!(m(r"C:\Notes\", "C:/Notes/a.md", true));
        assert!(!m("C:", r"C:\Notes\a.md", true), "a bare drive is ignored");
        assert!(!m(r"Notes\Web", r"C:\Notes\Web\a.md", true));
        assert!(m(r"\\server\share\n", r"\\SERVER\share\n\a.md", true));
    }

    #[test]
    fn remote_content_is_trusted_only_inside_a_trusted_folder_or_with_trust_on() {
        let base = std::env::temp_dir().join("trust");
        let dirs = AppDirs::at(&base.join("home"));
        let note = base.join("web").join("a.md");
        let (c, _) = AppConfig::from_json(b"{}", "t");
        assert!(!c.trust_remote && c.trusted_folders.is_empty());
        assert!(!c.remote_trusted(&dirs, &note));
        let mut c = c;
        c.trusted_folders = vec![String::new(), base.join("we").to_string_lossy().into()];
        assert!(
            !c.remote_trusted(&dirs, &note),
            "a prefix of a name is not a parent"
        );
        c.trusted_folders
            .push(base.join("web").to_string_lossy().into_owned());
        assert!(c.remote_trusted(&dirs, &note));
        assert!(!c.remote_trusted(&dirs, &base.join("other.md")));
        c.trusted_folders.clear();
        c.trust_remote = true;
        assert!(c.remote_trusted(&dirs, &base.join("other.md")));
        let mine = dirs.shared_dir().join("Team").join("a.md");
        c.trusted_folders = vec![base.to_string_lossy().into_owned()];
        assert!(!c.remote_trusted(&dirs, &mine), "written by others");
        assert!(!c.remote_trusted(
            &dirs,
            &base.join("x").join("..").join("home/config/shared/a.md")
        ));
        assert!(c.remote_trusted(&dirs, &dirs.config.join("sharedx").join("a.md")));
    }

    #[test]
    fn dots_in_a_path_do_not_reach_trust() {
        let base = std::env::temp_dir().join("trust");
        let web = base.join("web");
        let folders = [web.to_string_lossy().into_owned()];
        let trusted = |p: PathBuf| trusted_by(&folders, &p).is_some();
        assert!(!trusted(web.join("..").join("Downloads").join("evil.md")));
        assert!(!trusted(
            web.join("a").join("..").join("..").join("evil.md")
        ));
        assert!(trusted(web.join(".").join("a").join("..").join("n.md")));
        assert!(trusted(base.join("x").join("..").join("web").join("n.md")));
    }

    #[test]
    fn buttons_for_the_old_default_fonts_keep_hack_and_ubuntu() {
        let mut c = AppConfig {
            newtab_buttons: vec!["setting:Editor font=".into()],
            palette_recent: vec![
                "setting:Preview font=".into(),
                "setting:Editor font=lilex".into(),
            ],
            ..AppConfig::default()
        };
        c.migrate(|_| None);
        c.migrate(|_| None);
        assert_eq!(c.newtab_buttons, ["setting:Editor font=hack"]);
        assert_eq!(
            c.palette_recent,
            ["setting:Preview font=sans", "setting:Editor font=lilex"]
        );
    }

    #[test]
    fn renamed_toolbar_and_view_rows_keep_their_buttons_and_recents() {
        let mut c = AppConfig {
            newtab_buttons: vec!["setting:Toolbar: sync button".into()],
            palette_recent: vec![
                "setting:Ctrl+E skips hidden view buttons".into(),
                "setting:Untitled notes when the default view is Preview=live".into(),
            ],
            ..AppConfig::default()
        };
        c.migrate(|_| None);
        assert_eq!(c.newtab_buttons, ["setting:Sync button"]);
        assert_eq!(
            c.palette_recent,
            [
                "setting:Cycling skips hidden view modes",
                "setting:View for untitled notes=live"
            ]
        );
    }

    #[test]
    fn renamed_professional_rows_keep_their_buttons_and_recents() {
        let mut c = AppConfig {
            newtab_buttons: vec!["setting:No caret trail".into()],
            palette_recent: vec![
                "setting:No caret trailer".into(),
                "settings.page:Typst".into(),
            ],
            ..AppConfig::default()
        };
        c.migrate(|_| None);
        assert_eq!(c.newtab_buttons, ["setting:Hide the caret trail"]);
        assert_eq!(
            c.palette_recent,
            ["setting:No caret trailer", "settings.page:Math & Typst"]
        );
    }

    #[test]
    fn the_renamed_re_render_setting_keeps_its_buttons_and_recents() {
        let mut c = AppConfig {
            newtab_buttons: vec!["setting:Re-render Mermaid diagrams=save".into()],
            palette_recent: vec![
                "setting:Re-render Mermaid diagrams".into(),
                "file.save".into(),
            ],
            ..AppConfig::default()
        };
        c.migrate(|_| None);
        assert_eq!(c.newtab_buttons, ["setting:Re-render diagrams=save"]);
        assert_eq!(
            c.palette_recent,
            ["setting:Re-render diagrams", "file.save"]
        );
    }

    #[test]
    fn choice_settings_keep_their_strings_and_unknown_values_load_as_default() {
        let old =
            br#"{"embed_mode": "collapsed", "page_preview": "always", "update_links": "never",
            "mermaid_render": "save", "symbol_insert_mode": "sym", "attachment_mode": "folder"}"#;
        let (c, note) = AppConfig::from_json(old, "t");
        assert!(note.is_none());
        assert_eq!(
            (
                c.embed_mode,
                c.page_preview,
                c.update_links,
                c.mermaid_render,
                c.symbol_insert_mode,
                c.attachment_mode
            ),
            (
                EmbedMode::Collapsed,
                PagePreview::Always,
                UpdateLinks::Never,
                MermaidRender::OnSave,
                SymbolInsertMode::SymName,
                AttachmentMode::Folder
            )
        );
        let json: serde_json::Value = serde_json::to_value(&c).unwrap();
        for (k, v) in [
            ("embed_mode", "collapsed"),
            ("page_preview", "always"),
            ("update_links", "never"),
            ("mermaid_render", "save"),
            ("symbol_insert_mode", "sym"),
            ("attachment_mode", "folder"),
        ] {
            assert_eq!(json[k], v, "{k}");
        }
        assert_eq!(AppConfig::from_json(json.to_string().as_bytes(), "t").0, c);
        let d = AppConfig::default();
        assert_eq!(
            (
                d.embed_mode.as_str(),
                d.symbol_insert_mode.as_str(),
                d.attachment_mode.as_str()
            ),
            ("", "auto", "")
        );
        let (c, note) = AppConfig::from_json(
            br#"{"embed_mode": "bogus", "symbol_insert_mode": "", "update_links": "ask"}"#,
            "t",
        );
        assert!(note.is_none());
        assert_eq!(
            (c.embed_mode, c.symbol_insert_mode, c.update_links),
            (EmbedMode::Inline, SymbolInsertMode::Auto, UpdateLinks::Ask)
        );
        let mut m = UpdateLinks::Ask;
        m.set_id("always");
        assert_eq!(m.id(), "always");
    }

    #[test]
    fn old_config_without_virtual_link_options_gets_their_defaults() {
        let (c, note) = AppConfig::from_json(br#"{"module_spell": true}"#, "t");
        assert!(note.is_none() && !c.module_vlinks && !c.vlinks_case_sensitive);
        assert!(c.vlinks_words == VlinkWords::Whole && !c.vlinks_self_links && !c.vlinks_headings);
        assert!(
            c.vlinks_min_len == 2 && c.vlinks_exclude.is_empty() && c.vlinks_folders.is_empty()
        );
        let (c, _) =
            AppConfig::from_json(br#"{"vlinks_words": "start", "module_vlinks": true}"#, "t");
        assert!(c.module_vlinks && c.vlinks_words == VlinkWords::Start);
    }

    #[test]
    fn old_config_without_nav_and_sidebar_buttons_shows_them() {
        let (c, note) = AppConfig::from_json(br#"{"toolbar_new_tab": false}"#, "t");
        assert!(note.is_none() && !c.toolbar_new_tab);
        assert!(c.toolbar_nav_buttons && c.status_sidebar_button);
    }

    #[test]
    fn old_config_without_trail_options_gets_their_defaults() {
        let (c, note) =
            AppConfig::from_json(br#"{"caret_trail": false, "caret_glide_ms": 60}"#, "t");
        assert!(note.is_none() && !c.caret_trail && c.caret_glide_ms == 60);
        assert_eq!(
            (c.caret_trail_ms, c.caret_trail_opacity, c.caret_trail_width),
            (110, 0.5, 0.3)
        );
    }

    #[test]
    fn old_config_without_caret_colour_options_gets_their_defaults() {
        let (c, note) = AppConfig::from_json(br#"{"collab_name": "Ann"}"#, "t");
        assert!(note.is_none());
        assert_eq!(
            (
                c.collab_name.as_str(),
                c.collab_color.as_str(),
                c.collab_caret_anim
            ),
            ("Ann", "", true)
        );
        assert!(c.collab_on_end.is_empty() && c.collab_preview_carets && !c.collab_scrollbar_marks);
        assert!(
            c.collab_closed.is_empty(),
            "every collaboration section open"
        );
        let (c, _) = AppConfig::from_json(
            br##"{"collab_color": "#ff8000", "collab_caret_anim": false}"##,
            "t",
        );
        assert_eq!(
            (c.collab_color.as_str(), c.collab_caret_anim),
            ("#ff8000", false)
        );
    }

    #[test]
    fn typst_embed_defaults_to_pages_and_roundtrips() {
        let (c, note) = AppConfig::from_json(br#"{"embed_max_depth": 3}"#, "t");
        assert!(note.is_none() && c.typst_embed == TypstEmbed::Pages);
        let json = serde_json::to_vec(&AppConfig {
            typst_embed: TypstEmbed::Source,
            ..c
        })
        .unwrap_or_default();
        assert!(String::from_utf8_lossy(&json).contains(r#""typst_embed":"source""#));
        let (back, _) = AppConfig::from_json(&json, "t");
        assert_eq!(back.typst_embed, TypstEmbed::Source);
    }

    #[test]
    fn embed_editing_options_default_and_roundtrip() {
        let (c, note) = AppConfig::from_json(br#"{"embed_max_depth": 3}"#, "t");
        assert!(
            note.is_none() && c.embed_edit_depth == 2 && c.embed_in_source,
            "an old config gets the defaults"
        );
        let json = serde_json::to_vec(&AppConfig {
            embed_edit_depth: 4,
            embed_in_source: false,
            ..c
        })
        .unwrap_or_default();
        let (back, _) = AppConfig::from_json(&json, "t");
        assert!(back.embed_edit_depth == 4 && !back.embed_in_source);
    }

    #[test]
    fn embed_size_options_default_and_roundtrip() {
        let (c, note) = AppConfig::from_json(br#"{"embed_max_depth": 3}"#, "t");
        assert!(
            note.is_none()
                && (c.embed_max_rows, c.page_embed_width, c.page_embed_height) == (40, 100, 0),
            "an old config gets the defaults"
        );
        let json = serde_json::to_vec(&AppConfig {
            embed_max_rows: 12,
            page_embed_width: 50,
            page_embed_height: 300,
            ..c
        })
        .unwrap_or_default();
        let (back, _) = AppConfig::from_json(&json, "t");
        assert_eq!(
            (
                back.embed_max_rows,
                back.page_embed_width,
                back.page_embed_height
            ),
            (12, 50, 300)
        );
    }

    #[test]
    fn live_view_mode_roundtrips_and_old_modes_load() {
        let (c, note) = AppConfig::from_json(br#"{"default_view": "Live"}"#, "t");
        assert!(note.is_none() && c.default_view == ViewMode::Live);
        let (c, _) = AppConfig::from_json(br#"{"default_view": "Preview"}"#, "t");
        assert_eq!(c.default_view, ViewMode::Preview);
        let json = serde_json::to_string(&ViewMode::Live).unwrap_or_default();
        assert_eq!(
            serde_json::from_str::<ViewMode>(&json).ok(),
            Some(ViewMode::Live)
        );
    }

    #[test]
    fn old_config_without_theme_and_newtab_keys_loads() {
        let (c, note) = AppConfig::from_json(br#"{"theme": "Dark"}"#, "t");
        assert!(note.is_none() && c.theme == ThemePref::Dark);
        assert!(
            c.theme_file.is_empty()
                && c.snippets.is_empty()
                && !c.professional
                && c.pro_theme == ProTheme::Light
                && c.pro_fonts
                && c.pro_overlay
                && c.newtab_quotes
                && c.newtab_image.is_empty()
                && c.language.is_empty()
        );
        let (c, _) = AppConfig::from_json(br#"{"language": "de"}"#, "t");
        assert_eq!(c.language, "de");
    }

    #[test]
    fn dark_mode_has_choice_ids() {
        let mut t = ThemePref::Dark;
        assert_eq!(t.id(), "dark");
        t.set_id("light");
        assert_eq!((t, t.id()), (ThemePref::Light, "light"));
        t.set_id("");
        assert_eq!(t, ThemePref::System);
        t.set_id("nonsense");
        assert_eq!(t, ThemePref::System);
    }

    #[test]
    fn old_one_variant_theme_keeps_its_look_as_the_dark_mode() {
        let old = |j: &str| AppConfig::from_json(j.as_bytes(), "t").0;
        let c = old(r#"{"theme": "Dark", "theme_file": "sepia"}"#);
        assert_eq!(
            (c.theme, c.theme_file.as_str(), c.themes_rev),
            (ThemePref::Light, "sepia", 1)
        );
        assert_eq!(
            old(r#"{"theme": "System", "theme_file": "fjord"}"#).theme,
            ThemePref::Dark
        );
        assert_eq!(old(r#"{"theme": "Light"}"#).theme, ThemePref::Light);
        let gone = old(r#"{"theme": "Light", "theme_file": "gone"}"#);
        assert_eq!(
            (gone.theme, gone.themes_rev),
            (ThemePref::Light, 0),
            "an unreadable theme retries the migration next start"
        );
        assert_eq!(old(r#"{"theme": "Dark"}"#).themes_rev, 1);
        assert_eq!(
            old(r#"{"theme": "Dark", "theme_file": "sepia", "themes_rev": 1}"#).theme,
            ThemePref::Dark,
            "new configs keep the chosen mode"
        );
        let saved = serde_json::to_string(&old(r#"{"theme_file": "sepia"}"#)).unwrap();
        assert_eq!(
            AppConfig::from_json(saved.as_bytes(), "t").0.theme,
            ThemePref::Light
        );

        let tmp = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(tmp.path());
        let themes = crate::themes::themes_dir(&dirs);
        std::fs::create_dir_all(&themes).unwrap();
        std::fs::write(themes.join("paper.toml"), "base = \"light\"").unwrap();
        std::fs::write(themes.join("duo.toml"), "[colors.dark]\n[colors.light]\n").unwrap();
        std::fs::write(themes.join("later.toml"), "= =").unwrap();
        std::fs::write(
            AppConfig::file(&dirs),
            r#"{"theme": "Dark", "theme_file": "later"}"#,
        )
        .unwrap();
        assert_eq!(
            AppConfig::load(&dirs).themes_rev,
            0,
            "a broken file retries"
        );
        std::fs::write(themes.join("later.toml"), "base = \"light\"").unwrap();
        assert_eq!(
            AppConfig::load(&dirs).theme,
            ThemePref::Light,
            "and migrates once it loads"
        );
        for (id, want) in [("paper", ThemePref::Light), ("duo", ThemePref::Dark)] {
            std::fs::write(
                AppConfig::file(&dirs),
                format!(r#"{{"theme": "Dark", "theme_file": "{id}"}}"#),
            )
            .unwrap();
            assert_eq!(AppConfig::load(&dirs).theme, want, "{id}");
        }
    }

    #[test]
    fn note_exts_and_newtab_images_default_and_old_single_image_migrates() {
        let (c, _) = AppConfig::from_json(br#"{"theme": "Dark"}"#, "t");
        assert_eq!(c.note_exts, ["md", "typ", "txt"]);
        assert_eq!(c.note_ext, "md");
        assert!(c.newtab_images.is_empty() && c.newtab_image.is_empty());
        let (c, _) = AppConfig::from_json(
            br#"{"newtab_image": "a.png", "newtab_images": ["b.png"]}"#,
            "t",
        );
        assert_eq!(c.newtab_images, ["b.png", "a.png"]);
        assert!(c.newtab_image.is_empty());
        let (c, _) = AppConfig::from_json(
            br#"{"newtab_image": "a.png", "newtab_images": ["a.png"]}"#,
            "t",
        );
        assert_eq!(c.newtab_images, ["a.png"]);
    }

    #[test]
    fn plugin_grants_default_roundtrip_and_tolerate_bad_entries() {
        let (c, note) = AppConfig::from_json(br#"{"theme": "Dark"}"#, "t");
        assert!(note.is_none() && c.module_plugins && c.plugins.is_empty());
        let (c, note) = AppConfig::from_json(
            br#"{"module_plugins": false, "plugins": {"a": {"enabled": true, "read": true}, "b": {}}}"#,
            "t",
        );
        assert!(note.is_none() && !c.module_plugins);
        assert_eq!(
            c.plugins.get("a"),
            Some(&PluginGrant {
                enabled: true,
                read: true,
                ..PluginGrant::default()
            })
        );
        assert_eq!(c.plugins.get("b"), Some(&PluginGrant::default()));
        let json = serde_json::to_vec(&c).unwrap_or_default();
        assert_eq!(AppConfig::from_json(&json, "t").0.plugins, c.plugins);
        let (c, note) = AppConfig::from_json(br#"{"plugins": 3, "theme": "Dark"}"#, "t");
        assert!(note.is_some() && c.plugins.is_empty() && c.theme == ThemePref::Dark);
    }

    #[test]
    fn ux3_settings_load_from_old_configs_and_roundtrip() {
        let (c, _) = AppConfig::from_json(br#"{"theme": "Dark"}"#, "t");
        assert_eq!(
            (c.line_spacing, c.heading_spacing, c.list_spacing),
            (1.0, 1.0, 1.0)
        );
        assert_eq!((c.wrap_same_spacing, c.wrap_line_spacing), (true, 1.0));
        assert_eq!(c.calendar_week_start, WeekStart::Auto);
        assert!(!c.calendar_subfolders && !c.tree_folder_tips);
        assert!(c.newtab_quote.is_empty() && c.newtab_image_pick.is_empty());
        assert_eq!(c.newtab_buttons, NEWTAB_BUTTONS);
        assert!(c.calendar_language.is_empty());
        let (c, _) = AppConfig::from_json(
            br#"{"line_spacing": 1.5, "calendar_week_start": "sunday"}"#,
            "t",
        );
        assert_eq!(
            (c.line_spacing, c.calendar_week_start),
            (1.5, WeekStart::Sunday)
        );
    }

    #[test]
    fn defaults_and_roundtrip() {
        let t = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(t.path());
        assert_eq!(AppConfig::load(&dirs), AppConfig::default());
        let c = AppConfig {
            theme: ThemePref::Dark,
            window: Some(WindowGeom {
                width: 10.0,
                height: 20.0,
                maximized: true,
                fullscreen: true,
            }),
            last_workspace: Some("w".into()),
            ..Default::default()
        };
        c.save(&dirs).unwrap();
        assert_eq!(AppConfig::load(&dirs), c);
    }

    #[test]
    fn graph_fields_default_and_load() {
        let (c, _) = AppConfig::from_json(b"{}", "t");
        assert!(c.graph_orphans && c.graph_tag_colors && !c.graph_tag_gravity);
        assert!(c.graph_animate && c.newtab_recent == 5);
        assert_eq!((c.graph_depth, c.graph_groups.len()), (1, 0));
        let (c, _) =
            AppConfig::from_json(br##"{"graph_groups":["tag:x #f00"],"graph_depth":3}"##, "t");
        assert_eq!(
            (c.graph_depth, c.graph_groups[0].as_str()),
            (3, "tag:x #f00")
        );
    }

    #[test]
    fn search_spell_and_math_fallback_fields_default_and_roundtrip() {
        let (c, _) = AppConfig::from_json(b"{}", "t");
        assert!(!c.find_regex && !c.search_regex);
        assert!(!c.spell_quotes && !c.spell_quote_callouts && c.spell_join_formatted);
        assert_eq!(c.math_empty_syntax, MathFallback::Latex);
        let (c, _) = AppConfig::from_json(
            br#"{"find_regex":true,"search_regex":true,"spell_quotes":true,"spell_quote_callouts":true,"spell_join_formatted":false,"math_empty_syntax":"typst"}"#,
            "t",
        );
        assert!(c.find_regex && c.search_regex);
        assert!(c.spell_quotes && c.spell_quote_callouts && !c.spell_join_formatted);
        assert_eq!(c.math_empty_syntax, MathFallback::Typst);
        let json = serde_json::to_string(&c).expect("json");
        assert!(json.contains(r#""math_empty_syntax":"typst""#), "{json}");
        let (c, _) = AppConfig::from_json(br#"{"math_empty_syntax":"Auto"}"#, "t");
        assert_eq!(c.math_empty_syntax, MathFallback::Latex);
    }

    #[test]
    fn update_mode_defaults_to_notify_and_unknown_values_fall_back() {
        let (c, _) = AppConfig::from_json(br#"{"update_mode":"auto","update_checked":5}"#, "t");
        assert_eq!((c.update_mode, c.update_checked), (UpdateMode::Auto, 5));
        let (c, _) = AppConfig::from_json(br#"{"update_mode":"weekly"}"#, "t");
        assert_eq!(c.update_mode, UpdateMode::Notify);
        assert_eq!(AppConfig::default().update_mode, UpdateMode::Notify);
    }

    #[test]
    fn custom_title_bar_defaults_off_and_roundtrips() {
        assert!(!AppConfig::default().custom_title_bar);
        let t = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(t.path());
        let c = AppConfig {
            custom_title_bar: true,
            ..Default::default()
        };
        c.save(&dirs).unwrap();
        assert!(AppConfig::load(&dirs).custom_title_bar);
    }

    #[test]
    fn launcher_entry_defaults_off_and_roundtrips() {
        assert!(!AppConfig::default().launcher_entry);
        let t = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(t.path());
        let c = AppConfig {
            launcher_entry: true,
            ..Default::default()
        };
        c.save(&dirs).unwrap();
        assert!(AppConfig::load(&dirs).launcher_entry);
    }

    #[test]
    fn web_search_defaults_to_brave_and_roundtrips() {
        let d = AppConfig::default();
        assert_eq!(
            d.web_search.template(&d.web_search_url),
            "https://search.brave.com/search?q=%s"
        );
        let (old, note) = AppConfig::from_json(br#"{"ui_zoom": 1.25}"#, "t");
        assert!(note.is_none() && old.web_search == SearchEngine::Brave);
        let c = AppConfig {
            web_search: SearchEngine::Custom,
            web_search_url: " https://s.example/?q=%s ".into(),
            ..Default::default()
        };
        let (back, note) = AppConfig::from_json(&serde_json::to_vec(&c).unwrap(), "t");
        assert!(note.is_none());
        assert_eq!(
            back.web_search.template(&back.web_search_url),
            "https://s.example/?q=%s"
        );
        for (e, host) in [
            (SearchEngine::DuckDuckGo, "duckduckgo.com"),
            (SearchEngine::Google, "google.com"),
            (SearchEngine::Startpage, "startpage.com"),
        ] {
            assert!(e.template("").contains(host) && e.template("").ends_with("=%s"));
        }
    }

    #[test]
    fn old_ligatures_key_loads_into_the_module() {
        let d = AppConfig::default();
        assert!(d.module_ligatures && d.ligatures_in_preview && !d.ligatures_in_code);
        let (c, note) =
            AppConfig::from_json(br#"{"ligatures": false, "ligatures_in_code": true}"#, "t");
        assert!(note.is_none() && !c.module_ligatures && c.ligatures_in_code);
        assert!(
            AppConfig::from_json(br#"{"ligatures": true}"#, "t")
                .0
                .module_ligatures
        );
        let back = AppConfig::from_json(serde_json::to_string(&c).unwrap().as_bytes(), "t").0;
        assert!(!back.module_ligatures);
    }

    #[test]
    fn tree_highlight_link_defaults_false_and_roundtrips() {
        assert!(!AppConfig::default().tree_highlight_link);
        assert!(
            !AppConfig::from_json(br#"{"ui_zoom": 1.25}"#, "t")
                .0
                .tree_highlight_link
        );
        let c = AppConfig {
            tree_highlight_link: true,
            ..Default::default()
        };
        let back = AppConfig::from_json(serde_json::to_string(&c).unwrap().as_bytes(), "t").0;
        assert!(back.tree_highlight_link);
    }

    #[test]
    fn hide_globs_and_folder_search_default_for_old_configs() {
        let c = AppConfig::from_json(br#"{"exclude_globs": ["assets"]}"#, "t").0;
        assert_eq!(c.exclude_globs, ["assets"]);
        assert!(c.tree_hide_globs.is_empty());
        assert!(c.quick_open_folders);
        let c = AppConfig::from_json(
            br#"{"tree_hide_globs": ["assets"], "quick_open_folders": false}"#,
            "t",
        )
        .0;
        assert_eq!(c.tree_hide_globs, ["assets"]);
        assert!(!c.quick_open_folders);
    }

    #[test]
    fn tree_label_options_default_for_old_configs() {
        let c = AppConfig::from_json(br#"{"ui_zoom": 1.25}"#, "t").0;
        assert_eq!(c.tree_hide_exts, ["md"]);
        assert_eq!(c.tree_ellipsis_pct, 75);
        assert_eq!(c.tree_indent, 14);
        assert!(c.hide_os_hidden_files);
        let c = AppConfig::from_json(br#"{"tree_hide_exts": []}"#, "t").0;
        assert!(c.tree_hide_exts.is_empty());
    }

    #[test]
    fn mouse_nav_buttons_defaults_true_and_roundtrips() {
        assert!(AppConfig::default().mouse_nav_buttons);
        assert!(
            AppConfig::from_json(br#"{"ui_zoom": 1.25}"#, "t")
                .0
                .mouse_nav_buttons
        );
        let c = AppConfig {
            mouse_nav_buttons: false,
            ..Default::default()
        };
        let back = AppConfig::from_json(serde_json::to_string(&c).unwrap().as_bytes(), "t").0;
        assert!(!back.mouse_nav_buttons);
    }

    #[test]
    fn confirm_trash_defaults_true_and_roundtrips() {
        assert!(AppConfig::default().confirm_trash);
        assert!(
            AppConfig::from_json(br#"{"ui_zoom": 1.25}"#, "t")
                .0
                .confirm_trash
        );
        let c = AppConfig {
            confirm_trash: false,
            ..Default::default()
        };
        let back = AppConfig::from_json(serde_json::to_string(&c).unwrap().as_bytes(), "t").0;
        assert!(!back.confirm_trash);
    }

    #[test]
    fn keep_tab_on_delete_defaults_true_for_old_configs_and_roundtrips() {
        assert!(AppConfig::default().keep_tab_on_delete);
        assert!(
            AppConfig::from_json(br#"{"ui_zoom": 1.25}"#, "t")
                .0
                .keep_tab_on_delete
        );
        let c = AppConfig {
            keep_tab_on_delete: false,
            ..Default::default()
        };
        let back = AppConfig::from_json(serde_json::to_string(&c).unwrap().as_bytes(), "t").0;
        assert!(!back.keep_tab_on_delete);
    }

    fn geom(x: f32, y: f32, width: f32, height: f32) -> AuxWindowGeom {
        AuxWindowGeom {
            width,
            height,
            x: Some(x),
            y: Some(y),
            open: true,
        }
    }

    const MAIN: ScreenRect = ScreenRect {
        x: 0.0,
        y: 0.0,
        w: 1920.0,
        h: 1040.0,
    };
    const FHD: Option<(f32, f32)> = Some((1920.0, 1080.0));

    #[test]
    fn a_saved_window_between_monitors_is_centred_over_the_main_window() {
        let saved = geom(2998.0002, 380.00003, 1336.0, 792.0);
        let p = saved.place(Some(MAIN), FHD);
        assert_eq!((p.x, p.y), (Some(292.0), Some(124.0)));
        assert_eq!((p.width, p.height, p.open), (1336.0, 792.0, true));
        let straddling = geom(1500.0, 100.0, 800.0, 600.0);
        assert_eq!(straddling.place(Some(MAIN), FHD).x, Some(560.0));
    }

    #[test]
    fn a_saved_window_on_the_main_windows_monitor_keeps_its_place() {
        let on_main = geom(100.0, 50.0, 760.0, 560.0);
        assert_eq!(on_main.place(Some(MAIN), FHD), on_main);
        let border = geom(-7.0, -7.0, 760.0, 560.0);
        assert_eq!(border.place(Some(MAIN), FHD), border, "invisible borders");
        let right = ScreenRect { x: 1920.0, ..MAIN };
        let there = geom(2100.0, 100.0, 760.0, 560.0);
        assert_eq!(there.place(Some(right), FHD), there);
        assert_eq!(on_main.place(Some(right), FHD).x, Some(2500.0));
    }

    #[test]
    fn broken_or_unknown_places_are_not_restored() {
        for (x, y) in [(f32::NAN, 0.0), (f32::INFINITY, 0.0), (-32000.0, -32000.0)] {
            let p = geom(x, y, 760.0, 560.0).place(Some(MAIN), FHD);
            assert_eq!((p.x, p.y), (Some(580.0), Some(240.0)), "{x} {y}");
        }
        let p = geom(100.0, 100.0, 760.0, 560.0).place(None, None);
        assert_eq!(
            (p.x, p.y),
            (None, None),
            "no main window yet: the OS places it"
        );
        let p = geom(100.0, 100.0, f32::NAN, -5.0).place(Some(MAIN), FHD);
        assert_eq!((p.width, p.height), (760.0, 560.0));
    }

    #[test]
    fn a_window_larger_than_the_monitor_shrinks_and_keeps_its_title_bar_visible() {
        let small = ScreenRect {
            x: 0.0,
            y: 300.0,
            w: 800.0,
            h: 400.0,
        };
        let p = geom(5000.0, 0.0, 3000.0, 1500.0).place(Some(small), FHD);
        assert_eq!((p.width, p.height), (1920.0, 1080.0));
        assert_eq!(
            (p.x, p.y),
            (Some(0.0), Some(300.0)),
            "left and top edge stay on the main window's monitor"
        );
    }

    #[test]
    fn a_place_away_from_a_small_main_window_is_not_trusted() {
        let main = ScreenRect {
            x: 1100.0,
            y: 100.0,
            w: 800.0,
            h: 700.0,
        };
        for x in [2000.0, -1000.0] {
            let p = geom(x, 100.0, 760.0, 560.0).place(Some(main), FHD);
            assert_eq!((p.x, p.y), (Some(1120.0), Some(170.0)), "saved x {x}");
        }
        let touching = geom(1500.0, 120.0, 760.0, 560.0);
        assert_eq!(touching.place(Some(main), FHD), touching);
        let beside = geom(1100.0 - 760.0 - 20.0, 120.0, 760.0, 560.0);
        assert_eq!(beside.place(Some(main), FHD), beside, "a small gap is fine");
    }

    #[test]
    fn sub_pixel_jitter_is_not_a_move() {
        let a = geom(2998.0, 380.0, 1336.0, 792.0);
        assert!(!a.moved_from(&geom(2998.0002, 380.00003, 1336.0, 792.0004)));
        assert!(a.moved_from(&geom(3000.0, 380.0, 1336.0, 792.0)));
        assert!(a.moved_from(&geom(2998.0, 380.0, 1300.0, 792.0)));
        assert!(a.moved_from(&AuxWindowGeom { x: None, ..a }));
    }

    #[test]
    fn settings_window_is_optional_and_roundtrips() {
        let t = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(t.path());
        std::fs::create_dir_all(&dirs.config).unwrap();
        std::fs::write(AppConfig::file(&dirs), r#"{"ui_zoom": 1.25}"#).unwrap();
        assert_eq!(AppConfig::load(&dirs).settings_window, None);
        std::fs::write(
            AppConfig::file(&dirs),
            r#"{"settings_window": {"open": true, "width": 900.0}}"#,
        )
        .unwrap();
        let g = AppConfig::load(&dirs).settings_window.unwrap();
        assert!(g.open && g.width == 900.0 && g.height == 560.0 && g.x.is_none() && g.y.is_none());
        let c = AppConfig {
            settings_window: Some(AuxWindowGeom {
                width: 800.0,
                height: 600.0,
                x: Some(10.0),
                y: Some(-20.0),
                open: true,
            }),
            ..Default::default()
        };
        c.save(&dirs).unwrap();
        assert_eq!(AppConfig::load(&dirs), c);
    }

    #[test]
    fn new_display_options_default_on_and_roundtrip() {
        let t = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(t.path());
        std::fs::create_dir_all(&dirs.config).unwrap();
        std::fs::write(AppConfig::file(&dirs), r#"{"ui_zoom": 1.25}"#).unwrap();
        let c = AppConfig::load(&dirs);
        assert!(
            c.status_counts
                && c.status_position
                && c.status_badge
                && c.status_notes
                && c.status_workspace
        );
        assert!(c.toolbar_view_buttons && c.toolbar_sync_button && c.toolbar_new_tab);
        assert!(
            c.editor_font.is_empty() && c.editor_font_file.is_empty() && c.colors_dark.is_empty()
        );
        assert_eq!(c.ui_font_size, 13.0);
        let mut c = AppConfig {
            status_counts: false,
            toolbar_new_tab: false,
            editor_font: "hack".into(),
            ui_font_size: 15.0,
            ..Default::default()
        };
        c.colors_light.insert("accent".into(), "#336699".into());
        c.save(&dirs).unwrap();
        assert_eq!(AppConfig::load(&dirs), c);
    }

    #[test]
    fn sidebar_views_default_empty_and_roundtrip() {
        let t = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(t.path());
        std::fs::create_dir_all(&dirs.config).unwrap();
        std::fs::write(AppConfig::file(&dirs), r#"{"ui_zoom": 1.25}"#).unwrap();
        assert!(AppConfig::load(&dirs).sidebar_views.is_empty());
        let c = AppConfig {
            sidebar_views: vec!["search".into(), "-outline".into()],
            ..Default::default()
        };
        c.save(&dirs).unwrap();
        assert_eq!(AppConfig::load(&dirs), c);
    }

    #[test]
    fn math_syntax_defaults_to_auto_and_keeps_explicit_choices() {
        let t = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(t.path());
        std::fs::create_dir_all(&dirs.config).unwrap();
        std::fs::write(AppConfig::file(&dirs), r#"{"math_in_markdown": true}"#).unwrap();
        assert_eq!(AppConfig::load(&dirs).math_syntax, MathSyntax::Auto);
        std::fs::write(AppConfig::file(&dirs), r#"{"math_syntax": "Typst"}"#).unwrap();
        assert_eq!(AppConfig::load(&dirs).math_syntax, MathSyntax::Typst);
        std::fs::write(AppConfig::file(&dirs), r#"{"math_syntax": "Latex"}"#).unwrap();
        assert_eq!(AppConfig::load(&dirs).math_syntax, MathSyntax::Latex);
        std::fs::write(AppConfig::file(&dirs), r#"{"math_syntax": "Tex2"}"#).unwrap();
        let _ = AppConfig::load(&dirs);
        let c = AppConfig {
            math_syntax: MathSyntax::Latex,
            ..Default::default()
        };
        c.save(&dirs).unwrap();
        assert_eq!(AppConfig::load(&dirs).math_syntax, MathSyntax::Latex);
    }

    #[test]
    fn partial_unknown_and_corrupt() {
        let t = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(t.path());
        std::fs::create_dir_all(&dirs.config).unwrap();
        std::fs::write(
            AppConfig::file(&dirs),
            r#"{"ui_zoom": 1.5, "future": [1,2], "autosave": false}"#,
        )
        .unwrap();
        let c = AppConfig::load(&dirs);
        assert_eq!(c.ui_zoom, 1.5);
        assert!(!c.autosave);
        assert_eq!(c.editor_font_size, 14.0);
        std::fs::write(AppConfig::file(&dirs), b"{ not json \xff").unwrap();
        assert_eq!(AppConfig::load(&dirs), AppConfig::default());
        let (c, msg) = AppConfig::load_checked(&dirs);
        assert_eq!(c, AppConfig::default());
        assert!(msg.is_some());
    }

    #[test]
    fn wrong_typed_value_drops_only_that_key() {
        let (c, msg) = AppConfig::from_json(
            br#"{"autosave": "yes", "ui_zoom": 2.0, "keybindings": {"file.save": ["Ctrl+Q"]}}"#,
            "x",
        );
        assert_eq!(c.ui_zoom, 2.0);
        assert!(c.autosave);
        assert_eq!(c.keybindings["file.save"], vec!["Ctrl+Q".to_string()]);
        assert!(msg.unwrap().contains("autosave"));
    }

    #[test]
    fn animations_follow_the_system_unless_told_not_to() {
        let (mut c, _) = AppConfig::from_json(br#"{"animations": true}"#, "x");
        assert!(c.follow_system_animations);
        assert!(c.animations_on(true));
        assert!(!c.animations_on(false));
        c.follow_system_animations = false;
        assert!(c.animations_on(false));
        c.animations = false;
        assert!(!c.animations_on(true) && !c.animations_on(false));
    }

    #[test]
    fn old_reduce_motion_switches_animations_off_and_is_not_written_back() {
        assert!(AppConfig::from_json(b"{}", "x").0.animations);
        let (c, _) = AppConfig::from_json(br#"{"reduce_motion": true}"#, "x");
        assert!(!c.animations);
        assert!(!serde_json::to_string(&c).unwrap().contains("reduce_motion"));
        assert!(
            AppConfig::from_json(br#"{"reduce_motion": false}"#, "x")
                .0
                .animations
        );
    }

    #[test]
    fn default_excludes_migration_and_explicit_choices() {
        let t = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(t.path());
        std::fs::create_dir_all(&dirs.config).unwrap();
        let want: Vec<String> = DEFAULT_EXCLUDES
            .iter()
            .map(std::string::ToString::to_string)
            .collect();
        let load = |json: &str| {
            std::fs::write(AppConfig::file(&dirs), json).unwrap();
            AppConfig::load(&dirs).exclude_globs
        };
        assert_eq!(AppConfig::default().exclude_globs, want);
        assert_eq!(load(r#"{"ui_zoom": 1.0}"#), want);
        assert_eq!(load(r#"{"exclude_globs": []}"#), want);
        assert_eq!(
            load(r#"{"exclude_globs": ["drafts"]}"#),
            vec!["drafts".to_string()]
        );
        let c = AppConfig {
            exclude_globs: Vec::new(),
            ..Default::default()
        };
        c.save(&dirs).unwrap();
        assert!(AppConfig::load(&dirs).exclude_globs.is_empty());
        AppConfig::default().save(&dirs).unwrap();
        assert_eq!(AppConfig::load(&dirs).exclude_globs, want);
    }

    #[test]
    fn editor_engine_defaults_to_auto_and_roundtrips() {
        let t = tempfile::tempdir().unwrap();
        let dirs = AppDirs::at(t.path());
        std::fs::create_dir_all(&dirs.config).unwrap();
        std::fs::write(AppConfig::file(&dirs), r#"{"ui_zoom": 1.25}"#).unwrap();
        assert_eq!(
            AppConfig::load(&dirs).editor_engine,
            "auto",
            "an old file has no such key"
        );
        for v in [r#""future""#, "3", "null"] {
            let (c, _) =
                AppConfig::from_json(format!("{{\"editor_engine\": {v}}}").as_bytes(), "t");
            assert_eq!(c.editor_engine, "auto", "{v}");
        }
        for v in ["own", "legacy", "auto"] {
            let c = AppConfig {
                editor_engine: v.into(),
                ..Default::default()
            };
            c.save(&dirs).unwrap();
            assert_eq!(AppConfig::load(&dirs), c, "{v}");
        }
    }

    #[test]
    fn missing_file_is_silent() {
        let t = tempfile::tempdir().unwrap();
        assert!(AppConfig::load_checked(&AppDirs::at(t.path())).1.is_none());
    }

    #[test]
    fn preview_same_font_defaults_false_and_roundtrips() {
        assert!(!AppConfig::default().preview_same_font);
        assert!(
            !AppConfig::from_json(br#"{"ui_zoom": 1.25}"#, "t")
                .0
                .preview_same_font
        );
        let c = AppConfig {
            preview_same_font: true,
            ..Default::default()
        };
        let back = AppConfig::from_json(serde_json::to_string(&c).unwrap().as_bytes(), "t").0;
        assert!(back.preview_same_font);
    }

    #[test]
    fn completion_options_default_true_and_roundtrip() {
        let d = AppConfig::default();
        assert!(d.completion_on_type && d.completion_arrow_keys && d.math_autocomplete);
        let (old, note) = AppConfig::from_json(br#"{"ui_zoom": 1.25}"#, "t");
        assert!(note.is_none() && old.completion_on_type && old.completion_arrow_keys);
        assert!(
            old.math_autocomplete,
            "old configs get math autocomplete on"
        );
        let c = AppConfig {
            completion_on_type: false,
            completion_arrow_keys: false,
            math_autocomplete: false,
            ..Default::default()
        };
        let json = serde_json::to_vec(&c).unwrap();
        let (back, note) = AppConfig::from_json(&json, "t");
        assert!(note.is_none() && !back.completion_on_type && !back.completion_arrow_keys);
        assert!(!back.math_autocomplete);
    }

    #[test]
    fn minimap_defaults_off_and_old_configs_load() {
        let (old, note) = AppConfig::from_json(br#"{"ui_zoom": 1.25}"#, "t");
        assert!(note.is_none());
        assert!(!old.minimap);
        assert_eq!(old.minimap_width, 80.0);
        assert!(old.minimap_blocks);
        let (c, _) = AppConfig::from_json(br#"{"minimap": true, "minimap_width": 120.0}"#, "t");
        assert!(c.minimap && c.minimap_width == 120.0 && c.minimap_blocks);
    }

    #[test]
    fn end_space_and_typewriter_default_and_roundtrip() {
        let d = AppConfig::default();
        assert_eq!(d.end_space, 0.0);
        assert!(!d.typewriter);
        assert_eq!(d.typewriter_height, 0.5);
        let (old, note) = AppConfig::from_json(br#"{"ui_zoom": 1.25}"#, "t");
        assert!(note.is_none());
        assert_eq!(old.end_space, 0.0);
        assert_eq!(old.top_space, 0.0);
        assert!(!old.typewriter);
        assert_eq!(old.typewriter_height, 0.5);
        let c = AppConfig {
            end_space: 0.5,
            top_space: 0.25,
            typewriter: true,
            typewriter_height: 0.35,
            ..Default::default()
        };
        let json = serde_json::to_vec(&c).unwrap();
        let (back, note) = AppConfig::from_json(&json, "t");
        assert!(note.is_none());
        assert_eq!(back.end_space, 0.5);
        assert_eq!(back.top_space, 0.25);
        assert!(back.typewriter);
        assert_eq!(back.typewriter_height, 0.35);
    }

    #[test]
    fn sync_align_defaults_to_top_and_roundtrips() {
        let d = AppConfig::default();
        assert_eq!(d.sync_align, SyncAlign::Top);
        assert_eq!(d.sync_align.as_str(), "top");
        let (old, note) = AppConfig::from_json(br#"{"ui_zoom": 1.25}"#, "t");
        assert!(note.is_none() && old.sync_align == SyncAlign::Top);
        let (bad, note) = AppConfig::from_json(br#"{"sync_align": "bogus"}"#, "t");
        assert!(note.is_none() && bad.sync_align == SyncAlign::Top);
        let c = AppConfig {
            sync_align: SyncAlign::Caret,
            ..Default::default()
        };
        let json = serde_json::to_vec(&c).unwrap();
        let (back, note) = AppConfig::from_json(&json, "t");
        assert!(note.is_none() && back.sync_align == SyncAlign::Caret);
        let mut a = SyncAlign::Top;
        a.set_id("caret");
        assert_eq!(a, SyncAlign::Caret);
        assert_eq!(a.id(), "caret");
    }

    #[test]
    fn editor_render_options_default_off_and_roundtrip() {
        let d = AppConfig::default();
        assert!(!d.editor_readable_width && d.source_code_bg == SourceCodeBg::Text);
        let (old, note) = AppConfig::from_json(br#"{"ui_zoom": 1.25}"#, "t");
        assert!(note.is_none() && !old.editor_readable_width);
        assert_eq!(old.source_code_bg, SourceCodeBg::Text);
        let c = AppConfig {
            editor_readable_width: true,
            source_code_bg: SourceCodeBg::Line,
            ..Default::default()
        };
        let json = serde_json::to_vec(&c).unwrap();
        let (back, note) = AppConfig::from_json(&json, "t");
        assert!(note.is_none() && back.editor_readable_width);
        assert_eq!(back.source_code_bg, SourceCodeBg::Line);
    }

    #[test]
    #[ignore]
    fn bench_parse() {
        let mut c = AppConfig::default();
        for i in 0..80 {
            c.keybindings.insert(
                format!("cmd.number_{i}"),
                vec![format!("Ctrl+Shift+F{}", i % 12 + 1), "Alt+X".into()],
            );
        }
        let json = serde_json::to_vec_pretty(&c).unwrap();
        let n = 2000;
        let t = std::time::Instant::now();
        for _ in 0..n {
            std::hint::black_box(serde_json::from_slice::<AppConfig>(&json).unwrap());
        }
        println!(
            "json {} bytes: {:.1} us/parse",
            json.len(),
            t.elapsed().as_secs_f64() * 1e6 / f64::from(n)
        );
    }
}
