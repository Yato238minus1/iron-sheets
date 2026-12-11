use super::abi::{Active, MAX_TOAST, Mark};
use super::visual::{
    ActiveVisualEffects, PluginVisualState, ResolvedCrtBoot, ResolvedEffectsPatch,
    ResolvedGalaxyPane, merge_effects,
};
use super::worker::{
    self, Edits, Grants, Job, Msg, Snapshot, Snapshots, Spawn, cap, granted, runnable,
};
use crate::command::Command;
use crate::docs::Doc;
use crate::editor::transaction::{Edit, Origin, Transaction};
use crate::i18n::{fill, tr, trn};
use crate::modules::{Deco, Module, ModuleCx, PLUGINS};
use crate::platform::Waker;
use crate::state::{AppState, CoreMut};
use crossbeam_channel::{Receiver, Sender, TryRecvError, unbounded};
use iron_sheets_core::index::Index;
use iron_sheets_core::plugins::{Events, Manifest, plugins_dir};
use iron_sheets_core::watch::FsEvent;
use parking_lot::RwLock;
use rustc_hash::{FxBuildHasher, FxHashMap, FxHashSet};
use std::any::Any;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::hash::BuildHasher;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

pub const SLOW_MS: u32 = 100;
pub const LOG_LINES: usize = 20;
pub const MAX_CACHED: usize = 20_000;
const MAX_NAME: usize = 40;
const MAX_CMD_TITLE: usize = 80;
const MAX_REASON: usize = 300;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginCmd {
    pub id: Arc<str>,
    pub title: String,
    pub plugin: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginState {
    New,
    Enabled,
    Disabled,
    Failed(String),
    Slow(u32),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PanelModel {
    pub title: String,
    pub rows: Vec<PanelRow>,
    pub seq: u64,
    pub cols: usize,
    pub cells: Vec<GridCell>,
    pub galaxy: Option<ResolvedGalaxyPane>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GridCell {
    pub text: String,
    pub fg: Option<[u8; 3]>,
    pub bg: Option<[u8; 3]>,
    pub mark: Option<Mark>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaneState<'a> {
    Off,
    Loading,
    Missing,
    NotRunning,
    Failed(&'a str),
    Waiting,
    Ready(&'a PanelModel),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelRow {
    pub text: String,
    pub path: Option<PathBuf>,
    pub cmd: Option<String>,
    pub inert: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelLine {
    Header(usize),
    Row(usize, usize),
    Empty(usize),
    Failed(usize),
}

pub struct PanelView {
    sections: Vec<(usize, usize, bool)>,
}

impl PanelView {
    pub fn len(&self) -> usize {
        self.sections
            .iter()
            .map(|&(_, rows, failed)| 1 + if failed { 1 } else { rows.max(1) })
            .sum()
    }

    pub fn is_empty(&self) -> bool {
        self.sections.is_empty()
    }

    pub fn line(&self, mut i: usize) -> Option<PanelLine> {
        for &(p, rows, failed) in &self.sections {
            let body = if failed { 1 } else { rows.max(1) };
            match i {
                0 => return Some(PanelLine::Header(p)),
                _ if i <= body => {
                    return Some(match (failed, rows) {
                        (true, _) => PanelLine::Failed(p),
                        (false, 0) => PanelLine::Empty(p),
                        _ => PanelLine::Row(p, i - 1),
                    });
                }
                _ => i -= 1 + body,
            }
        }
        None
    }

    pub fn step(&self, host: &PluginHost, from: Option<usize>, dir: isize) -> Option<usize> {
        let ok = |i: &usize| self.line(*i).and_then(|l| host.line_command(l)).is_some();
        if dir > 0 {
            (from.map_or(0, |f| f + 1)..self.len()).find(ok).or(from)
        } else {
            (0..from.unwrap_or(self.len())).rev().find(ok).or(from)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginSettingItem {
    pub group: String,
    pub label: String,
    pub cmd: String,
    pub checked: Option<bool>,
    pub value: Option<String>,
    pub button: Option<String>,
}

#[derive(Debug)]
pub struct PluginInfo {
    pub dir: PathBuf,
    pub manifest: Result<Manifest, String>,
    pub failed: Option<String>,
    pub last_ms: Option<u32>,
    pub log: VecDeque<String>,
    pub panel: Option<PanelModel>,
    pub panes: Vec<(String, PanelModel)>,
    pub settings: Vec<PluginSettingItem>,
}

impl PluginInfo {
    pub fn id(&self) -> String {
        match &self.manifest {
            Ok(m) => m.id.clone(),
            Err(_) => self
                .dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        }
    }

    pub fn name(&self) -> String {
        match &self.manifest {
            Ok(m) if !m.name.trim().is_empty() => cap(&m.name, MAX_NAME),
            Ok(m) => cap(&m.id, MAX_NAME),
            Err(_) => cap(&self.id(), MAX_NAME),
        }
    }
}

type Notice = (String, Option<(&'static str, Command)>, u64);

fn plugin_cmd(id: String) -> Command {
    Command::Plugin {
        id: id.into(),
        arg: String::new(),
    }
}

#[derive(Default)]
pub struct PluginHost {
    dir: Option<PathBuf>,
    grants: Grants,
    roots: Vec<PathBuf>,
    tx: Option<Sender<Job>>,
    rx: Option<Receiver<Msg>>,
    waker: Option<Arc<dyn Waker>>,
    plugins: Option<Vec<PluginInfo>>,
    commands: Vec<PluginCmd>,
    notices: Vec<Notice>,
    reviewed: bool,
    busy: Arc<AtomicUsize>,
    wakes: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    index: Option<Arc<RwLock<Index>>>,
    pub(super) acts: Vec<Msg>,
    decorates: bool,
    cache: FxHashMap<u64, Arc<[Deco]>>,
    queued: RefCell<FxHashSet<u64>>,
    epoch: u64,
    generation: u64,
    panels_asked: bool,
    panel_gen: u64,
    panes_asked: FxHashSet<String>,
    live: bool,
    pub(super) live_sent: FxHashMap<PathBuf, u64>,
    pub(super) snapshots: Snapshots,
    effects_by_plugin: std::collections::BTreeMap<String, PluginVisualState>,
    active_effects: ActiveVisualEffects,
    global_boot_seq: u64,
    last_boot: Option<ResolvedCrtBoot>,
    effects_gen: u64,
}

fn edit_tx(
    doc: Option<&Doc>,
    version: u64,
    live: bool,
    mut edits: Edits,
) -> Result<Transaction, String> {
    let doc = doc.ok_or("the note is not open")?;
    if doc.version != version {
        return Err(format!(
            "the note changed (version {version}, now {})",
            doc.version
        ));
    }
    if doc.is_dirty() && !live {
        return Err("the note has unsaved changes".to_string());
    }
    edits.sort_by_key(|e| e.0.start);
    let tx = Transaction {
        edits: edits
            .into_iter()
            .map(|(range, insert)| Edit { range, insert })
            .collect(),
        select: None,
        origin: Origin::Command,
    };
    tx.validate(&doc.text).map_err(|e| e.to_string())?;
    Ok(tx)
}

impl Drop for PluginHost {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl PluginHost {
    pub fn configure(&mut self, dir: PathBuf, grants: Grants) {
        self.dir = Some(dir);
        if grants != self.grants {
            self.grants = grants.clone();
            self.send(Job::Grants(grants));
            self.panels_asked = false;
            self.panes_asked.clear();
            self.panel_gen += 1;
            self.recompute();
            self.prune_disabled_effects();
            self.invalidate();
        }
        self.spawn();
    }

    pub fn set_index(&mut self, ix: &Arc<RwLock<Index>>) {
        if self.index.as_ref().is_some_and(|i| Arc::ptr_eq(i, ix)) {
            return;
        }
        self.index = Some(ix.clone());
        self.send(Job::Index(ix.clone()));
    }

    fn invalidate(&mut self) {
        if !self.decorates && self.cache.is_empty() {
            return;
        }
        self.generation += 1;
        self.epoch += 1;
        self.cache.clear();
        self.queued.get_mut().clear();
    }

    pub fn cached(&self) -> usize {
        self.cache.len()
    }

    fn spawn(&mut self) {
        let (None, Some(waker), Some(dir)) = (&self.tx, &self.waker, &self.dir) else {
            return;
        };
        let (jtx, jrx) = unbounded();
        let (mtx, mrx) = unbounded();
        let waker = waker.clone();
        let sp = Spawn {
            dir: dir.clone(),
            grants: self.grants.clone(),
            roots: self.roots.clone(),
            index: self.index.clone(),
            wakes: self.wakes.clone(),
            busy: self.busy.clone(),
            stop: {
                self.stop = Arc::new(AtomicBool::new(false));
                self.stop.clone()
            },
            snapshots: {
                self.snapshots = Snapshots::default();
                self.snapshots.clone()
            },
        };
        self.busy.store(0, Ordering::Relaxed);
        self.live_sent.clear();
        match std::thread::Builder::new()
            .name("iron-sheets-plugins".into())
            .spawn(move || worker::run(jrx, mtx, waker, sp))
        {
            Ok(_) => {
                self.tx = Some(jtx);
                self.rx = Some(mrx);
            }
            Err(e) => self.notices.push((
                fill(
                    tr("Plugins cannot start their thread: {error}"),
                    &[("error", &e.to_string())],
                ),
                None,
                30,
            )),
        }
    }

    fn send(&self, job: Job) -> bool {
        self.tx.as_ref().is_some_and(|tx| tx.send(job).is_ok())
    }

    fn send_counted(&self, job: Job) -> bool {
        self.busy.fetch_add(1, Ordering::Relaxed);
        let sent = self.send(job);
        if !sent {
            self.busy.fetch_sub(1, Ordering::Relaxed);
        }
        sent
    }

    pub fn running(&self) -> bool {
        self.tx.is_some()
    }

    pub fn wakes(&self) -> usize {
        self.wakes.load(Ordering::Relaxed)
    }

    pub fn plugins(&self) -> Option<&[PluginInfo]> {
        self.plugins.as_deref()
    }

    pub fn commands(&self) -> &[PluginCmd] {
        &self.commands
    }

    pub fn visual_effects(&self, professional_blocked: bool) -> ActiveVisualEffects {
        if professional_blocked {
            ActiveVisualEffects::default()
        } else {
            self.active_effects.clone()
        }
    }

    pub fn effects_generation(&self) -> u64 {
        self.effects_gen
    }

    fn apply_effects_patch(&mut self, plugin: &str, patch: ResolvedEffectsPatch) {
        let entry = self.effects_by_plugin.entry(plugin.to_string()).or_default();
        if let Some(sp) = patch.focus_spotlight {
            entry.spotlight = Some(sp);
        }
        if let Some(boot) = patch.crt_boot {
            entry.crt_boot = Some(boot);
        }
        if let Some(crt) = patch.crt_screen {
            entry.crt_screen = Some(crt);
        }
        if let Some(cb) = patch.code_blocks {
            entry.code_blocks = Some(cb);
        }
        if let Some(cg) = patch.color_glow {
            entry.color_glow = Some(cg);
        }
        self.recompute_effects();
    }

    fn clear_plugin_effects(&mut self, plugin: &str) {
        if self.effects_by_plugin.remove(plugin).is_some() {
            self.recompute_effects();
        }
    }

    fn clear_all_effects(&mut self) {
        if !self.effects_by_plugin.is_empty() || self.last_boot.is_some() {
            self.effects_by_plugin.clear();
            self.recompute_effects();
        }
    }

    fn prune_disabled_effects(&mut self) {
        let Some(list) = &self.plugins else {
            return;
        };
        let keep: std::collections::BTreeSet<String> = list
            .iter()
            .filter(|p| {
                self.runs(p)
                    && p.manifest
                        .as_ref()
                        .is_ok_and(|m| m.permissions.visual)
            })
            .map(PluginInfo::id)
            .collect();
        let before = self.effects_by_plugin.len();
        self.effects_by_plugin.retain(|id, _| keep.contains(id));
        if self.effects_by_plugin.len() != before {
            self.recompute_effects();
        }
    }

    fn recompute_effects(&mut self) {
        let next = merge_effects(
            &mut self.effects_by_plugin,
            &mut self.global_boot_seq,
            &mut self.last_boot,
        );
        if next != self.active_effects {
            self.active_effects = next;
            self.effects_gen += 1;
        }
    }

    pub fn state(&self, p: &PluginInfo) -> PluginState {
        let m = match &p.manifest {
            Ok(m) => m,
            Err(e) => return PluginState::Failed(e.clone()),
        };
        let g = self.grants.get(&m.id);
        match (&p.failed, g, p.last_ms) {
            (Some(f), _, _) => PluginState::Failed(f.clone()),
            (None, None, _) => PluginState::New,
            (None, Some(g), _) if !g.enabled => PluginState::Disabled,
            _ if granted(m, g).is_none() => PluginState::New,
            (None, _, Some(ms)) if ms > SLOW_MS => PluginState::Slow(ms),
            _ => PluginState::Enabled,
        }
    }

    fn runs(&self, p: &PluginInfo) -> bool {
        matches!(self.state(p), PluginState::Enabled | PluginState::Slow(_))
    }

    fn wants(&self, f: impl Fn(&Events) -> bool) -> bool {
        self.plugins.as_ref().is_some_and(|l| {
            l.iter()
                .any(|p| p.manifest.as_ref().is_ok_and(|m| f(&m.events)) && self.runs(p))
        })
    }

    fn recompute(&mut self) {
        let mut cmds = Vec::new();
        for p in self.plugins.iter().flatten().filter(|p| self.runs(p)) {
            if let Ok(m) = &p.manifest {
                cmds.extend(m.commands.iter().map(|c| PluginCmd {
                    id: format!("{}/{}", m.id, c.id).into(),
                    title: cap(&c.title, MAX_CMD_TITLE),
                    plugin: p.name(),
                }));
            }
        }
        for p in self.plugins.iter().flatten().filter(|p| self.runs(p)) {
            if let Ok(m) = &p.manifest {
                cmds.extend(m.panes.iter().map(|c| PluginCmd {
                    id: format!("{}/@pane/{}", m.id, c.id).into(),
                    title: cap(&c.title, MAX_CMD_TITLE),
                    plugin: p.name(),
                }));
            }
        }
        self.commands = cmds;
        self.live = self.plugins.iter().flatten().any(|p| {
            self.runs(p)
                && p.manifest
                    .as_ref()
                    .is_ok_and(|m| m.events.doc_changed && m.permissions.read)
        });
        if !self.live {
            let gone: Vec<PathBuf> = std::mem::take(&mut self.live_sent).into_keys().collect();
            self.snapshot(gone.into_iter().map(|p| (p, None)));
        }
        self.decorates = self.plugins.iter().flatten().any(|p| {
            self.runs(p)
                && p.manifest
                    .as_ref()
                    .is_ok_and(|m| m.events.decorate && m.permissions.read)
        });
    }

    fn info_mut(&mut self, id: &str) -> Option<&mut PluginInfo> {
        self.plugins
            .iter_mut()
            .flatten()
            .find(|p| p.manifest.as_ref().is_ok_and(|m| m.id == id))
    }

    fn name_of(&self, id: &str) -> String {
        self.plugins
            .iter()
            .flatten()
            .find(|p| p.manifest.as_ref().is_ok_and(|m| m.id == id))
            .map_or_else(|| cap(id, MAX_NAME), PluginInfo::name)
    }

    pub fn reload(&mut self) {
        if self.tx.is_some() {
            self.send(Job::Reload);
        } else {
            self.spawn();
        }
    }

    pub fn retry(&mut self, id: &str) {
        if self.send_counted(Job::Retry(id.to_string())) {
            if let Some(p) = self.info_mut(id) {
                p.failed = None;
                p.panel = None;
                p.panes.clear();
                p.settings.clear();
            }
            let prefix = format!("{id}/");
            self.panes_asked.retain(|k| !k.starts_with(&prefix));
            self.panel_gen += 1;
            self.recompute();
            self.invalidate();
        }
    }

    pub fn command(
        &mut self,
        plugin: &str,
        cmd: &str,
        arg: String,
        active: Option<Active>,
    ) -> bool {
        let id = format!("{plugin}/{cmd}");
        self.commands.iter().any(|c| *c.id == id)
            && self.send_counted(Job::Command {
                plugin: plugin.to_string(),
                cmd: cmd.to_string(),
                arg,
                active,
            })
    }

    fn shows_panel(&self, p: &PluginInfo) -> bool {
        p.manifest.as_ref().is_ok_and(|m| {
            runnable(m, self.grants.get(&m.id)) && (m.events.panel || p.panel.is_some())
        })
    }

    pub fn panel_view(&self) -> PanelView {
        PanelView {
            sections: self
                .plugins
                .iter()
                .flatten()
                .enumerate()
                .filter(|(_, p)| self.shows_panel(p))
                .map(|(i, p)| {
                    let rows = p.panel.as_ref().map_or(0, |m| m.rows.len());
                    (i, rows, p.failed.is_some())
                })
                .collect(),
        }
    }

    pub fn panel_title(&self, plugin: usize) -> String {
        let Some(p) = self.plugins.as_ref().and_then(|l| l.get(plugin)) else {
            return String::new();
        };
        match p.panel.as_ref().filter(|m| !m.title.is_empty()) {
            Some(m) => format!("{} · {}", p.name(), m.title),
            None => p.name(),
        }
    }

    pub fn panel_gen(&self) -> u64 {
        self.panel_gen
    }

    pub fn panel_reason(&self, plugin: usize) -> Option<&str> {
        self.plugins.as_ref()?.get(plugin)?.failed.as_deref()
    }

    pub fn panel_text(&self, plugin: usize, row: usize) -> &str {
        self.panel_entry(plugin, row)
            .map_or("", |(_, _, r)| &r.text)
    }

    fn panel_entry(
        &self,
        plugin: usize,
        row: usize,
    ) -> Option<(&PluginInfo, &Manifest, &PanelRow)> {
        let p = self.plugins.as_ref()?.get(plugin)?;
        let m = p.manifest.as_ref().ok()?;
        Some((p, m, p.panel.as_ref()?.rows.get(row)?))
    }

    pub fn line_command(&self, line: PanelLine) -> Option<Command> {
        let (plugin, row) = match line {
            PanelLine::Row(p, r) => (p, r),
            PanelLine::Failed(p) => {
                let m = self.plugins.as_ref()?.get(p)?.manifest.as_ref().ok()?;
                return Some(plugin_cmd(format!("{}/@retry", m.id)));
            }
            PanelLine::Header(_) | PanelLine::Empty(_) => return None,
        };
        let (p, m, r) = self.panel_entry(plugin, row)?;
        let seq = p.panel.as_ref().map_or(0, |m| m.seq);
        self.row_command(p, m, r, row, seq, None)
    }

    fn row_command(
        &self,
        p: &PluginInfo,
        m: &Manifest,
        r: &PanelRow,
        row: usize,
        seq: u64,
        pane: Option<&str>,
    ) -> Option<Command> {
        if !self.runs(p) || r.inert {
            return None;
        }
        if let Some(path) = &r.path {
            let inside = self.roots.iter().any(|root| path.starts_with(root));
            return (m.permissions.read && inside).then(|| Command::OpenPath {
                path: path.clone(),
                new_tab: false,
                line: None,
            });
        }
        if let Some(cmd) = &r.cmd {
            let id = format!("{}/{cmd}", m.id);
            return self
                .commands
                .iter()
                .any(|c| *c.id == id)
                .then(|| plugin_cmd(id));
        }
        let arg = match pane {
            Some(pane) => format!("{row} {seq} {pane}"),
            None if m.events.panel => format!("{row} {seq}"),
            None => return None,
        };
        Some(Command::Plugin {
            id: format!("{}/@row", m.id).into(),
            arg,
        })
    }

    fn info(&self, plugin: &str) -> Option<(&PluginInfo, &Manifest)> {
        self.plugins.iter().flatten().find_map(|p| {
            p.manifest
                .as_ref()
                .ok()
                .filter(|m| m.id == plugin)
                .map(|m| (p, m))
        })
    }

    pub fn pane_title(&self, plugin: &str, pane: &str) -> Option<String> {
        let (_, m) = self.info(plugin)?;
        let t = m.panes.iter().find(|p| p.id == pane)?;
        Some(cap(&t.title, MAX_CMD_TITLE))
    }

    pub fn pane(&self, plugin: &str, pane: &str) -> PaneState<'_> {
        if self.tx.is_none() {
            return PaneState::Off;
        }
        if self.plugins.is_none() {
            return PaneState::Loading;
        }
        let Some((p, m)) = self.info(plugin).filter(|(_, m)| m.panes.iter().any(|x| x.id == pane))
        else {
            return PaneState::Missing;
        };
        match (&p.failed, self.runs(p), p.panes.iter().find(|x| x.0 == pane)) {
            (Some(f), _, _) => PaneState::Failed(f),
            (None, false, _) => PaneState::NotRunning,
            (None, true, Some(x)) => PaneState::Ready(&x.1),
            (None, true, None) if runnable(m, self.grants.get(&m.id)) => PaneState::Waiting,
            _ => PaneState::NotRunning,
        }
    }

    pub fn open_pane(&mut self, plugin: &str, pane: &str, active: Option<Active>) -> bool {
        if !matches!(
            self.pane(plugin, pane),
            PaneState::Waiting | PaneState::Ready(_)
        ) {
            return false;
        }
        self.panes_asked.insert(format!("{plugin}/{pane}"));
        self.send_counted(Job::PaneOpen {
            plugin: plugin.to_string(),
            pane: pane.to_string(),
            active,
        })
    }

    pub fn ensure_pane(&mut self, plugin: &str, pane: &str) {
        if !self.panes_asked.contains(&format!("{plugin}/{pane}")) {
            self.open_pane(plugin, pane, None);
        }
    }

    pub fn pane_cell_command(&self, plugin: &str, pane: &str, cell: usize) -> Option<Command> {
        let PaneState::Ready(m) = self.pane(plugin, pane) else {
            return None;
        };
        (cell < m.cells.len()).then(|| Command::Plugin {
            id: format!("{plugin}/@cell").into(),
            arg: format!("{cell} {} {pane}", m.seq),
        })
    }

    pub fn pane_row_command(&self, plugin: &str, pane: &str, row: usize) -> Option<Command> {
        let (p, m) = self.info(plugin)?;
        let model = &p.panes.iter().find(|x| x.0 == pane)?.1;
        self.row_command(p, m, model.rows.get(row)?, row, model.seq, Some(pane))
    }

    fn pane_click(&mut self, plugin: &str, arg: &str, cell: bool) -> bool {
        let mut it = arg.splitn(3, ' ');
        let (Some(Ok(n)), Some(Ok(seq)), Some(pane)) = (
            it.next().map(str::parse::<usize>),
            it.next().map(str::parse::<u64>),
            it.next(),
        ) else {
            return false;
        };
        let PaneState::Ready(m) = self.pane(plugin, pane) else {
            return false;
        };
        let ok = if cell { n < m.cells.len() } else { n < m.rows.len() };
        let (plugin, pane) = (plugin.to_string(), pane.to_string());
        ok && self.send_counted(if cell {
            Job::PanelCell {
                plugin,
                pane,
                cell: n,
                seq,
            }
        } else {
            Job::PanelRow {
                plugin,
                pane: Some(pane),
                row: n,
                seq,
            }
        })
    }

    pub fn open_panels(&mut self) {
        if !self.panels_asked && self.plugins.is_some() {
            self.panels_asked = self.send(Job::Panels);
        }
    }

    pub fn panel_row(&mut self, plugin: &str, row: usize, seq: u64) -> bool {
        let Some(p) = self
            .plugins
            .iter()
            .flatten()
            .find(|p| p.manifest.as_ref().is_ok_and(|m| m.id == plugin))
        else {
            return false;
        };
        let wants = p.manifest.as_ref().is_ok_and(|m| m.events.panel)
            && self.runs(p)
            && p.panel.as_ref().is_some_and(|m| row < m.rows.len());
        wants
            && self.send_counted(Job::PanelRow {
                plugin: plugin.to_string(),
                pane: None,
                row,
                seq,
            })
    }

    fn listed(&mut self, found: worker::Listing) {
        let mut old = self.plugins.take().unwrap_or_default();
        let list: Vec<PluginInfo> = found
            .into_iter()
            .map(|r| {
                let (dir, manifest) = match r {
                    Ok(m) => (m.dir.clone(), Ok(m)),
                    Err((dir, e)) => (dir, Err(e)),
                };
                let log = old
                    .iter_mut()
                    .find(|p| p.dir == dir)
                    .map(|p| std::mem::take(&mut p.log))
                    .unwrap_or_default();
                PluginInfo {
                    dir,
                    manifest,
                    failed: None,
                    last_ms: None,
                    log,
                    panel: None,
                    panes: Vec::new(),
                    settings: Vec::new(),
                }
            })
            .collect();
        let new = list
            .iter()
            .filter(|p| self.state(p) == PluginState::New)
            .count();
        self.plugins = Some(list);
        self.panels_asked = false;
        self.panes_asked.clear();
        self.panel_gen += 1;
        self.recompute();
        self.clear_all_effects();
        self.invalidate();
        if new > 0 && !self.reviewed {
            self.reviewed = true;
            self.notices.push((
                trn("{n} new plugin", "{n} new plugins", new),
                Some((tr("Review"), plugin_cmd("@review".into()))),
                30,
            ));
        }
    }

    fn take(&mut self, m: Msg) {
        match m {
            Msg::Listed(found) => self.listed(found),
            Msg::Toast { plugin, text } => {
                let text = format!("{}: {}", self.name_of(&plugin), cap(&text, MAX_TOAST));
                self.notices.push((text, None, 8));
            }
            Msg::Ran { plugin, ms } => {
                if let Some(p) = self.info_mut(&plugin) {
                    p.last_ms = Some(ms);
                }
                self.recompute();
            }
            Msg::Failed { plugin, reason } => {
                let reason = cap(&reason, MAX_REASON);
                let name = self.name_of(&plugin);
                if let Some(p) = self.info_mut(&plugin) {
                    p.failed = Some(reason.clone());
                }
                self.clear_plugin_effects(&plugin);
                self.panel_gen += 1;
                self.recompute();
                self.invalidate();
                self.notices.push((
                    fill(
                        tr("Plugin {name} stopped: {reason}"),
                        &[("name", &name), ("reason", &reason)],
                    ),
                    Some((tr("Retry"), plugin_cmd(format!("{plugin}/@retry")))),
                    30,
                ));
            }
            Msg::Log { plugin, line } => self.log(&plugin, line),
            Msg::Panel {
                plugin,
                pane,
                panel,
            } => {
                if let Some(p) = self.info_mut(&plugin) {
                    match pane {
                        None => p.panel = Some(panel),
                        Some(id) => match p.panes.iter_mut().find(|x| x.0 == id) {
                            Some(x) => x.1 = panel,
                            None => p.panes.push((id, panel)),
                        },
                    }
                }
                self.panel_gen += 1;
            }
            Msg::Effects { plugin, patch } => self.apply_effects_patch(&plugin, patch),
            Msg::Settings { plugin, settings } => {
                if let Some(p) = self.info_mut(&plugin) {
                    p.settings = settings;
                }
                self.panel_gen += 1;
            }
            Msg::ClearEffects { plugin } => {
                if let Some(p) = self.info_mut(&plugin) {
                    p.settings.clear();
                }
                self.clear_plugin_effects(&plugin);
            }
            Msg::Decorated {
                generation,
                key,
                decos,
            } => {
                if generation == self.generation {
                    self.queued.get_mut().remove(&key);
                    if self.cache.len() >= MAX_CACHED {
                        self.cache.clear();
                    }
                    self.cache.insert(key, decos);
                    self.epoch += 1;
                }
            }
            Msg::Invalidate => self.invalidate(),
            m @ (Msg::Edit { .. } | Msg::Insert { .. } | Msg::Open { .. }) => self.acts.push(m),
            #[cfg(test)]
            Msg::Pong => {}
        }
    }

    fn log(&mut self, plugin: &str, line: String) {
        if let Some(p) = self.info_mut(plugin) {
            p.log.push_back(line);
            if p.log.len() > LOG_LINES {
                p.log.pop_front();
            }
        }
    }

    pub(super) fn snapshot(&self, snaps: impl IntoIterator<Item = (PathBuf, Snapshot)>) {
        let mut inbox = self.snapshots.lock();
        let was_empty = inbox.is_empty();
        inbox.extend(snaps);
        if was_empty && !inbox.is_empty() {
            self.send(Job::Live);
        }
    }

    pub fn take_notices(&mut self) -> Vec<Notice> {
        std::mem::take(&mut self.notices)
    }
}

impl Module for PluginHost {
    fn id(&self) -> &'static str {
        PLUGINS
    }

    fn start(&mut self, cx: &mut ModuleCx) {
        self.waker = Some(cx.waker.clone());
        self.spawn();
    }

    fn on_doc_changed(&mut self, path: &Path, version: u64) {
        if self.wants(|e| e.doc_changed) {
            self.send(Job::DocChanged(path.to_path_buf(), version));
        }
    }

    fn on_save(&mut self, path: &Path) {
        if self.wants(|e| e.save) {
            self.send(Job::Save(path.to_path_buf()));
        }
    }

    fn on_workspace_roots(&mut self, roots: &[PathBuf]) {
        self.roots = roots.to_vec();
        self.send(Job::Roots(self.roots.clone()));
    }

    fn on_fs_event(&mut self, _evs: &[FsEvent]) {
        if self.wants(|e| e.index) {
            self.send(Job::FsChanged);
        }
    }

    fn poll(&mut self) -> bool {
        let Some(rx) = &self.rx else { return false };
        let mut msgs = Vec::new();
        let dead = loop {
            match rx.try_recv() {
                Ok(m) => msgs.push(m),
                Err(TryRecvError::Empty) => break false,
                Err(TryRecvError::Disconnected) => break true,
            }
        };
        let any = dead || !msgs.is_empty() || !self.acts.is_empty();
        for m in msgs {
            self.take(m);
        }
        if dead {
            self.tx = None;
            self.rx = None;
            self.clear_all_effects();
            self.invalidate();
            self.notices.push((
                tr("Plugins stopped").to_string(),
                Some((tr("Retry"), plugin_cmd("@reload".into()))),
                30,
            ));
        }
        any
    }

    fn in_flight(&self) -> usize {
        self.busy.load(Ordering::Relaxed) + self.queued.borrow().len()
    }

    fn decorate(
        &self,
        path: &Path,
        text: &str,
        skip: &[Range<usize>],
        out: &mut Vec<Deco>,
    ) -> bool {
        if !self.roots.iter().any(|r| path.starts_with(r)) {
            return false;
        }
        if !self.decorates || self.tx.is_none() || text.is_empty() {
            return false;
        }
        let key = FxBuildHasher.hash_one((self.generation, text, skip));
        if let Some(d) = self.cache.get(&key) {
            out.extend(
                d.iter()
                    .filter(|d| text.get(d.range.clone()).is_some())
                    .cloned(),
            );
            return false;
        }
        if self.queued.borrow_mut().insert(key) {
            self.send(Job::Decorate {
                generation: self.generation,
                key,
                text: text.to_owned(),
                skip: skip.iter().map(|r| [r.start, r.end]).collect(),
            });
        }
        true
    }

    fn epoch(&self) -> u64 {
        self.epoch
    }

    fn generation(&self) -> u64 {
        self.generation
    }

    fn as_any(&self) -> Option<&dyn Any> {
        Some(self)
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

pub(crate) fn run(state: &mut CoreMut<'_>, id: &str, arg: String) {
    match id {
        "@review" => {
            state.commands.push(crate::command::Command::OpenSettings);
            state.settings.section = crate::settings_model::Section::Plugins;
            return;
        }
        "@folder" => {
            let dir = plugins_dir(state.dirs);
            return crate::command::open_folder(
                state,
                dir,
                crate::i18n::tr("Cannot open plugins folder: {error}"),
            );
        }
        _ => {}
    }
    let active = state.tabs.active_tab().and_then(|t| {
        let d = state.docs.get(&t.path)?;
        let r = t.sel.primary_range();
        Some(Active {
            path: t.path.clone(),
            version: d.version,
            sel: [r.start, r.end],
        })
    });
    let Some(host) = state.modules.get_mut::<PluginHost>(PLUGINS) else {
        state
            .status
            .error(tr("Plugins are turned off (Settings > Plugins)"));
        return;
    };
    let ok = match (id, id.split_once('/')) {
        ("@reload", _) => {
            host.reload();
            true
        }
        (_, Some((p, "@retry"))) => {
            host.retry(p);
            true
        }
        (_, Some((p, "@cell"))) => host.pane_click(p, &arg, true),
        (_, Some((p, "@row"))) if arg.matches(' ').count() >= 2 => host.pane_click(p, &arg, false),
        (_, Some((p, "@row"))) => match arg.split_once(' ').map(|(r, s)| (r.parse(), s.parse())) {
            Some((Ok(row), Ok(seq))) => host.panel_row(p, row, seq),
            _ => false,
        },
        (_, Some((p, c))) if c.starts_with("@pane/") => {
            let pane = &c["@pane/".len()..];
            let ok = host.open_pane(p, pane, active);
            if ok {
                let key = format!("{p}/{pane}");
                let i = match state.tabs.tabs.iter().position(|t| t.pane.as_ref() == Some(&key)) {
                    Some(i) => i,
                    None if state.tabs.active_is_empty() => {
                        let i = state.tabs.active.unwrap_or(0);
                        state.tabs.tabs[i].pane = Some(key);
                        i
                    }
                    None => {
                        let i = state.tabs.push_tab(
                            PathBuf::new(),
                            iron_sheets_core::config::ViewMode::Source,
                            false,
                        );
                        state.tabs.tabs[i].pane = Some(key);
                        i
                    }
                };
                state.tabs.active = Some(i);
            }
            ok
        }
        (_, Some((p, c))) => host.command(p, c, arg, active),
        _ => false,
    };
    if !ok {
        state.status.error(fill(
            tr("Plugin command {id} is not available"),
            &[("id", id)],
        ));
    }
}

pub fn report<U>(state: &mut AppState<U>) {
    let Some(host) = state.modules.get_mut::<PluginHost>(PLUGINS) else {
        return;
    };
    host.set_index(&state.indexer.index());
    if host.live {
        let docs = &state.docs;
        let fits = |d: &Doc| d.text.len() <= super::abi::MAX_NOTE;
        let mut snaps = Vec::new();
        host.live_sent.retain(|p, _| {
            let keep = docs.get(p).is_some_and(fits);
            if !keep {
                snaps.push((p.clone(), None));
            }
            keep
        });
        for d in state.docs.iter().filter(|d| fits(d)) {
            if host.live_sent.get(&d.path) != Some(&d.version) {
                let changed = host.live_sent.insert(d.path.clone(), d.version).is_some();
                snaps.push((d.path.clone(), Some((d.version, d.shared_text(), changed))));
            }
        }
        host.snapshot(snaps);
    }
    let acts = if state.commands.is_empty() {
        std::mem::take(&mut host.acts)
    } else {
        Vec::new()
    };
    for m in acts {
        match m {
            Msg::Edit {
                plugin,
                path,
                version,
                live,
                edits,
            } => {
                let earlier = state.commands.iter().any(|c| match c {
                    Command::Apply(p, _) => *p == path,
                    Command::InsertText(_) => true,
                    _ => false,
                });
                let made = if earlier {
                    Err("the note changed (by an earlier plugin edit)".to_string())
                } else {
                    edit_tx(state.docs.get(&path), version, live, edits)
                };
                match made {
                    Ok(tx) => state.commands.push(Command::Apply(path, tx)),
                    Err(why) => host.log(
                        &plugin,
                        cap(&format!("edit dropped: {why}"), worker::MAX_LOG_LINE),
                    ),
                }
            }
            Msg::Insert { text } => state.commands.push(Command::InsertText(text)),
            Msg::Open { path, line } => state.commands.push(Command::OpenPath {
                path,
                new_tab: false,
                line,
            }),
            _ => {}
        }
    }
    for (text, action, secs) in host.take_notices() {
        state.notify(text, action, secs);
    }
}
