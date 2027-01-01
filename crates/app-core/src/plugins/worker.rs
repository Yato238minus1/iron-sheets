use super::abi::{
    self, Active, Answer, Create, DecoItem, DecoSpan, Decorations, EditorSnapshot,
    EditorStylePatch, Event, FontReg, GraphNode, HostError, HostReq, MAX_ASSET, MAX_FONT_BYTES,
    MAX_KV_KEYS, MAX_NOTE, MAX_STATE, MAX_TEX_BYTES, NoteEntry, Reply, SearchHitEntry,
    SettingControl, Span, Style, TexFilter, TexWrap, TextureReg, TextureSource, ThemeOverridePatch,
    ThemeSnapshot,
};
use super::draw::{
    ContextMenuItem, HudWidget, LayerPatch, LayerTarget, StatusItem, ToolbarButton, ToolbarLocation,
};
use super::gpu::{LoadedPass, MAX_BUFFER_BYTES_PER_PLUGIN, ReadyShaderOp, ShaderOp};
use super::host::{Failure, Host, Plugin};
use super::module::{GridCell, PanelModel, PanelRow};
use super::network::{
    HttpOutcome, MAX_ASYNC_TIMEOUT_MS, MAX_SYNC_TIMEOUT_MS, RateLimiter, execute_http,
};
use crate::modules::{Deco, DecoExtra, DecoStyle, InlineTag};
use crate::platform::Waker;
use chrono::Timelike;
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use iron_sheets_core::config::PluginGrant;
use iron_sheets_core::index::Index;
use iron_sheets_core::plugins::{API, Manifest, Permissions, discover, valid_rel_asset_path};
use iron_sheets_core::search::{SearchQuery, search_files};
use iron_sheets_core::textio::{BoundedLoadError, load_text_bounded};
use parking_lot::{Mutex, RwLock};
use rustc_hash::{FxHashMap, FxHashSet};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io::Read;
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

pub const DOC_DEBOUNCE: Duration = Duration::from_millis(300);
pub const INDEX_DEBOUNCE: Duration = Duration::from_secs(1);
pub const MAX_LOG_LINE: usize = 200;
pub const DECO_BATCH: usize = 256 << 10;
pub const DECO_ITEMS: usize = 64;

pub type Grants = BTreeMap<String, PluginGrant>;
pub type Listing = Vec<Result<Manifest, (PathBuf, String)>>;

pub fn granted(m: &Manifest, g: Option<&PluginGrant>) -> Option<Permissions> {
    let g = g?;
    let p = &m.permissions;
    let domains_ok = !p.network
        || p.network_domains.iter().all(|d| {
            g.network_domains
                .iter()
                .any(|gd| gd.eq_ignore_ascii_case(d))
        });
    (g.read >= p.read
        && g.write >= p.write
        && g.visual >= p.visual
        && g.theme >= p.theme
        && g.input >= p.input
        && g.network >= p.network
        && domains_ok)
        .then(|| p.clone())
}

pub fn runnable(m: &Manifest, g: Option<&PluginGrant>) -> bool {
    granted(m, g).is_some() && g.is_some_and(|g| g.enabled)
}

pub enum Job {
    Grants(Grants),
    Reload,
    Roots(Vec<PathBuf>),
    Command {
        plugin: String,
        cmd: String,
        arg: String,
        active: Option<Active>,
    },
    Retry(String),
    Uninstall {
        dir: PathBuf,
        name: String,
    },
    Panels,
    PanelRow {
        plugin: String,
        pane: Option<String>,
        row: usize,
        seq: u64,
    },
    PanelCell {
        plugin: String,
        pane: String,
        cell: usize,
        seq: u64,
    },
    PaneOpen {
        plugin: String,
        pane: String,
        active: Option<Active>,
    },
    Live,
    #[cfg(test)]
    Ping,
    Save(PathBuf),
    DocChanged(PathBuf, u64),
    FsChanged,
    Index(Arc<RwLock<Index>>),
    AppInfo(AppInfoSnap),
    ThemeChanged(ThemeSnapshot),
    EditorSnap(Box<EditorSnapshot>),
    Tick(TickData),
    InputEvent(Event),
    WidgetAction {
        plugin: String,
        surface: String,
        id: String,
        value: serde_json::Value,
    },
    ContextMenu {
        plugin: String,
        item: String,
        path: Option<PathBuf>,
        selection: Option<Span>,
        text: Option<String>,
        surface: abi::Surface,
    },
    ShaderError {
        plugin: String,
        shader: String,
        error: String,
    },
    HttpDone {
        plugin: String,
        id: String,
        outcome: Result<HttpOutcome, HostError>,
    },
    Decorate {
        generation: u64,
        key: u64,
        text: String,
        skip: Vec<Span>,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AppInfoSnap {
    pub dark: bool,
    pub professional: bool,
    pub animations: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TickData {
    pub time_s: f64,
    pub dt_s: f32,
    pub frame: u64,
    pub viewport: [f32; 2],
    pub pointer: Option<[f32; 2]>,
    pub pointer_down: bool,
    pub scroll_delta: [f32; 2],
    pub idle_ms: u64,
    pub focused: bool,
    pub caret: Option<[f32; 4]>,
}

pub type Edits = Vec<(Range<usize>, String)>;
pub type Snapshot = Option<(u64, Arc<str>, bool)>;
pub type Snapshots = Arc<Mutex<FxHashMap<PathBuf, Snapshot>>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedPluginFont {
    pub plugin: String,
    pub id: String,
    pub bytes: Arc<[u8]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextureData {
    Encoded(Arc<[u8]>),
    Rgba8 {
        width: u32,
        height: u32,
        pixels: Arc<[u8]>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedPluginTexture {
    pub plugin: String,
    pub id: String,
    pub data: TextureData,
    pub filter: TexFilter,
    pub wrap: TexWrap,
}

#[derive(Debug, PartialEq)]
pub enum Msg {
    Listed(Listing),
    Uninstalled {
        name: String,
        error: Option<String>,
    },
    Toast {
        plugin: String,
        text: String,
    },
    Ran {
        plugin: String,
        ms: u32,
    },
    Failed {
        plugin: String,
        reason: String,
    },
    Log {
        plugin: String,
        line: String,
    },
    Decorated {
        generation: u64,
        key: u64,
        decos: Arc<[Deco]>,
    },
    Invalidate,
    Edit {
        plugin: String,
        path: PathBuf,
        version: u64,
        live: bool,
        edits: Edits,
    },
    Insert {
        text: String,
    },
    Open {
        path: PathBuf,
        line: Option<u32>,
    },
    Panel {
        plugin: String,
        pane: Option<String>,
        panel: PanelModel,
    },
    Settings {
        plugin: String,
        controls: Vec<SettingControl>,
    },
    ThemeOverride {
        plugin: String,
        patch: ThemeOverridePatch,
    },
    EditorStyle {
        plugin: String,
        patch: EditorStylePatch,
    },
    RegisterFont(LoadedPluginFont),
    RegisterTexture(LoadedPluginTexture),
    ScrollTo {
        line: Option<u32>,
        offset: Option<f32>,
    },
    SetSelection(Span),
    HostFlags {
        tick_hz: u32,
        wants_input: bool,
        wants_viewport: bool,
    },
    DrawLayers {
        plugin: String,
        layers: Vec<LayerPatch>,
    },
    StatusItems {
        plugin: String,
        items: Vec<StatusItem>,
    },
    ToolbarButtons {
        plugin: String,
        buttons: Vec<ToolbarButton>,
    },
    ContextMenuItems {
        plugin: String,
        items: Vec<ContextMenuItem>,
    },
    Huds {
        plugin: String,
        huds: Vec<HudWidget>,
    },
    ShaderOps {
        plugin: String,
        ops: Vec<ReadyShaderOp>,
    },
    #[cfg(test)]
    Pong,
}

fn invisible(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

pub fn cap(text: &str, max: usize) -> String {
    let t: String = text
        .chars()
        .filter(|c| !c.is_control() && !invisible(*c))
        .take(max + 1)
        .collect();
    if t.chars().count() > max {
        t.chars().take(max - 1).chain(['…']).collect()
    } else {
        t
    }
}

#[derive(Default)]
pub(super) struct Env {
    pub(super) roots: Vec<PathBuf>,
    pub(super) index: Option<Arc<RwLock<Index>>>,
    pub(super) deny: Option<PathBuf>,
    pub(super) live: FxHashMap<PathBuf, (u64, Arc<str>)>,
    pub(super) reads: Vec<(PathBuf, u64)>,
    pub(super) app_info: AppInfoSnap,
    pub(super) theme: Option<ThemeSnapshot>,
    pub(super) editor: EditorSnapshot,
}

fn fold(p: &Path, case: fn(&str) -> String) -> PathBuf {
    p.components()
        .map(|c| match c {
            Component::Normal(n) => case(n.to_string_lossy().trim_end_matches([' ', '.'])),
            c => case(&c.as_os_str().to_string_lossy()),
        })
        .collect()
}

pub(super) fn denied(p: &Path, deny: &Path, windows: bool) -> bool {
    if !windows {
        return p.starts_with(deny);
    }
    [str::to_lowercase, str::to_uppercase]
        .into_iter()
        .any(|case| fold(p, case).starts_with(fold(deny, case)))
}

pub(super) fn windows_alias(p: &Path) -> bool {
    p.components().any(|c| {
        let n = c.as_os_str().to_string_lossy();
        n.contains(':') || short_name(&n)
    })
}

fn short_name(n: &str) -> bool {
    let (stem, ext) = n.split_once('.').unwrap_or((n, ""));
    let Some((head, num)) = stem.rsplit_once('~') else {
        return false;
    };
    !head.is_empty()
        && !num.is_empty()
        && num.bytes().all(|b| b.is_ascii_digit())
        && stem.len() <= 8
        && ext.len() <= 3
        && !n.contains(' ')
}

impl Env {
    fn resolve(&self, path: &str) -> Option<PathBuf> {
        let win = cfg!(windows);
        abi::resolve(&self.roots, path).filter(|p| {
            let rest = self.roots.iter().find_map(|r| p.strip_prefix(r).ok());
            !(win && rest.is_some_and(windows_alias))
                && self.deny.as_ref().is_none_or(|d| {
                    !denied(p, d, win)
                        || self
                            .roots
                            .iter()
                            .any(|r| denied(r, d, win) && p.starts_with(r))
                })
        })
    }
}

pub(super) struct Bridge {
    pub(super) id: String,
    pub(super) plugin_dir: PathBuf,
    pub(super) perms: Permissions,
    pub(super) tx: Sender<Msg>,
    pub(super) env: Arc<Mutex<Env>>,
    pub(super) rate_limiter: Arc<Mutex<RateLimiter>>,
    pub(super) started_at: Instant,
}

impl Host for Bridge {
    fn request(&mut self, req: HostReq) -> Result<Answer, HostError> {
        if let HostReq::HttpRequest(http_req) = req {
            if !self.perms.network {
                return Err(HostError::Denied);
            }
            self.rate_limiter
                .lock()
                .try_sync(&self.id, Instant::now())?;
            let out = execute_http(
                &self.id,
                &http_req,
                &self.perms.network_domains,
                MAX_SYNC_TIMEOUT_MS,
            )?;
            return Ok(Answer::HttpResponse {
                status: out.status,
                headers: out.headers,
                body: out.body,
                truncated: out.truncated,
            });
        }
        let mut env = self.env.lock();
        match req {
            HostReq::HttpRequest(_) => unreachable!(),
            HostReq::Log { text } => {
                let _ = self.tx.send(Msg::Log {
                    plugin: self.id.clone(),
                    line: cap(&text, MAX_LOG_LINE),
                });
                Ok(Answer::Done)
            }
            HostReq::LoadState => load_state(&self.plugin_dir),
            HostReq::SaveState { data } => save_state(&self.plugin_dir, &data),
            HostReq::KvGet { key } => kv_get(&self.plugin_dir, &key),
            HostReq::KvSet { key, value } => kv_set(&self.plugin_dir, &key, value),
            HostReq::KvList => kv_list(&self.plugin_dir),
            HostReq::ReadAsset { path } => read_asset(&self.plugin_dir, &path, false),
            HostReq::ReadAssetBase64 { path } => read_asset(&self.plugin_dir, &path, true),
            HostReq::Clock => {
                let now = chrono::Local::now();
                Ok(Answer::Clock {
                    unix_ms: now.timestamp_millis(),
                    local_hour: now.hour() as u8,
                    local_minute: now.minute() as u8,
                    local_second: now.second() as u8,
                    utc_offset_s: now.offset().local_minus_utc(),
                    uptime_ms: self
                        .started_at
                        .elapsed()
                        .as_millis()
                        .min(u128::from(u64::MAX)) as u64,
                })
            }
            HostReq::AppInfo => Ok(Answer::AppInfo {
                version: env!("CARGO_PKG_VERSION").to_string(),
                api: API,
                api_minor: abi::API_MINOR,
                dark: env.app_info.dark,
                professional: env.app_info.professional,
                animations: env.app_info.animations,
                os: std::env::consts::OS.to_string(),
            }),
            HostReq::GetTheme => {
                if !self.perms.theme && !self.perms.visual {
                    return Err(HostError::Denied);
                }
                env.theme
                    .clone()
                    .map(Answer::Theme)
                    .ok_or(HostError::Unavailable)
            }
            _ if !self.perms.read => Err(HostError::Denied),
            HostReq::ReadNote { path, live: false } => read_note(&env, &path),
            HostReq::ReadNote { path, live: true } => read_live(&mut env, &path),
            HostReq::ListNotes { under } => list_notes(&env, under.as_deref()),
            HostReq::Links { path } => links(&env, &path, false),
            HostReq::Backlinks { path } => links(&env, &path, true),
            HostReq::EditorState => Ok(Answer::EditorState(Box::new(env.editor.clone()))),
            HostReq::WorkspaceGraph => workspace_graph(&env),
            HostReq::QueryTags => query_tags(&env),
            HostReq::SearchNotes { query, limit } => search_notes(&env, &query, limit),
        }
    }
}

fn workspace_graph(env: &Env) -> Result<Answer, HostError> {
    const MAX_GRAPH_NODES: usize = 10_000;
    const MAX_GRAPH_EDGES: usize = 50_000;
    let index = env.index.as_ref().ok_or(HostError::Unavailable)?;
    let ix = index.try_read().ok_or(HostError::Unavailable)?;
    let mut metas: Vec<_> = ix.notes().take(MAX_GRAPH_NODES).collect();
    metas.sort_by(|a, b| a.path.cmp(&b.path));
    let mut id_to_idx: FxHashMap<u32, usize> = FxHashMap::default();
    let mut nodes = Vec::with_capacity(metas.len());
    for (idx, m) in metas.iter().enumerate() {
        id_to_idx.insert(m.id, idx);
        nodes.push(GraphNode {
            path: m.path.clone(),
            title: m.title.clone().unwrap_or_else(|| m.stem.clone()),
            tags: m.tags.clone(),
            headings: m.headings.iter().map(|h| h.text.clone()).collect(),
        });
    }
    let mut seen_edges: FxHashSet<(usize, usize)> = FxHashSet::default();
    let mut edges = Vec::new();
    for (from_idx, m) in metas.iter().enumerate() {
        for l in &m.links {
            if edges.len() >= MAX_GRAPH_EDGES {
                break;
            }
            if let Some(target_id) = ix.resolve(&l.target, Some(&m.path)) {
                if let Some(&to_idx) = id_to_idx.get(&target_id) {
                    if seen_edges.insert((from_idx, to_idx)) {
                        edges.push([from_idx, to_idx]);
                    }
                }
            }
        }
    }
    Ok(Answer::Graph { nodes, edges })
}

fn query_tags(env: &Env) -> Result<Answer, HostError> {
    let index = env.index.as_ref().ok_or(HostError::Unavailable)?;
    let ix = index.try_read().ok_or(HostError::Unavailable)?;
    let mut map: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for m in ix.notes() {
        for t in &m.tags {
            map.entry(t.clone()).or_default().push(m.path.clone());
        }
    }
    for paths in map.values_mut() {
        paths.sort();
        paths.dedup();
    }
    Ok(Answer::Tags(map))
}

fn search_notes(env: &Env, query: &str, limit: Option<usize>) -> Result<Answer, HostError> {
    let q_str = query.trim();
    if q_str.is_empty() || q_str.len() > 256 {
        return Err(HostError::BadRequest);
    }
    let index = env.index.as_ref().ok_or(HostError::Unavailable)?;
    let ix = index.try_read().ok_or(HostError::Unavailable)?;
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut titles: FxHashMap<PathBuf, String> = FxHashMap::default();
    for m in ix.notes() {
        if env.roots.iter().any(|r| m.path.starts_with(r)) {
            titles.insert(
                m.path.clone(),
                m.title.clone().unwrap_or_else(|| m.stem.clone()),
            );
            paths.push(m.path.clone());
        }
    }
    drop(ix);
    let q = SearchQuery {
        text: q_str.to_string(),
        case_sensitive: false,
        whole_word: false,
        regex: false,
    };
    let cancel = AtomicBool::new(false);
    let cap = limit.unwrap_or(50).clamp(1, 200);
    let hits = search_files(&paths, &q, &cancel, cap);
    let out = hits
        .into_iter()
        .map(|h| {
            let path = h.path.to_path_buf();
            let title = titles.get(&path).cloned().unwrap_or_default();
            SearchHitEntry {
                path,
                title,
                line: h.line,
                snippet: h.line_text,
            }
        })
        .collect();
    Ok(Answer::SearchHits(out))
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), HostError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|_| HostError::Unavailable)?;
    }
    iron_sheets_core::textio::atomic_write(path, bytes).map_err(|_| HostError::Unavailable)
}

fn read_bounded(path: &Path, cap: usize) -> Result<Vec<u8>, HostError> {
    let f = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(HostError::NotFound),
        Err(_) => return Err(HostError::Unavailable),
    };
    let md = f.metadata().map_err(|_| HostError::Unavailable)?;
    if !md.is_file() {
        return Err(HostError::Denied);
    }
    if md.len() > cap as u64 {
        return Err(HostError::TooLarge);
    }
    let mut buf = Vec::new();
    f.take(cap as u64 + 1)
        .read_to_end(&mut buf)
        .map_err(|_| HostError::Unavailable)?;
    if buf.len() > cap {
        return Err(HostError::TooLarge);
    }
    Ok(buf)
}

fn load_state(dir: &Path) -> Result<Answer, HostError> {
    match read_bounded(&dir.join("state.json"), MAX_STATE) {
        Ok(bytes) => String::from_utf8(bytes)
            .map(Answer::Text)
            .map_err(|_| HostError::Unavailable),
        Err(HostError::NotFound) => Ok(Answer::Text(String::new())),
        Err(e) => Err(e),
    }
}

fn save_state(dir: &Path, data: &str) -> Result<Answer, HostError> {
    if data.len() > MAX_STATE {
        return Err(HostError::TooLarge);
    }
    atomic_write(&dir.join("state.json"), data.as_bytes())?;
    Ok(Answer::Done)
}

fn load_kv_map(dir: &Path) -> Result<BTreeMap<String, serde_json::Value>, HostError> {
    match read_bounded(&dir.join("kv.json"), MAX_STATE) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| HostError::Unavailable),
        Err(HostError::NotFound) => Ok(BTreeMap::new()),
        Err(e) => Err(e),
    }
}

fn kv_get(dir: &Path, key: &str) -> Result<Answer, HostError> {
    if key.is_empty() || key.len() > 128 {
        return Err(HostError::BadRequest);
    }
    let map = load_kv_map(dir)?;
    Ok(Answer::Json(
        map.get(key).cloned().unwrap_or(serde_json::Value::Null),
    ))
}

fn kv_set(dir: &Path, key: &str, value: serde_json::Value) -> Result<Answer, HostError> {
    if key.is_empty() || key.len() > 128 || key.chars().any(char::is_control) {
        return Err(HostError::BadRequest);
    }
    iron_sheets_core::instance::locked(&dir.join("kv.lock"), || {
        let mut map = load_kv_map(dir)?;
        if value.is_null() {
            map.remove(key);
        } else {
            if !map.contains_key(key) && map.len() >= MAX_KV_KEYS {
                return Err(HostError::TooLarge);
            }
            map.insert(key.to_string(), value);
        }
        let bytes = serde_json::to_vec(&map).map_err(|_| HostError::BadRequest)?;
        if bytes.len() > MAX_STATE {
            return Err(HostError::TooLarge);
        }
        atomic_write(&dir.join("kv.json"), &bytes)?;
        Ok(Answer::Done)
    })
}

fn kv_list(dir: &Path) -> Result<Answer, HostError> {
    let map = load_kv_map(dir)?;
    Ok(Answer::Json(serde_json::Value::Array(
        map.into_keys().map(serde_json::Value::String).collect(),
    )))
}

fn read_asset(dir: &Path, rel: &str, base64: bool) -> Result<Answer, HostError> {
    if !valid_rel_asset_path(rel) {
        return Err(HostError::Denied);
    }
    let Ok(base) = std::path::absolute(dir) else {
        return Err(HostError::Unavailable);
    };
    let Ok(full) = std::path::absolute(base.join(rel)) else {
        return Err(HostError::Denied);
    };
    if !full.starts_with(&base) {
        return Err(HostError::Denied);
    }
    let bytes = read_bounded(&full, MAX_ASSET)?;
    if base64 {
        Ok(Answer::Text(abi::b64_encode(&bytes)))
    } else {
        String::from_utf8(bytes)
            .map(Answer::Text)
            .map_err(|_| HostError::BadRequest)
    }
}

pub(super) fn read_note(env: &Env, path: &str) -> Result<Answer, HostError> {
    let p = env.resolve(path).ok_or(HostError::Denied)?;
    match load_text_bounded(&p, MAX_NOTE as u64) {
        Ok(t) => Ok(Answer::Text(t.text)),
        Err(BoundedLoadError::TooLarge { .. }) => Err(HostError::TooLarge),
        Err(BoundedLoadError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
            Err(HostError::NotFound)
        }
        Err(_) => Err(HostError::Unavailable),
    }
}

pub(super) fn read_live(env: &mut Env, path: &str) -> Result<Answer, HostError> {
    let p = env.resolve(path).ok_or(HostError::Denied)?;
    let Some((version, text)) = env.live.get(&p).cloned() else {
        return match read_note(env, path)? {
            Answer::Text(text) => Ok(Answer::Live {
                text,
                version: None,
            }),
            a => Ok(a),
        };
    };
    if text.len() > MAX_NOTE {
        return Err(HostError::TooLarge);
    }
    env.reads.push((p, version));
    Ok(Answer::Live {
        text: text.to_string(),
        version: Some(version),
    })
}

pub(super) fn list_notes(env: &Env, under: Option<&str>) -> Result<Answer, HostError> {
    let dir = match under {
        Some(u) => Some(env.resolve(u).ok_or(HostError::Denied)?),
        None => None,
    };
    let index = env.index.as_ref().ok_or(HostError::Unavailable)?;
    let ix = index.try_read().ok_or(HostError::Unavailable)?;
    let mut notes: Vec<NoteEntry> = ix
        .notes()
        .filter(|m| dir.as_ref().is_none_or(|d| m.path.starts_with(d)))
        .map(|m| NoteEntry {
            path: m.path.clone(),
            title: m.title.clone().unwrap_or_else(|| m.stem.clone()),
        })
        .collect();
    notes.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Answer::Notes(notes))
}

pub(super) fn links(env: &Env, path: &str, back: bool) -> Result<Answer, HostError> {
    let p = env.resolve(path).ok_or(HostError::Denied)?;
    let index = env.index.as_ref().ok_or(HostError::Unavailable)?;
    let ix = index.try_read().ok_or(HostError::Unavailable)?;
    let id = ix.by_path(&p).ok_or(HostError::NotFound)?;
    let ids: Vec<_> = if back {
        ix.backlinks(id).iter().map(|b| b.from).collect()
    } else {
        ix.get(id)
            .map(|m| {
                m.links
                    .iter()
                    .filter_map(|l| ix.resolve(&l.target, Some(&p)))
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut seen = FxHashSet::default();
    Ok(Answer::Paths(
        ids.into_iter()
            .filter(|id| seen.insert(*id))
            .filter_map(|id| Some(ix.get(id)?.path.clone()))
            .collect(),
    ))
}

fn style(s: Style) -> DecoStyle {
    match s {
        Style::Squiggle => DecoStyle::Squiggle,
        Style::Underline => DecoStyle::Underline,
        Style::Highlight => DecoStyle::Highlight,
        Style::Custom => DecoStyle::Custom,
    }
}

fn build_deco(plugin: &str, s: &DecoSpan) -> Deco {
    let tag = |t: &Option<abi::InlineTagSpec>| {
        t.as_ref().map(|x| InlineTag {
            text: cap(&x.text, 64),
            color: x.color.as_deref().and_then(abi::color_rgba),
            bg: x.bg.as_deref().and_then(abi::color_rgba),
            cmd: x.cmd.as_ref().map(|c| {
                if c.contains('/') {
                    c.clone()
                } else {
                    format!("{plugin}/{c}")
                }
            }),
        })
    };
    let fg = s.fg.as_deref().and_then(abi::color_rgba);
    let bg = s.bg.as_deref().and_then(abi::color_rgba);
    let underline_color = s.underline_color.as_deref().and_then(abi::color_rgba);
    let border_color = s.border_color.as_deref().and_then(abi::color_rgba);
    let glow_color = s.glow_color.as_deref().and_then(abi::color_rgba);
    let glow_radius = s.glow_radius.unwrap_or(0.0).clamp(0.0, 32.0);
    let inline_before = tag(&s.inline_before);
    let inline_after = tag(&s.inline_after);
    let glyph_replace = s.glyph_replace.as_deref().map(|g| cap(g, 64));
    let surfaces = s.surfaces.as_ref().map_or(0, |v| {
        v.iter()
            .fold(crate::modules::SURFACES_LISTED, |m, s| m | s.bit())
    });
    let tooltip = s.tooltip.as_deref().map(|t| cap(t, abi::MAX_TOAST));
    let has_extra = fg.is_some()
        || bg.is_some()
        || underline_color.is_some()
        || border_color.is_some()
        || glow_color.is_some()
        || s.bold
        || s.italic
        || s.strikethrough
        || inline_before.is_some()
        || inline_after.is_some()
        || glyph_replace.is_some()
        || surfaces != 0
        || tooltip.is_some();
    Deco {
        range: s.range[0]..s.range[1],
        style: style(s.style),
        extra: has_extra.then(|| {
            Box::new(DecoExtra {
                fg,
                bg,
                underline_color,
                border_color,
                glow_color,
                glow_radius,
                bold: s.bold,
                italic: s.italic,
                strikethrough: s.strikethrough,
                inline_before,
                inline_after,
                glyph_replace,
                surfaces,
                tooltip,
            })
        }),
    }
}

fn base_name(name: &str) -> (&str, &str) {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && matches!(ext, "md" | "typ") => (stem, ext),
        _ => (name, "md"),
    }
}

fn without_paths(ev: &Event) -> Event {
    match ev.clone() {
        Event::Start { api, api_minor, .. } => Event::Start {
            roots: Vec::new(),
            api,
            api_minor,
        },
        Event::Command { cmd, arg, .. } => Event::Command {
            cmd,
            arg,
            active: None,
        },
        Event::Save { .. } => Event::Save {
            path: PathBuf::new(),
        },
        Event::DocChanged { version, .. } => Event::DocChanged {
            path: PathBuf::new(),
            version,
        },
        Event::PaneOpen { pane, .. } => Event::PaneOpen { pane, active: None },
        Event::TabSwitch { tab_id, .. } => Event::TabSwitch {
            from: None,
            to: None,
            tab_id,
        },
        Event::Tick {
            time_s,
            dt_s,
            frame,
            viewport,
            pointer,
            pointer_down,
            scroll_delta,
            idle_ms,
            focused,
            ..
        } => Event::Tick {
            time_s,
            dt_s,
            frame,
            viewport,
            pointer,
            pointer_down,
            scroll_delta,
            idle_ms,
            focused,
            caret: None,
        },
        e => e,
    }
}

struct Slot {
    m: Manifest,
    plugin: Option<Plugin>,
    failed: bool,
    panel: u64,
    panes: Vec<PaneSeq>,
    tick_hz: Option<u32>,
    last_tick: Option<Instant>,
    idle_threshold_ms: u64,
    was_idle: bool,
}

struct PaneSeq {
    id: String,
    since: u64,
    seq: u64,
    shape: [usize; 2],
}

impl Slot {
    fn seqs(&self, pane: Option<&str>, cell: bool) -> Option<std::ops::RangeInclusive<u64>> {
        match pane {
            None => self.m.events.panel.then_some(self.panel..=self.panel),
            Some(id) => self.m.panes.iter().any(|p| p.id == id).then(|| {
                self.panes.iter().find(|p| p.id == id).map_or(0..=0, |p| {
                    if cell { p.since..=p.seq } else { p.seq..=p.seq }
                })
            }),
        }
    }
}

struct Worker {
    dir: PathBuf,
    grants: Grants,
    env: Arc<Mutex<Env>>,
    rate_limiter: Arc<Mutex<RateLimiter>>,
    jobs_tx: Option<Sender<Job>>,
    slots: Vec<Slot>,
    tx: Sender<Msg>,
    sent: bool,
    docs: Vec<(PathBuf, u64, Instant)>,
    index: Option<Instant>,
    index_gen: u64,
    decos: Vec<(u64, DecoItem)>,
    panel_seq: u64,
    snapshots: Snapshots,
    fired: FxHashMap<PathBuf, u64>,
    started_at: Instant,
    last_host_flags: (u32, bool, bool),
    #[cfg(test)]
    pong: bool,
}

impl Worker {
    fn roots(&self) -> Vec<PathBuf> {
        self.env.lock().roots.clone()
    }

    fn resolve(&self, path: &str) -> Option<PathBuf> {
        self.env.lock().resolve(path)
    }

    fn list(&mut self) {
        iron_sheets_core::plugins::recover(&self.dir);
        let found = discover(&self.dir);
        self.slots = found
            .iter()
            .filter_map(|r| r.as_ref().ok())
            .map(|m| Slot {
                tick_hz: m.events.tick_hz,
                m: m.clone(),
                plugin: None,
                failed: false,
                panel: 0,
                panes: Vec::new(),
                last_tick: None,
                idle_threshold_ms: 60_000,
                was_idle: false,
            })
            .collect();
        self.send(Msg::Listed(found));
        self.start_startup();
        self.emit_host_flags();
    }

    fn emit_host_flags(&mut self) {
        let mut tick_hz = 0u32;
        let mut wants_input = false;
        let mut wants_viewport = false;
        for s in &self.slots {
            if !s.failed && runnable(&s.m, self.grants.get(&s.m.id)) {
                if s.m.permissions.input {
                    if let Some(hz) = s.tick_hz {
                        tick_hz = tick_hz.max(hz);
                    }
                    if s.m.events.input || s.m.events.tab_switch || s.tick_hz.is_some_and(|h| h > 0)
                    {
                        wants_input = true;
                    }
                }
                if s.m.permissions.read && s.m.events.viewport {
                    wants_viewport = true;
                }
            }
        }
        let next = (tick_hz, wants_input, wants_viewport);
        if next != self.last_host_flags {
            self.last_host_flags = next;
            self.send(Msg::HostFlags {
                tick_hz,
                wants_input,
                wants_viewport,
            });
        }
    }

    fn sync_loaded_slot(&mut self, i: usize) {
        if self.slots[i].failed {
            return;
        }
        let (theme, editor, want_theme, want_vp) = {
            let s = &self.slots[i];
            let env = self.env.lock();
            (
                env.theme.clone(),
                env.editor.clone(),
                s.m.events.theme_changed && (s.m.permissions.theme || s.m.permissions.visual),
                s.m.permissions.read && s.m.events.viewport,
            )
        };
        if want_theme && let Some(t) = theme {
            self.call(i, &Event::ThemeChanged(t));
        }
        if want_vp && editor.active_tab_id.is_some() && !self.slots[i].failed {
            self.call(i, &Event::ViewportChanged(Box::new(editor)));
        }
    }

    fn start_startup(&mut self) {
        let roots = self.roots();
        let ev = Event::Start {
            roots,
            api: API,
            api_minor: abi::API_MINOR,
        };
        for i in 0..self.slots.len() {
            let s = &self.slots[i];
            if s.m.events.startup
                && s.plugin.is_none()
                && !s.failed
                && runnable(&s.m, self.grants.get(&s.m.id))
            {
                self.call(i, &ev);
                self.sync_loaded_slot(i);
            }
        }
    }

    fn set_grants(&mut self, grants: Grants) {
        self.grants = grants;
        for s in &mut self.slots {
            if !runnable(&s.m, self.grants.get(&s.m.id)) {
                s.plugin = None;
            }
        }
        self.start_startup();
        self.emit_host_flags();
    }

    fn dispatch(&mut self, ev: &Event, wants: impl Fn(&Manifest) -> bool) {
        for i in 0..self.slots.len() {
            if wants(&self.slots[i].m) {
                self.call(i, ev);
            }
        }
    }

    fn call(&mut self, i: usize, ev: &Event) -> Vec<Decorations> {
        let s = &self.slots[i];
        let g = self.grants.get(&s.m.id);
        let Some(perms) = granted(&s.m, g).filter(|_| !s.failed && runnable(&s.m, g)) else {
            return Vec::new();
        };
        let t = Instant::now();
        let start = Event::Start {
            roots: if perms.read { self.roots() } else { Vec::new() },
            api: API,
            api_minor: abi::API_MINOR,
        };
        let ev = if perms.read {
            Cow::Borrowed(ev)
        } else {
            Cow::Owned(without_paths(ev))
        };
        let tx = self.tx.clone();
        let env = self.env.clone();
        let shared = self.env.clone();
        shared.lock().reads.clear();
        let reads = || std::mem::take(&mut shared.lock().reads);
        let started_at = self.started_at;
        let rate_limiter = self.rate_limiter.clone();
        let s = &mut self.slots[i];
        let mut just_loaded = false;
        let mut manifest_fonts = Vec::new();
        let mut manifest_textures = Vec::new();
        let mut manifest_toolbar: Vec<ToolbarButton> = Vec::new();
        let mut manifest_ctx: Vec<ContextMenuItem> = Vec::new();
        let plugin_dir_for_assets = s.m.dir.clone();
        let mut replies = Vec::new();
        let result = catch_unwind(AssertUnwindSafe(|| {
            if s.plugin.is_none() {
                let bridge = Bridge {
                    id: s.m.id.clone(),
                    plugin_dir: s.m.dir.clone(),
                    perms: perms.clone(),
                    tx,
                    env,
                    rate_limiter,
                    started_at,
                };
                let mut p = Plugin::load(&s.m, Box::new(bridge))?;
                let r = p.call(&start);
                if r.is_ok() || !p.failed() {
                    s.plugin = Some(p);
                    just_loaded = true;
                    if perms.visual {
                        manifest_fonts =
                            s.m.fonts
                                .iter()
                                .map(|f| FontReg {
                                    id: f.id.clone(),
                                    file: Some(f.file.clone()),
                                    bytes_b64: None,
                                })
                                .collect();
                        manifest_textures =
                            s.m.textures
                                .iter()
                                .map(|t| TextureReg {
                                    id: t.id.clone(),
                                    source: TextureSource::File {
                                        path: t.file.clone(),
                                    },
                                    filter: TexFilter::Linear,
                                    wrap: TexWrap::Clamp,
                                })
                                .collect();
                        manifest_toolbar =
                            s.m.toolbar
                                .iter()
                                .map(|tb| ToolbarButton {
                                    id: tb.id.clone(),
                                    label: tb.title.clone(),
                                    icon: tb.icon.clone(),
                                    tooltip: None,
                                    location: match tb.location.as_deref() {
                                        Some("tab_bar") => ToolbarLocation::TabBar,
                                        _ => ToolbarLocation::MenuBar,
                                    },
                                    active: false,
                                    cmd: tb.cmd.clone(),
                                    arg: String::new(),
                                })
                                .collect();
                        manifest_ctx =
                            s.m.context_menu
                                .iter()
                                .map(|cm| ContextMenuItem {
                                    id: cm.id.clone(),
                                    label: cm.title.clone(),
                                    target: cm.target.clone().unwrap_or_else(|| "editor".into()),
                                    when_selection: cm.when_selection,
                                    cmd: cm.cmd.clone(),
                                    arg: String::new(),
                                })
                                .collect();
                    }
                }
                replies.push((r?, reads()));
                if matches!(*ev, Event::Start { .. }) {
                    return Ok(());
                }
            }
            match &mut s.plugin {
                Some(p) => p.call(&ev).map(|r| replies.push((r, reads()))),
                None => Err(Failure("not loaded".into())),
            }
        }))
        .unwrap_or_else(|_| {
            s.plugin = None;
            Err(Failure("the plugin host crashed".into()))
        });
        let plugin = s.m.id.clone();
        let host_side = result.is_err() && s.plugin.as_ref().is_some_and(|p| !p.failed());
        if result.is_err() && !host_side {
            s.plugin = None;
            s.failed = true;
            self.emit_host_flags();
        }
        if just_loaded && result.is_ok() {
            if !manifest_fonts.is_empty() {
                self.register_fonts(&plugin, &plugin_dir_for_assets, manifest_fonts);
            }
            if !manifest_textures.is_empty() {
                self.register_textures(&plugin, &plugin_dir_for_assets, manifest_textures);
            }
            if !manifest_toolbar.is_empty() {
                self.send(Msg::ToolbarButtons {
                    plugin: plugin.clone(),
                    buttons: manifest_toolbar,
                });
            }
            if !manifest_ctx.is_empty() {
                self.send(Msg::ContextMenuItems {
                    plugin: plugin.clone(),
                    items: manifest_ctx,
                });
            }
        }
        let mut decos = Vec::new();
        let decorating = matches!(*ev, Event::Decorate { .. });
        for (mut r, reads) in replies {
            decos.append(&mut r.decorations);
            r.invalidate_decorations &= !decorating;
            self.effects(&plugin, &plugin_dir_for_assets, &perms, r, &reads);
        }
        match result {
            Ok(()) => {
                let ms = t.elapsed().as_millis().min(u128::from(u32::MAX)) as u32;
                self.send(Msg::Ran { plugin, ms });
            }
            Err(Failure(reason)) if host_side => {
                self.log(&plugin, format!("event not sent: {reason}"));
            }
            Err(Failure(reason)) => self.send(Msg::Failed { plugin, reason }),
        }
        decos
    }

    fn log(&mut self, plugin: &str, line: String) {
        self.send(Msg::Log {
            plugin: plugin.to_string(),
            line: cap(&line, MAX_LOG_LINE),
        });
    }

    fn effects(
        &mut self,
        plugin: &str,
        plugin_dir: &Path,
        perms: &Permissions,
        r: Reply,
        reads: &[(PathBuf, u64)],
    ) {
        if let Some(text) = r.toast {
            self.send(Msg::Toast {
                plugin: plugin.to_string(),
                text,
            });
        }
        if r.invalidate_decorations {
            self.send(Msg::Invalidate);
        }
        if let Some(controls) = r.settings {
            self.send(Msg::Settings {
                plugin: plugin.to_string(),
                controls,
            });
        }
        let denied =
            |what: &str, perm: &str| format!("{what} denied: the plugin has no {perm} permission");
        if !r.edits.is_empty() && !perms.write {
            self.log(plugin, denied("edits", "write"));
        } else if !r.edits.is_empty() {
            let mut groups: Vec<(PathBuf, u64, Edits)> = Vec::new();
            for e in r.edits {
                let Some(path) = self.resolve(&e.path) else {
                    self.log(
                        plugin,
                        format!("edit dropped: {} is outside the workspace", e.path),
                    );
                    continue;
                };
                let edit = (e.range[0]..e.range[1], e.text);
                match groups.iter_mut().find(|g| g.0 == path && g.1 == e.version) {
                    Some(g) => g.2.push(edit),
                    None => groups.push((path, e.version, vec![edit])),
                }
            }
            for (path, version, edits) in groups {
                let live = reads.iter().any(|r| r.0 == path && r.1 == version);
                self.send(Msg::Edit {
                    plugin: plugin.to_string(),
                    path,
                    version,
                    live,
                    edits,
                });
            }
        }
        match r.insert {
            Some(_) if !perms.write => self.log(plugin, denied("insert", "write")),
            Some(text) => self.send(Msg::Insert { text }),
            None => {}
        }
        match r.create {
            Some(_) if !perms.write => self.log(plugin, denied("create", "write")),
            Some(c) => self.create(plugin, c),
            None => {}
        }
        if let Some(panel) = r.panel {
            self.panel(plugin, perms, panel, None);
        }
        if let Some(p) = r.pane {
            self.panel(plugin, perms, p.panel, Some(p.id));
        }
        match r.open {
            Some(_) if !perms.read => self.log(plugin, denied("open", "read")),
            Some(o) => match self.resolve(&o.path) {
                Some(path) => self.send(Msg::Open { path, line: o.line }),
                None => self.log(
                    plugin,
                    format!("open dropped: {} is outside the workspace", o.path),
                ),
            },
            None => {}
        }
        if let Some(patch) = r.theme_overrides {
            if !perms.theme {
                self.log(plugin, denied("theme_overrides", "theme"));
            } else {
                self.send(Msg::ThemeOverride {
                    plugin: plugin.to_string(),
                    patch,
                });
            }
        }
        if let Some(patch) = r.editor_style {
            if !perms.visual {
                self.log(plugin, denied("editor_style", "visual"));
            } else {
                self.send(Msg::EditorStyle {
                    plugin: plugin.to_string(),
                    patch,
                });
            }
        }
        if !r.register_fonts.is_empty() {
            if !perms.visual {
                self.log(plugin, denied("register_fonts", "visual"));
            } else {
                self.register_fonts(plugin, plugin_dir, r.register_fonts);
            }
        }
        if !r.register_textures.is_empty() {
            if !perms.visual {
                self.log(plugin, denied("register_textures", "visual"));
            } else {
                self.register_textures(plugin, plugin_dir, r.register_textures);
            }
        }
        if let Some(st) = r.scroll_to {
            if !perms.read {
                self.log(plugin, denied("scroll_to", "read"));
            } else {
                self.send(Msg::ScrollTo {
                    line: st.line,
                    offset: st.offset,
                });
            }
        }
        if let Some(sel) = r.set_selection {
            if !perms.write {
                self.log(plugin, denied("set_selection", "write"));
            } else {
                self.send(Msg::SetSelection(sel));
            }
        }
        if let Some(hz) = r.set_tick_hz {
            if !perms.input {
                self.log(plugin, denied("set_tick_hz", "input"));
            } else if let Some(s) = self.slots.iter_mut().find(|s| s.m.id == plugin) {
                s.tick_hz = Some(hz.min(iron_sheets_core::plugins::MAX_TICK_HZ));
                self.emit_host_flags();
            }
        }
        if let Some(ms) = r.idle_threshold_ms {
            if !perms.input {
                self.log(plugin, denied("idle_threshold_ms", "input"));
            } else if let Some(s) = self.slots.iter_mut().find(|s| s.m.id == plugin) {
                s.idle_threshold_ms = ms.clamp(1_000, 3_600_000);
            }
        }
        if !r.draw_layers.is_empty() {
            if !perms.visual {
                self.log(plugin, denied("draw_layers", "visual"));
            } else {
                self.send(Msg::DrawLayers {
                    plugin: plugin.to_string(),
                    layers: r.draw_layers,
                });
            }
        }
        if let Some(items) = r.status_items {
            if !perms.visual {
                self.log(plugin, denied("status_items", "visual"));
            } else {
                self.send(Msg::StatusItems {
                    plugin: plugin.to_string(),
                    items,
                });
            }
        }
        if let Some(buttons) = r.toolbar_buttons {
            if !perms.visual {
                self.log(plugin, denied("toolbar_buttons", "visual"));
            } else {
                self.send(Msg::ToolbarButtons {
                    plugin: plugin.to_string(),
                    buttons,
                });
            }
        }
        if let Some(items) = r.context_menu {
            if !perms.visual {
                self.log(plugin, denied("context_menu", "visual"));
            } else {
                self.send(Msg::ContextMenuItems {
                    plugin: plugin.to_string(),
                    items,
                });
            }
        }
        if !r.huds.is_empty() {
            if !perms.visual {
                self.log(plugin, denied("huds", "visual"));
            } else {
                self.send(Msg::Huds {
                    plugin: plugin.to_string(),
                    huds: r.huds,
                });
            }
        }
        if !r.shaders.is_empty() {
            if !perms.visual {
                self.log(plugin, denied("shaders", "visual"));
            } else {
                let mut ops = Vec::with_capacity(r.shaders.len());
                for op in r.shaders {
                    match op {
                        ShaderOp::RegisterShader { id, vert, frag } => {
                            ops.push(ReadyShaderOp::RegisterShader { id, vert, frag });
                        }
                        ShaderOp::RemoveShader { id } => {
                            ops.push(ReadyShaderOp::RemoveShader { id });
                        }
                        ShaderOp::UploadBuffer {
                            id,
                            kind,
                            data_b64,
                            layout,
                        } => match abi::b64_decode(&data_b64) {
                            Ok(data) if data.len() <= MAX_BUFFER_BYTES_PER_PLUGIN => {
                                ops.push(ReadyShaderOp::UploadBuffer {
                                    id,
                                    kind,
                                    data: Arc::new(data),
                                    layout,
                                });
                            }
                            _ => self.log(
                                plugin,
                                format!("buffer {id:?} dropped: invalid base64 or over 16 MB"),
                            ),
                        },
                        ShaderOp::RemoveBuffer { id } => {
                            ops.push(ReadyShaderOp::RemoveBuffer { id });
                        }
                        ShaderOp::SetPass {
                            id,
                            target,
                            z,
                            shader,
                            blend,
                            depth_test,
                            uniforms,
                            textures,
                            draw,
                            capture_screen,
                            feedback,
                            output_target,
                            resolution_scale,
                            animated,
                            fps,
                            enabled,
                        } => {
                            if let Ok(target) = LayerTarget::parse(&target) {
                                ops.push(ReadyShaderOp::SetPass(LoadedPass {
                                    id,
                                    target,
                                    z,
                                    shader,
                                    blend,
                                    depth_test,
                                    uniforms,
                                    textures,
                                    draw,
                                    capture_screen,
                                    feedback,
                                    output_target,
                                    resolution_scale: resolution_scale.clamp(0.125, 1.0),
                                    animated,
                                    fps: fps.clamp(1, iron_sheets_core::plugins::MAX_TICK_HZ),
                                    enabled,
                                }));
                            }
                        }
                        ShaderOp::RemovePass { id } => ops.push(ReadyShaderOp::RemovePass { id }),
                    }
                }
                if !ops.is_empty() {
                    self.send(Msg::ShaderOps {
                        plugin: plugin.to_string(),
                        ops,
                    });
                }
            }
        }
        if !r.http_requests.is_empty() && !perms.network {
            self.log(plugin, denied("http_requests", "network"));
        } else if !r.http_requests.is_empty() {
            for hreq in r.http_requests {
                let Some(jobs_tx) = self.jobs_tx.clone() else {
                    self.log(
                        plugin,
                        "http_request dropped: worker queue unavailable".into(),
                    );
                    continue;
                };
                if self
                    .rate_limiter
                    .lock()
                    .try_start_async(plugin, Instant::now())
                    .is_err()
                {
                    let _ = jobs_tx.send(Job::HttpDone {
                        plugin: plugin.to_string(),
                        id: hreq.id,
                        outcome: Err(HostError::Unavailable),
                    });
                    continue;
                }
                let plugin_id = plugin.to_string();
                let domains = perms.network_domains.clone();
                let limiter = self.rate_limiter.clone();
                let tx_done = jobs_tx.clone();
                let req_id = hreq.id.clone();
                let spawned = std::thread::Builder::new()
                    .name("iron-sheets-plugin-http".into())
                    .spawn(move || {
                        let outcome =
                            execute_http(&plugin_id, &hreq.req, &domains, MAX_ASYNC_TIMEOUT_MS);
                        limiter.lock().finish_async(&plugin_id);
                        let _ = tx_done.send(Job::HttpDone {
                            plugin: plugin_id,
                            id: req_id,
                            outcome,
                        });
                    });
                if spawned.is_err() {
                    self.rate_limiter.lock().finish_async(plugin);
                    let _ = jobs_tx.send(Job::HttpDone {
                        plugin: plugin.to_string(),
                        id: hreq.id,
                        outcome: Err(HostError::Unavailable),
                    });
                }
            }
        }
    }

    fn register_fonts(&mut self, plugin: &str, plugin_dir: &Path, fonts: Vec<FontReg>) {
        let Ok(base) = std::path::absolute(plugin_dir) else {
            return;
        };
        for f in fonts {
            let bytes = match (&f.file, &f.bytes_b64) {
                (Some(rel), None) => {
                    if !valid_rel_asset_path(rel) {
                        self.log(plugin, format!("font {:?} dropped: invalid path", f.id));
                        continue;
                    }
                    let Ok(full) = std::path::absolute(base.join(rel)) else {
                        continue;
                    };
                    if !full.starts_with(&base) {
                        continue;
                    }
                    match read_bounded(&full, MAX_FONT_BYTES) {
                        Ok(b) => b,
                        Err(_) => {
                            self.log(
                                plugin,
                                format!("font {:?} dropped: cannot read {rel}", f.id),
                            );
                            continue;
                        }
                    }
                }
                (None, Some(b64)) => match abi::b64_decode(b64) {
                    Ok(b) if b.len() <= MAX_FONT_BYTES => b,
                    _ => {
                        self.log(
                            plugin,
                            format!("font {:?} dropped: invalid or oversized base64", f.id),
                        );
                        continue;
                    }
                },
                _ => continue,
            };
            if !matches!(
                bytes.get(..4),
                Some([0, 1, 0, 0] | b"OTTO" | b"true" | b"ttcf")
            ) {
                self.log(plugin, format!("font {:?} dropped: not TTF or OTF", f.id));
                continue;
            }
            self.send(Msg::RegisterFont(LoadedPluginFont {
                plugin: plugin.to_string(),
                id: f.id,
                bytes: bytes.into(),
            }));
        }
    }

    fn register_textures(&mut self, plugin: &str, plugin_dir: &Path, textures: Vec<TextureReg>) {
        let Ok(base) = std::path::absolute(plugin_dir) else {
            return;
        };
        for t in textures {
            let data = match t.source {
                TextureSource::File { path: rel } => {
                    if !valid_rel_asset_path(&rel) {
                        self.log(plugin, format!("texture {:?} dropped: invalid path", t.id));
                        continue;
                    }
                    let Ok(full) = std::path::absolute(base.join(&rel)) else {
                        continue;
                    };
                    if !full.starts_with(&base) {
                        continue;
                    }
                    match read_bounded(&full, MAX_FONT_BYTES) {
                        Ok(b) => TextureData::Encoded(b.into()),
                        Err(_) => {
                            self.log(
                                plugin,
                                format!("texture {:?} dropped: cannot read {rel}", t.id),
                            );
                            continue;
                        }
                    }
                }
                TextureSource::Rgba8 {
                    width,
                    height,
                    data_b64,
                } => {
                    let want = (width as usize) * (height as usize) * 4;
                    if want > MAX_TEX_BYTES {
                        continue;
                    }
                    match abi::b64_decode(&data_b64) {
                        Ok(b) if b.len() == want => TextureData::Rgba8 {
                            width,
                            height,
                            pixels: b.into(),
                        },
                        _ => {
                            self.log(
                                plugin,
                                format!("texture {:?} dropped: rgba8 size mismatch", t.id),
                            );
                            continue;
                        }
                    }
                }
            };
            self.send(Msg::RegisterTexture(LoadedPluginTexture {
                plugin: plugin.to_string(),
                id: t.id,
                data,
                filter: t.filter,
                wrap: t.wrap,
            }));
        }
    }

    fn panel(
        &mut self,
        plugin: &str,
        perms: &Permissions,
        panel: abi::Panel,
        pane: Option<String>,
    ) {
        let Some(s) = self.slots.iter_mut().find(|s| s.m.id == plugin) else {
            return;
        };
        if pane.as_ref().is_some_and(|id| {
            !s.m.panes.iter().any(|p| &p.id == id) && !s.m.views.iter().any(|v| &v.id == id)
        }) {
            let id = pane.unwrap_or_default();
            return self.log(
                plugin,
                format!("pane {id:?} dropped: the plugin does not declare it"),
            );
        }
        self.panel_seq += 1;
        let seq = self.panel_seq;
        let shape = [panel.cols, panel.cells.len()];
        match &pane {
            None => s.panel = seq,
            Some(id) => match s.panes.iter_mut().find(|p| &p.id == id) {
                Some(p) => {
                    if p.shape != shape {
                        (p.since, p.shape) = (seq, shape);
                    }
                    p.seq = seq;
                }
                None => s.panes.push(PaneSeq {
                    id: id.clone(),
                    since: seq,
                    seq,
                    shape,
                }),
            },
        }
        let cmds: Vec<String> = s.m.commands.iter().map(|c| c.id.clone()).collect();
        let (mut outside, mut undeclared) = (0, 0);
        let has_paths = panel.rows.iter().any(|r| r.path.is_some());
        let rows = panel
            .rows
            .into_iter()
            .map(|r| {
                let asked = r.path.is_some() || r.cmd.is_some();
                let path = r.path.filter(|_| perms.read).and_then(|p| {
                    let found = self.resolve(&p);
                    outside += usize::from(found.is_none());
                    found
                });
                let cmd = r.cmd.filter(|c| {
                    let ok = cmds.contains(c);
                    undeclared += usize::from(!ok);
                    ok
                });
                PanelRow {
                    text: cap(&r.text, abi::MAX_ROW_TEXT),
                    inert: asked && path.is_none() && cmd.is_none(),
                    path,
                    cmd,
                }
            })
            .collect();
        if has_paths && !perms.read {
            self.log(
                plugin,
                "panel paths denied: the plugin has no read permission".into(),
            );
        }
        if outside > 0 {
            self.log(
                plugin,
                format!("panel: {outside} row path outside the workspace dropped"),
            );
        }
        if undeclared > 0 {
            self.log(
                plugin,
                format!("panel: {undeclared} row command the plugin does not declare dropped"),
            );
        }
        let cells = panel
            .cells
            .into_iter()
            .map(|c| GridCell {
                text: cap(&c.text, abi::MAX_CELL_TEXT),
                fg: c.fg.as_deref().and_then(abi::color),
                bg: c.bg.as_deref().and_then(abi::color),
                mark: c.mark,
            })
            .collect();
        let (widgets, canvas, camera_3d) =
            if (!panel.widgets.is_empty() || panel.canvas.is_some() || panel.camera_3d.is_some())
                && !perms.visual
            {
                self.log(
                    plugin,
                    "panel widgets/canvas denied: the plugin has no visual permission".into(),
                );
                (Vec::new(), None, None)
            } else {
                (panel.widgets, panel.canvas, panel.camera_3d)
            };
        self.send(Msg::Panel {
            plugin: plugin.to_string(),
            pane,
            panel: PanelModel {
                title: cap(&panel.title, abi::MAX_TITLE),
                rows,
                seq,
                cols: panel.cols,
                cells,
                widgets,
                canvas,
                camera_3d,
            },
        });
    }

    fn create(&mut self, plugin: &str, c: Create) {
        let dir = if c.dir.is_empty() { "." } else { &c.dir };
        let made = match self.resolve(dir) {
            None => Err(format!("{} is outside the workspace", c.dir)),
            Some(_) if !abi::plain_name(&c.name) => {
                Err(format!("{:?} is not a plain file name", c.name))
            }
            Some(dir) => {
                let (stem, ext) = base_name(&c.name);
                iron_sheets_core::ops::create_note(&dir, stem, ext, &c.text)
                    .map_err(|e| e.to_string())
            }
        };
        match made {
            Ok(path) => self.send(Msg::Open { path, line: None }),
            Err(e) => self.log(plugin, format!("create failed: {e}")),
        }
    }

    fn decorate(&mut self, stop: &AtomicBool) {
        let jobs = std::mem::take(&mut self.decos);
        let Some(generation) = jobs.iter().map(|j| j.0).max() else {
            return;
        };
        let mut jobs: Vec<DecoItem> = jobs
            .into_iter()
            .filter(|j| j.0 == generation)
            .map(|j| j.1)
            .collect();
        while !jobs.is_empty() && !stop.load(Ordering::Relaxed) {
            let mut size = 0;
            let n = jobs
                .iter()
                .take(DECO_ITEMS)
                .take_while(|it| {
                    size += it.text.len();
                    size <= DECO_BATCH
                })
                .count()
                .max(1);
            let ev = Event::Decorate {
                items: jobs.drain(..n).collect(),
            };
            let mut got: FxHashMap<u64, Vec<Deco>> = FxHashMap::default();
            for i in 0..self.slots.len() {
                let plugin_id = self.slots[i].m.id.clone();
                if self.slots[i].m.events.decorate && self.slots[i].m.permissions.read {
                    for d in self.call(i, &ev) {
                        got.entry(d.key)
                            .or_default()
                            .extend(d.decos.iter().map(|s| build_deco(&plugin_id, s)));
                    }
                }
            }
            let Event::Decorate { items } = ev else {
                return;
            };
            for item in items {
                let mut decos = got.remove(&item.key).unwrap_or_default();
                decos.sort_by_key(|d| d.range.start);
                self.send(Msg::Decorated {
                    generation,
                    key: item.key,
                    decos: decos.into(),
                });
            }
        }
    }

    fn send(&mut self, m: Msg) {
        self.sent |= self.tx.send(m).is_ok();
    }

    fn handle(&mut self, job: Job) {
        match job {
            Job::Grants(g) => self.set_grants(g),
            Job::Reload => self.list(),
            Job::Roots(r) => {
                self.env.lock().roots = r.clone();
                let ev = Event::Start {
                    roots: r,
                    api: API,
                    api_minor: abi::API_MINOR,
                };
                for i in 0..self.slots.len() {
                    if self.slots[i].plugin.is_some() {
                        self.call(i, &ev);
                    }
                }
                self.start_startup();
            }
            Job::Command {
                plugin,
                cmd,
                arg,
                active,
            } => {
                let ev = Event::Command { cmd, arg, active };
                if let Some(i) = self.slots.iter().position(|s| s.m.id == plugin) {
                    self.call(i, &ev);
                }
            }
            Job::Retry(id) => {
                if let Some(i) = self.slots.iter().position(|s| s.m.id == id) {
                    self.slots[i].failed = false;
                    self.slots[i].plugin = None;
                    let ev = Event::Start {
                        roots: self.roots(),
                        api: API,
                        api_minor: abi::API_MINOR,
                    };
                    self.call(i, &ev);
                    self.sync_loaded_slot(i);
                    self.emit_host_flags();
                }
            }
            Job::Uninstall { dir, name } => {
                self.slots.retain(|s| s.m.dir != dir);
                self.emit_host_flags();
                let error = iron_sheets_core::ops::trash(&dir).err();
                let failed = error.is_some();
                self.send(Msg::Uninstalled {
                    name,
                    error: error.map(|e| e.to_string()),
                });
                if failed {
                    self.list();
                }
            }
            Job::Panels => {
                let start = Event::Start {
                    roots: self.roots(),
                    api: API,
                    api_minor: abi::API_MINOR,
                };
                for i in 0..self.slots.len() {
                    let s = &self.slots[i];
                    if s.m.events.panel && s.plugin.is_none() && !s.failed {
                        self.call(i, &start);
                    }
                }
            }
            Job::PanelRow {
                plugin,
                pane,
                row,
                seq,
            } => {
                let at = pane.clone();
                self.click(
                    &plugin,
                    at.as_deref(),
                    seq,
                    Event::PanelRow { row, pane },
                    "row",
                );
            }
            Job::PanelCell {
                plugin,
                pane,
                cell,
                seq,
            } => {
                let at = Some(pane.clone());
                self.click(
                    &plugin,
                    at.as_deref(),
                    seq,
                    Event::PanelCell { cell, pane },
                    "cell",
                );
            }
            Job::PaneOpen {
                plugin,
                pane,
                active,
            } => {
                let i = self.slots.iter().position(|s| {
                    s.m.id == plugin
                        && (s.m.panes.iter().any(|p| p.id == pane)
                            || s.m.views.iter().any(|v| v.id == pane))
                });
                if let Some(i) = i {
                    self.call(i, &Event::PaneOpen { pane, active });
                }
            }
            Job::Live => {
                let snaps = std::mem::take(&mut *self.snapshots.lock());
                for (path, doc) in snaps {
                    let Some((version, text, changed)) = doc else {
                        self.fired.remove(&path);
                        self.env.lock().live.remove(&path);
                        continue;
                    };
                    let old = self.env.lock().live.insert(path.clone(), (version, text));
                    let new = old.is_none_or(|o| o.0 != version);
                    if changed && new && self.fired.get(&path) != Some(&version) {
                        self.handle(Job::DocChanged(path, version));
                    }
                }
            }
            Job::Save(path) => self.dispatch(&Event::Save { path }, |m| m.events.save),
            Job::DocChanged(path, version) => {
                self.fired.insert(path.clone(), version);
                let due = Instant::now() + self.doc_debounce();
                match self.docs.iter_mut().find(|d| d.0 == path) {
                    Some(d) => (d.1, d.2) = (version, due),
                    None => self.docs.push((path, version, due)),
                }
            }
            Job::FsChanged => {
                self.index_gen += 1;
                self.index.get_or_insert(Instant::now() + INDEX_DEBOUNCE);
            }
            Job::Index(ix) => self.env.lock().index = Some(ix),
            Job::AppInfo(info) => self.env.lock().app_info = info,
            Job::ThemeChanged(snap) => {
                self.env.lock().theme = Some(snap.clone());
                let ev = Event::ThemeChanged(snap);
                self.dispatch(&ev, |m| {
                    m.events.theme_changed && (m.permissions.theme || m.permissions.visual)
                });
            }
            Job::EditorSnap(snap) => self.handle_editor_snap(*snap),
            Job::Tick(tick) => self.handle_tick(tick),
            Job::InputEvent(ev) => match &ev {
                Event::Key { .. }
                | Event::Pointer { .. }
                | Event::Camera { .. }
                | Event::Focus { .. } => {
                    self.dispatch(&ev, |m| m.permissions.input && m.events.input);
                }
                Event::TabSwitch { .. } => {
                    self.dispatch(&ev, |m| {
                        m.permissions.input && (m.events.tab_switch || m.events.input)
                    });
                }
                _ => {}
            },
            Job::WidgetAction {
                plugin,
                surface,
                id,
                value,
            } => {
                if let Some(i) = self.slots.iter().position(|s| s.m.id == plugin) {
                    self.call(i, &Event::WidgetAction { surface, id, value });
                }
            }
            Job::ContextMenu {
                plugin,
                item,
                path,
                selection,
                text,
                surface,
            } => {
                if let Some(i) = self.slots.iter().position(|s| s.m.id == plugin) {
                    let read = self.slots[i].m.permissions.read;
                    self.call(
                        i,
                        &Event::ContextMenu {
                            item,
                            path: if read { path } else { None },
                            selection: if read { selection } else { None },
                            text: if read { text } else { None },
                            surface,
                        },
                    );
                }
            }
            Job::ShaderError {
                plugin,
                shader,
                error,
            } => {
                if let Some(i) = self.slots.iter().position(|s| s.m.id == plugin) {
                    self.call(i, &Event::ShaderError { shader, error });
                }
            }
            Job::HttpDone {
                plugin,
                id,
                outcome,
            } => {
                let ev = match outcome {
                    Ok(out) => Event::HttpResponse {
                        id,
                        ok: true,
                        status: Some(out.status),
                        headers: out.headers,
                        body: out.body,
                        truncated: out.truncated,
                        error: None,
                    },
                    Err(e) => {
                        let msg = match e {
                            HostError::BadRequest => "bad request",
                            HostError::Denied => "denied",
                            HostError::Unavailable => "unavailable",
                            HostError::NotFound => "not found",
                            HostError::TooLarge => "too large",
                        };
                        Event::HttpResponse {
                            id,
                            ok: false,
                            status: None,
                            headers: BTreeMap::new(),
                            body: String::new(),
                            truncated: false,
                            error: Some(msg.to_string()),
                        }
                    }
                };
                if let Some(i) = self.slots.iter().position(|s| s.m.id == plugin) {
                    self.call(i, &ev);
                }
            }
            #[cfg(test)]
            Job::Ping => self.pong = true,
            Job::Decorate {
                generation,
                key,
                text,
                skip,
            } => self.decos.push((generation, DecoItem { key, text, skip })),
        }
    }

    fn click(&mut self, plugin: &str, pane: Option<&str>, seq: u64, ev: Event, what: &str) {
        let Some(i) = self.slots.iter().position(|s| s.m.id == plugin) else {
            return;
        };
        match self.slots[i].seqs(pane, matches!(ev, Event::PanelCell { .. })) {
            Some(s) if s.contains(&seq) => {
                self.call(i, &ev);
            }
            Some(_) => self.log(plugin, format!("panel {what} dropped: the panel changed")),
            None => {}
        }
    }

    fn handle_editor_snap(&mut self, snap: EditorSnapshot) {
        self.env.lock().editor = snap.clone();
        let ev = Event::ViewportChanged(Box::new(snap));
        self.dispatch(&ev, |m| m.permissions.read && m.events.viewport);
    }

    fn handle_tick(&mut self, tick: TickData) {
        let now = Instant::now();
        for i in 0..self.slots.len() {
            let (want_input, hz, last, thresh, was_idle) = {
                let s = &self.slots[i];
                if s.failed || !runnable(&s.m, self.grants.get(&s.m.id)) || !s.m.permissions.input {
                    continue;
                }
                (
                    s.m.events.input,
                    s.tick_hz.unwrap_or(0),
                    s.last_tick,
                    s.idle_threshold_ms,
                    s.was_idle,
                )
            };
            if want_input {
                let is_idle = tick.idle_ms >= thresh;
                if is_idle != was_idle {
                    self.slots[i].was_idle = is_idle;
                    self.call(
                        i,
                        &Event::Idle {
                            idle_ms: tick.idle_ms,
                            active: is_idle,
                        },
                    );
                }
            }
            if hz > 0 {
                let period = Duration::from_secs_f64(1.0 / f64::from(hz));
                if last.is_none_or(|t| now.saturating_duration_since(t) >= period) {
                    self.slots[i].last_tick = Some(now);
                    let ev = Event::Tick {
                        time_s: tick.time_s,
                        dt_s: tick.dt_s,
                        frame: tick.frame,
                        viewport: tick.viewport,
                        pointer: tick.pointer,
                        pointer_down: tick.pointer_down,
                        scroll_delta: tick.scroll_delta,
                        idle_ms: tick.idle_ms,
                        focused: tick.focused,
                        caret: tick.caret,
                    };
                    self.call(i, &ev);
                }
            }
        }
    }

    fn doc_debounce(&self) -> Duration {
        debounce(
            self.slots
                .iter()
                .filter(|s| s.m.events.doc_changed && runnable(&s.m, self.grants.get(&s.m.id)))
                .map(|s| s.m.events.doc_changed_ms),
        )
    }

    fn fire_due(&mut self, now: Instant) {
        let (due, later) = std::mem::take(&mut self.docs)
            .into_iter()
            .partition(|d| d.2 <= now);
        self.docs = later;
        for (path, version, _) in due {
            self.dispatch(&Event::DocChanged { path, version }, |m| {
                m.events.doc_changed
            });
        }
        if self.index.is_some_and(|t| t <= now) {
            self.index = None;
            let generation = self.index_gen;
            self.dispatch(&Event::IndexChanged { generation }, |m| m.events.index);
        }
    }

    fn next_due(&self) -> Option<Instant> {
        self.docs.iter().map(|d| d.2).chain(self.index).min()
    }
}

pub(super) fn debounce(asked: impl Iterator<Item = Option<u64>>) -> Duration {
    asked
        .flatten()
        .map(|ms| Duration::from_millis(ms.max(iron_sheets_core::plugins::MIN_DOC_CHANGED_MS)))
        .fold(DOC_DEBOUNCE, Duration::min)
}

pub struct Spawn {
    pub dir: PathBuf,
    pub grants: Grants,
    pub roots: Vec<PathBuf>,
    pub index: Option<Arc<RwLock<Index>>>,
    pub wakes: Arc<AtomicUsize>,
    pub busy: Arc<AtomicUsize>,
    pub stop: Arc<AtomicBool>,
    pub snapshots: Snapshots,
    pub jobs_tx: Option<Sender<Job>>,
}

pub fn run(rx: Receiver<Job>, tx: Sender<Msg>, waker: Arc<dyn Waker>, sp: Spawn) {
    let deny = sp.dir.parent().map(PathBuf::from);
    let mut w = Worker {
        dir: sp.dir,
        grants: sp.grants,
        env: Arc::new(Mutex::new(Env {
            roots: sp.roots,
            index: sp.index,
            deny,
            live: FxHashMap::default(),
            reads: Vec::new(),
            app_info: AppInfoSnap::default(),
            theme: None,
            editor: EditorSnapshot::default(),
        })),
        rate_limiter: Arc::new(Mutex::new(RateLimiter::default())),
        jobs_tx: sp.jobs_tx,
        slots: Vec::new(),
        tx,
        sent: false,
        docs: Vec::new(),
        index: None,
        index_gen: 0,
        decos: Vec::new(),
        panel_seq: 0,
        snapshots: sp.snapshots,
        fired: FxHashMap::default(),
        started_at: Instant::now(),
        last_host_flags: (0, false, false),
        #[cfg(test)]
        pong: false,
    };
    w.list();
    waker.wake();
    w.sent = false;
    loop {
        let first = match w.next_due() {
            Some(t) => rx.recv_timeout(t.saturating_duration_since(Instant::now())),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        sp.wakes.fetch_add(1, Ordering::Relaxed);
        let mut batch = match first {
            Ok(j) => vec![j],
            Err(RecvTimeoutError::Timeout) => Vec::new(),
            Err(RecvTimeoutError::Disconnected) => return,
        };
        batch.extend(rx.try_iter());
        let mut last_snap: Option<EditorSnapshot> = None;
        let mut last_tick: Option<TickData> = None;
        let mut pending_cam: Option<Event> = None;
        let flush_cam = |w: &mut Worker, pending: &mut Option<Event>| {
            if let Some(ev) = pending.take() {
                w.handle(Job::InputEvent(ev));
            }
        };
        for j in batch {
            if sp.stop.load(Ordering::Relaxed) {
                return;
            }
            match j {
                Job::EditorSnap(s) => last_snap = Some(*s),
                Job::Tick(t) => last_tick = Some(t),
                Job::InputEvent(ev @ Event::Camera { .. }) => {
                    let same_pane = matches!(
                        (&pending_cam, &ev),
                        (
                            Some(Event::Camera { pane: a, .. }),
                            Event::Camera { pane: b, .. }
                        ) if a == b
                    );
                    if !same_pane {
                        flush_cam(&mut w, &mut pending_cam);
                    }
                    pending_cam = Some(ev);
                }
                j => {
                    flush_cam(&mut w, &mut pending_cam);
                    let counted = matches!(
                        j,
                        Job::Command { .. }
                            | Job::Retry(_)
                            | Job::PanelRow { .. }
                            | Job::PanelCell { .. }
                            | Job::PaneOpen { .. }
                    );
                    w.handle(j);
                    if counted {
                        sp.busy.fetch_sub(1, Ordering::Relaxed);
                    }
                }
            }
        }
        flush_cam(&mut w, &mut pending_cam);
        if let Some(snap) = last_snap {
            w.handle_editor_snap(snap);
        }
        if let Some(tick) = last_tick {
            w.handle_tick(tick);
        }
        w.fire_due(Instant::now());
        w.decorate(&sp.stop);
        #[cfg(test)]
        if std::mem::take(&mut w.pong) {
            w.send(Msg::Pong);
        }
        if std::mem::take(&mut w.sent) {
            waker.wake();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_set_by_two_windows_at_once_are_all_kept() {
        let t = tempfile::tempdir().unwrap();
        std::thread::scope(|s| {
            for w in 0..2 {
                let dir = t.path();
                s.spawn(move || {
                    for i in 0..20 {
                        assert!(kv_set(dir, &format!("{w}-{i}"), i.into()).is_ok());
                    }
                });
            }
        });
        assert_eq!(load_kv_map(t.path()).map(|m| m.len()).ok(), Some(40));
    }
}
