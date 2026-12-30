use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

pub const MAX_MSG: usize = 1 << 20;
pub const MAX_NOTE: usize = 4 << 20;
pub const MAX_DECOS: usize = 10_000;
pub const MAX_ROWS: usize = 5_000;
pub const MAX_TOAST: usize = 200;
pub const MAX_TITLE: usize = 100;
pub const MAX_ROW_TEXT: usize = 500;
pub const MAX_EDITS: usize = 1_000;
pub const MAX_CELLS: usize = 4_096;
pub const MAX_COLS: usize = 64;
pub const MAX_CELL_TEXT: usize = 8;
pub const MAX_STATE: usize = 256 << 10;
pub const MAX_KV_KEYS: usize = 256;
pub use iron_sheets_core::plugins::MAX_ASSET;
pub const MAX_SETTINGS: usize = 128;
pub const MAX_SELECT_OPTIONS: usize = 64;
pub const MAX_HTTP_REQS: usize = 4;
pub use iron_sheets_core::plugins::MAX_FONT_BYTES;
pub const MAX_TEX_DIM: u32 = 2048;
pub use iron_sheets_core::plugins::MAX_TEX_BYTES;
pub const MAX_THEME_TOKENS: usize = 128;

pub type Span = [usize; 2];

pub const API_MINOR: u32 = 2;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Surface {
    #[default]
    Source,
    Live,
    Preview,
    #[serde(other)]
    Unknown,
}

impl Surface {
    pub fn bit(self) -> u8 {
        match self {
            Surface::Source => crate::modules::SURFACE_SOURCE,
            Surface::Live => crate::modules::SURFACE_LIVE,
            Surface::Preview => crate::modules::SURFACE_PREVIEW,
            Surface::Unknown => 0,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Surface::Source => "source",
            Surface::Live => "live",
            Surface::Preview => "preview",
            Surface::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Start {
        roots: Vec<PathBuf>,
        api: u32,
        api_minor: u32,
    },
    Command {
        cmd: String,
        arg: String,
        active: Option<Active>,
    },
    Save {
        path: PathBuf,
    },
    DocChanged {
        path: PathBuf,
        version: u64,
    },
    IndexChanged {
        generation: u64,
    },
    Decorate {
        items: Vec<DecoItem>,
    },
    PanelRow {
        row: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        pane: Option<String>,
    },
    PanelCell {
        cell: usize,
        pane: String,
    },
    PaneOpen {
        pane: String,
        active: Option<Active>,
    },
    HttpResponse {
        id: String,
        ok: bool,
        status: Option<u16>,
        headers: BTreeMap<String, String>,
        body: String,
        truncated: bool,
        error: Option<String>,
    },
    ThemeChanged(ThemeSnapshot),
    Tick {
        time_s: f64,
        dt_s: f32,
        frame: u64,
        viewport: [f32; 2],
        pointer: Option<[f32; 2]>,
        pointer_down: bool,
        scroll_delta: [f32; 2],
        idle_ms: u64,
        focused: bool,
        caret: Option<[f32; 4]>,
    },
    Key {
        key: String,
        text: Option<String>,
        ctrl: bool,
        alt: bool,
        shift: bool,
        meta: bool,
        pressed: bool,
        repeat: bool,
    },
    Pointer {
        kind: String,
        pos: [f32; 2],
        delta: [f32; 2],
        button: Option<String>,
        pane: Option<String>,
        norm: Option<[f32; 2]>,
    },
    Camera {
        pane: String,
        yaw: f32,
        pitch: f32,
        distance: f32,
        target: [f32; 3],
        aspect: f32,
    },
    Idle {
        idle_ms: u64,
        active: bool,
    },
    TabSwitch {
        from: Option<PathBuf>,
        to: Option<PathBuf>,
        tab_id: u64,
    },
    Focus {
        focused: bool,
    },
    ViewportChanged(Box<EditorSnapshot>),
    WidgetAction {
        surface: String,
        id: String,
        value: serde_json::Value,
    },
    ContextMenu {
        item: String,
        path: Option<PathBuf>,
        selection: Option<Span>,
        text: Option<String>,
        surface: Surface,
    },
    ShaderError {
        shader: String,
        error: String,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct VisibleHeading {
    pub line: usize,
    pub level: u8,
    pub text: String,
    pub rect: [f32; 4],
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct VisibleCodeBlock {
    pub start_line: usize,
    pub end_line: usize,
    pub lang: String,
    pub rect: [f32; 4],
    pub hovered: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct VisibleCallout {
    pub line: usize,
    pub kind: String,
    pub rect: [f32; 4],
    pub hovered: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HoveredLink {
    pub target: String,
    pub rect: [f32; 4],
    pub dwell_ms: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabSnapshot {
    pub id: u64,
    pub path: Option<PathBuf>,
    pub title: String,
    pub active: bool,
    pub dirty: bool,
    pub pane: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EditorSnapshot {
    pub active_tab_id: Option<u64>,
    pub path: Option<PathBuf>,
    pub version: Option<u64>,
    pub view_mode: String,
    pub dirty: bool,
    pub read_only: bool,
    pub selection: Option<Span>,
    pub carets: Vec<Span>,
    pub caret_rect: Option<[f32; 4]>,
    pub editor_rect: Option<[f32; 4]>,
    pub window_size: [f32; 2],
    pub scroll_offset: f32,
    pub scroll_delta: [f32; 2],
    pub viewport_h: f32,
    pub content_h: f32,
    pub visible_lines: [usize; 2],
    pub visible_headings: Vec<VisibleHeading>,
    pub visible_code_blocks: Vec<VisibleCodeBlock>,
    pub visible_callouts: Vec<VisibleCallout>,
    pub hovered_link: Option<HoveredLink>,
    pub open_tabs: Vec<TabSnapshot>,
    #[serde(default)]
    pub surface: Surface,
    #[serde(default)]
    pub surfaces: Vec<SurfaceSnapshot>,
    #[serde(default)]
    pub heading_jump: Option<[u64; 2]>,
    #[serde(default)]
    pub pane_rect: Option<[f32; 4]>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SurfaceSnapshot {
    pub surface: Surface,
    pub rect: [f32; 4],
    pub caret_rect: Option<[f32; 4]>,
    pub scroll_offset: f32,
    pub viewport_h: f32,
    pub content_h: f32,
    pub visible_lines: [usize; 2],
    pub visible_headings: Vec<VisibleHeading>,
    pub visible_code_blocks: Vec<VisibleCodeBlock>,
    pub visible_callouts: Vec<VisibleCallout>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeSnapshot {
    pub id: String,
    pub name: String,
    pub dark: bool,
    pub high_contrast: bool,
    pub colors: BTreeMap<String, String>,
    #[serde(default)]
    pub extra: serde_json::Value,
}

impl ThemeSnapshot {
    pub fn from_parts(
        id: String,
        name: String,
        dark: bool,
        high_contrast: bool,
        colors: BTreeMap<String, String>,
        extra: Option<&BTreeMap<String, serde_json::Value>>,
    ) -> Self {
        let extra = extra.map_or_else(
            || serde_json::Value::Object(Default::default()),
            |m| serde_json::Value::Object(m.iter().map(|(k, v)| (k.clone(), v.clone())).collect()),
        );
        Self {
            id,
            name,
            dark,
            high_contrast,
            colors,
            extra,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Active {
    pub path: PathBuf,
    pub version: u64,
    pub sel: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DecoItem {
    pub key: u64,
    pub text: String,
    pub skip: Vec<Span>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HostReq {
    ReadNote {
        path: String,
        #[serde(default)]
        live: bool,
    },
    ListNotes {
        under: Option<String>,
    },
    Links {
        path: String,
    },
    Backlinks {
        path: String,
    },
    Log {
        text: String,
    },
    LoadState,
    SaveState {
        data: String,
    },
    KvGet {
        key: String,
    },
    KvSet {
        key: String,
        value: serde_json::Value,
    },
    KvList,
    ReadAsset {
        path: String,
    },
    ReadAssetBase64 {
        path: String,
    },
    Clock,
    AppInfo,
    GetTheme,
    EditorState,
    WorkspaceGraph,
    QueryTags,
    SearchNotes {
        query: String,
        #[serde(default)]
        limit: Option<usize>,
    },
    HttpRequest(HttpRequest),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum HttpMethod {
    #[default]
    Get,
    Post,
    Put,
    Delete,
    Head,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct HttpRequest {
    #[serde(default)]
    pub method: HttpMethod,
    pub url: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub timeout_ms: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AsyncHttpRequest {
    pub id: String,
    #[serde(flatten)]
    pub req: HttpRequest,
}

impl HostReq {
    pub fn answer_cap(&self) -> usize {
        match self {
            Self::ReadNote { .. } => MAX_NOTE,
            Self::ReadAssetBase64 { .. } => (MAX_ASSET * 4 / 3) + 64,
            _ => MAX_MSG,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Answer {
    Text(String),
    Notes(Vec<NoteEntry>),
    Paths(Vec<PathBuf>),
    Live {
        text: String,
        version: Option<u64>,
    },
    Json(serde_json::Value),
    Clock {
        unix_ms: i64,
        local_hour: u8,
        local_minute: u8,
        local_second: u8,
        utc_offset_s: i32,
        uptime_ms: u64,
    },
    AppInfo {
        version: String,
        api: u32,
        api_minor: u32,
        dark: bool,
        professional: bool,
        animations: bool,
        os: String,
    },
    HttpResponse {
        status: u16,
        headers: BTreeMap<String, String>,
        body: String,
        truncated: bool,
    },
    Theme(ThemeSnapshot),
    EditorState(Box<EditorSnapshot>),
    Graph {
        nodes: Vec<GraphNode>,
        edges: Vec<[usize; 2]>,
    },
    Tags(BTreeMap<String, Vec<PathBuf>>),
    SearchHits(Vec<SearchHitEntry>),
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GraphNode {
    pub path: PathBuf,
    pub title: String,
    pub tags: Vec<String>,
    pub headings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SearchHitEntry {
    pub path: PathBuf,
    pub title: String,
    pub line: u32,
    pub snippet: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NoteEntry {
    pub path: PathBuf,
    pub title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostError {
    BadRequest = -1,
    Denied = -2,
    Unavailable = -3,
    NotFound = -4,
    TooLarge = -5,
}

impl HostError {
    pub fn code(self) -> i32 {
        self as i32
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Reply {
    pub decorations: Vec<Decorations>,
    pub edits: Vec<Edit>,
    pub insert: Option<String>,
    pub create: Option<Create>,
    pub open: Option<Open>,
    pub toast: Option<String>,
    pub panel: Option<Panel>,
    pub pane: Option<PaneReply>,
    pub settings: Option<Vec<SettingControl>>,
    pub http_requests: Vec<AsyncHttpRequest>,
    pub theme_overrides: Option<ThemeOverridePatch>,
    pub editor_style: Option<EditorStylePatch>,
    pub register_fonts: Vec<FontReg>,
    pub register_textures: Vec<TextureReg>,
    pub scroll_to: Option<ScrollTarget>,
    pub set_selection: Option<Span>,
    pub set_tick_hz: Option<u32>,
    pub idle_threshold_ms: Option<u64>,
    pub draw_layers: Vec<super::draw::LayerPatch>,
    pub status_items: Option<Vec<super::draw::StatusItem>>,
    pub toolbar_buttons: Option<Vec<super::draw::ToolbarButton>>,
    pub context_menu: Option<Vec<super::draw::ContextMenuItem>>,
    pub huds: Vec<super::draw::HudWidget>,
    pub shaders: Vec<super::gpu::ShaderOp>,
    pub invalidate_decorations: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ScrollTarget {
    pub line: Option<u32>,
    pub offset: Option<f32>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TintScopeSpec {
    #[default]
    All,
    Ui,
    Editor,
    Accent,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ThemeTint {
    pub color: String,
    pub strength: f32,
    #[serde(default)]
    pub scope: TintScopeSpec,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ThemeOverridePatch {
    pub clear: bool,
    pub tokens: BTreeMap<String, String>,
    pub tint: Option<ThemeTint>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct EditorStylePatch {
    pub clear: bool,
    pub font_family: Option<String>,
    pub font_size_delta: Option<f32>,
    pub line_height_scale: Option<f32>,
    pub column_max_width: Option<f32>,
    pub center_caret_y: Option<f32>,
    pub hide_chrome: Option<bool>,
    pub glyph_substitutions: Option<Vec<[String; 2]>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FontReg {
    pub id: String,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub bytes_b64: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TexFilter {
    #[default]
    Linear,
    Nearest,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TexWrap {
    #[default]
    Clamp,
    Repeat,
    MirroredRepeat,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TextureSource {
    File {
        path: String,
    },
    Rgba8 {
        width: u32,
        height: u32,
        data_b64: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TextureReg {
    pub id: String,
    #[serde(flatten)]
    pub source: TextureSource,
    #[serde(default)]
    pub filter: TexFilter,
    #[serde(default)]
    pub wrap: TexWrap,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SettingControl {
    pub group: String,
    pub label: String,
    pub cmd: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(flatten)]
    pub kind: SettingKind,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SettingKind {
    Toggle {
        checked: bool,
    },
    Slider {
        value: f32,
        min: f32,
        max: f32,
        #[serde(default)]
        step: Option<f32>,
        #[serde(default)]
        suffix: Option<String>,
    },
    Select {
        value: String,
        options: Vec<String>,
    },
    Text {
        value: String,
        #[serde(default)]
        placeholder: Option<String>,
    },
    Color {
        value: String,
    },
    Button {
        text: String,
    },
    Label {
        text: String,
    },
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PaneReply {
    pub id: String,
    #[serde(flatten)]
    pub panel: Panel,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Decorations {
    pub key: u64,
    pub decos: Vec<DecoSpan>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct DecoSpan {
    pub range: Span,
    #[serde(default)]
    pub style: Style,
    #[serde(default)]
    pub fg: Option<String>,
    #[serde(default)]
    pub bg: Option<String>,
    #[serde(default)]
    pub underline_color: Option<String>,
    #[serde(default)]
    pub border_color: Option<String>,
    #[serde(default)]
    pub glow_color: Option<String>,
    #[serde(default)]
    pub glow_radius: Option<f32>,
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub strikethrough: bool,
    #[serde(default)]
    pub inline_before: Option<InlineTagSpec>,
    #[serde(default)]
    pub inline_after: Option<InlineTagSpec>,
    #[serde(default)]
    pub glyph_replace: Option<String>,
    #[serde(default)]
    pub surfaces: Option<Vec<Surface>>,
    #[serde(default)]
    pub tooltip: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct InlineTagSpec {
    pub text: String,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub bg: Option<String>,
    #[serde(default)]
    pub cmd: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    Squiggle,
    Underline,
    Highlight,
    #[default]
    Custom,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Edit {
    pub path: String,
    pub version: u64,
    pub range: Span,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Create {
    pub dir: String,
    pub name: String,
    #[serde(default)]
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Open {
    pub path: String,
    pub line: Option<u32>,
}

fn default_cam_yaw() -> f32 {
    0.45
}

fn default_cam_pitch() -> f32 {
    0.52
}

fn default_cam_dist() -> f32 {
    6.2
}

fn default_cam_fov() -> f32 {
    48.0
}

fn default_cam_min_dist() -> f32 {
    1.2
}

fn default_cam_max_dist() -> f32 {
    24.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Camera3DSpec {
    #[serde(default = "default_cam_yaw")]
    pub yaw: f32,
    #[serde(default = "default_cam_pitch")]
    pub pitch: f32,
    #[serde(default = "default_cam_dist")]
    pub distance: f32,
    #[serde(default)]
    pub target: [f32; 3],
    #[serde(default = "default_cam_fov")]
    pub fov_deg: f32,
    #[serde(default = "default_cam_min_dist")]
    pub min_distance: f32,
    #[serde(default = "default_cam_max_dist")]
    pub max_distance: f32,
    #[serde(default)]
    pub reset_seq: u64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Panel {
    pub title: String,
    #[serde(default)]
    pub rows: Vec<Row>,
    #[serde(default)]
    pub cols: usize,
    #[serde(default)]
    pub cells: Vec<Cell>,
    #[serde(default)]
    pub widgets: Vec<super::draw::UiWidget>,
    #[serde(default)]
    pub canvas: Option<String>,
    #[serde(default)]
    pub camera_3d: Option<Camera3DSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Cell {
    #[serde(default)]
    pub text: String,
    pub fg: Option<String>,
    pub bg: Option<String>,
    pub mark: Option<Mark>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    Dot,
    Ring,
    Frame,
}

pub fn color(s: &str) -> Option<[u8; 3]> {
    let hex = s.strip_prefix('#').filter(|h| h.len() == 6)?;
    let at = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
    Some([at(0)?, at(2)?, at(4)?])
}

pub fn color_rgba(s: &str) -> Option<[u8; 4]> {
    let hex = s.strip_prefix('#')?;
    if !matches!(hex.len(), 6 | 8) {
        return None;
    }
    let at = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
    let a = if hex.len() == 8 { at(6)? } else { 255 };
    Some([at(0)?, at(2)?, at(4)?, a])
}

pub fn b64_decode(s: &str) -> Result<Vec<u8>, String> {
    let bytes: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !bytes.len().is_multiple_of(4) {
        return Err("base64 length must be a multiple of 4".to_string());
    }
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    let val = |b: u8| -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    for (ci, chunk) in bytes.as_chunks::<4>().0.iter().enumerate() {
        let last = ci + 1 == bytes.len() / 4;
        let pad = chunk.iter().rev().take_while(|&&b| b == b'=').count();
        if pad > 2 || (pad > 0 && !last) {
            return Err("invalid base64 padding".to_string());
        }
        let a = val(chunk[0]).ok_or_else(|| "invalid base64 character".to_string())?;
        let b = val(chunk[1]).ok_or_else(|| "invalid base64 character".to_string())?;
        let c = if pad >= 2 {
            0
        } else {
            val(chunk[2]).ok_or_else(|| "invalid base64 character".to_string())?
        };
        let d = if pad >= 1 {
            0
        } else {
            val(chunk[3]).ok_or_else(|| "invalid base64 character".to_string())?
        };
        let n = (u32::from(a) << 18) | (u32::from(b) << 12) | (u32::from(c) << 6) | u32::from(d);
        out.push((n >> 16) as u8);
        if pad < 2 {
            out.push((n >> 8) as u8);
        }
        if pad < 1 {
            out.push(n as u8);
        }
    }
    Ok(out)
}

pub fn b64_encode(bytes: &[u8]) -> String {
    const TBL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        out.push(TBL[((n >> 18) & 0x3f) as usize] as char);
        out.push(TBL[((n >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TBL[((n >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TBL[(n & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

impl Panel {
    fn check(&self, pane: bool) -> Result<(), String> {
        if self.rows.len() > MAX_ROWS {
            return Err(format!(
                "panel has {} rows, the limit is {MAX_ROWS}",
                self.rows.len()
            ));
        }
        if self.title.chars().count() > MAX_TITLE {
            return Err(format!("panel title is over {MAX_TITLE} characters"));
        }
        if self
            .rows
            .iter()
            .any(|r| r.text.chars().count() > MAX_ROW_TEXT)
        {
            return Err(format!("a panel row is over {MAX_ROW_TEXT} characters"));
        }
        if !self.widgets.is_empty() {
            let mut count = 0usize;
            super::draw::check_widgets(&self.widgets, 1, &mut count)?;
        }
        if self.canvas.is_some() && !pane {
            return Err("panel canvas is shown only in a pane".to_string());
        }
        if let Some(c) = &self.canvas {
            if c.is_empty() || c.len() > 64 {
                return Err("panel canvas id must be 1..=64 chars".to_string());
            }
        }
        if self.cells.is_empty() && self.cols == 0 {
            return Ok(());
        }
        if !pane {
            return Err("grid cells are shown only in a pane".to_string());
        }
        if !(1..=MAX_COLS).contains(&self.cols) {
            return Err(format!("grid cols must be 1 to {MAX_COLS}"));
        }
        if self.cells.len() > MAX_CELLS {
            return Err(format!(
                "grid has {} cells, the limit is {MAX_CELLS}",
                self.cells.len()
            ));
        }
        for c in &self.cells {
            if c.text.chars().count() > MAX_CELL_TEXT {
                return Err(format!("a grid cell is over {MAX_CELL_TEXT} characters"));
            }
            if let Some(bad) = [&c.fg, &c.bg]
                .into_iter()
                .flatten()
                .find(|s| color(s).is_none())
            {
                return Err(format!("colour {bad:?} is not #rrggbb"));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Row {
    pub text: String,
    pub path: Option<String>,
    pub cmd: Option<String>,
}

pub fn decode_reply(bytes: &[u8], event: &Event) -> Result<Reply, String> {
    if bytes.len() > MAX_MSG {
        return Err(format!(
            "reply of {} bytes is over the 1 MB limit",
            bytes.len()
        ));
    }
    let reply: Reply = serde_json::from_slice(bytes).map_err(|e| format!("bad reply: {e}"))?;
    reply.check(event)?;
    Ok(reply)
}

pub fn decode_req(bytes: &[u8]) -> Result<HostReq, HostError> {
    if bytes.len() > MAX_MSG {
        return Err(HostError::TooLarge);
    }
    serde_json::from_slice(bytes).map_err(|_| HostError::BadRequest)
}

impl Reply {
    pub fn check(&self, event: &Event) -> Result<(), String> {
        if let Some(t) = &self.toast {
            if t.chars().count() > MAX_TOAST {
                return Err(format!("toast is over {MAX_TOAST} characters"));
            }
        }
        if let Some(p) = &self.panel {
            p.check(false)?;
        }
        if let Some(p) = &self.pane {
            p.panel.check(true)?;
        }
        if self.edits.len() > MAX_EDITS {
            return Err(format!(
                "{} edits, the limit is {MAX_EDITS}",
                self.edits.len()
            ));
        }
        if let Some(e) = self.edits.iter().find(|e| e.range[0] > e.range[1]) {
            return Err(format!(
                "edit range {}..{} is reversed",
                e.range[0], e.range[1]
            ));
        }
        if self.http_requests.len() > MAX_HTTP_REQS {
            return Err(format!(
                "{} http_requests, the limit is {MAX_HTTP_REQS}",
                self.http_requests.len()
            ));
        }
        for r in &self.http_requests {
            if r.id.is_empty() || r.id.len() > 64 {
                return Err("http_request id must be 1..=64 characters".to_string());
            }
            if r.req.headers.len() > 16 {
                return Err("http_request headers exceed limit of 16".to_string());
            }
            if r.req.body.as_ref().is_some_and(|b| b.len() > (256 << 10)) {
                return Err("http_request body exceeds 256 KB limit".to_string());
            }
        }
        if let Some(patch) = &self.theme_overrides {
            if patch.tokens.len() > MAX_THEME_TOKENS {
                return Err(format!(
                    "theme_overrides has {} tokens, limit is {MAX_THEME_TOKENS}",
                    patch.tokens.len()
                ));
            }
            for (k, v) in &patch.tokens {
                if k.is_empty() || color_rgba(v).is_none() {
                    return Err(format!("invalid theme override {k:?} = {v:?}"));
                }
            }
            if let Some(t) = &patch.tint {
                if color_rgba(&t.color).is_none() || !t.strength.is_finite() {
                    return Err("invalid theme tint".to_string());
                }
            }
        }
        if let Some(es) = &self.editor_style {
            for v in [
                es.font_size_delta,
                es.line_height_scale,
                es.column_max_width,
                es.center_caret_y,
            ]
            .into_iter()
            .flatten()
            {
                if !v.is_finite() {
                    return Err("non-finite float in editor_style".to_string());
                }
            }
        }
        if self.register_fonts.len() > 8 {
            return Err("too many register_fonts in one reply".to_string());
        }
        for f in &self.register_fonts {
            if !iron_sheets_core::plugins::valid_id(&f.id) {
                return Err(format!("invalid font id {:?}", f.id));
            }
            match (&f.file, &f.bytes_b64) {
                (Some(path), None) => {
                    if !iron_sheets_core::plugins::valid_rel_asset_path(path) {
                        return Err(format!("invalid font path {path:?}"));
                    }
                }
                (None, Some(b64)) => {
                    if b64.len() > MAX_FONT_BYTES * 2 {
                        return Err("font base64 exceeds limit".to_string());
                    }
                }
                _ => {
                    return Err(
                        "font registration needs exactly one of file or bytes_b64".to_string()
                    );
                }
            }
        }
        if self.register_textures.len() > 16 {
            return Err("too many register_textures in one reply".to_string());
        }
        for t in &self.register_textures {
            if !iron_sheets_core::plugins::valid_id(&t.id) {
                return Err(format!("invalid texture id {:?}", t.id));
            }
            match &t.source {
                TextureSource::File { path } => {
                    if !iron_sheets_core::plugins::valid_rel_asset_path(path) {
                        return Err(format!("invalid texture path {path:?}"));
                    }
                }
                TextureSource::Rgba8 {
                    width,
                    height,
                    data_b64,
                } => {
                    if !(1..=MAX_TEX_DIM).contains(width) || !(1..=MAX_TEX_DIM).contains(height) {
                        return Err("texture dimensions must be 1..=2048".to_string());
                    }
                    let want = (*width as usize) * (*height as usize) * 4;
                    if want > MAX_TEX_BYTES || data_b64.len() > want * 2 + 16 {
                        return Err("texture exceeds 16 MB RGBA8 limit".to_string());
                    }
                }
            }
        }
        if let Some(settings) = &self.settings {
            if settings.len() > MAX_SETTINGS {
                return Err(format!(
                    "{} settings controls, the limit is {MAX_SETTINGS}",
                    settings.len()
                ));
            }
            for s in settings {
                match &s.kind {
                    SettingKind::Slider {
                        value,
                        min,
                        max,
                        step,
                        ..
                    } => {
                        if !value.is_finite()
                            || !min.is_finite()
                            || !max.is_finite()
                            || *min >= *max
                            || step.is_some_and(|st| !st.is_finite() || st <= 0.0)
                        {
                            return Err(format!("invalid slider bounds in setting {:?}", s.label));
                        }
                    }
                    SettingKind::Select { options, .. } => {
                        if options.len() > MAX_SELECT_OPTIONS {
                            return Err(format!(
                                "setting {:?} has more than {MAX_SELECT_OPTIONS} options",
                                s.label
                            ));
                        }
                    }
                    SettingKind::Color { value } if color_rgba(value).is_none() => {
                        return Err(format!(
                            "setting {:?} color {value:?} is not #rrggbb or #rrggbbaa",
                            s.label
                        ));
                    }
                    _ => {}
                }
            }
        }
        if let Some(st) = &self.scroll_to {
            if st.offset.is_some_and(|o| !o.is_finite() || o < 0.0) {
                return Err("scroll_to offset must be finite and non-negative".to_string());
            }
        }
        if let Some([a, b]) = self.set_selection {
            if a > b {
                return Err("set_selection range is reversed".to_string());
            }
        }
        if let Some(hz) = self.set_tick_hz {
            if hz > iron_sheets_core::plugins::MAX_TICK_HZ {
                return Err(format!(
                    "set_tick_hz {hz} exceeds max {}",
                    iron_sheets_core::plugins::MAX_TICK_HZ
                ));
            }
        }
        let items: &[DecoItem] = match event {
            Event::Decorate { items } => items,
            _ => &[],
        };
        if self.decorations.len() > items.len() {
            return Err("decorations for paragraphs that were not asked for".to_string());
        }
        let total: usize = self.decorations.iter().map(|d| d.decos.len()).sum();
        if total > MAX_DECOS {
            return Err(format!("{total} decorations, the limit is {MAX_DECOS}"));
        }
        for (i, d) in self.decorations.iter().enumerate() {
            if self.decorations[..i].iter().any(|e| e.key == d.key) {
                return Err(format!("decorations for key {} twice", d.key));
            }
            let item = items
                .iter()
                .find(|i| i.key == d.key)
                .ok_or_else(|| format!("decorations for unknown key {}", d.key))?;
            check_spans(&item.text, d.decos.iter().map(|s| s.range))?;
            for s in &d.decos {
                for c in [
                    &s.fg,
                    &s.bg,
                    &s.underline_color,
                    &s.border_color,
                    &s.glow_color,
                ]
                .into_iter()
                .flatten()
                {
                    if color_rgba(c).is_none() {
                        return Err(format!("invalid decoration colour {c:?}"));
                    }
                }
                if s.glow_radius
                    .is_some_and(|r| !r.is_finite() || !(0.0..=32.0).contains(&r))
                {
                    return Err("glow_radius must be in 0..=32".to_string());
                }
                if s.glyph_replace
                    .as_ref()
                    .is_some_and(|g| g.chars().count() > 64)
                {
                    return Err("glyph_replace exceeds 64 characters".to_string());
                }
                if s.tooltip
                    .as_ref()
                    .is_some_and(|t| t.chars().count() > MAX_TOAST)
                {
                    return Err(format!("tooltip exceeds {MAX_TOAST} characters"));
                }
                for tag in [&s.inline_before, &s.inline_after].into_iter().flatten() {
                    if tag.text.chars().count() > 64 {
                        return Err("inline tag text exceeds 64 characters".to_string());
                    }
                    for c in [&tag.color, &tag.bg].into_iter().flatten() {
                        if color_rgba(c).is_none() {
                            return Err(format!("invalid inline tag colour {c:?}"));
                        }
                    }
                }
            }
        }
        if !self.draw_layers.is_empty() {
            super::draw::check_draw_layers(&self.draw_layers)?;
        }
        if let Some(items) = &self.status_items {
            super::draw::check_status_items(items)?;
        }
        if let Some(btns) = &self.toolbar_buttons {
            super::draw::check_toolbar_buttons(btns)?;
        }
        if let Some(items) = &self.context_menu {
            super::draw::check_context_menu(items)?;
        }
        if !self.huds.is_empty() {
            super::draw::check_huds(&self.huds)?;
        }
        if !self.shaders.is_empty() {
            super::gpu::check_shader_ops(&self.shaders)?;
        }
        Ok(())
    }
}

pub fn check_spans(text: &str, spans: impl IntoIterator<Item = Span>) -> Result<(), String> {
    let mut end = 0;
    for [a, b] in spans {
        if a < end
            || a >= b
            || b > text.len()
            || !text.is_char_boundary(a)
            || !text.is_char_boundary(b)
        {
            return Err(format!(
                "range {a}..{b} is not a sorted, disjoint, non-empty range on char boundaries of a {} byte text",
                text.len()
            ));
        }
        end = b;
    }
    Ok(())
}

pub fn resolve(roots: &[PathBuf], path: &str) -> Option<PathBuf> {
    let p = Path::new(path);
    let dots = |c: Component| match c {
        Component::Normal(n) => n.to_string_lossy().trim_end_matches([' ', '.']).is_empty(),
        _ => false,
    };
    if path.is_empty() || p.components().any(|c| c == Component::ParentDir || dots(c)) {
        return None;
    }
    roots.iter().find_map(|root| {
        let root = std::path::absolute(root).ok()?;
        let full = std::path::absolute(root.join(p)).ok()?;
        full.starts_with(&root).then_some(full)
    })
}

pub fn plain_name(name: &str) -> bool {
    let mut c = Path::new(name).components();
    matches!((c.next(), c.next()), (Some(Component::Normal(n)), None) if n.to_str() == Some(name))
        && !name.contains(['/', '\\', ':', '\0'])
        && !name.ends_with([' ', '.'])
        && !name.chars().any(char::is_control)
        && !reserved(name)
}

fn reserved(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end()
        .to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deco_event() -> Event {
        Event::Decorate {
            items: vec![
                DecoItem {
                    key: 1,
                    text: "über alles".into(),
                    skip: vec![],
                },
                DecoItem {
                    key: 2,
                    text: "plain text".into(),
                    skip: vec![[0, 2]],
                },
            ],
        }
    }

    #[test]
    fn surface_fields_in_events_and_replies() {
        let start = Event::Start {
            roots: vec![],
            api: 1,
            api_minor: API_MINOR,
        };
        assert_eq!(
            serde_json::to_string(&start).unwrap(),
            r#"{"type":"start","roots":[],"api":1,"api_minor":2}"#
        );
        let menu = Event::ContextMenu {
            item: "x".into(),
            path: None,
            selection: None,
            text: Some("w".into()),
            surface: Surface::Preview,
        };
        assert!(
            serde_json::to_string(&menu)
                .unwrap()
                .ends_with(r#""text":"w","surface":"preview"}"#)
        );
        let snap: EditorSnapshot = serde_json::from_str(
            &serde_json::to_string(&EditorSnapshot {
                surface: Surface::Live,
                surfaces: vec![SurfaceSnapshot {
                    surface: Surface::Preview,
                    ..SurfaceSnapshot::default()
                }],
                ..EditorSnapshot::default()
            })
            .unwrap(),
        )
        .unwrap();
        assert_eq!(snap.surface, Surface::Live);
        assert_eq!(snap.surfaces[0].surface, Surface::Preview);
        let ev = deco_event();
        let r = decode_reply(
            br#"{"decorations":[{"key":1,"decos":[{"range":[0,2],"surfaces":["preview"],"tooltip":"t"}]}]}"#,
            &ev,
        )
        .unwrap();
        assert_eq!(
            r.decorations[0].decos[0].surfaces,
            Some(vec![Surface::Preview])
        );
        let long = format!(
            r#"{{"decorations":[{{"key":1,"decos":[{{"range":[0,2],"tooltip":"{}"}}]}}]}}"#,
            "x".repeat(MAX_TOAST + 1)
        );
        assert!(decode_reply(long.as_bytes(), &ev).is_err());
        let later = decode_reply(
            br#"{"decorations":[{"key":1,"decos":[{"range":[0,2],"surfaces":["print"]}]}]}"#,
            &ev,
        )
        .expect("an unknown surface keeps the reply");
        assert_eq!(
            later.decorations[0].decos[0].surfaces,
            Some(vec![Surface::Unknown])
        );
    }

    #[test]
    fn context_menu_targets_pick_surfaces() {
        use super::super::draw::{ContextMenuItem, check_context_menu};
        let item = |t: &str| ContextMenuItem {
            id: "i".into(),
            label: "I".into(),
            target: t.into(),
            cmd: "c".into(),
            ..ContextMenuItem::default()
        };
        let on = |t: &str| {
            [Surface::Source, Surface::Live, Surface::Preview].map(|s| item(t).shown_on(s))
        };
        assert_eq!(on(""), [true, true, false]);
        assert_eq!(on("editor"), [true, true, false]);
        assert_eq!(on("all"), [true, true, true]);
        assert_eq!(on("preview"), [false, false, true]);
        assert_eq!(on("live"), [false, true, false]);
        assert!(check_context_menu(&[item("preview"), item("source")]).is_ok());
        assert!(check_context_menu(&[item("print")]).is_err());
    }

    #[test]
    fn event_json_shape() {
        let e = Event::Command {
            cmd: "count".into(),
            arg: String::new(),
            active: Some(Active {
                path: "a.md".into(),
                version: 3,
                sel: [1, 2],
            }),
        };
        assert_eq!(
            serde_json::to_string(&e).unwrap(),
            r#"{"type":"command","cmd":"count","arg":"","active":{"path":"a.md","version":3,"sel":[1,2]}}"#
        );
        assert_eq!(
            serde_json::to_string(&Answer::Text("x".into())).unwrap(),
            r#""x""#
        );
        assert_eq!(serde_json::to_string(&Answer::Done).unwrap(), "null");
    }

    #[test]
    fn reply_decodes_all_fields_and_ignores_unknown() {
        let json = r#"{"future":1,"decorations":[{"key":1,"decos":[{"range":[0,2],"style":"squiggle"},{"range":[2,5],"style":"highlight"}]}],
            "edits":[{"path":"a.md","version":2,"range":[1,1],"text":"x"}],"insert":"i","create":{"dir":"d","name":"n"},
            "open":{"path":"a.md","line":4},"toast":"hi","panel":{"title":"T","rows":[{"text":"r","path":"a.md"},{"text":"c","cmd":"count"}]},
            "invalidate_decorations":true}"#;
        let r = decode_reply(json.as_bytes(), &deco_event()).unwrap();
        assert_eq!(r.decorations[0].decos[1].style, Style::Highlight);
        assert_eq!(r.create.as_ref().unwrap().text, "");
        assert_eq!(r.open.as_ref().unwrap().line, Some(4));
        assert_eq!(
            r.panel.as_ref().unwrap().rows[1].cmd.as_deref(),
            Some("count")
        );
        assert!(r.invalidate_decorations);
        assert_eq!(
            decode_reply(b"{}", &deco_event()).unwrap(),
            Reply::default()
        );
    }

    #[test]
    fn reply_checks() {
        let bad = [
            r#"{"decorations":[{"key":1,"decos":[{"range":[0,1],"style":"squiggle"}]}]}"#,
            r#"{"decorations":[{"key":2,"decos":[{"range":[0,11],"style":"squiggle"}]}]}"#,
            r#"{"decorations":[{"key":2,"decos":[{"range":[3,3],"style":"squiggle"}]}]}"#,
            r#"{"decorations":[{"key":2,"decos":[{"range":[0,4],"style":"squiggle"},{"range":[3,5],"style":"squiggle"}]}]}"#,
            r#"{"decorations":[{"key":2,"decos":[{"range":[5,6],"style":"squiggle"},{"range":[0,1],"style":"squiggle"}]}]}"#,
            r#"{"decorations":[{"key":9,"decos":[]}]}"#,
            r#"{"decorations":[{"key":1,"decos":[]},{"key":1,"decos":[]},{"key":1,"decos":[]}]}"#,
            r#"{"decorations":[{"key":2,"decos":[{"range":[0,4],"style":"squiggle"}]},{"key":2,"decos":[{"range":[2,6],"style":"squiggle"}]}]}"#,
            r#"{"decorations":[{"key":2,"decos":[{"range":[0,1],"style":"blink"}]}]}"#,
            r#"{"edits":[{"path":"a","version":1,"range":[2,1],"text":""}]}"#,
            r#"{"toast":1}"#,
            "{",
        ];
        for json in bad {
            assert!(
                decode_reply(json.as_bytes(), &deco_event()).is_err(),
                "{json}"
            );
        }
        let ok = r#"{"decorations":[{"key":1,"decos":[{"range":[0,2],"style":"underline"},{"range":[2,6],"style":"squiggle"}]}]}"#;
        assert!(decode_reply(ok.as_bytes(), &deco_event()).is_ok());
        assert!(decode_reply(ok.as_bytes(), &Event::IndexChanged { generation: 1 }).is_err());
    }

    #[test]
    fn caps_are_failures_not_truncation() {
        let ev = Event::PanelRow { row: 0, pane: None };
        let toast = |n: usize| format!(r#"{{"toast":"{}"}}"#, "ä".repeat(n));
        assert!(decode_reply(toast(MAX_TOAST).as_bytes(), &ev).is_ok());
        assert!(decode_reply(toast(MAX_TOAST + 1).as_bytes(), &ev).is_err());
        let rows = |n: usize| {
            let rows = vec![r#"{"text":""}"#; n].join(",");
            format!(r#"{{"panel":{{"title":"t","rows":[{rows}]}}}}"#)
        };
        assert!(decode_reply(rows(MAX_ROWS).as_bytes(), &ev).is_ok());
        assert!(decode_reply(rows(MAX_ROWS + 1).as_bytes(), &ev).is_err());
        let text = "x".repeat(MAX_DECOS + 1);
        let big = Event::Decorate {
            items: vec![DecoItem {
                key: 7,
                text,
                skip: vec![],
            }],
        };
        let decos = |n: usize| {
            let d: Vec<String> = (0..n)
                .map(|i| format!(r#"{{"range":[{i},{}],"style":"squiggle"}}"#, i + 1))
                .collect();
            format!(
                r#"{{"decorations":[{{"key":7,"decos":[{}]}}]}}"#,
                d.join(",")
            )
        };
        assert!(decode_reply(decos(MAX_DECOS).as_bytes(), &big).is_ok());
        assert!(decode_reply(decos(MAX_DECOS + 1).as_bytes(), &big).is_err());
        let panel = |title: usize, row: usize| {
            format!(
                r#"{{"panel":{{"title":"{}","rows":[{{"text":"{}"}}]}}}}"#,
                "ä".repeat(title),
                "ä".repeat(row)
            )
        };
        assert!(decode_reply(panel(MAX_TITLE, MAX_ROW_TEXT).as_bytes(), &ev).is_ok());
        assert!(decode_reply(panel(MAX_TITLE + 1, 1).as_bytes(), &ev).is_err());
        assert!(decode_reply(panel(1, MAX_ROW_TEXT + 1).as_bytes(), &ev).is_err());
        let edits = |n: usize| {
            let e = vec![r#"{"path":"a.md","version":1,"range":[0,0],"text":""}"#; n].join(",");
            format!(r#"{{"edits":[{e}]}}"#)
        };
        assert!(decode_reply(edits(MAX_EDITS).as_bytes(), &ev).is_ok());
        assert!(decode_reply(edits(MAX_EDITS + 1).as_bytes(), &ev).is_err());
        let pad = format!(r#"{{"insert":"{}"}}"#, "x".repeat(MAX_MSG));
        assert!(decode_reply(pad.as_bytes(), &ev).is_err());
    }

    #[test]
    fn pane_grids_are_checked_and_old_event_shapes_stay() {
        let json = |e: &Event| serde_json::to_string(e).unwrap();
        assert_eq!(
            json(&Event::PanelRow { row: 0, pane: None }),
            r#"{"type":"panel_row","row":0}"#
        );
        assert_eq!(
            json(&Event::PanelRow {
                row: 1,
                pane: Some("b".into())
            }),
            r#"{"type":"panel_row","row":1,"pane":"b"}"#
        );
        assert_eq!(
            json(&Event::PanelCell {
                cell: 12,
                pane: "board".into()
            }),
            r#"{"type":"panel_cell","cell":12,"pane":"board"}"#
        );
        assert_eq!(
            json(&Event::PaneOpen {
                pane: "board".into(),
                active: None
            }),
            r#"{"type":"pane_open","pane":"board","active":null}"#
        );
        assert_eq!(
            serde_json::to_string(&Answer::Live {
                text: "x".into(),
                version: Some(3)
            })
            .unwrap(),
            r#"{"text":"x","version":3}"#
        );
        let ev = Event::PanelRow { row: 0, pane: None };
        let grid = |cols: usize, cells: &str| {
            format!(
                r#"{{"pane":{{"id":"b","title":"t","cols":{cols},"cells":[{cells}],"rows":[{{"text":"New"}}]}}}}"#
            )
        };
        let ok = grid(
            8,
            r##"{"text":"♞","fg":"#000000","bg":"#B58863","mark":"dot"},{},{"mark":"ring"},{"mark":"frame"}"##,
        );
        let r = decode_reply(ok.as_bytes(), &ev).unwrap();
        let p = r.pane.unwrap();
        assert_eq!(
            (p.id.as_str(), p.panel.cols, p.panel.cells.len()),
            ("b", 8, 4)
        );
        assert_eq!(p.panel.cells[0].mark, Some(Mark::Dot));
        assert_eq!(color("#B58863"), Some([0xb5, 0x88, 0x63]));
        let many = vec!["{}"; MAX_CELLS].join(",");
        assert!(decode_reply(grid(8, &many).as_bytes(), &ev).is_ok());
        let too_many = vec!["{}"; MAX_CELLS + 1].join(",");
        for bad in [
            grid(0, "{}"),
            grid(MAX_COLS + 1, "{}"),
            grid(8, r##"{"bg":"#zz0000"}"##),
            grid(8, r#"{"fg":"red"}"#),
            grid(8, r##"{"bg":"#fff"}"##),
            grid(8, r#"{"text":"123456789"}"#),
            grid(8, r#"{"mark":"blink"}"#),
            grid(8, &too_many),
            r#"{"panel":{"title":"t","cols":8,"cells":[{}]}}"#.to_string(),
            r#"{"pane":{"title":"t"}}"#.to_string(),
        ] {
            assert!(decode_reply(bad.as_bytes(), &ev).is_err(), "{bad:.80}");
        }
        assert!(
            decode_reply(br#"{"panel":{"title":"no rows"}}"#, &ev).is_ok(),
            "rows may be left out"
        );
    }

    #[test]
    fn host_requests_decode() {
        assert_eq!(
            decode_req(br#"{"type":"list_notes"}"#),
            Ok(HostReq::ListNotes { under: None })
        );
        assert_eq!(
            decode_req(br#"{"type":"read_note","path":"a.md"}"#),
            Ok(HostReq::ReadNote {
                path: "a.md".into(),
                live: false
            })
        );
        assert_eq!(
            decode_req(br#"{"type":"read_note","path":"a.md","live":true}"#),
            Ok(HostReq::ReadNote {
                path: "a.md".into(),
                live: true
            })
        );
        assert_eq!(
            decode_req(br#"{"type":"exec"}"#),
            Err(HostError::BadRequest)
        );
        assert_eq!(
            decode_req(&vec![b' '; MAX_MSG + 1]),
            Err(HostError::TooLarge)
        );
        assert_eq!(
            HostReq::ReadNote {
                path: String::new(),
                live: true
            }
            .answer_cap(),
            MAX_NOTE
        );
    }

    #[test]
    fn paths_stay_inside_roots() {
        let t = tempfile::tempdir().unwrap();
        let a = t.path().join("a");
        let b = t.path().join("b");
        let roots = [a.clone(), b.clone()];
        assert_eq!(resolve(&roots, "n.md"), Some(a.join("n.md")));
        assert_eq!(resolve(&roots, "x/./n.md"), Some(a.join("x").join("n.md")));
        let inside_b = b.join("n.md");
        assert_eq!(resolve(&roots, inside_b.to_str().unwrap()), Some(inside_b));
        let outside = t.path().join("c").join("n.md");
        for bad in [
            "",
            "../n.md",
            "x/../../n.md",
            ".. /n.md",
            "x/.../n.md",
            outside.to_str().unwrap(),
        ] {
            assert_eq!(resolve(&roots, bad), None, "{bad}");
        }
        assert_eq!(resolve(&[], "n.md"), None);
    }

    #[test]
    fn path_escapes_never_leave_the_roots() {
        let t = tempfile::tempdir().unwrap();
        let a = t.path().join("a");
        let roots = [a.clone()];
        let outside = t.path().join("b").join("n.md");
        let table = [
            "..",
            "../n.md",
            "x/../../n.md",
            "x/..",
            ".. /n.md",
            "../ /n.md",
            "x/.. ./n.md",
            "x/. ./n.md",
            "...",
            "/etc/passwd",
            "/",
            outside.to_str().unwrap(),
            "C:\\Windows\\win.ini",
            "C:n.md",
            "\\\\server\\share\\n.md",
            "\\\\?\\C:\\n.md",
            "\\n.md",
            "x\\..\\..\\n.md",
        ];
        for bad in table {
            let got = resolve(&roots, bad);
            assert!(
                got.as_ref().is_none_or(|p| p.starts_with(&a) && p != &a),
                "{bad}: {got:?}"
            );
        }
        for unix_bad in [
            "..",
            "../n.md",
            "x/..",
            ".. /n.md",
            "...",
            "/etc/passwd",
            "/",
        ] {
            assert_eq!(resolve(&roots, unix_bad), None, "{unix_bad}");
        }
    }

    #[test]
    fn plain_names_are_one_normal_component() {
        for ok in ["n.md", "Idea", ".hidden.md", "ä b.typ"] {
            assert!(plain_name(ok), "{ok}");
        }
        for bad in [
            "", ".", "..", "...", "a/b", "/abs", "a\\b", "C:n.md", "C:\\x", "\\\\s\\x", "n. ",
            "n.", "x/", "./x", "a\0b", "a\nb",
        ] {
            assert!(!plain_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn seeded_decode_loop_never_panics_and_keeps_caps() {
        let mut s: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next = move || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        let event = deco_event();
        let seeds: [&[u8]; 4] = [
            br#"{"decorations":[{"key":1,"decos":[{"range":[0,2],"style":"squiggle"},{"range":[2,6],"style":"underline"}]},{"key":2,"decos":[{"range":[0,5],"style":"highlight"}]}]}"#,
            br#"{"toast":"hello","panel":{"title":"t","rows":[{"text":"a","path":"x.md"},{"text":"b","cmd":"c"}]},"invalidate_decorations":true}"#,
            br#"{"edits":[{"path":"a.md","version":1,"range":[0,3],"text":"xyz"}],"open":{"path":"a.md","line":2}}"#,
            br#"{"type":"read_note","path":"a.md"}"#,
        ];
        let alphabet = b"{}[]:,\"0123456789-eE.abcdefghijklmnopqrstuvwxyz \\\xc3\xbc\xff";
        let mut accepted = 0;
        for i in 0..100_000 {
            let input: Vec<u8> = match i % 3 {
                0 => (0..next() % 200).map(|_| next() as u8).collect(),
                1 => {
                    let seed = seeds[(next() % 4) as usize];
                    seed[..(next() as usize % (seed.len() + 1))].to_vec()
                }
                _ => {
                    let mut v = seeds[(next() % 4) as usize].to_vec();
                    for _ in 0..=(next() % 4) {
                        let at = next() as usize % v.len();
                        v[at] = alphabet[next() as usize % alphabet.len()];
                    }
                    v
                }
            };
            let _ = decode_req(&input);
            if let Ok(r) = decode_reply(&input, &event) {
                accepted += 1;
                assert!(
                    r.toast
                        .as_ref()
                        .is_none_or(|t| t.chars().count() <= MAX_TOAST)
                );
                assert!(r.panel.as_ref().is_none_or(|p| p.rows.len() <= MAX_ROWS));
                for d in &r.decorations {
                    let Event::Decorate { items } = &event else {
                        unreachable!()
                    };
                    let text = &items.iter().find(|it| it.key == d.key).unwrap().text;
                    for s in &d.decos {
                        assert!(!text[s.range[0]..s.range[1]].is_empty());
                    }
                }
            }
        }
        assert!(accepted > 100, "{accepted}");
    }
}
