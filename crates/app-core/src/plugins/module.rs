use super::abi::{
    Active, Camera3DSpec, EditorSnapshot, EditorStylePatch, Event, MAX_TOAST, Mark, SettingControl,
    ThemeOverridePatch, ThemeSnapshot, TintScopeSpec,
};
use super::draw::{
    ContextMenuItem, HudWidget, LayerPatch, LayerTarget, MAX_HUDS, MAX_LAYERS_PER_PLUGIN,
    StatusItem, ToolbarButton, ToolbarLocation, UiWidget,
};
use super::gpu::{
    LoadedBuffer, LoadedPass, LoadedShader, MAX_BUFFER_BYTES_PER_PLUGIN, MAX_BUFFERS, MAX_PASSES,
    MAX_SHADERS, ReadyShaderOp,
};
use super::worker::{
    self, AppInfoSnap, Edits, Grants, Job, LoadedPluginFont, LoadedPluginTexture, Msg, Snapshot,
    Snapshots, Spawn, TickData, cap, granted, runnable,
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
pub type GpuLiveKeys = (Vec<(String, String)>, Vec<(String, String)>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginCmd {
    pub id: Arc<str>,
    pub title: String,
    pub plugin: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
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
    pub widgets: Vec<UiWidget>,
    pub canvas: Option<String>,
    pub camera_3d: Option<Camera3DSpec>,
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

#[derive(Debug)]
pub struct PluginInfo {
    pub dir: PathBuf,
    pub manifest: Result<Manifest, String>,
    pub failed: Option<String>,
    pub last_ms: Option<u32>,
    pub log: VecDeque<String>,
    pub panel: Option<PanelModel>,
    pub panes: Vec<(String, PanelModel)>,
    pub settings: Vec<SettingControl>,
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
    dark_mode: bool,
    last_app_info: Option<AppInfoSnap>,
    last_theme: Option<ThemeSnapshot>,
    theme_overrides: Vec<(String, ThemeOverridePatch)>,
    theme_override_gen: u64,
    editor_styles: Vec<(String, EditorStylePatch)>,
    merged_editor_style: EditorStylePatch,
    editor_style_gen: u64,
    fonts: Vec<LoadedPluginFont>,
    fonts_gen: u64,
    textures: Vec<LoadedPluginTexture>,
    textures_gen: u64,
    active_tick_hz: u32,
    wants_input: bool,
    wants_viewport: bool,
    last_editor_snap: Option<EditorSnapshot>,
    last_tick_sent: Option<std::time::Instant>,
    draw_layers: Vec<(String, LayerPatch)>,
    status_items: Vec<(String, StatusItem)>,
    toolbar_buttons: Vec<(String, ToolbarButton)>,
    context_menu: Vec<(String, ContextMenuItem)>,
    huds: Vec<(String, HudWidget)>,
    gpu_shaders: Vec<(String, LoadedShader)>,
    gpu_buffers: Vec<(String, LoadedBuffer)>,
    pub(super) gpu_passes: Vec<(String, LoadedPass)>,
    shaders_gen: u64,
    next_gpu_rev: u64,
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
            if let Some(list) = &mut self.plugins {
                for p in list.iter_mut() {
                    let ok = p.failed.is_none()
                        && p.manifest
                            .as_ref()
                            .is_ok_and(|m| runnable(m, self.grants.get(&m.id)));
                    if !ok {
                        p.settings.clear();
                    }
                }
            }
            self.panels_asked = false;
            self.panes_asked.clear();
            self.panel_gen += 1;
            self.prune_visual_assets();
            self.recompute();
            self.invalidate();
        }
        self.spawn();
    }

    fn prune_visual_assets(&mut self) {
        let Some(list) = &self.plugins else { return };
        let keep: FxHashSet<String> = list
            .iter()
            .filter(|p| {
                p.manifest
                    .as_ref()
                    .is_ok_and(|m| runnable(m, self.grants.get(&m.id)) && p.failed.is_none())
            })
            .map(PluginInfo::id)
            .collect();
        let before_t = self.theme_overrides.len();
        self.theme_overrides.retain(|(p, _)| keep.contains(p));
        if self.theme_overrides.len() != before_t {
            self.theme_override_gen += 1;
        }
        let before_e = self.editor_styles.len();
        self.editor_styles.retain(|(p, _)| keep.contains(p));
        if self.editor_styles.len() != before_e {
            self.rebuild_editor_style();
        }
        let before_f = self.fonts.len();
        self.fonts.retain(|f| keep.contains(&f.plugin));
        if self.fonts.len() != before_f {
            self.fonts_gen += 1;
        }
        let before_x = self.textures.len();
        self.textures.retain(|t| keep.contains(&t.plugin));
        if self.textures.len() != before_x {
            self.textures_gen += 1;
        }
        self.draw_layers.retain(|(p, _)| keep.contains(p));
        self.status_items.retain(|(p, _)| keep.contains(p));
        self.toolbar_buttons.retain(|(p, _)| keep.contains(p));
        self.context_menu.retain(|(p, _)| keep.contains(p));
        self.huds.retain(|(p, _)| keep.contains(p));
        let before_g = self.gpu_shaders.len() + self.gpu_buffers.len() + self.gpu_passes.len();
        self.gpu_shaders.retain(|(p, _)| keep.contains(p));
        self.gpu_buffers.retain(|(p, _)| keep.contains(p));
        self.gpu_passes.retain(|(p, _)| keep.contains(p));
        if self.gpu_shaders.len() + self.gpu_buffers.len() + self.gpu_passes.len() != before_g {
            self.shaders_gen += 1;
        }
    }

    fn clear_all_visuals(&mut self) {
        if !self.theme_overrides.is_empty() {
            self.theme_overrides.clear();
            self.theme_override_gen += 1;
        }
        if !self.editor_styles.is_empty() {
            self.editor_styles.clear();
            self.rebuild_editor_style();
        }
        if !self.fonts.is_empty() {
            self.fonts.clear();
            self.fonts_gen += 1;
        }
        if !self.textures.is_empty() {
            self.textures.clear();
            self.textures_gen += 1;
        }
        self.draw_layers.clear();
        self.status_items.clear();
        self.toolbar_buttons.clear();
        self.context_menu.clear();
        self.huds.clear();
        if !self.gpu_shaders.is_empty()
            || !self.gpu_buffers.is_empty()
            || !self.gpu_passes.is_empty()
        {
            self.gpu_shaders.clear();
            self.gpu_buffers.clear();
            self.gpu_passes.clear();
            self.shaders_gen += 1;
        }
    }

    fn clear_plugin_visuals(&mut self, plugin: &str) {
        let mut t_changed = false;
        self.theme_overrides.retain(|(p, _)| {
            let keep = p != plugin;
            t_changed |= !keep;
            keep
        });
        if t_changed {
            self.theme_override_gen += 1;
        }
        let before_e = self.editor_styles.len();
        self.editor_styles.retain(|(p, _)| p != plugin);
        if self.editor_styles.len() != before_e {
            self.rebuild_editor_style();
        }
        let before_f = self.fonts.len();
        self.fonts.retain(|f| f.plugin != plugin);
        if self.fonts.len() != before_f {
            self.fonts_gen += 1;
        }
        let before_x = self.textures.len();
        self.textures.retain(|t| t.plugin != plugin);
        if self.textures.len() != before_x {
            self.textures_gen += 1;
        }
        self.draw_layers.retain(|(p, _)| p != plugin);
        self.status_items.retain(|(p, _)| p != plugin);
        self.toolbar_buttons.retain(|(p, _)| p != plugin);
        self.context_menu.retain(|(p, _)| p != plugin);
        self.huds.retain(|(p, _)| p != plugin);
        let before_g = self.gpu_shaders.len() + self.gpu_buffers.len() + self.gpu_passes.len();
        self.gpu_shaders.retain(|(p, _)| p != plugin);
        self.gpu_buffers.retain(|(p, _)| p != plugin);
        self.gpu_passes.retain(|(p, _)| p != plugin);
        if self.gpu_shaders.len() + self.gpu_buffers.len() + self.gpu_passes.len() != before_g {
            self.shaders_gen += 1;
        }
    }

    fn rebuild_editor_style(&mut self) {
        let mut out = EditorStylePatch::default();
        for (_, patch) in &self.editor_styles {
            if let Some(ff) = &patch.font_family {
                out.font_family = Some(ff.clone());
            }
            if let Some(d) = patch.font_size_delta {
                out.font_size_delta = Some(d.clamp(-6.0, 16.0));
            }
            if let Some(s) = patch.line_height_scale {
                out.line_height_scale = Some(s.clamp(0.8, 2.5));
            }
            if let Some(w) = patch.column_max_width {
                out.column_max_width = Some(w.clamp(320.0, 2400.0));
            }
            if let Some(y) = patch.center_caret_y {
                out.center_caret_y = Some(y.clamp(0.15, 0.85));
            }
            if let Some(h) = patch.hide_chrome {
                out.hide_chrome = Some(h);
            }
            if let Some(subs) = &patch.glyph_substitutions {
                let clean: Vec<[String; 2]> = subs
                    .iter()
                    .filter(|[pat, repl]| {
                        !pat.is_empty() && pat.len() <= 8 && !repl.is_empty() && repl.len() <= 16
                    })
                    .take(64)
                    .cloned()
                    .collect();
                out.glyph_substitutions = Some(clean);
            }
        }
        self.merged_editor_style = out;
        self.editor_style_gen += 1;
    }

    pub fn set_theme(&mut self, snap: ThemeSnapshot) {
        if self.last_theme.as_ref() != Some(&snap) {
            self.last_theme = Some(snap.clone());
            self.send(Job::ThemeChanged(snap));
        }
    }

    pub fn theme_overrides_gen(&self) -> u64 {
        self.theme_override_gen
    }

    pub fn apply_theme_overrides(&self, model: &mut crate::theme_model::ThemeModel) {
        for (_, patch) in &self.theme_overrides {
            if !patch.tokens.is_empty() {
                model.apply_overrides(&patch.tokens);
            }
            if let Some(tint) = &patch.tint {
                if let Some(c) = crate::theme_model::parse_hex(&tint.color) {
                    let scope = match tint.scope {
                        TintScopeSpec::All => crate::theme_model::TintScope::All,
                        TintScopeSpec::Ui => crate::theme_model::TintScope::Ui,
                        TintScopeSpec::Editor => crate::theme_model::TintScope::Editor,
                        TintScopeSpec::Accent => crate::theme_model::TintScope::Accent,
                    };
                    model.apply_tint(c, tint.strength, scope);
                }
            }
        }
    }

    pub fn editor_style(&self) -> &EditorStylePatch {
        &self.merged_editor_style
    }

    pub fn editor_style_gen(&self) -> u64 {
        self.editor_style_gen
    }

    pub fn fonts(&self) -> &[LoadedPluginFont] {
        &self.fonts
    }

    pub fn fonts_gen(&self) -> u64 {
        self.fonts_gen
    }

    pub fn textures(&self) -> &[LoadedPluginTexture] {
        &self.textures
    }

    pub fn textures_gen(&self) -> u64 {
        self.textures_gen
    }

    pub fn active_tick_hz(&self) -> u32 {
        self.active_tick_hz
    }

    pub fn wants_input(&self) -> bool {
        self.wants_input
    }

    pub fn decorates(&self) -> bool {
        self.decorates
    }

    pub fn wants_viewport(&self) -> bool {
        self.wants_viewport
    }

    pub fn last_editor_snap(&self) -> Option<&EditorSnapshot> {
        self.last_editor_snap.as_ref()
    }

    pub fn send_editor_snap(&mut self, snap: EditorSnapshot) {
        if self.last_editor_snap.as_ref() != Some(&snap) {
            self.last_editor_snap = Some(snap.clone());
            self.send(Job::EditorSnap(Box::new(snap)));
        }
    }

    pub fn send_tick(&mut self, tick: TickData) {
        let hz = self.active_tick_hz;
        if hz > 0 {
            let now = std::time::Instant::now();
            let period = std::time::Duration::from_secs_f64(1.0 / f64::from(hz));
            if self
                .last_tick_sent
                .is_none_or(|t| now.saturating_duration_since(t) >= period)
            {
                self.last_tick_sent = Some(now);
                self.send(Job::Tick(tick));
            }
        } else if self.wants_input {
            let now = std::time::Instant::now();
            if self.last_tick_sent.is_none_or(|t| {
                now.saturating_duration_since(t) >= std::time::Duration::from_millis(250)
            }) {
                self.last_tick_sent = Some(now);
                self.send(Job::Tick(tick));
            }
        }
    }

    pub fn send_input_event(&mut self, ev: Event) {
        if self.wants_input {
            self.send(Job::InputEvent(ev));
        }
    }

    pub fn draw_layers_for(&self, target: &LayerTarget) -> Vec<(&str, &LayerPatch)> {
        let mut out: Vec<(&str, &LayerPatch)> = self
            .draw_layers
            .iter()
            .filter_map(|(p, l)| {
                LayerTarget::parse(&l.target)
                    .ok()
                    .filter(|t| t == target)
                    .map(|_| (p.as_str(), l))
            })
            .collect();
        out.sort_by(|(pa, la), (pb, lb)| {
            la.z.cmp(&lb.z)
                .then_with(|| pa.cmp(pb))
                .then_with(|| la.id.cmp(&lb.id))
        });
        out
    }

    pub fn status_items(&self) -> Vec<(&str, &StatusItem)> {
        let mut out: Vec<(&str, &StatusItem)> = self
            .status_items
            .iter()
            .map(|(p, it)| (p.as_str(), it))
            .collect();
        out.sort_by(|(pa, a), (pb, b)| {
            a.priority
                .cmp(&b.priority)
                .then_with(|| pa.cmp(pb))
                .then_with(|| a.id.cmp(&b.id))
        });
        out
    }

    pub fn toolbar_buttons(&self, loc: ToolbarLocation) -> Vec<(&str, &ToolbarButton)> {
        self.toolbar_buttons
            .iter()
            .filter(|(_, b)| b.location == loc)
            .map(|(p, b)| (p.as_str(), b))
            .collect()
    }

    pub fn context_menu_items(&self) -> Vec<(&str, &ContextMenuItem)> {
        self.context_menu
            .iter()
            .map(|(p, c)| (p.as_str(), c))
            .collect()
    }

    pub fn huds(&self) -> Vec<(&str, &HudWidget)> {
        self.huds.iter().map(|(p, h)| (p.as_str(), h)).collect()
    }

    pub fn send_widget_click(&self, plugin: &str, surface: &str, id: &str) {
        self.send_widget_action(plugin, surface, id, serde_json::Value::Null);
    }

    pub fn send_widget_bool(&self, plugin: &str, surface: &str, id: &str, value: bool) {
        self.send_widget_action(plugin, surface, id, serde_json::Value::Bool(value));
    }

    pub fn send_widget_f32(&self, plugin: &str, surface: &str, id: &str, value: f32) {
        if let Some(n) = serde_json::Number::from_f64(f64::from(value)) {
            self.send_widget_action(plugin, surface, id, serde_json::Value::Number(n));
        }
    }

    pub fn send_widget_string(&self, plugin: &str, surface: &str, id: &str, value: &str) {
        self.send_widget_action(
            plugin,
            surface,
            id,
            serde_json::Value::String(value.to_string()),
        );
    }

    pub fn send_widget_action(
        &self,
        plugin: &str,
        surface: &str,
        id: &str,
        value: serde_json::Value,
    ) {
        self.send(Job::WidgetAction {
            plugin: plugin.to_string(),
            surface: surface.to_string(),
            id: id.to_string(),
            value,
        });
    }

    pub fn send_context_menu(
        &self,
        plugin: &str,
        item: &str,
        path: Option<PathBuf>,
        selection: Option<[usize; 2]>,
        text: Option<String>,
        surface: super::abi::Surface,
    ) {
        self.send(Job::ContextMenu {
            plugin: plugin.to_string(),
            item: item.to_string(),
            path,
            selection,
            text,
            surface,
        });
    }

    pub fn shaders_gen(&self) -> u64 {
        self.shaders_gen
    }

    pub fn gpu_live_keys(&self) -> GpuLiveKeys {
        (
            self.gpu_shaders
                .iter()
                .map(|(p, s)| (p.clone(), s.id.clone()))
                .collect(),
            self.gpu_buffers
                .iter()
                .map(|(p, b)| (p.clone(), b.id.clone()))
                .collect(),
        )
    }

    pub fn gpu_live_render_targets(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for (p, pass) in &self.gpu_passes {
            if !pass.feedback
                && let Some(rt) = &pass.output_target
            {
                let key = (p.clone(), rt.clone());
                if !out.contains(&key) {
                    out.push(key);
                }
            }
        }
        out
    }

    pub fn gpu_live_feedback_keys(&self) -> Vec<(String, String)> {
        self.gpu_passes
            .iter()
            .filter(|(_, pass)| pass.enabled && pass.feedback)
            .map(|(p, pass)| {
                let key = pass.output_target.as_ref().unwrap_or(&pass.id);
                (p.clone(), key.clone())
            })
            .collect()
    }

    pub fn gpu_passes_for(&self, target: &LayerTarget) -> Vec<(&str, &LoadedPass)> {
        let mut out: Vec<(&str, &LoadedPass)> = self
            .gpu_passes
            .iter()
            .filter(|(_, p)| p.enabled && &p.target == target)
            .map(|(plugin, p)| (plugin.as_str(), p))
            .collect();
        out.sort_by(|(pa, a), (pb, b)| {
            a.z.cmp(&b.z)
                .then_with(|| pa.cmp(pb))
                .then_with(|| a.id.cmp(&b.id))
        });
        out
    }

    pub fn gpu_shader(&self, plugin: &str, id: &str) -> Option<&LoadedShader> {
        self.gpu_shaders
            .iter()
            .find(|(p, s)| p == plugin && s.id == id)
            .map(|(_, s)| s)
    }

    pub fn gpu_buffer(&self, plugin: &str, id: &str) -> Option<&LoadedBuffer> {
        self.gpu_buffers
            .iter()
            .find(|(p, b)| p == plugin && b.id == id)
            .map(|(_, b)| b)
    }

    pub fn any_animated_fps(&self) -> u32 {
        self.gpu_passes
            .iter()
            .filter(|(_, p)| p.enabled && p.animated)
            .map(|(_, p)| p.fps.clamp(1, iron_sheets_core::plugins::MAX_TICK_HZ))
            .max()
            .unwrap_or(0)
    }

    pub fn report_shader_error(&self, plugin: &str, shader: &str, error: &str) {
        self.send(Job::ShaderError {
            plugin: plugin.to_string(),
            shader: shader.to_string(),
            error: cap(error, MAX_REASON),
        });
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
            jobs_tx: Some(jtx.clone()),
        };
        self.busy.store(0, Ordering::Relaxed);
        self.live_sent.clear();
        match std::thread::Builder::new()
            .name("iron-sheets-plugins".into())
            .spawn(move || worker::run(jrx, mtx, waker, sp))
        {
            Ok(_) => {
                if let Some(snap) = self.last_theme.clone() {
                    let _ = jtx.send(Job::ThemeChanged(snap));
                }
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
                cmds.extend(m.views.iter().map(|v| PluginCmd {
                    id: format!("{}/@view/{}", m.id, v.id).into(),
                    title: cap(&v.title, MAX_CMD_TITLE),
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

    pub fn set_dark_mode(&mut self, dark: bool) {
        self.dark_mode = dark;
    }

    pub fn retry(&mut self, id: &str) {
        if self.send_counted(Job::Retry(id.to_string())) {
            if let Some(p) = self.info_mut(id) {
                p.failed = None;
                p.panel = None;
                p.panes.clear();
                p.settings.clear();
            }
            self.clear_plugin_visuals(id);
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
        let allowed = self.commands.iter().any(|c| *c.id == id)
            || self
                .info(plugin)
                .is_some_and(|(p, _)| self.runs(p) && p.settings.iter().any(|s| s.cmd == cmd))
            || self
                .toolbar_buttons
                .iter()
                .any(|(p, b)| p == plugin && b.cmd == cmd)
            || self
                .context_menu
                .iter()
                .any(|(p, c)| p == plugin && c.cmd == cmd)
            || self
                .status_items
                .iter()
                .any(|(p, s)| p == plugin && s.cmd.as_deref() == Some(cmd));
        allowed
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

    pub fn row_key(&self, line: PanelLine) -> Option<(String, usize, PanelRow)> {
        let PanelLine::Row(plugin, row) = line else {
            return None;
        };
        let (_, m, r) = self.panel_entry(plugin, row)?;
        Some((m.id.clone(), row, r.clone()))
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
        let title = m
            .panes
            .iter()
            .find(|p| p.id == pane)
            .map(|p| p.title.as_str())
            .or_else(|| {
                m.views
                    .iter()
                    .find(|v| v.id == pane)
                    .map(|v| v.title.as_str())
            })?;
        Some(cap(title, MAX_CMD_TITLE))
    }

    pub fn pane(&self, plugin: &str, pane: &str) -> PaneState<'_> {
        if self.tx.is_none() {
            return PaneState::Off;
        }
        if self.plugins.is_none() {
            return PaneState::Loading;
        }
        let Some((p, m)) = self.info(plugin).filter(|(_, m)| {
            m.panes.iter().any(|x| x.id == pane) || m.views.iter().any(|v| v.id == pane)
        }) else {
            return PaneState::Missing;
        };
        match (
            &p.failed,
            self.runs(p),
            p.panes.iter().find(|x| x.0 == pane),
        ) {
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
        let ok = if cell {
            n < m.cells.len()
        } else {
            n < m.rows.len()
        };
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

    fn uninstall(&mut self, id: &str) -> bool {
        let list = self.plugins.iter().flatten();
        let Some((at, dir, name)) = list
            .enumerate()
            .find(|(_, p)| p.id() == id && p.dir.parent() == self.dir.as_deref())
            .map(|(i, p)| (i, p.dir.clone(), p.name()))
        else {
            return false;
        };
        if !self.send(Job::Uninstall { dir, name }) {
            return false;
        }
        if let Some(list) = &mut self.plugins {
            list.remove(at);
        }
        self.clear_plugin_visuals(id);
        let prefix = format!("{id}/");
        self.panes_asked.retain(|k| !k.starts_with(&prefix));
        self.panel_gen += 1;
        self.recompute();
        self.invalidate();
        true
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
        self.clear_all_visuals();
        self.recompute();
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
            Msg::Uninstalled { name, error } => self.notices.push(match error {
                None => (
                    fill(
                        tr("Uninstalled plugin {name}; its folder is in the trash"),
                        &[("name", &name)],
                    ),
                    None,
                    8,
                ),
                Some(e) => (
                    fill(
                        tr("Cannot uninstall plugin {name}: {error}"),
                        &[("name", &name), ("error", &e)],
                    ),
                    None,
                    30,
                ),
            }),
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
                    p.settings.clear();
                }
                self.clear_plugin_visuals(&plugin);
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
            Msg::Settings { plugin, controls } => {
                if let Some(p) = self.info_mut(&plugin) {
                    p.settings = controls;
                }
            }
            Msg::ThemeOverride { plugin, patch } => {
                if patch.clear {
                    self.theme_overrides.retain(|(p, _)| p != &plugin);
                }
                if !patch.tokens.is_empty() || patch.tint.is_some() {
                    match self.theme_overrides.iter_mut().find(|(p, _)| p == &plugin) {
                        Some(entry) => {
                            if patch.clear {
                                entry.1 = patch;
                            } else {
                                entry.1.tokens.extend(patch.tokens);
                                if patch.tint.is_some() {
                                    entry.1.tint = patch.tint;
                                }
                            }
                        }
                        None => self.theme_overrides.push((plugin, patch)),
                    }
                }
                self.theme_override_gen += 1;
            }
            Msg::EditorStyle { plugin, patch } => {
                if patch.clear {
                    self.editor_styles.retain(|(p, _)| p != &plugin);
                }
                let has_any = patch.font_family.is_some()
                    || patch.font_size_delta.is_some()
                    || patch.line_height_scale.is_some()
                    || patch.column_max_width.is_some()
                    || patch.center_caret_y.is_some()
                    || patch.hide_chrome.is_some()
                    || patch.glyph_substitutions.is_some();
                if has_any {
                    match self.editor_styles.iter_mut().find(|(p, _)| p == &plugin) {
                        Some(entry) => {
                            if patch.clear {
                                entry.1 = patch;
                            } else {
                                if patch.font_family.is_some() {
                                    entry.1.font_family = patch.font_family;
                                }
                                if patch.font_size_delta.is_some() {
                                    entry.1.font_size_delta = patch.font_size_delta;
                                }
                                if patch.line_height_scale.is_some() {
                                    entry.1.line_height_scale = patch.line_height_scale;
                                }
                                if patch.column_max_width.is_some() {
                                    entry.1.column_max_width = patch.column_max_width;
                                }
                                if patch.center_caret_y.is_some() {
                                    entry.1.center_caret_y = patch.center_caret_y;
                                }
                                if patch.hide_chrome.is_some() {
                                    entry.1.hide_chrome = patch.hide_chrome;
                                }
                                if patch.glyph_substitutions.is_some() {
                                    entry.1.glyph_substitutions = patch.glyph_substitutions;
                                }
                            }
                        }
                        None => self.editor_styles.push((plugin, patch)),
                    }
                }
                self.rebuild_editor_style();
            }
            Msg::RegisterFont(f) => {
                match self
                    .fonts
                    .iter_mut()
                    .find(|x| x.plugin == f.plugin && x.id == f.id)
                {
                    Some(x) => *x = f,
                    None => self.fonts.push(f),
                }
                self.fonts_gen += 1;
            }
            Msg::RegisterTexture(t) => {
                match self
                    .textures
                    .iter_mut()
                    .find(|x| x.plugin == t.plugin && x.id == t.id)
                {
                    Some(x) => *x = t,
                    None => self.textures.push(t),
                }
                self.textures_gen += 1;
            }
            Msg::HostFlags {
                tick_hz,
                wants_input,
                wants_viewport,
            } => {
                self.active_tick_hz = tick_hz;
                self.wants_input = wants_input;
                self.wants_viewport = wants_viewport;
            }
            Msg::DrawLayers { plugin, layers } => {
                for l in layers {
                    if l.clear {
                        self.draw_layers
                            .retain(|(p, x)| !(p == &plugin && x.id == l.id));
                        if l.cmds.is_empty() {
                            continue;
                        }
                    }
                    if let Some((_, cur)) = self
                        .draw_layers
                        .iter_mut()
                        .find(|(p, x)| p == &plugin && x.id == l.id)
                    {
                        *cur = l;
                    } else if self
                        .draw_layers
                        .iter()
                        .filter(|(p, _)| p == &plugin)
                        .count()
                        < MAX_LAYERS_PER_PLUGIN
                    {
                        self.draw_layers.push((plugin.clone(), l));
                    }
                }
            }
            Msg::StatusItems { plugin, items } => {
                self.status_items.retain(|(p, _)| p != &plugin);
                self.status_items
                    .extend(items.into_iter().map(|it| (plugin.clone(), it)));
            }
            Msg::ToolbarButtons { plugin, buttons } => {
                self.toolbar_buttons.retain(|(p, _)| p != &plugin);
                self.toolbar_buttons
                    .extend(buttons.into_iter().map(|b| (plugin.clone(), b)));
            }
            Msg::ContextMenuItems { plugin, items } => {
                self.context_menu.retain(|(p, _)| p != &plugin);
                self.context_menu
                    .extend(items.into_iter().map(|c| (plugin.clone(), c)));
            }
            Msg::Huds { plugin, huds } => {
                for h in huds {
                    if h.clear {
                        self.huds.retain(|(p, x)| !(p == &plugin && x.id == h.id));
                        if h.widgets.is_empty() {
                            continue;
                        }
                    }
                    if let Some((_, cur)) = self
                        .huds
                        .iter_mut()
                        .find(|(p, x)| p == &plugin && x.id == h.id)
                    {
                        *cur = h;
                    } else if self.huds.iter().filter(|(p, _)| p == &plugin).count() < MAX_HUDS {
                        self.huds.push((plugin.clone(), h));
                    }
                }
            }
            Msg::ShaderOps { plugin, ops } => {
                for op in ops {
                    self.next_gpu_rev += 1;
                    let rev = self.next_gpu_rev;
                    match op {
                        ReadyShaderOp::RegisterShader { id, vert, frag } => {
                            if let Some((_, cur)) = self
                                .gpu_shaders
                                .iter_mut()
                                .find(|(p, s)| p == &plugin && s.id == id)
                            {
                                *cur = LoadedShader {
                                    id,
                                    vert,
                                    frag,
                                    rev,
                                };
                            } else if self
                                .gpu_shaders
                                .iter()
                                .filter(|(p, _)| p == &plugin)
                                .count()
                                < MAX_SHADERS
                            {
                                self.gpu_shaders.push((
                                    plugin.clone(),
                                    LoadedShader {
                                        id,
                                        vert,
                                        frag,
                                        rev,
                                    },
                                ));
                            }
                        }
                        ReadyShaderOp::RemoveShader { id } => {
                            self.gpu_shaders
                                .retain(|(p, s)| !(p == &plugin && s.id == id));
                        }
                        ReadyShaderOp::UploadBuffer {
                            id,
                            kind,
                            data,
                            layout,
                        } => {
                            let existing_idx = self
                                .gpu_buffers
                                .iter()
                                .position(|(p, b)| p == &plugin && b.id == id);
                            let other_bytes: usize = self
                                .gpu_buffers
                                .iter()
                                .enumerate()
                                .filter(|(i, (p, _))| p == &plugin && Some(*i) != existing_idx)
                                .map(|(_, (_, b))| b.data.len())
                                .sum();
                            if other_bytes.saturating_add(data.len()) <= MAX_BUFFER_BYTES_PER_PLUGIN
                            {
                                if let Some(idx) = existing_idx {
                                    self.gpu_buffers[idx].1 = LoadedBuffer {
                                        id,
                                        kind,
                                        data,
                                        layout,
                                        rev,
                                    };
                                } else if self
                                    .gpu_buffers
                                    .iter()
                                    .filter(|(p, _)| p == &plugin)
                                    .count()
                                    < MAX_BUFFERS
                                {
                                    self.gpu_buffers.push((
                                        plugin.clone(),
                                        LoadedBuffer {
                                            id,
                                            kind,
                                            data,
                                            layout,
                                            rev,
                                        },
                                    ));
                                }
                            } else {
                                self.log(
                                    &plugin,
                                    format!("buffer {id:?} dropped: total plugin buffer memory exceeds 16 MB"),
                                );
                            }
                        }
                        ReadyShaderOp::RemoveBuffer { id } => {
                            self.gpu_buffers
                                .retain(|(p, b)| !(p == &plugin && b.id == id));
                        }
                        ReadyShaderOp::SetPass(pass) => {
                            let id = pass.id.clone();
                            let rt_allowed = pass.output_target.as_ref().is_none_or(|rt| {
                                let existing: std::collections::BTreeSet<&str> = self
                                    .gpu_passes
                                    .iter()
                                    .filter(|(p, cur)| p == &plugin && cur.id != id)
                                    .filter_map(|(_, cur)| cur.output_target.as_deref())
                                    .collect();
                                existing.contains(rt.as_str())
                                    || existing.len() < super::gpu::MAX_RENDER_TARGETS
                            });
                            if !rt_allowed {
                                self.log(
                                    &plugin,
                                    format!(
                                        "pass {id:?} dropped: exceeds {} render targets",
                                        super::gpu::MAX_RENDER_TARGETS
                                    ),
                                );
                            } else if let Some((_, cur)) = self
                                .gpu_passes
                                .iter_mut()
                                .find(|(p, cur)| p == &plugin && cur.id == id)
                            {
                                *cur = pass;
                            } else if self.gpu_passes.iter().filter(|(p, _)| p == &plugin).count()
                                < MAX_PASSES
                            {
                                self.gpu_passes.push((plugin.clone(), pass));
                            }
                        }
                        ReadyShaderOp::RemovePass { id } => {
                            self.gpu_passes
                                .retain(|(p, cur)| !(p == &plugin && cur.id == id));
                        }
                    }
                }
                self.shaders_gen += 1;
            }
            Msg::Invalidate => self.invalidate(),
            m @ (Msg::Edit { .. }
            | Msg::Insert { .. }
            | Msg::Open { .. }
            | Msg::ScrollTo { .. }
            | Msg::SetSelection(_)) => self.acts.push(m),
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
            if let Some(list) = &mut self.plugins {
                for p in list.iter_mut() {
                    p.settings.clear();
                }
            }
            self.clear_all_visuals();
            self.active_tick_hz = 0;
            self.wants_input = false;
            self.wants_viewport = false;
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
        (_, Some((p, "@uninstall"))) => host.uninstall(p),
        (_, Some((p, "@cell"))) => host.pane_click(p, &arg, true),
        (_, Some((p, "@row"))) if arg.matches(' ').count() >= 2 => host.pane_click(p, &arg, false),
        (_, Some((p, "@row"))) => match arg.split_once(' ').map(|(r, s)| (r.parse(), s.parse())) {
            Some((Ok(row), Ok(seq))) => host.panel_row(p, row, seq),
            _ => false,
        },
        (_, Some((p, c))) if c.starts_with("@pane/") || c.starts_with("@view/") => {
            let pane = c
                .strip_prefix("@pane/")
                .or_else(|| c.strip_prefix("@view/"))
                .unwrap_or("");
            let ok = host.open_pane(p, pane, active);
            if ok {
                let key = format!("{p}/{pane}");
                let i = match state
                    .tabs
                    .tabs
                    .iter()
                    .position(|t| t.pane.as_ref() == Some(&key))
                {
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
    let dark = state
        .modules
        .get::<PluginHost>(PLUGINS)
        .is_some_and(|h| h.dark_mode);
    let info = AppInfoSnap {
        dark,
        professional: state.config.professional,
        animations: state.config.animations_on(state.system_animations),
    };
    let Some(host) = state.modules.get_mut::<PluginHost>(PLUGINS) else {
        return;
    };
    if host.last_app_info != Some(info) {
        host.last_app_info = Some(info);
        host.send(Job::AppInfo(info));
    }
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
            Msg::ScrollTo { line, offset } => {
                if let Some(tab) = state.tabs.active_tab_mut() {
                    if line.is_some() {
                        tab.pending_line = line;
                    }
                    if let Some(y) = offset {
                        tab.editor_scroll.force = Some(y.max(0.0));
                    }
                }
            }
            Msg::SetSelection([a, b]) => {
                if let Some(tab) = state.tabs.active_tab_mut() {
                    if let Some(doc) = state.docs.get(&tab.path) {
                        let clamp = |pos: usize| {
                            let mut p = pos.min(doc.text.len());
                            while p > 0 && !doc.text.is_char_boundary(p) {
                                p -= 1;
                            }
                            p
                        };
                        let (s, e) = (clamp(a), clamp(b));
                        tab.pending_cursor = Some(s.min(e)..s.max(e));
                    }
                }
            }
            _ => {}
        }
    }
    for (text, action, secs) in host.take_notices() {
        state.notify(text, action, secs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyph_substitutions_are_sanitised_and_limited() {
        let pair = |a: &str, b: &str| [a.to_string(), b.to_string()];
        let mut subs = vec![
            pair("", "x"),
            pair("->", ""),
            pair("123456789", "x"),
            pair("=>", "12345678901234567"),
            pair("12345678", "1234567890123456"),
        ];
        subs.extend((0..100).map(|i| pair(&format!("p{i}"), "x")));
        let mut h = PluginHost::default();
        h.take(Msg::EditorStyle {
            plugin: "p".into(),
            patch: EditorStylePatch {
                glyph_substitutions: Some(subs),
                ..Default::default()
            },
        });
        let got = h.editor_style().glyph_substitutions.clone().expect("subs");
        assert_eq!(got.len(), 64);
        assert_eq!(got[0], pair("12345678", "1234567890123456"));
        assert_eq!(got[1], pair("p0", "x"));
    }
}
