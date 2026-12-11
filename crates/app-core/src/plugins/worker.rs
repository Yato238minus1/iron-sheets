use super::abi::{
    self, Active, Answer, Create, DecoItem, Decorations, Event, HostError, HostReq, MAX_NOTE,
    MAX_SETTINGS, MAX_STATE, NoteEntry, Reply, Span, Style,
};
use super::host::{Failure, Host, Plugin};
use super::module::{GridCell, PanelModel, PanelRow, PluginSettingItem};
use super::visual::{ResolvedEffectsPatch, resolve_galaxy, resolve_patch};
use crate::modules::{Deco, DecoStyle};
use crate::platform::Waker;
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use iron_sheets_core::config::PluginGrant;
use iron_sheets_core::index::Index;
use iron_sheets_core::plugins::{API, Manifest, Permissions, discover};
use iron_sheets_core::textio::{BoundedLoadError, load_text_bounded};
use parking_lot::{Mutex, RwLock};
use rustc_hash::{FxHashMap, FxHashSet};
use std::borrow::Cow;
use std::collections::BTreeMap;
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
    let p = m.permissions;
    (g.read >= p.read && g.write >= p.write && g.visual >= p.visual).then_some(p)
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
    Decorate {
        generation: u64,
        key: u64,
        text: String,
        skip: Vec<Span>,
    },
}

pub type Edits = Vec<(Range<usize>, String)>;
pub type Snapshot = Option<(u64, Arc<str>, bool)>;
pub type Snapshots = Arc<Mutex<FxHashMap<PathBuf, Snapshot>>>;

#[derive(Debug, PartialEq)]
pub enum Msg {
    Listed(Listing),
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
    Effects {
        plugin: String,
        patch: ResolvedEffectsPatch,
    },
    Settings {
        plugin: String,
        settings: Vec<PluginSettingItem>,
    },
    ClearEffects {
        plugin: String,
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

struct Bridge {
    id: String,
    plugin_dir: PathBuf,
    perms: Permissions,
    tx: Sender<Msg>,
    env: Arc<Mutex<Env>>,
}

fn load_plugin_state(dir: &Path) -> Result<Answer, HostError> {
    let path = dir.join("state.json");
    match std::fs::read_to_string(&path) {
        Ok(text) if text.len() > MAX_STATE => Err(HostError::TooLarge),
        Ok(text) => Ok(Answer::Text(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Answer::Text(String::new())),
        Err(_) => Err(HostError::Unavailable),
    }
}

fn save_plugin_state(dir: &Path, data: &str) -> Result<Answer, HostError> {
    if data.len() > MAX_STATE {
        return Err(HostError::TooLarge);
    }
    let tmp = dir.join(".state.tmp");
    let target = dir.join("state.json");
    if std::fs::write(&tmp, data.as_bytes()).is_err() {
        return Err(HostError::Unavailable);
    }
    if std::fs::rename(&tmp, &target).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return Err(HostError::Unavailable);
    }
    Ok(Answer::Done)
}

#[cfg(test)]
pub(super) fn run_bridge_for_test(plugin_dir: PathBuf, tx: Sender<Msg>) -> Box<dyn Host> {
    Box::new(Bridge {
        id: "test".into(),
        plugin_dir,
        perms: Permissions::default(),
        tx,
        env: Arc::default(),
    })
}

impl Host for Bridge {
    fn request(&mut self, req: HostReq) -> Result<Answer, HostError> {
        match req {
            HostReq::Log { text } => {
                let _ = self.tx.send(Msg::Log {
                    plugin: self.id.clone(),
                    line: cap(&text, MAX_LOG_LINE),
                });
                Ok(Answer::Done)
            }
            HostReq::LoadState => load_plugin_state(&self.plugin_dir),
            HostReq::SaveState { data } => save_plugin_state(&self.plugin_dir, &data),
            other => {
                if !self.perms.read {
                    return Err(HostError::Denied);
                }
                let mut env = self.env.lock();
                match other {
                    HostReq::ReadNote { path, live: false } => read_note(&env, &path),
                    HostReq::ReadNote { path, live: true } => read_live(&mut env, &path),
                    HostReq::ListNotes { under } => list_notes(&env, under.as_deref()),
                    HostReq::Links { path } => links(&env, &path, false),
                    HostReq::Backlinks { path } => links(&env, &path, true),
                    HostReq::Log { .. } | HostReq::LoadState | HostReq::SaveState { .. } => {
                        unreachable!()
                    }
                }
            }
        }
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
        Event::Start { api, .. } => Event::Start {
            roots: Vec::new(),
            api,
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
        e => e,
    }
}

struct Slot {
    m: Manifest,
    plugin: Option<Plugin>,
    failed: bool,
    panel: u64,
    panes: Vec<PaneSeq>,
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
                self.panes
                    .iter()
                    .find(|p| p.id == id)
                    .map_or(0..=0, |p| if cell { p.since..=p.seq } else { p.seq..=p.seq })
            }),
        }
    }
}

struct Worker {
    dir: PathBuf,
    grants: Grants,
    env: Arc<Mutex<Env>>,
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

    fn start_visual_plugins(&mut self) {
        let ev = Event::Start {
            roots: self.roots(),
            api: API,
        };
        for i in 0..self.slots.len() {
            let s = &self.slots[i];
            if s.m.permissions.visual
                && s.plugin.is_none()
                && !s.failed
                && runnable(&s.m, self.grants.get(&s.m.id))
            {
                self.call(i, &ev);
            }
        }
    }

    fn list(&mut self) {
        let found = discover(&self.dir);
        self.slots = found
            .iter()
            .filter_map(|r| r.as_ref().ok())
            .map(|m| Slot {
                m: m.clone(),
                plugin: None,
                failed: false,
                panel: 0,
                panes: Vec::new(),
            })
            .collect();
        self.send(Msg::Listed(found));
        self.start_visual_plugins();
    }

    fn set_grants(&mut self, grants: Grants) {
        self.grants = grants;
        let mut cleared = Vec::new();
        for s in &mut self.slots {
            if !runnable(&s.m, self.grants.get(&s.m.id)) {
                s.plugin = None;
                cleared.push(s.m.id.clone());
            }
        }
        for plugin in cleared {
            self.send(Msg::ClearEffects { plugin });
        }
        self.start_visual_plugins();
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
        let s = &mut self.slots[i];
        let mut replies = Vec::new();
        let result = catch_unwind(AssertUnwindSafe(|| {
            if s.plugin.is_none() {
                let bridge = Bridge {
                    id: s.m.id.clone(),
                    plugin_dir: s.m.dir.clone(),
                    perms,
                    tx,
                    env,
                };
                let mut p = Plugin::load(&s.m, Box::new(bridge))?;
                let r = p.call(&start);
                if r.is_ok() || !p.failed() {
                    s.plugin = Some(p);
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
        }
        let mut decos = Vec::new();
        let decorating = matches!(*ev, Event::Decorate { .. });
        for (mut r, reads) in replies {
            decos.append(&mut r.decorations);
            r.invalidate_decorations &= !decorating;
            self.effects(&plugin, perms, r, &reads);
        }
        match result {
            Ok(()) => {
                let ms = t.elapsed().as_millis().min(u32::MAX as u128) as u32;
                self.send(Msg::Ran { plugin, ms });
            }
            Err(Failure(reason)) if host_side => {
                self.log(&plugin, format!("event not sent: {reason}"))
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

    fn effects(&mut self, plugin: &str, perms: Permissions, r: Reply, reads: &[(PathBuf, u64)]) {
        if let Some(text) = r.toast {
            self.send(Msg::Toast {
                plugin: plugin.to_string(),
                text,
            });
        }
        if r.invalidate_decorations {
            self.send(Msg::Invalidate);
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
        if let Some(fx) = r.effects {
            if !perms.visual {
                self.log(plugin, denied("effects", "visual"));
            } else {
                let cmds: Vec<String> = self
                    .slots
                    .iter()
                    .find(|s| s.m.id == plugin)
                    .map(|s| s.m.commands.iter().map(|c| c.id.clone()).collect())
                    .unwrap_or_default();
                let (patch, bad_cmds) = resolve_patch(plugin, fx, &cmds);
                for c in bad_cmds {
                    self.log(
                        plugin,
                        format!("effects: undeclared command {c:?} dropped"),
                    );
                }
                self.send(Msg::Effects {
                    plugin: plugin.to_string(),
                    patch,
                });
            }
        }
        if let Some(items) = r.settings {
            let cmds: Vec<String> = self
                .slots
                .iter()
                .find(|s| s.m.id == plugin)
                .map(|s| s.m.commands.iter().map(|c| c.id.clone()).collect())
                .unwrap_or_default();
            let mut settings = Vec::new();
            for item in items.into_iter().take(MAX_SETTINGS) {
                if !cmds.iter().any(|c| c == &item.cmd) {
                    self.log(
                        plugin,
                        format!("settings: undeclared command {:?} dropped", item.cmd),
                    );
                    continue;
                }
                settings.push(PluginSettingItem {
                    group: cap(&item.group, 80),
                    label: cap(&item.label, 80),
                    cmd: item.cmd,
                    checked: item.checked,
                    value: item.value.map(|v| cap(&v, 40)),
                    button: item.button.map(|b| cap(&b, 40)),
                });
            }
            self.send(Msg::Settings {
                plugin: plugin.to_string(),
                settings,
            });
        }
    }

    fn panel(&mut self, plugin: &str, perms: Permissions, panel: abi::Panel, pane: Option<String>) {
        let Some(s) = self.slots.iter_mut().find(|s| s.m.id == plugin) else {
            return;
        };
        if pane.as_ref().is_some_and(|id| !s.m.panes.iter().any(|p| &p.id == id)) {
            let id = pane.unwrap_or_default();
            return self.log(plugin, format!("pane {id:?} dropped: the plugin does not declare it"));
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
        let galaxy = match panel.galaxy {
            Some(_) if !perms.visual => {
                self.log(plugin, "galaxy pane denied: the plugin has no visual permission".into());
                None
            }
            Some(g) => {
                let filter_cap = cap(&g.filter, abi::MAX_TITLE);
                let (resolved, bad) = resolve_galaxy(plugin, g, &cmds, filter_cap);
                if bad {
                    self.log(
                        plugin,
                        "galaxy: undeclared solar_toggle_cmd dropped".into(),
                    );
                }
                Some(resolved)
            }
            None => None,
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
                galaxy,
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
                let m = &self.slots[i].m;
                if m.events.decorate && m.permissions.read {
                    for d in self.call(i, &ev) {
                        got.entry(d.key)
                            .or_default()
                            .extend(d.decos.iter().map(|s| Deco {
                                range: s.range[0]..s.range[1],
                                style: style(s.style),
                            }));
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
                let ev = Event::Start { roots: r, api: API };
                for i in 0..self.slots.len() {
                    if self.slots[i].plugin.is_some() {
                        self.call(i, &ev);
                    }
                }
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
                    };
                    self.call(i, &ev);
                }
            }
            Job::Panels => {
                let start = Event::Start {
                    roots: self.roots(),
                    api: API,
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
                self.click(&plugin, at.as_deref(), seq, Event::PanelRow { row, pane }, "row");
            }
            Job::PanelCell {
                plugin,
                pane,
                cell,
                seq,
            } => {
                let at = Some(pane.clone());
                self.click(&plugin, at.as_deref(), seq, Event::PanelCell { cell, pane }, "cell");
            }
            Job::PaneOpen {
                plugin,
                pane,
                active,
            } => {
                let i = self.slots.iter().position(|s| {
                    s.m.id == plugin && s.m.panes.iter().any(|p| p.id == pane)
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
        })),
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
        for j in batch {
            if sp.stop.load(Ordering::Relaxed) {
                return;
            }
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
