use crate::command::Command;
use crate::dialogs::Dialogs;
use crate::docs::DocStore;
use crate::i18n::{fill, tr};
use crate::instances::Instance;
use crate::palette_model::PaletteModel;
use crate::perf::Perf;
use crate::platform::Waker;
use crate::services::MathRenderer;
#[cfg(not(feature = "typst"))]
use crate::services::NoMath;
use crate::settings_model::{InsertMode, SettingsUi};
use crate::tabs::Tabs;
use crossbeam_channel::{Receiver, Sender, unbounded};
use iron_sheets_core::config::{AppConfig, ConfigBase, ViewMode};
use iron_sheets_core::glob::ExcludeSet;
use iron_sheets_core::index::Indexer;
use iron_sheets_core::overrides::workspace_key;
use iron_sheets_core::paths::AppDirs;
use iron_sheets_core::tree::{TreeCacheSnapshot, TreeModel};
use iron_sheets_core::watch::{FsEvent, Watcher};
use iron_sheets_core::workspace::{
    DockLayout, PdfZoom, Session, TabState, Workspace, WorkspaceStore,
};
use parking_lot::{Condvar, Mutex};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarView {
    #[default]
    Files,
    Search,
    Outline,
    Links,
    Symbols,
    #[cfg(feature = "git")]
    Git,
    #[cfg(feature = "calendar")]
    Calendar,
    History,
    #[cfg(feature = "plugins")]
    Plugins,
    #[cfg(feature = "collab")]
    Collab,
    #[cfg(feature = "graph")]
    Graph,
    Tags,
}

impl SidebarView {
    pub const ALL: &'static [SidebarView] = &[
        SidebarView::Files,
        SidebarView::Search,
        SidebarView::Outline,
        SidebarView::Links,
        SidebarView::Symbols,
        #[cfg(feature = "git")]
        SidebarView::Git,
        #[cfg(feature = "calendar")]
        SidebarView::Calendar,
        SidebarView::History,
        #[cfg(feature = "plugins")]
        SidebarView::Plugins,
        #[cfg(feature = "collab")]
        SidebarView::Collab,
        #[cfg(feature = "graph")]
        SidebarView::Graph,
        SidebarView::Tags,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            SidebarView::Files => "files",
            SidebarView::Search => "search",
            SidebarView::Outline => "outline",
            SidebarView::Links => "links",
            SidebarView::Symbols => "symbols",
            #[cfg(feature = "git")]
            SidebarView::Git => "git",
            #[cfg(feature = "calendar")]
            SidebarView::Calendar => "calendar",
            SidebarView::History => "history",
            #[cfg(feature = "plugins")]
            SidebarView::Plugins => "plugins",
            #[cfg(feature = "collab")]
            SidebarView::Collab => "collab",
            #[cfg(feature = "graph")]
            SidebarView::Graph => "graph",
            SidebarView::Tags => "tags",
        }
    }

    pub const TAB_BASE: u64 = u64::MAX - 0xFF;
    const STABLE: [&'static str; 12] = [
        "files", "search", "outline", "links", "symbols", "git", "calendar", "plugins", "collab",
        "history", "graph", "tags",
    ];

    pub fn tab_id(self) -> u64 {
        let i = Self::STABLE
            .iter()
            .position(|s| *s == self.id())
            .unwrap_or(0);
        Self::TAB_BASE + i as u64
    }

    pub const TREE_BASE: u64 = Self::TAB_BASE + 0x80;

    pub fn is_tree(id: u64) -> bool {
        (Self::TREE_BASE..u64::MAX).contains(&id)
    }

    pub fn from_tab_id(id: u64) -> Option<SidebarView> {
        let s = Self::STABLE.get(usize::try_from(id.checked_sub(Self::TAB_BASE)?).ok()?)?;
        Self::ALL.iter().copied().find(|v| v.id() == *s)
    }
}

pub struct StatusMsg {
    pub text: String,
    pub error: bool,
    pub until: Instant,
    pub action: Option<(&'static str, Command)>,
    pub note: Option<PathBuf>,
}

#[derive(Default)]
pub struct Status {
    pub msgs: Vec<StatusMsg>,
    pub listed: bool,
}

fn notify_inner(
    notice: &mut Option<Notice>,
    text: String,
    action: Option<(&'static str, Command)>,
    secs: u64,
) {
    *notice = Some(Notice {
        text,
        action,
        until: Instant::now() + Duration::from_secs(secs),
        held: None,
    });
}

impl<U> AppState<U> {
    pub fn notify(
        &mut self,
        text: impl Into<String>,
        action: Option<(&'static str, Command)>,
        secs: u64,
    ) {
        notify_inner(&mut self.notice, text.into(), action, secs);
    }
}

impl Status {
    pub fn info(&mut self, text: impl Into<String>) {
        self.push(text.into(), None, false, 4);
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.push(text.into(), None, true, 8);
    }

    pub fn error_with(&mut self, text: impl Into<String>, label: &'static str, cmd: Command) {
        self.push(text.into(), Some((label, cmd)), true, 12);
    }

    pub fn error_once(&mut self, text: String) {
        let now = Instant::now();
        let told = |m: &StatusMsg| m.text == text && m.until + REMIND_AFTER > now;
        if !self.msgs.iter().any(told) {
            self.error(text);
        }
    }

    fn push(
        &mut self,
        text: String,
        action: Option<(&'static str, Command)>,
        error: bool,
        secs: u64,
    ) {
        let same = |m: &StatusMsg| {
            (&m.text, m.error) == (&text, error)
                && format!("{:?}", m.action) == format!("{action:?}")
        };
        if self.msgs.last().is_some_and(same) {
            self.msgs.pop();
        }
        self.msgs.push(StatusMsg {
            text,
            error,
            until: Instant::now() + Duration::from_secs(secs),
            action,
            note: None,
        });
        if self.msgs.len() > 20 {
            self.msgs.remove(0);
        }
    }

    pub fn about(&mut self, note: PathBuf) {
        if let Some(m) = self.msgs.last_mut() {
            m.note = Some(note);
        }
    }

    pub fn end(&mut self, over: impl Fn(&StatusMsg) -> bool) {
        let now = Instant::now();
        for m in self.msgs.iter_mut().filter(|m| m.until > now && over(m)) {
            m.until = now;
        }
    }

    pub fn clear(&mut self, text: &str) {
        self.msgs.retain(|m| m.text != text);
    }

    pub fn current(&self) -> Option<&StatusMsg> {
        let now = Instant::now();
        self.msgs.iter().rev().find(|m| m.until > now)
    }

    pub fn next_expiry(&self) -> Option<Duration> {
        let until = self.current()?.until;
        Some(until.saturating_duration_since(Instant::now()))
    }
}

pub struct Notice {
    pub text: String,
    pub action: Option<(&'static str, Command)>,
    pub until: Instant,
    pub held: Option<bool>,
}

pub struct RemovedRoot {
    pub workspace: String,
    pub idx: usize,
    pub path: PathBuf,
    pub label: Option<String>,
    pub expanded: Vec<PathBuf>,
}

const SAVE_RETRY: Duration = Duration::from_secs(30);
const REMIND_AFTER: Duration = Duration::from_secs(600);

pub struct AppOptions {
    pub dirs: AppDirs,
    pub config: AppConfig,
    pub start: Instant,
    pub paths: Vec<PathBuf>,
    pub workspace: Option<String>,
    pub print_milestones: bool,
    pub index_start_timeout: Duration,
    pub config_error: Option<String>,
    pub config_base: ConfigBase,
    pub counts: bool,
    pub system_animations: fn() -> bool,
    pub system_contrast: fn() -> bool,
}

impl AppOptions {
    pub fn new(dirs: AppDirs) -> Self {
        let (config, config_base, config_error) = AppConfig::load_with_base(&dirs);
        AppOptions {
            dirs,
            config,
            start: Instant::now(),
            paths: Vec::new(),
            workspace: None,
            print_milestones: false,
            index_start_timeout: Duration::ZERO,
            config_error,
            config_base,
            counts: true,
            system_animations: || true,
            system_contrast: || false,
        }
    }
}

pub struct AppState<U = ()> {
    pub waker: Arc<dyn Waker>,
    pub dirs: AppDirs,
    pub config: AppConfig,
    pub config_global: AppConfig,
    pub store: WorkspaceStore,
    pub workspace: Workspace,
    pub docs: DocStore,
    pub tabs: Tabs,
    pub tree: TreeModel,
    pub indexer: Indexer,
    pub watcher: Option<Watcher>,
    pub watch_limit_forced: bool,
    pub fs_rx: Receiver<Vec<FsEvent>>,
    pub relink_tx: Sender<crate::sidebar::moves::Done>,
    pub relink_rx: Receiver<crate::sidebar::moves::Done>,
    pub trash_tx: Sender<(PathBuf, std::io::Result<()>)>,
    pub trash_rx: Receiver<(PathBuf, std::io::Result<()>)>,
    pub link_registration: Option<Receiver<crate::applink::LinkReply>>,
    pub link_state: Option<Result<crate::applink::LinkState, String>>,
    pub link_server: Option<std::io::Result<iron_sheets_core::handoff::LinkServer>>,
    pub pending_trash: usize,
    pub copies: crate::command::CopyJobs,
    pub journal: crate::change_history::Journal,
    pub note_jobs: crate::command::NoteJobs,
    #[cfg(feature = "calendar")]
    pub daily: crate::calendar::DailyJobs,
    pub pending_move: Option<crate::sidebar::moves::Pending>,
    pub after_saves: Vec<Command>,
    pub commands: Vec<Command>,
    pub status: Status,
    pub notice: Option<Notice>,
    pub removed_root: Option<RemovedRoot>,
    pub dialogs: Dialogs,
    pub sidebar_view: SidebarView,
    pub perf: Perf,
    pub math: Arc<dyn MathRenderer>,
    #[cfg(feature = "typst")]
    pub typst: Arc<iron_sheets_typst::Engine>,
    pub keymap: crate::keymap::Keymap,
    pub settings: SettingsUi,
    pub palette: PaletteModel,
    pub symbol_mode: InsertMode,
    pub ui: U,
    pub search_request: Option<String>,
    pub find_request: bool,
    pub find_replace: bool,
    pub reveal_request: Option<PathBuf>,
    pub runtime_gen: u64,
    pub quit_ok: bool,
    pub restarting: bool,
    pub session_sig: u64,
    pub session_dirty_at: Option<Instant>,
    pub config_dirty_at: Option<Instant>,
    pub had_focus: bool,
    pub system_animations: bool,
    pub read_system_animations: fn() -> bool,
    pub system_contrast: bool,
    pub read_system_contrast: fn() -> bool,
    pub rename_restart: bool,
    pub settings_gen: u64,
    pub config_gen: u64,
    pub focus_empty_page: bool,
    pub focus_sidebar: bool,
    pub focus_editor: bool,
    pub stats: crate::statusbar_model::StatusBarModel,
    pub modules: crate::modules::Registry,
    persist: PersistWorker,
    pub instance: Instance,
    workspace_list: Vec<String>,
    workspace_list_at: Option<Instant>,
    pub pending_link: Option<crate::command::PendingLink>,
    pub link_prefetch: crate::command::LinkPrefetch,
    pub dock_layout: Option<DockLayout>,
    pub dock_restore: Option<DockLayout>,
    #[cfg(feature = "remote-images")]
    pub remote_images: crate::remote_images::RemoteImages,
    #[cfg(feature = "webview")]
    pub web: crate::webview::Browser,
    #[cfg(feature = "terminal")]
    pub terms: crate::terminal::Terminals,
    #[cfg(feature = "collab")]
    pub collab: crate::collab::session::Collab,
    #[cfg(feature = "updater")]
    pub update: crate::update::Updater,
}

const WORKSPACE_LIST_TTL: Duration = Duration::from_secs(2);

struct PersistInner {
    workspace: Option<(WorkspaceStore, Workspace, bool)>,
    config: Option<(AppDirs, AppConfig)>,
    tree_cache: Option<(String, PathBuf, TreeCacheSnapshot)>,
    in_flight: bool,
    closed: bool,
    errors: Vec<String>,
}

struct PersistShared {
    mu: Mutex<PersistInner>,
    wake_worker: Condvar,
    wake_done: Condvar,
    workspace_saved: AtomicBool,
    config_base: Mutex<ConfigBase>,
    workspace_base: Mutex<Option<Workspace>>,
    #[cfg(test)]
    panic_next: AtomicBool,
}

struct PersistWorker {
    shared: Arc<PersistShared>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Default for PersistWorker {
    fn default() -> Self {
        PersistWorker {
            shared: Arc::new(PersistShared {
                mu: Mutex::new(PersistInner {
                    workspace: None,
                    config: None,
                    tree_cache: None,
                    in_flight: false,
                    closed: false,
                    errors: Vec::new(),
                }),
                wake_worker: Condvar::new(),
                wake_done: Condvar::new(),
                workspace_saved: AtomicBool::new(false),
                config_base: Default::default(),
                workspace_base: Default::default(),
                #[cfg(test)]
                panic_next: AtomicBool::new(false),
            }),
            thread: None,
        }
    }
}

impl Drop for PersistWorker {
    fn drop(&mut self) {
        {
            let mut g = self.shared.mu.lock();
            g.closed = true;
            self.shared.wake_worker.notify_all();
        }
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}

impl PersistShared {
    fn save_workspace(
        &self,
        store: &WorkspaceStore,
        ws: &Workspace,
        owns_session: bool,
    ) -> std::io::Result<bool> {
        #[cfg(test)]
        assert!(!self.panic_next.swap(false, Ordering::AcqRel), "test panic");
        if !ws.roots.is_empty()
            || !ws.session.tabs.is_empty()
            || !ws.session.closed.is_empty()
            || !ws.settings.is_empty()
            || store.list().contains(&ws.name)
        {
            store.save_merged(ws, &mut self.workspace_base.lock(), owns_session)?;
            return Ok(true);
        }
        Ok(false)
    }

    fn save_config(&self, dirs: &AppDirs, config: &AppConfig) -> std::io::Result<()> {
        config.save_merged(dirs, &mut self.config_base.lock())
    }
}

fn unpanicked<T>(write: impl FnOnce() -> std::io::Result<T>) -> std::io::Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(write))
        .unwrap_or_else(|_| Err(std::io::Error::other(tr("internal error"))))
}

fn persist_loop(sh: Arc<PersistShared>, waker: Arc<dyn Waker>) {
    loop {
        let (ws, cfg, tc) = {
            let mut g = sh.mu.lock();
            loop {
                if g.workspace.is_some() || g.config.is_some() || g.tree_cache.is_some() {
                    g.in_flight = true;
                    break (g.workspace.take(), g.config.take(), g.tree_cache.take());
                }
                g.in_flight = false;
                sh.wake_done.notify_all();
                if g.closed {
                    return;
                }
                sh.wake_worker.wait(&mut g);
            }
        };
        let mut errs = Vec::new();
        if let Some((store, ws, owns)) = ws {
            match unpanicked(|| sh.save_workspace(&store, &ws, owns)) {
                Ok(true) => sh.workspace_saved.store(true, Ordering::Release),
                Ok(false) => {}
                Err(e) => errs.push(fill(
                    tr("Cannot save workspace: {error}"),
                    &[("error", &e.to_string())],
                )),
            }
        }
        if let Some((dirs, cfg)) = cfg {
            if let Err(e) = unpanicked(|| sh.save_config(&dirs, &cfg)) {
                errs.push(fill(
                    tr("Cannot save settings: {error}"),
                    &[("error", &e.to_string())],
                ));
            }
        }
        if let Some((_, path, snap)) = tc {
            let _ = unpanicked(|| TreeModel::save_cache_snapshot(&path, &snap));
        }
        if !errs.is_empty() {
            sh.mu.lock().errors.extend(errs);
            waker.wake();
        }
    }
}

impl PersistWorker {
    fn ensure_started(&mut self, waker: &Arc<dyn Waker>) -> bool {
        if self.thread.is_some() {
            return true;
        }
        let sh = self.shared.clone();
        let w = waker.clone();
        match std::thread::Builder::new()
            .name("iron-sheets-persist".into())
            .spawn(move || persist_loop(sh, w))
        {
            Ok(h) => {
                self.thread = Some(h);
                true
            }
            Err(_) => false,
        }
    }

    fn enqueue_workspace(
        &mut self,
        store: WorkspaceStore,
        ws: Workspace,
        owns_session: bool,
        waker: &Arc<dyn Waker>,
    ) {
        if !self.ensure_started(waker) {
            match self.shared.save_workspace(&store, &ws, owns_session) {
                Ok(true) => self.shared.workspace_saved.store(true, Ordering::Release),
                Ok(false) => {}
                Err(e) => self.shared.mu.lock().errors.push(fill(
                    tr("Cannot save workspace: {error}"),
                    &[("error", &e.to_string())],
                )),
            }
            return;
        }
        self.shared.mu.lock().workspace = Some((store, ws, owns_session));
        self.shared.wake_worker.notify_one();
    }

    fn enqueue_config(&mut self, dirs: AppDirs, config: AppConfig, waker: &Arc<dyn Waker>) {
        if !self.ensure_started(waker) {
            if let Err(e) = self.shared.save_config(&dirs, &config) {
                self.shared.mu.lock().errors.push(fill(
                    tr("Cannot save settings: {error}"),
                    &[("error", &e.to_string())],
                ));
            }
            return;
        }
        self.shared.mu.lock().config = Some((dirs, config));
        self.shared.wake_worker.notify_one();
    }

    fn enqueue_tree_cache(
        &mut self,
        name: String,
        path: PathBuf,
        snap: TreeCacheSnapshot,
        waker: &Arc<dyn Waker>,
    ) {
        if !self.ensure_started(waker) {
            let _ = TreeModel::save_cache_snapshot(&path, &snap);
            return;
        }
        self.shared.mu.lock().tree_cache = Some((name, path, snap));
        self.shared.wake_worker.notify_one();
    }

    fn drain_workspace_only(&self, name: &str) {
        let mut g = self.shared.mu.lock();
        if g.workspace.as_ref().is_some_and(|(_, w, _)| w.name == name) {
            g.workspace = None;
        }
        while g.in_flight || g.workspace.is_some() {
            self.shared.wake_done.wait(&mut g);
        }
    }

    fn take_and_drain_tree_cache(
        &self,
        name: &str,
    ) -> Option<(String, PathBuf, TreeCacheSnapshot)> {
        let mut g = self.shared.mu.lock();
        let taken = if g.tree_cache.as_ref().is_some_and(|(n, _, _)| n == name) {
            g.tree_cache.take()
        } else {
            None
        };
        while g.in_flight || g.tree_cache.is_some() {
            self.shared.wake_done.wait(&mut g);
        }
        taken
    }

    fn cancel_and_drain_workspace(&self, name: &str) {
        let mut g = self.shared.mu.lock();
        if g.workspace.as_ref().is_some_and(|(_, w, _)| w.name == name) {
            g.workspace = None;
        }
        if g.tree_cache.as_ref().is_some_and(|(n, _, _)| n == name) {
            g.tree_cache = None;
        }
        while g.in_flight || g.workspace.is_some() || g.tree_cache.is_some() {
            self.shared.wake_done.wait(&mut g);
        }
    }

    fn wait_idle(&self) {
        let mut g = self.shared.mu.lock();
        while g.in_flight || g.workspace.is_some() || g.config.is_some() || g.tree_cache.is_some() {
            self.shared.wake_done.wait(&mut g);
        }
    }

    fn drain_for_config(&self) {
        let mut g = self.shared.mu.lock();
        g.config = None;
        while g.in_flight || g.config.is_some() {
            self.shared.wake_done.wait(&mut g);
        }
    }

    fn take_updates(&self) -> (bool, Vec<String>) {
        let saved = self.shared.workspace_saved.swap(false, Ordering::AcqRel);
        let mut g = self.shared.mu.lock();
        let errs = std::mem::take(&mut g.errors);
        (saved, errs)
    }
}

pub(crate) fn tree_globs(config: &AppConfig) -> Vec<String> {
    let mut v = config.exclude_globs.clone();
    v.extend(config.tree_hide_globs.iter().cloned());
    v
}

pub(crate) fn globs_sig(globs: &[String]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    };
    mix(&(globs.len() as u64).to_le_bytes());
    for g in globs {
        mix(&(g.len() as u64).to_le_bytes());
        mix(g.as_bytes());
    }
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^ (h >> 31)
}

fn effective_config(global: &AppConfig, ws: &mut Workspace) -> (AppConfig, Vec<String>) {
    let (config, ignored) = global.with_overrides(&ws.settings, workspace_key);
    ws.settings.retain(|k, _| !ignored.contains(k));
    (config, ignored)
}

fn start_runtime(
    waker: &Arc<dyn Waker>,
    dirs_store: &WorkspaceStore,
    ws: &Workspace,
    config: &AppConfig,
    index_timeout: Duration,
) -> (TreeModel, Indexer, Option<Watcher>, Receiver<Vec<FsEvent>>) {
    let excludes = ExcludeSet::new(&config.exclude_globs);
    let mut tree = TreeModel::new(ws.roots.clone(), config.show_hidden_files);
    tree.set_hide_os_hidden(config.hide_os_hidden_files);
    let shown = tree_globs(config);
    tree.set_filter(config.show_other_files, ExcludeSet::new(&shown));
    tree.set_folder_notes(config.folder_notes, config.folder_note_hide);
    tree.set_filter_sig(globs_sig(&shown));
    tree.set_sort(ws.tree_sort);
    let w = waker.clone();
    let notify: Arc<dyn Fn() + Send + Sync> = Arc::new(move || w.wake());
    tree.enable_async(notify.clone());
    for r in &ws.roots {
        tree.set_expanded(r, true);
    }
    tree.restore_expanded(&ws.session.expanded);
    tree.set_focus(ws.session.focus.clone());
    for f in &ws.session.focus_more {
        tree.add_focus(f.clone());
    }
    let _ = tree.seed_from_cache(&dirs_store.tree_cache_file(&ws.name));
    tree.prefetch_startup();
    let indexer = Indexer::spawn_after(
        ws.roots.clone(),
        Some(dirs_store.index_cache_file(&ws.name)),
        notify,
        excludes.clone(),
        index_timeout,
    );
    tree.set_index(indexer.index());
    let (tx, rx) = unbounded();
    let w = waker.clone();
    let watcher = Watcher::new_with_excludes(&ws.roots, excludes, move |evs| {
        let _ = tx.send(evs);
        w.wake();
    });
    (tree, indexer, watcher, rx)
}

pub(crate) struct CoreMut<'a> {
    pub(crate) waker: &'a mut Arc<dyn Waker>,
    pub(crate) dirs: &'a mut AppDirs,
    pub(crate) config: &'a mut AppConfig,
    pub(crate) config_global: &'a mut AppConfig,
    pub(crate) store: &'a mut WorkspaceStore,
    pub(crate) workspace: &'a mut Workspace,
    pub(crate) docs: &'a mut DocStore,
    pub(crate) tabs: &'a mut Tabs,
    pub(crate) tree: &'a mut TreeModel,
    pub(crate) indexer: &'a mut Indexer,
    pub(crate) watcher: &'a mut Option<Watcher>,
    pub(crate) fs_rx: &'a mut Receiver<Vec<FsEvent>>,
    pub(crate) relink_tx: &'a mut Sender<crate::sidebar::moves::Done>,
    pub(crate) relink_rx: &'a mut Receiver<crate::sidebar::moves::Done>,
    pub(crate) trash_tx: &'a mut Sender<(PathBuf, std::io::Result<()>)>,
    pub(crate) trash_rx: &'a mut Receiver<(PathBuf, std::io::Result<()>)>,
    pub(crate) pending_trash: &'a mut usize,
    pub(crate) copies: &'a mut crate::command::CopyJobs,
    pub(crate) journal: &'a mut crate::change_history::Journal,
    pub(crate) note_jobs: &'a mut crate::command::NoteJobs,
    #[cfg(feature = "calendar")]
    pub(crate) daily: &'a mut crate::calendar::DailyJobs,
    pub(crate) pending_move: &'a mut Option<crate::sidebar::moves::Pending>,
    pub(crate) after_saves: &'a mut Vec<Command>,
    pub(crate) commands: &'a mut Vec<Command>,
    pub(crate) status: &'a mut Status,
    pub(crate) notice: &'a mut Option<Notice>,
    pub(crate) removed_root: &'a mut Option<RemovedRoot>,
    pub(crate) dialogs: &'a mut Dialogs,
    pub(crate) sidebar_view: &'a mut SidebarView,
    pub(crate) perf: &'a mut Perf,
    pub(crate) math: &'a dyn MathRenderer,
    pub(crate) keymap: &'a mut crate::keymap::Keymap,
    pub(crate) settings: &'a mut SettingsUi,
    pub(crate) palette: &'a mut PaletteModel,
    pub(crate) symbol_mode: &'a mut InsertMode,
    pub(crate) search_request: &'a mut Option<String>,
    pub(crate) find_request: &'a mut bool,
    pub(crate) find_replace: &'a mut bool,
    pub(crate) reveal_request: &'a mut Option<PathBuf>,
    pub(crate) runtime_gen: &'a mut u64,
    pub(crate) quit_ok: &'a mut bool,
    pub(crate) session_sig: &'a mut u64,
    pub(crate) session_dirty_at: &'a mut Option<Instant>,
    pub(crate) config_dirty_at: &'a mut Option<Instant>,
    pub(crate) rename_restart: &'a mut bool,
    pub(crate) settings_gen: &'a mut u64,
    pub(crate) config_gen: &'a mut u64,
    pub(crate) focus_empty_page: &'a mut bool,
    pub(crate) focus_sidebar: &'a mut bool,
    pub(crate) focus_editor: &'a mut bool,
    pub(crate) modules: &'a mut crate::modules::Registry,
    persist: &'a mut PersistWorker,
    pub(crate) instance: &'a mut Instance,
    workspace_list: &'a mut Vec<String>,
    workspace_list_at: &'a mut Option<Instant>,
    pub(crate) pending_link: &'a mut Option<crate::command::PendingLink>,
    pub(crate) dock_layout: &'a mut Option<DockLayout>,
    pub(crate) dock_restore: &'a mut Option<DockLayout>,
    #[cfg(feature = "remote-images")]
    pub(crate) remote_images: &'a crate::remote_images::RemoteImages,
}

fn new_unit(waker: Arc<dyn Waker>, opts: AppOptions) -> AppState<()> {
    let AppOptions {
        dirs,
        config,
        start,
        paths,
        workspace,
        print_milestones,
        index_start_timeout,
        config_error,
        config_base,
        counts,
        system_animations,
        system_contrast,
    } = opts;
    let store = WorkspaceStore::new(&dirs);
    let (mut dirs_arg, mut files_arg, mut links_arg) = (Vec::new(), Vec::new(), Vec::new());
    for p in paths {
        if let Some(l) = p
            .to_str()
            .filter(|s| iron_sheets_core::applink::is_app_link(s))
        {
            links_arg.push(l.to_string());
            continue;
        }
        let abs = std::path::absolute(&p).unwrap_or(p);
        if abs.is_dir() {
            dirs_arg.push(abs);
        } else {
            files_arg.push(abs);
        }
    }
    let name = workspace
        .or_else(|| {
            let d = dirs_arg.first()?.file_name()?;
            Some(d.to_string_lossy().into_owned())
        })
        .or_else(|| {
            let last = config.last_workspace.clone();
            last.filter(|n| dirs_arg.is_empty() && !matches!(store.load_checked(n), Ok(None)))
        })
        .unwrap_or_else(|| "Default".into());
    let mut instance = Instance::new(&dirs, counts);
    let mut on_disk = None;
    let (stored, load_error) = match instance.enter_at_start(&store, &name) {
        Ok(w) => (w, None),
        Err(e) => (None, Some(e)),
    };
    let mut ws = stored.unwrap_or_else(|| Workspace::new(name.clone()));
    if !dirs_arg.is_empty() {
        let mut fresh = Workspace::new(name);
        for d in &dirs_arg {
            fresh.add_root(d);
        }
        if fresh.roots != ws.roots {
            on_disk = Some(ws);
            ws = fresh;
        }
    }
    let persist = PersistWorker::default();
    *persist.shared.config_base.lock() = config_base;
    *persist.shared.workspace_base.lock() = Some(on_disk.unwrap_or_else(|| ws.clone()));
    let mut config_global = config;
    config_global.last_workspace = Some(ws.name.clone());
    let (config, ignored) = effective_config(&config_global, &mut ws);
    crate::settings_model::set_kinds(&config);
    let (tree, indexer, watcher, fs_rx) =
        start_runtime(&waker, &store, &ws, &config, index_start_timeout);
    let mut perf = Perf::new(start);
    perf.print = print_milestones;
    perf.milestone("tree seeded");
    #[cfg(feature = "typst")]
    let typst = {
        let w = waker.clone();
        Arc::new(iron_sheets_typst::Engine::new(
            iron_sheets_typst::EngineConfig {
                system_fonts: config.typst_system_fonts,
                notify: Arc::new(move || w.wake()),
            },
        ))
    };
    let untitled_dir = dirs.untitled_dir();
    let dirs_cache_history = dirs.cache.join("history");
    #[cfg(feature = "webview")]
    let dirs_cache_webview = dirs.cache.join("webview");
    let (relink_tx, relink_rx) = unbounded();
    let (trash_tx, trash_rx) = unbounded();
    let mut st = AppState {
        waker,
        dirs,
        config,
        config_global,
        store,
        workspace: ws,
        docs: DocStore::new(untitled_dir.clone()),
        tabs: Tabs::new(untitled_dir),
        tree,
        indexer,
        watcher,
        watch_limit_forced: false,
        fs_rx,
        relink_tx,
        relink_rx,
        trash_tx,
        trash_rx,
        link_registration: None,
        link_state: None,
        link_server: None,
        pending_trash: 0,
        copies: Default::default(),
        journal: crate::change_history::Journal::new(dirs_cache_history),
        note_jobs: Default::default(),
        #[cfg(feature = "calendar")]
        daily: Default::default(),
        pending_move: None,
        after_saves: Vec::new(),
        commands: Vec::new(),
        status: Status::default(),
        notice: None,
        removed_root: None,
        dialogs: Dialogs::default(),
        sidebar_view: SidebarView::Files,
        perf,
        #[cfg(feature = "typst")]
        math: Arc::new(crate::services::TypstMath::new(typst.clone())),
        #[cfg(not(feature = "typst"))]
        math: Arc::new(NoMath),
        #[cfg(feature = "typst")]
        typst,
        keymap: crate::keymap::Keymap::defaults(),
        settings: Default::default(),
        palette: Default::default(),
        symbol_mode: InsertMode::default(),
        ui: (),
        search_request: None,
        find_request: false,
        find_replace: false,
        reveal_request: None,
        runtime_gen: 0,
        quit_ok: false,
        restarting: false,
        session_sig: 0,
        session_dirty_at: None,
        config_dirty_at: None,
        had_focus: true,
        system_animations: system_animations(),
        read_system_animations: system_animations,
        system_contrast: system_contrast(),
        read_system_contrast: system_contrast,
        rename_restart: false,
        settings_gen: 0,
        config_gen: 0,
        focus_empty_page: false,
        focus_sidebar: false,
        focus_editor: false,
        stats: Default::default(),
        modules: Default::default(),
        persist,
        instance,
        workspace_list: Vec::new(),
        workspace_list_at: None,
        pending_link: None,
        link_prefetch: Default::default(),
        dock_layout: None,
        dock_restore: None,
        #[cfg(feature = "remote-images")]
        remote_images: Default::default(),
        #[cfg(feature = "webview")]
        web: crate::webview::Browser::new(dirs_cache_webview),
        #[cfg(feature = "terminal")]
        terms: Default::default(),
        #[cfg(feature = "collab")]
        collab: Default::default(),
        #[cfg(feature = "updater")]
        update: Default::default(),
    };
    st.docs.locks = st.dirs.locks();
    st.docs.set_waker(&st.waker.clone());
    st.restore_session();
    st.tabs.ensure_one();
    st.focus_empty_page = files_arg.is_empty() && links_arg.is_empty() && st.tabs.active_is_empty();
    crate::instances::sync_claims(&mut st.core_mut());
    if files_arg.is_empty() {
        if let Some(active) = st.tabs.active_path().map(Path::to_path_buf) {
            st.docs.prefetch.request_open(&active, st.waker.clone());
        }
    }
    crate::settings_model::apply(&mut st, true);
    if let Some(e) = load_error {
        let name = st.workspace.name.clone();
        crate::instances::tell_unread(&mut st.core_mut(), &name, &e);
    } else if st.instance.session_elsewhere {
        st.status.info(st.instance.elsewhere_note());
    }
    st.keymap = crate::keymap::Keymap::of(&st.config);
    st.modules.set_roots(&st.workspace.roots);
    st.sidebar_view = st.first_sidebar_view();
    if let Some(e) = config_error {
        st.status.error(e);
    }
    st.core_mut().report_ignored_overrides(&ignored);
    if !ignored.is_empty() {
        st.session_dirty_at = Some(Instant::now());
    }
    if !st.keymap.warnings.is_empty() {
        let w = st.keymap.warnings.join("; ");
        st.status
            .error(fill(tr("Ignored keybindings: {list}"), &[("list", &w)]));
    }
    for f in files_arg {
        st.commands.push(Command::OpenPath {
            path: f,
            new_tab: true,
            line: None,
        });
    }
    st.commands
        .extend(links_arg.into_iter().map(Command::OpenUrl));
    st.session_sig = st.compute_session_sig();
    st.perf.milestone("state built");
    st
}

impl AppState<()> {
    fn with_ui<U>(self, ui: U) -> AppState<U> {
        AppState {
            waker: self.waker,
            dirs: self.dirs,
            config: self.config,
            config_global: self.config_global,
            store: self.store,
            workspace: self.workspace,
            docs: self.docs,
            tabs: self.tabs,
            tree: self.tree,
            indexer: self.indexer,
            watcher: self.watcher,
            watch_limit_forced: self.watch_limit_forced,
            fs_rx: self.fs_rx,
            relink_tx: self.relink_tx,
            relink_rx: self.relink_rx,
            trash_tx: self.trash_tx,
            trash_rx: self.trash_rx,
            link_registration: self.link_registration,
            link_state: self.link_state,
            link_server: self.link_server,
            pending_trash: self.pending_trash,
            copies: self.copies,
            journal: self.journal,
            note_jobs: self.note_jobs,
            #[cfg(feature = "calendar")]
            daily: self.daily,
            pending_move: self.pending_move,
            after_saves: self.after_saves,
            commands: self.commands,
            status: self.status,
            notice: self.notice,
            removed_root: self.removed_root,
            dialogs: self.dialogs,
            sidebar_view: self.sidebar_view,
            perf: self.perf,
            math: self.math,
            #[cfg(feature = "typst")]
            typst: self.typst,
            keymap: self.keymap,
            settings: self.settings,
            palette: self.palette,
            symbol_mode: self.symbol_mode,
            ui,
            search_request: self.search_request,
            find_request: self.find_request,
            find_replace: self.find_replace,
            reveal_request: self.reveal_request,
            runtime_gen: self.runtime_gen,
            quit_ok: self.quit_ok,
            restarting: self.restarting,
            session_sig: self.session_sig,
            session_dirty_at: self.session_dirty_at,
            config_dirty_at: self.config_dirty_at,
            had_focus: self.had_focus,
            system_animations: self.system_animations,
            read_system_animations: self.read_system_animations,
            system_contrast: self.system_contrast,
            read_system_contrast: self.read_system_contrast,
            rename_restart: self.rename_restart,
            settings_gen: self.settings_gen,
            config_gen: self.config_gen,
            focus_empty_page: self.focus_empty_page,
            focus_sidebar: self.focus_sidebar,
            focus_editor: self.focus_editor,
            stats: self.stats,
            modules: self.modules,
            persist: self.persist,
            instance: self.instance,
            workspace_list: self.workspace_list,
            workspace_list_at: self.workspace_list_at,
            pending_link: self.pending_link,
            link_prefetch: self.link_prefetch,
            dock_layout: self.dock_layout,
            dock_restore: self.dock_restore,
            #[cfg(feature = "remote-images")]
            remote_images: self.remote_images,
            #[cfg(feature = "webview")]
            web: self.web,
            #[cfg(feature = "terminal")]
            terms: self.terms,
            #[cfg(feature = "collab")]
            collab: self.collab,
            #[cfg(feature = "updater")]
            update: self.update,
        }
    }
}

fn is_active_tab_loading_parts(tabs: &Tabs, docs: &DocStore) -> bool {
    tabs.active_tab()
        .is_some_and(|t| !t.is_empty() && t.load_error.is_none() && docs.get(&t.path).is_none())
}

fn is_blank_untitled_parts(tabs: &Tabs, docs: &DocStore, path: &Path) -> bool {
    tabs.is_untitled(path) && docs.get(path).is_some_and(|d| d.text.is_empty())
}

fn stored_parts(tabs: &Tabs, docs: &DocStore, t: &crate::tabs::Tab) -> bool {
    t.web.is_some()
        || t.pane.is_some()
        || (!t.is_empty() && !is_blank_untitled_parts(tabs, docs, &t.path))
}

fn session_parts(
    tabs: &Tabs,
    docs: &DocStore,
    tree: &TreeModel,
    dock: Option<&DockLayout>,
) -> Session {
    let active = tabs.active.map(|a| {
        tabs.tabs[..a.min(tabs.tabs.len())]
            .iter()
            .filter(|t| stored_parts(tabs, docs, t))
            .count()
    });
    let stored: Vec<u64> = tabs
        .tabs
        .iter()
        .filter(|t| stored_parts(tabs, docs, t))
        .map(|t| t.id)
        .collect();
    Session {
        dock: dock.and_then(|l| {
            l.map(|id| {
                stored
                    .iter()
                    .position(|s| *s == id)
                    .map(|i| i as u64)
                    .or_else(|| {
                        (SidebarView::from_tab_id(id).is_some() || SidebarView::is_tree(id))
                            .then_some(id)
                    })
            })
        }),
        tabs: tabs
            .tabs
            .iter()
            .filter(|t| stored_parts(tabs, docs, t))
            .map(|t| (t, t.stored_history()))
            .map(|(t, (history, spots, hist_pos))| TabState {
                path: t.path.clone(),
                view: t.view,
                cursor: t
                    .cursor
                    .as_ref()
                    .or(t.pending_cursor.as_ref())
                    .map_or(0, |c| c.start as u32),
                scroll: t
                    .editor_scroll
                    .force
                    .filter(|_| t.editor_scroll.offset == 0.0)
                    .unwrap_or(t.editor_scroll.offset),
                scroll_x: t.editor_scroll.force_x.unwrap_or(t.editor_scroll.x),
                preview_x: t.preview_scroll.force_x.unwrap_or(t.preview_scroll.x),
                blocks_x: t.preview_scroll.blocks_x.clone(),
                folds: docs.fold_marks(&t.path),
                url: t.web.as_ref().map(|w| w.url.clone()),
                pane: t.pane.clone(),
                history,
                spots,
                hist_pos,
                preview_line: (t.view == ViewMode::Preview)
                    .then(|| t.spot().preview_line)
                    .flatten(),
                split_ratio: if t.split_ratio.is_finite() {
                    t.split_ratio
                } else {
                    0.5
                },
                split_modes: t.split_modes,
                pdf: t.pdf,
                image: t.image,
            })
            .collect(),
        active,
        expanded: tree.session_expanded(),
        recent: tabs.recent.clone(),
        focus: tree.focus().map(Path::to_path_buf),
        focus_more: tree.focuses().iter().skip(1).cloned().collect(),
        closed: tabs.closed.iter().map(crate::tabs::stored_closed).collect(),
    }
}

fn compute_session_sig_parts(
    tabs: &Tabs,
    docs: &DocStore,
    tree: &TreeModel,
    dock: Option<&DockLayout>,
) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = rustc_hash::FxHasher::default();
    for t in tabs.tabs.iter().filter(|t| stored_parts(tabs, docs, t)) {
        t.path.hash(&mut h);
        (t.view as u8).hash(&mut h);
        docs.get(&t.path).map(|d| d.folds.generation()).hash(&mut h);
        t.web.as_ref().map(|w| &w.url).hash(&mut h);
        t.pane.hash(&mut h);
        t.split_ratio.to_bits().hash(&mut h);
        (t.split_modes.0 as u8, t.split_modes.1 as u8).hash(&mut h);
        if let Some(p) = t.pdf {
            let zoom = match p.zoom {
                PdfZoom::FitWidth => -1.0,
                PdfZoom::FitHeight => -2.0,
                PdfZoom::Scale(z) => z,
            };
            (zoom.to_bits(), p.invert, p.page as i32).hash(&mut h);
        }
        if let Some(v) = t.image {
            (v.zoom.to_bits(), v.pan[0] as i32, v.pan[1] as i32).hash(&mut h);
        }
    }
    tabs.active
        .map(|a| {
            tabs.tabs[..a.min(tabs.tabs.len())]
                .iter()
                .filter(|t| stored_parts(tabs, docs, t))
                .count()
        })
        .hash(&mut h);
    tree.expanded_hash().hash(&mut h);
    tree.focuses().hash(&mut h);
    tabs.recent.first().hash(&mut h);
    if let Some(d) = dock {
        d.hash_into(&mut h);
    }
    h.finish()
}

fn default_view_for_cfg(config: &AppConfig, path: &Path, untitled: bool) -> ViewMode {
    use iron_sheets_core::FileKind::*;
    let want = match config.default_view {
        ViewMode::Preview if untitled => config.untitled_view.view(),
        v => v,
    };
    match iron_sheets_core::FileKind::from_path(path) {
        Image | Excalidraw | Pdf | Sheet | Document => ViewMode::Preview,
        Svg => ViewMode::Split,
        Other => ViewMode::Source,
        k @ (Markdown | Typst | Html | D2) => config.view_for(k, want),
    }
}

fn default_note_dir_parts(tabs: &Tabs, workspace: &Workspace) -> Option<PathBuf> {
    if let Some(p) = tabs.active_path() {
        if workspace.root_of(p).is_some() {
            if let Some(d) = p.parent() {
                return Some(d.to_path_buf());
            }
        }
    }
    workspace.roots.first().cloned()
}

impl CoreMut<'_> {
    pub(crate) fn notify(
        &mut self,
        text: impl Into<String>,
        action: Option<(&'static str, Command)>,
        secs: u64,
    ) {
        notify_inner(self.notice, text.into(), action, secs);
    }

    pub(crate) fn load_workspace(&mut self, ws: Workspace) {
        self.route_config(false);
        self.flush_session();
        self.flush_tree_cache();
        if !self.workspace.name.is_empty()
            && (self.instance.session_elsewhere || !self.config.restore_session)
        {
            let left = std::mem::take(&mut self.workspace.session);
            self.instance
                .parked
                .insert(self.workspace.name.clone(), left);
        }
        self.invalidate_workspace_list();
        *self.removed_root = None;
        *self.notice = None;
        let untitled_dir = self.tabs.untitled_dir.clone();
        let undo = self.docs.undo_dir().map(Path::to_path_buf);
        let gate = self.docs.undo_gate.clone();
        self.docs.flush();
        let drops = |c: &mut Command| matches!(c, Command::DropUntitled(_));
        self.commands.extend(self.after_saves.extract_if(.., drops));
        self.status.msgs.clear();
        if self
            .after_saves
            .iter()
            .any(|c| matches!(c, Command::Move { .. } | Command::MoveMany { .. }))
        {
            self.status
                .error(tr("Not moved: the workspace changed meanwhile"));
        }
        self.after_saves.clear();
        self.copies.trashed.clear();
        *self.pending_move = None;
        *self.docs = DocStore::new(untitled_dir);
        self.docs.undo_gate = gate;
        self.docs.locks = self.dirs.locks();
        self.docs.set_undo_dir(undo, self.waker);
        self.docs.set_waker(self.waker);
        *self.tabs = self.tabs.emptied();
        crate::instances::sync_claims(self);
        let ws = match self.instance.enter(self.store, &ws.name) {
            Ok(stored) => stored.unwrap_or(ws),
            Err(e) => {
                crate::instances::tell_unread(self, &ws.name, &e);
                ws
            }
        };
        *self.persist.shared.workspace_base.lock() = Some(ws.clone());
        *self.workspace = ws;
        self.config_global.last_workspace = Some(self.workspace.name.clone());
        let (config, ignored) = effective_config(self.config_global, self.workspace);
        *self.config = config;
        self.report_ignored_overrides(&ignored);
        if !ignored.is_empty() {
            *self.session_dirty_at = Some(Instant::now());
        }
        self.start_runtime();
        crate::settings_model::apply_inner(self, false);
        self.restore_session();
        self.tabs.ensure_one();
        *self.focus_empty_page = self.tabs.active_is_empty();
        crate::instances::sync_claims(self);
        if self.instance.session_elsewhere {
            self.status.info(self.instance.elsewhere_note());
        }
        if let Some(active) = self.tabs.active_path().map(Path::to_path_buf) {
            self.docs.prefetch.request_open(&active, self.waker.clone());
        }
        self.config.last_workspace = Some(self.workspace.name.clone());
        *self.config_dirty_at = Some(Instant::now());
        *self.session_sig = self.compute_session_sig();
        self.check_remembered();
    }

    pub(crate) fn check_remembered(&mut self) {
        let all = self.tabs.remembered().cloned().collect();
        self.journal.check(all, self.waker);
    }

    pub(crate) fn start_runtime(&mut self) {
        let (tree, indexer, watcher, rx) = start_runtime(
            self.waker,
            self.store,
            self.workspace,
            self.config,
            Duration::ZERO,
        );
        *self.tree = tree;
        *self.indexer = indexer;
        *self.watcher = watcher;
        *self.fs_rx = rx;
        *self.reveal_request = None;
        *self.runtime_gen += 1;
        #[cfg(feature = "git")]
        crate::settings_model::sync_git(self, true);
        self.modules.set_roots(&self.workspace.roots);
    }

    pub(crate) fn restart_indexer(&mut self, excludes: ExcludeSet) {
        let w = self.waker.clone();
        let notify: Arc<dyn Fn() + Send + Sync> = Arc::new(move || w.wake());
        *self.indexer = Indexer::spawn_with(
            self.workspace.roots.clone(),
            Some(self.store.index_cache_file(&self.workspace.name)),
            notify,
            excludes,
        );
        self.tree.set_index(self.indexer.index());
    }

    pub(crate) fn refresh_workspace_list(&mut self) {
        let (saved, errs) = self.persist.take_updates();
        if saved {
            *self.workspace_list_at = None;
        }
        for e in errs {
            self.status.error(e);
        }
        if self
            .workspace_list_at
            .is_none_or(|t| t.elapsed() >= WORKSPACE_LIST_TTL)
        {
            *self.workspace_list = self.store.list();
            *self.workspace_list_at = Some(Instant::now());
        }
    }

    pub(crate) fn workspace_names(&self) -> &[String] {
        self.workspace_list
    }

    pub(crate) fn invalidate_workspace_list(&mut self) {
        *self.workspace_list_at = None;
    }

    pub(crate) fn is_active_tab_loading(&self) -> bool {
        is_active_tab_loading_parts(self.tabs, self.docs)
    }

    fn restore_session(&mut self) {
        self.instance.skipped.clear();
        let patience = Instant::now() + 2 * crate::instances::BUSY_WAIT;
        *self.dock_layout = None;
        *self.dock_restore = Some(DockLayout {
            main: iron_sheets_core::workspace::DockNode::Leaf {
                tabs: Vec::new(),
                active: 0,
            },
            windows: Vec::new(),
            geoms: Vec::new(),
            sidebar: None,
            right: None,
            trees: Vec::new(),
        });
        self.tabs.recent.clone_from(&self.workspace.session.recent);
        let kept = self.config.restore_session && !self.instance.session_elsewhere;
        let stored = kept.then(|| self.workspace.session.clone());
        let s = match (self.instance.parked.remove(&self.workspace.name), stored) {
            (Some(here), Some(stored)) => crate::instances::join_sessions(stored, here),
            (Some(s), None) | (None, Some(s)) => s,
            (None, None) => return,
        };
        self.tabs.closed = s.closed;
        let mut ids = Vec::with_capacity(s.tabs.len());
        for t in &s.tabs {
            if let Some(n) = iron_sheets_core::untitled::number_of(&self.tabs.untitled_dir, &t.path)
                && !self.instance.take_soon(n, patience)
            {
                ids.push(None);
                self.instance.skipped.push(t.clone());
                let title = crate::command::untitled_title(&t.path);
                self.status.error(fill(
                    tr("{name} is open in another window and was left out here"),
                    &[("name", &title)],
                ));
                continue;
            }
            let i = self.tabs.push_tab(t.path.clone(), t.view, true);
            let tab = &mut self.tabs.tabs[i];
            tab.pending_cursor = Some(t.cursor as usize..t.cursor as usize);
            tab.editor_scroll.force = Some(t.scroll);
            tab.editor_scroll.force_x = (t.scroll_x > 0.0).then_some(t.scroll_x);
            tab.preview_scroll.force_x = (t.preview_x > 0.0).then_some(t.preview_x);
            tab.preview_scroll.blocks_x.clone_from(&t.blocks_x);
            if !t.folds.is_empty() && self.docs.get(&t.path).is_none() {
                self.docs.folded.insert(t.path.clone(), t.folds.clone());
            }
            tab.web = t.url.clone().map(|url| crate::tabs::Web {
                url,
                title: String::new(),
            });
            tab.pane.clone_from(&t.pane);
            if !t.history.is_empty() {
                tab.set_history(t.history.clone(), t.spots.clone(), t.hist_pos);
            }
            tab.split_ratio = t.split_ratio;
            tab.split_modes = t.split_modes;
            tab.pdf = t.pdf;
            tab.image = t.image;
            tab.restore = t.preview_line.map(|l| crate::tabs::Restore {
                editor: None,
                preview: Some(l),
                frames: crate::tabs::RESTORE_FRAMES,
                fresh: true,
            });
            ids.push(Some(tab.id));
        }
        *self.dock_layout = s.dock.as_ref().and_then(|l| {
            l.map(|i| {
                (SidebarView::from_tab_id(i).is_some() || SidebarView::is_tree(i))
                    .then_some(i)
                    .or_else(|| usize::try_from(i).ok().and_then(|i| *ids.get(i)?))
            })
        });
        if let Some(l) = self.dock_layout.clone() {
            *self.dock_restore = Some(l);
        }
        let active = s.active.and_then(|a| *ids.get(a)?);
        self.tabs.active = match self.tabs.tabs.iter().position(|t| Some(t.id) == active) {
            Some(a) => Some(a),
            _ if !self.tabs.tabs.is_empty() => Some(0),
            _ => None,
        };
    }

    pub(crate) fn ensure_tab(&mut self) {
        self.tabs.ensure_one();
    }

    pub(crate) fn next_untitled(&mut self) -> PathBuf {
        let dir = &self.tabs.untitled_dir;
        let n = iron_sheets_core::untitled::next_number(dir, |n| {
            let path = iron_sheets_core::untitled::path_for(dir, n);
            self.tabs.is_open(&path)
                || self.docs.get(&path).is_some()
                || !self.instance.claims.take(n)
        });
        iron_sheets_core::untitled::path_for(dir, n)
    }

    pub(crate) fn start_untitled(&mut self, text: &str) -> bool {
        let path = self.next_untitled();
        match self.docs.open(&path) {
            Ok(d) => {
                if !text.is_empty() {
                    d.apply_edit(0..0, text);
                }
            }
            Err(e) => {
                self.status.error(fill(
                    tr("Cannot open a new note: {error}"),
                    &[("error", &e.to_string())],
                ));
                return false;
            }
        }
        let view = self.default_view_for(&path);
        let i = if self.tabs.active_is_empty() {
            self.tabs.open_ex(&path, false, false, view, false).index
        } else {
            self.tabs.new_untitled(path, view)
        };
        if !text.is_empty() {
            self.tabs.tabs[i].pending_cursor = Some(text.len()..text.len());
        }
        true
    }

    pub(crate) fn new_untitled(&mut self) -> bool {
        let path = self.next_untitled();
        if let Err(e) = self.docs.open(&path) {
            self.status.error(fill(
                tr("Cannot open a new note: {error}"),
                &[("error", &e.to_string())],
            ));
            return false;
        }
        let view = self.default_view_for(&path);
        self.tabs.new_untitled(path, view);
        true
    }

    pub(crate) fn session(&self) -> Session {
        let mut s = session_parts(self.tabs, self.docs, self.tree, self.dock_layout.as_ref());
        s.tabs.extend(self.instance.skipped.iter().cloned());
        s
    }

    pub(crate) fn compute_session_sig(&self) -> u64 {
        compute_session_sig_parts(self.tabs, self.docs, self.tree, self.dock_layout.as_ref())
    }

    pub(crate) fn flush_session(&mut self) -> bool {
        if self.workspace.name.is_empty() {
            return true;
        }
        self.workspace.session = self.session();
        *self.session_sig = self.compute_session_sig();
        *self.session_dirty_at = None;
        self.persist.drain_workspace_only(&self.workspace.name);
        match self.persist.shared.save_workspace(
            self.store,
            self.workspace,
            !self.instance.session_elsewhere,
        ) {
            Ok(changed) => {
                self.instance.save_told = false;
                if changed {
                    self.invalidate_workspace_list();
                }
                true
            }
            Err(e) => {
                *self.session_dirty_at = Some(Instant::now() + SAVE_RETRY);
                self.status.error(fill(
                    tr("Cannot save workspace: {error}"),
                    &[("error", &e.to_string())],
                ));
                false
            }
        }
    }

    pub(crate) fn flush_session_async(&mut self) {
        if self.workspace.name.is_empty() {
            return;
        }
        self.workspace.session = self.session();
        *self.session_sig = self.compute_session_sig();
        *self.session_dirty_at = None;
        let owns = !self.instance.session_elsewhere;
        self.persist.enqueue_workspace(
            self.store.clone(),
            self.workspace.clone(),
            owns,
            self.waker,
        );
    }

    pub(crate) fn flush_tree_cache(&mut self) {
        if self.workspace.name.is_empty() {
            return;
        }
        let pending = self.persist.take_and_drain_tree_cache(&self.workspace.name);
        self.tree
            .set_filter_sig(globs_sig(&tree_globs(self.config)));
        if let Some((hash, snap)) = self.tree.cache_snapshot() {
            let path = self.store.tree_cache_file(&self.workspace.name);
            if TreeModel::save_cache_snapshot(&path, &snap).is_ok() {
                self.tree.mark_cache_persisted(hash);
            }
        } else if let Some((_, path, snap)) = pending {
            let _ = TreeModel::save_cache_snapshot(&path, &snap);
        }
    }

    pub(crate) fn flush_tree_cache_async(&mut self) {
        if self.workspace.name.is_empty() {
            return;
        }
        self.tree
            .set_filter_sig(globs_sig(&tree_globs(self.config)));
        if let Some((hash, snap)) = self.tree.cache_snapshot() {
            self.tree.mark_cache_persisted(hash);
            let path = self.store.tree_cache_file(&self.workspace.name);
            self.persist
                .enqueue_tree_cache(self.workspace.name.clone(), path, snap, self.waker);
        }
    }

    pub(crate) fn cancel_pending_workspace(&mut self, name: &str) {
        self.persist.cancel_and_drain_workspace(name);
    }

    pub(crate) fn workspace_renamed(&mut self) {
        let stored = match self.instance.enter(self.store, &self.workspace.name) {
            Ok(stored) => stored,
            Err(e) => {
                let name = self.workspace.name.clone();
                crate::instances::tell_unread(self, &name, &e);
                None
            }
        };
        let base = stored.unwrap_or_else(|| self.workspace.clone());
        *self.persist.shared.workspace_base.lock() = Some(base);
    }

    pub(crate) fn wait_persist_idle(&self) {
        self.persist.wait_idle();
    }

    pub(crate) fn route_config(&mut self, to_workspace: bool) -> bool {
        let changed = self.config.route(
            self.config_global,
            &mut self.workspace.settings,
            to_workspace,
        );
        if changed {
            *self.session_dirty_at = Some(Instant::now());
        }
        changed
    }

    pub(crate) fn report_ignored_overrides(&mut self, ignored: &[String]) {
        if !ignored.is_empty() {
            self.status.error(fill(
                tr("Ignored workspace settings: {list}"),
                &[("list", &ignored.join(", "))],
            ));
        }
    }

    pub(crate) fn save_config_now(&mut self) {
        if self.route_config(false) {
            self.flush_session();
        }
        *self.config_dirty_at = None;
        self.persist.drain_for_config();
        if let Err(e) = self
            .persist
            .shared
            .save_config(self.dirs, self.config_global)
        {
            *self.config_dirty_at = Some(Instant::now() + SAVE_RETRY);
            self.status.error(fill(
                tr("Cannot save settings: {error}"),
                &[("error", &e.to_string())],
            ));
        }
    }

    pub(crate) fn save_config_async(&mut self) {
        *self.config_dirty_at = None;
        self.route_config(false);
        self.persist
            .enqueue_config(self.dirs.clone(), self.config_global.clone(), self.waker);
    }

    pub(crate) fn poll_persist(&mut self) {
        let (saved, errs) = self.persist.take_updates();
        if saved {
            self.invalidate_workspace_list();
        }
        if !errs.is_empty() {
            let at = Some(Instant::now() + SAVE_RETRY);
            (*self.session_dirty_at, *self.config_dirty_at) = (at, at);
        }
        for e in errs {
            self.status.error_once(e);
        }
    }

    pub(crate) fn touch_config(&mut self) {
        *self.config_gen += 1;
        *self.config_dirty_at = Some(Instant::now());
    }

    pub(crate) fn active_path(&self) -> Option<PathBuf> {
        self.tabs.active_path().map(Path::to_path_buf)
    }

    pub(crate) fn default_view_for(&self, path: &Path) -> ViewMode {
        default_view_for_cfg(self.config, path, self.tabs.is_untitled(path))
    }

    pub(crate) fn default_note_dir(&self) -> Option<PathBuf> {
        default_note_dir_parts(self.tabs, self.workspace)
    }
}

impl<U> AppState<U> {
    pub fn view_available(&self, v: SidebarView) -> bool {
        #[cfg(feature = "git")]
        if v == SidebarView::Git && !crate::git::GitModule::panel_shown(self) {
            return false;
        }
        !crate::modules::view_off(&self.config, v)
    }

    pub fn first_sidebar_view(&self) -> SidebarView {
        crate::settings_model::sidebar_layout(&self.config.sidebar_views)
            .into_iter()
            .find(|&(v, shown)| shown && self.view_available(v))
            .map_or(SidebarView::Files, |o| o.0)
    }

    pub(crate) fn core_mut(&mut self) -> CoreMut<'_> {
        CoreMut {
            waker: &mut self.waker,
            dirs: &mut self.dirs,
            config: &mut self.config,
            config_global: &mut self.config_global,
            store: &mut self.store,
            workspace: &mut self.workspace,
            docs: &mut self.docs,
            tabs: &mut self.tabs,
            tree: &mut self.tree,
            indexer: &mut self.indexer,
            watcher: &mut self.watcher,
            fs_rx: &mut self.fs_rx,
            relink_tx: &mut self.relink_tx,
            relink_rx: &mut self.relink_rx,
            trash_tx: &mut self.trash_tx,
            trash_rx: &mut self.trash_rx,
            pending_trash: &mut self.pending_trash,
            copies: &mut self.copies,
            journal: &mut self.journal,
            note_jobs: &mut self.note_jobs,
            #[cfg(feature = "calendar")]
            daily: &mut self.daily,
            pending_move: &mut self.pending_move,
            after_saves: &mut self.after_saves,
            commands: &mut self.commands,
            status: &mut self.status,
            notice: &mut self.notice,
            removed_root: &mut self.removed_root,
            dialogs: &mut self.dialogs,
            sidebar_view: &mut self.sidebar_view,
            perf: &mut self.perf,
            math: &*self.math,
            keymap: &mut self.keymap,
            settings: &mut self.settings,
            palette: &mut self.palette,
            symbol_mode: &mut self.symbol_mode,
            search_request: &mut self.search_request,
            find_request: &mut self.find_request,
            find_replace: &mut self.find_replace,
            reveal_request: &mut self.reveal_request,
            runtime_gen: &mut self.runtime_gen,
            quit_ok: &mut self.quit_ok,
            session_sig: &mut self.session_sig,
            session_dirty_at: &mut self.session_dirty_at,
            config_dirty_at: &mut self.config_dirty_at,
            rename_restart: &mut self.rename_restart,
            settings_gen: &mut self.settings_gen,
            config_gen: &mut self.config_gen,
            focus_empty_page: &mut self.focus_empty_page,
            focus_sidebar: &mut self.focus_sidebar,
            focus_editor: &mut self.focus_editor,
            modules: &mut self.modules,
            persist: &mut self.persist,
            instance: &mut self.instance,
            workspace_list: &mut self.workspace_list,
            workspace_list_at: &mut self.workspace_list_at,
            pending_link: &mut self.pending_link,
            dock_layout: &mut self.dock_layout,
            dock_restore: &mut self.dock_restore,
            #[cfg(feature = "remote-images")]
            remote_images: &self.remote_images,
        }
    }

    pub fn new(waker: Arc<dyn Waker>, opts: AppOptions, ui: U) -> AppState<U> {
        new_unit(waker, opts).with_ui(ui)
    }

    pub fn load_workspace(&mut self, ws: Workspace) {
        self.core_mut().load_workspace(ws);
    }

    pub fn check_remembered(&mut self) {
        self.core_mut().check_remembered();
    }

    pub fn start_runtime(&mut self) {
        self.core_mut().start_runtime();
    }

    pub fn watch_limit_hit(&self) -> bool {
        self.watch_limit_forced || self.watcher.as_ref().is_some_and(Watcher::limit_hit)
    }

    pub fn restart_indexer(&mut self, excludes: ExcludeSet) {
        self.core_mut().restart_indexer(excludes);
    }

    pub fn workspace_list(&mut self) -> &[String] {
        self.core_mut().refresh_workspace_list();
        &self.workspace_list
    }

    pub fn invalidate_workspace_list(&mut self) {
        self.workspace_list_at = None;
    }

    pub fn is_active_tab_loading(&self) -> bool {
        is_active_tab_loading_parts(&self.tabs, &self.docs)
    }

    pub fn has_pending_trash(&self) -> bool {
        self.pending_trash > 0
    }

    pub fn writes_running(&self) -> bool {
        let jobs = &self.copies;
        jobs.busy() || jobs.relinking() || jobs.moving > 0 || self.pending_trash > 0
    }

    pub fn has_pending_copies(&self) -> bool {
        self.copies.busy()
    }

    fn restore_session(&mut self) {
        self.core_mut().restore_session();
    }

    pub fn is_blank_untitled(&self, path: &Path) -> bool {
        is_blank_untitled_parts(&self.tabs, &self.docs, path)
    }

    pub fn ensure_tab(&mut self) {
        self.tabs.ensure_one();
    }

    pub fn start_untitled(&mut self, text: &str) -> bool {
        self.core_mut().start_untitled(text)
    }

    pub fn new_untitled(&mut self) -> bool {
        self.core_mut().new_untitled()
    }

    pub fn session(&self) -> Session {
        session_parts(
            &self.tabs,
            &self.docs,
            &self.tree,
            self.dock_layout.as_ref(),
        )
    }

    pub fn compute_session_sig(&self) -> u64 {
        compute_session_sig_parts(
            &self.tabs,
            &self.docs,
            &self.tree,
            self.dock_layout.as_ref(),
        )
    }

    pub fn flush_session(&mut self) -> bool {
        self.core_mut().flush_session()
    }

    pub fn flush_session_async(&mut self) {
        self.core_mut().flush_session_async();
    }

    pub fn flush_tree_cache(&mut self) {
        self.core_mut().flush_tree_cache();
    }

    pub fn flush_tree_cache_async(&mut self) {
        self.core_mut().flush_tree_cache_async();
    }

    pub fn cancel_pending_workspace(&mut self, name: &str) {
        self.core_mut().cancel_pending_workspace(name);
    }

    pub fn wait_persist_idle(&self) {
        self.persist.wait_idle();
    }

    pub fn save_config_now(&mut self) {
        self.core_mut().save_config_now();
    }

    pub fn route_config(&mut self, to_workspace: bool) -> bool {
        self.core_mut().route_config(to_workspace)
    }

    pub fn save_config_async(&mut self) {
        self.core_mut().save_config_async();
    }

    pub fn poll_persist(&mut self) {
        self.core_mut().poll_persist();
    }

    pub fn touch_config(&mut self) {
        self.config_gen += 1;
        self.config_dirty_at = Some(Instant::now());
    }

    pub fn active_path(&self) -> Option<PathBuf> {
        self.tabs.active_path().map(Path::to_path_buf)
    }

    pub fn default_view_for(&self, path: &Path) -> ViewMode {
        default_view_for_cfg(&self.config, path, self.tabs.is_untitled(path))
    }

    pub fn default_note_dir(&self) -> Option<PathBuf> {
        default_note_dir_parts(&self.tabs, &self.workspace)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "svg")]
    #[test]
    fn svg_files_open_in_split_view() {
        let cfg = AppConfig::default();
        assert_eq!(
            default_view_for_cfg(&cfg, Path::new("a/logo.svg"), false),
            ViewMode::Split
        );
        assert_eq!(
            default_view_for_cfg(&cfg, Path::new("a/pic.png"), false),
            ViewMode::Preview
        );
    }

    #[test]
    fn html_files_open_like_markdown_but_never_in_live_view() {
        let mut cfg = AppConfig::default();
        for v in [ViewMode::Split, ViewMode::Preview, ViewMode::Source] {
            cfg.default_view = v;
            assert_eq!(default_view_for_cfg(&cfg, Path::new("a/p.html"), false), v);
        }
        cfg.default_view = ViewMode::Live;
        assert_ne!(
            default_view_for_cfg(&cfg, Path::new("a/p.html"), false),
            ViewMode::Live
        );
    }

    #[test]
    fn sidebar_views_have_stable_tab_ids_apart_from_note_tabs() {
        for &v in SidebarView::ALL {
            assert_eq!(SidebarView::from_tab_id(v.tab_id()), Some(v));
            assert!(v.tab_id() >= SidebarView::TAB_BASE);
            assert!(!SidebarView::is_tree(v.tab_id()));
        }
        assert_eq!(SidebarView::Search.tab_id(), SidebarView::TAB_BASE + 1);
        assert_eq!(SidebarView::from_tab_id(7), None);
        assert_eq!(SidebarView::from_tab_id(u64::MAX), None);
    }

    #[test]
    fn a_newer_info_shows_for_its_time_and_then_the_error_again() {
        let mut s = Status::default();
        s.error_with("Cannot open a.md", "Retry", Command::About);
        s.error("Cannot copy b.png");
        for _ in 0..30 {
            s.info("Saved");
        }
        assert_eq!(s.current().unwrap().text, "Saved");
        assert!(s.next_expiry().unwrap() <= Duration::from_secs(4));
        s.msgs.last_mut().unwrap().until = Instant::now();
        assert_eq!(s.current().unwrap().text, "Cannot copy b.png");
        let left = s.next_expiry().unwrap();
        assert!(
            left > Duration::from_secs(6) && left <= Duration::from_secs(8),
            "looked at again when the shown error ends: {left:?}"
        );
        for m in s.msgs.iter_mut().filter(|m| m.error) {
            m.until = Instant::now();
        }
        assert!(s.current().is_none());
        let texts = |s: &Status| s.msgs.iter().map(|m| m.text.clone()).collect::<Vec<_>>();
        assert_eq!(
            texts(&s),
            ["Cannot open a.md", "Cannot copy b.png", "Saved"]
        );
        for file in ["a", "a", "b"] {
            let show = Command::RevealInFileManager(file.into());
            s.error_with("Cannot move: denied", "Show", show);
        }
        assert_eq!(texts(&s).len(), 5, "equal only with the same action");
    }

    #[test]
    fn a_panic_while_persisting_is_told_and_nobody_waits_forever() {
        let (_d, mut st) = crate::test_support::state_with(&[]);
        st.persist.shared.panic_next.store(true, Ordering::Release);
        st.core_mut().flush_session_async();
        let start = Instant::now();
        loop {
            let g = st.persist.shared.mu.lock();
            if g.workspace.is_none() && !g.in_flight && !g.errors.is_empty() {
                break;
            }
            drop(g);
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "never idle again"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        st.core_mut().flush_session_async();
        st.wait_persist_idle();
        st.poll_persist();
        assert!(st.status.msgs.iter().any(|m| m.error));
    }

    #[test]
    fn a_settings_file_that_cannot_be_written_is_told_once_not_at_every_retry() {
        let (_d, mut st) = crate::test_support::state_with(&[]);
        st.save_config_now();
        let file = st.dirs.config.join("config.json");
        let mut only = std::fs::metadata(&file).unwrap().permissions();
        only.set_readonly(true);
        std::fs::set_permissions(&file, only).unwrap();
        st.config.tab_width += 1;
        for _ in 0..3 {
            st.touch_config();
            st.core_mut().save_config_async();
            st.wait_persist_idle();
            st.poll_persist();
            assert!(st.config_dirty_at.is_some(), "tried again later");
        }
        let told = |m: &&StatusMsg| m.error && m.text.contains("read-only file");
        assert_eq!(st.status.msgs.iter().filter(told).count(), 1);
    }

    #[test]
    fn async_persistence_coalesces_respects_sync_barrier_and_preserves_empty_invariant() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let opts = AppOptions::new(AppDirs::at(&home));
        let mut st = AppState::new(Arc::new(crate::test_support::NoopWaker), opts, ());

        st.flush_session_async();
        st.wait_persist_idle();
        assert!(st.store.load("Default").is_none());

        let r1 = dir.path().join("r1");
        let r2 = dir.path().join("r2");
        std::fs::create_dir_all(&r1).unwrap();
        std::fs::create_dir_all(&r2).unwrap();
        st.workspace.add_root(&r1);
        st.flush_session_async();
        st.workspace.add_root(&r2);
        st.flush_session_async();
        st.workspace.tree_sort.desc = true;
        st.flush_session();
        let on_disk = st.store.load("Default").expect("saved");
        assert_eq!(on_disk.roots.len(), 2);
        assert!(on_disk.tree_sort.desc);

        st.workspace.roots.clear();
        st.flush_session_async();
        st.wait_persist_idle();
        let emptied = st.store.load("Default").expect("still exists as empty");
        assert!(emptied.roots.is_empty());

        st.config.editor_font_size = 21.0;
        st.save_config_async();
        st.config.editor_font_size = 23.0;
        st.save_config_now();
        assert_eq!(AppConfig::load(&st.dirs).editor_font_size, 23.0);

        assert_eq!(st.workspace_list(), &["Default".to_string()]);
        st.store.save(&Workspace::new("Alpha")).unwrap();
        assert_eq!(st.workspace_list(), &["Default".to_string()]);
        st.invalidate_workspace_list();
        assert_eq!(
            st.workspace_list(),
            &["Alpha".to_string(), "Default".to_string()]
        );
    }

    #[test]
    fn the_start_page_takes_the_keyboard_only_when_nothing_else_opens() {
        let dir = tempfile::tempdir().unwrap();
        let note = dir.path().join("a.md");
        std::fs::write(&note, "a").unwrap();
        let start = |paths: Vec<std::path::PathBuf>| {
            let mut o = AppOptions::new(AppDirs::at(&dir.path().join("home")));
            o.paths = paths;
            let waker = Arc::new(crate::test_support::NoopWaker);
            AppState::new(waker, o, ()).focus_empty_page
        };
        assert!(start(vec![]));
        assert!(!start(vec![note]));
        assert!(!start(vec!["iron-sheets://open?file=a.md".into()]));
    }

    #[test]
    fn dock_layout_is_saved_as_session_indices_and_restored_as_new_ids() {
        use iron_sheets_core::workspace::DockNode;
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let root = dir.path().join("vault");
        std::fs::create_dir_all(&root).unwrap();
        let opts = || {
            let mut o = AppOptions::new(AppDirs::at(&home));
            o.paths = vec![root.clone()];
            o.workspace = Some("Dock".into());
            o
        };
        let mut st = AppState::new(Arc::new(crate::test_support::NoopWaker), opts(), ());
        for n in ["a.md", "b.md", "c.md"] {
            std::fs::write(root.join(n), n).unwrap();
            st.tabs.open(&root.join(n), true, false, ViewMode::Source);
        }
        st.tabs
            .push_tab(std::path::PathBuf::new(), ViewMode::Source, false);
        let id = |st: &AppState<()>, n: &str| {
            st.tabs
                .tabs
                .iter()
                .find(|t| t.path.ends_with(n))
                .map(|t| t.id)
                .unwrap()
        };
        let (a, b, c) = (id(&st, "a.md"), id(&st, "b.md"), id(&st, "c.md"));
        let leaf = |tabs: Vec<u64>| DockNode::Leaf { tabs, active: 0 };
        let split = |a, b| DockNode::Split {
            vertical: false,
            fraction: 0.4,
            a: Box::new(a),
            b: Box::new(b),
        };
        let blank = st
            .tabs
            .tabs
            .iter()
            .find(|t| t.is_empty())
            .map(|t| t.id)
            .unwrap();
        let sig = st.compute_session_sig();
        let tree = iron_sheets_core::workspace::TreeView {
            id: SidebarView::TREE_BASE,
            expanded: vec![root.clone()],
            focus: vec![root.clone()],
        };
        let geom = iron_sheets_core::config::AuxWindowGeom::default();
        st.dock_layout = Some(DockLayout {
            main: split(leaf(vec![c, blank]), leaf(vec![a, b])),
            windows: vec![leaf(vec![SidebarView::TREE_BASE])],
            geoms: vec![geom],
            sidebar: Some(leaf(vec![SidebarView::Outline.tab_id()])),
            right: Some(leaf(vec![SidebarView::Links.tab_id()])),
            trees: vec![tree.clone()],
        });
        assert_ne!(
            st.compute_session_sig(),
            sig,
            "a split marks the session dirty"
        );
        st.flush_session();
        let saved = st.store.load("Dock").expect("saved");
        let idx = |p: &str| {
            saved
                .session
                .tabs
                .iter()
                .position(|t| t.path.ends_with(p))
                .unwrap() as u64
        };
        assert_eq!(saved.session.tabs.len(), 3);
        assert!(
            saved.session.tabs.iter().all(|t| t
                .history
                .iter()
                .filter(|p| !p.as_os_str().is_empty())
                .count()
                <= 1),
            "a tab without navigation saves no note history"
        );
        assert_eq!(
            saved.session.dock.as_ref().map(|d| &d.main),
            Some(&split(
                leaf(vec![idx("c.md")]),
                leaf(vec![idx("a.md"), idx("b.md")])
            ))
        );
        drop(st);
        let mut st = AppState::new(Arc::new(crate::test_support::NoopWaker), opts(), ());
        let (a, b, c) = (id(&st, "a.md"), id(&st, "b.md"), id(&st, "c.md"));
        let want = Some(DockLayout {
            main: split(leaf(vec![c]), leaf(vec![a, b])),
            windows: vec![leaf(vec![SidebarView::TREE_BASE])],
            geoms: vec![geom],
            sidebar: Some(leaf(vec![SidebarView::Outline.tab_id()])),
            right: Some(leaf(vec![SidebarView::Links.tab_id()])),
            trees: vec![tree],
        });
        assert_eq!((&st.dock_restore, &st.dock_layout), (&want, &want));
        let used = st.tabs.tabs.iter().map(|t| t.id).max().unwrap();
        st.load_workspace(Workspace::new("Other"));
        assert!(
            st.tabs.tabs.iter().all(|t| t.id > used),
            "no tab takes over what the old workspace kept under its number"
        );
        assert_eq!(
            (st.dock_restore, st.dock_layout),
            (
                Some(DockLayout {
                    main: leaf(vec![]),
                    windows: vec![],
                    geoms: vec![],
                    sidebar: None,
                    right: None,
                    trees: Vec::new(),
                }),
                None
            )
        );
    }

    #[test]
    fn a_plugin_pane_tab_survives_a_restart_and_is_never_reused_for_a_note() {
        let dir = tempfile::tempdir().unwrap();
        let (home, root) = (dir.path().join("home"), dir.path().join("vault"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.md"), "a").unwrap();
        let opts = || {
            let mut o = AppOptions::new(AppDirs::at(&home));
            o.paths = vec![root.clone()];
            o.workspace = Some("Pane".into());
            o
        };
        let mut st = AppState::new(Arc::new(crate::test_support::NoopWaker), opts(), ());
        let i = st
            .tabs
            .push_tab(std::path::PathBuf::new(), ViewMode::Source, false);
        st.tabs.tabs[i].pane = Some("chess/board".into());
        st.tabs.active = Some(i);
        let sig = st.compute_session_sig();
        st.tabs.tabs[i].pane = Some("chess/other".into());
        assert_ne!(st.compute_session_sig(), sig);
        st.tabs.tabs[i].pane = Some("chess/board".into());
        st.tabs
            .open(&root.join("a.md"), false, false, ViewMode::Source);
        assert_eq!(st.tabs.tabs[i].pane.as_deref(), Some("chess/board"));
        assert!(st.tabs.tabs[i].is_empty());
        st.flush_session();
        drop(st);
        let st = AppState::new(Arc::new(crate::test_support::NoopWaker), opts(), ());
        let panes: Vec<_> = st
            .tabs
            .tabs
            .iter()
            .filter_map(|t| t.pane.as_deref())
            .collect();
        assert_eq!(panes, ["chess/board"]);
    }

    #[test]
    fn pdf_view_split_and_preview_line_survive_a_restart() {
        use iron_sheets_core::workspace::PdfView;
        let dir = tempfile::tempdir().unwrap();
        let (home, root) = (dir.path().join("home"), dir.path().join("vault"));
        std::fs::create_dir_all(&root).unwrap();
        let opts = || {
            let mut o = AppOptions::new(AppDirs::at(&home));
            o.paths = vec![root.clone()];
            o.workspace = Some("Pdf".into());
            o
        };
        let mut st = AppState::new(Arc::new(crate::test_support::NoopWaker), opts(), ());
        let (pdf, md) = (root.join("a.pdf"), root.join("b.md"));
        std::fs::write(&pdf, "%PDF").unwrap();
        std::fs::write(&md, "x").unwrap();
        st.tabs.open(&pdf, true, false, ViewMode::Preview);
        st.tabs.open(&md, true, false, ViewMode::Preview);
        let sig = st.compute_session_sig();
        let view = PdfView {
            zoom: PdfZoom::FitHeight,
            page: 2.5,
            invert: true,
            x: 0.0,
        };
        st.tabs.tabs[0].pdf = Some(view);
        let sig2 = st.compute_session_sig();
        assert_ne!(sig2, sig, "a pdf view change marks the session dirty");
        st.tabs.tabs[1].split_ratio = 0.3;
        st.tabs.tabs[1].split_modes = (ViewMode::Preview, ViewMode::Source);
        assert_ne!(st.compute_session_sig(), sig2, "a split change too");
        st.tabs.tabs[1].preview_scroll.map =
            crate::scrollsync::ScrollMap::from_points(vec![(0.0, 0.0), (10.0, 1000.0)]);
        st.tabs.tabs[1].preview_scroll.offset = 500.0;
        st.tabs.tabs[0].split_ratio = f32::NAN;
        st.flush_session();
        drop(st);
        let st = AppState::new(Arc::new(crate::test_support::NoopWaker), opts(), ());
        let t = |p: &Path| st.tabs.tabs.iter().find(|t| t.path == p).unwrap();
        assert_eq!((t(&pdf).pdf, t(&pdf).split_ratio), (Some(view), 0.5));
        assert!(
            st.docs.get(&pdf).is_none(),
            "the pdf is not loaded at startup"
        );
        let m = t(&md);
        assert_eq!(
            (m.split_ratio, m.split_modes, m.pdf),
            (0.3, (ViewMode::Preview, ViewMode::Source), None)
        );
        assert_eq!(m.restore.and_then(|r| r.preview), Some(5.0));
    }

    #[test]
    fn folds_survive_a_fence_above_and_typing_does_not_touch_the_session() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("vault");
        std::fs::create_dir_all(&root).unwrap();
        let mut o = AppOptions::new(AppDirs::at(&dir.path().join("home")));
        o.paths = vec![root.clone()];
        o.workspace = Some("Folds".into());
        let mut st = AppState::new(Arc::new(crate::test_support::NoopWaker), o, ());
        let p = root.join("a.md");
        std::fs::write(&p, "é\n\n# A\na\n## Ü\nu\n").unwrap();
        st.tabs.open(&p, true, false, ViewMode::Source);
        let doc = st.docs.open(&p).unwrap();
        let text = doc.text.clone();
        doc.folds.fold_all(&text);
        let saved = st.docs.fold_marks(&p);
        let sig = st.compute_session_sig();
        let doc = st.docs.get_mut(&p).unwrap();
        for i in 0..3 {
            assert!(doc.apply_edit(3 + i..3 + i, "`"));
        }
        assert!(doc.apply_edit(6..6, "\n"));
        assert!(doc.folds.heads().is_empty());
        assert_eq!(st.compute_session_sig(), sig, "typing is no session change");
        st.flush_session();
        let marks = |st: &AppState| -> Vec<(u32, u32)> {
            let tabs = &st.workspace.session.tabs;
            tabs.iter().find(|t| t.path == p).unwrap().folds.clone()
        };
        let down: Vec<_> = saved.iter().map(|m| (m.0 + 1, m.1)).collect();
        assert_eq!(marks(&st), down, "the kept folds with their new lines");
        let doc = st.docs.get_mut(&p).unwrap();
        assert!(doc.apply_edit(7..7, "x\n```\n"));
        assert_eq!(doc.folds.heads().len(), 2, "the fence is closed");
        doc.folds.unfold_all();
        assert_ne!(st.compute_session_sig(), sig);
    }

    #[test]
    fn horizontal_scroll_of_editor_preview_blocks_and_pdf_survives_a_restart() {
        use iron_sheets_core::workspace::PdfView;
        let dir = tempfile::tempdir().unwrap();
        let (home, root) = (dir.path().join("home"), dir.path().join("vault"));
        std::fs::create_dir_all(&root).unwrap();
        let opts = || {
            let mut o = AppOptions::new(AppDirs::at(&home));
            o.paths = vec![root.clone()];
            o.workspace = Some("Hx".into());
            o
        };
        let mut st = AppState::new(Arc::new(crate::test_support::NoopWaker), opts(), ());
        let (pdf, md, plain) = (root.join("a.pdf"), root.join("b.md"), root.join("c.md"));
        std::fs::write(&pdf, "%PDF").unwrap();
        std::fs::write(&md, "x").unwrap();
        std::fs::write(&plain, "x").unwrap();
        st.tabs.open(&pdf, true, false, ViewMode::Preview);
        st.tabs.open(&md, true, false, ViewMode::Split);
        st.tabs.open(&plain, true, false, ViewMode::Split);
        st.tabs.tabs[0].pdf = Some(PdfView {
            x: 120.0,
            ..PdfView::default()
        });
        st.tabs.tabs[1].editor_scroll.x = 33.0;
        st.tabs.tabs[1].preview_scroll.x = 44.0;
        st.tabs.tabs[1].preview_scroll.blocks_x = vec![(3, 55.0), (7, 66.0)];
        st.docs.open(&md).unwrap().folds.fold_all("x\n# A\na\n");
        std::fs::write(&md, "x\n# A\na\n").unwrap();
        st.docs.get_mut(&md).unwrap().text = "x\n# A\na\n".into();
        st.flush_session();
        drop(st);
        let mut st = AppState::new(Arc::new(crate::test_support::NoopWaker), opts(), ());
        assert_eq!(
            st.docs.fold_marks(&md)[0].0,
            1,
            "known before the note loads"
        );
        assert_eq!(st.docs.open(&md).unwrap().folds.heads(), &[2]);
        st.docs.remove(&md);
        assert_eq!(
            st.docs.open(&md).unwrap().folds.heads(),
            &[2],
            "closing the note keeps its folds"
        );
        let t = |p: &Path| st.tabs.tabs.iter().find(|t| t.path == p).unwrap();
        assert_eq!(t(&pdf).pdf.map(|v| v.x), Some(120.0));
        let m = t(&md);
        assert_eq!(
            (m.editor_scroll.force_x, m.preview_scroll.force_x),
            (Some(33.0), Some(44.0))
        );
        assert_eq!(m.preview_scroll.blocks_x, vec![(3, 55.0), (7, 66.0)]);
        let c = t(&plain);
        assert_eq!(
            (
                c.editor_scroll.force_x,
                c.preview_scroll.force_x,
                c.preview_scroll.blocks_x.len()
            ),
            (None, None, 0),
            "a tab never scrolled sideways restores nothing"
        );
    }

    #[test]
    fn image_tab_zoom_and_pan_survive_a_restart() {
        use iron_sheets_core::workspace::ImageView;
        let dir = tempfile::tempdir().unwrap();
        let (home, root) = (dir.path().join("home"), dir.path().join("vault"));
        std::fs::create_dir_all(&root).unwrap();
        let opts = || {
            let mut o = AppOptions::new(AppDirs::at(&home));
            o.paths = vec![root.clone()];
            o.workspace = Some("Img".into());
            o
        };
        let mut st = AppState::new(Arc::new(crate::test_support::NoopWaker), opts(), ());
        let (png, md) = (root.join("a.png"), root.join("b.md"));
        std::fs::write(&png, "x").unwrap();
        std::fs::write(&md, "x").unwrap();
        st.tabs.open(&png, true, false, ViewMode::Preview);
        st.tabs.open(&md, true, false, ViewMode::Preview);
        let sig = st.compute_session_sig();
        let view = ImageView {
            zoom: 2.5,
            pan: [12.0, -4.0],
        };
        st.tabs.tabs[0].image = Some(view);
        assert_ne!(
            st.compute_session_sig(),
            sig,
            "a zoom change marks the session dirty"
        );
        st.flush_session();
        drop(st);
        let st = AppState::new(Arc::new(crate::test_support::NoopWaker), opts(), ());
        let t = |p: &Path| st.tabs.tabs.iter().find(|t| t.path == p).unwrap();
        assert_eq!((t(&png).image, t(&md).image), (Some(view), None));
    }

    #[test]
    fn tab_history_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let (home, root) = (dir.path().join("home"), dir.path().join("vault"));
        std::fs::create_dir_all(&root).unwrap();
        let opts = || {
            let mut o = AppOptions::new(AppDirs::at(&home));
            o.paths = vec![root.clone()];
            o.workspace = Some("Hist".into());
            o
        };
        let mut st = AppState::new(Arc::new(crate::test_support::NoopWaker), opts(), ());
        let (a, b) = (root.join("a.md"), root.join("b.md"));
        for p in [&a, &b] {
            std::fs::write(p, "x").unwrap();
        }
        st.tabs.open(&a, true, false, ViewMode::Source);
        st.tabs.touch_recent();
        st.tabs.open(&b, false, true, ViewMode::Source);
        st.tabs.touch_recent();
        let hist = vec![PathBuf::new(), a.clone(), b.clone()];
        assert_eq!(st.tabs.tabs[0].history, hist);
        assert_eq!(
            st.tabs.recent,
            vec![b.clone(), a.clone()],
            "most recent first"
        );
        st.flush_session();
        drop(st);
        let st = AppState::new(Arc::new(crate::test_support::NoopWaker), opts(), ());
        let t = &st.tabs.tabs[0];
        assert_eq!(
            (t.path.clone(), t.history.clone(), t.hist_pos, t.can_back()),
            (b.clone(), hist, 2, true)
        );
        assert_eq!(
            st.tabs.recent,
            vec![b.clone(), a.clone()],
            "recent notes come back too"
        );
        drop(st);
        std::fs::remove_file(&a).unwrap();
        let mut st = AppState::new(Arc::new(crate::test_support::NoopWaker), opts(), ());
        assert_eq!(st.tabs.recent.len(), 2, "no wait for the disk at the start");
        st.check_remembered();
        let t = Instant::now();
        while st.tabs.recent.len() == 2 && t.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(1));
            crate::change_history::poll(&mut st);
        }
        assert_eq!(st.tabs.recent, vec![b], "a deleted note leaves the list");
    }

    #[test]
    fn tree_cache_async_flush_barrier_and_delete_cancellation() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let root = dir.path().join("vault");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("note.md"), "# Note").unwrap();
        let mut opts = AppOptions::new(AppDirs::at(&home));
        opts.paths = vec![root.clone()];
        opts.workspace = Some("TreeWs".into());
        let mut st = AppState::new(Arc::new(crate::test_support::NoopWaker), opts, ());
        st.tree.wait_idle();

        st.flush_tree_cache_async();
        st.wait_persist_idle();
        let cache_file = st.store.tree_cache_file("TreeWs");
        assert!(cache_file.exists(), "tree cache persisted");

        let past = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        std::fs::OpenOptions::new()
            .write(true)
            .open(&cache_file)
            .unwrap()
            .set_modified(past)
            .unwrap();
        st.flush_tree_cache();
        assert_eq!(
            std::fs::metadata(&cache_file).unwrap().modified().unwrap(),
            past
        );

        std::fs::write(root.join("extra.md"), "# Extra").unwrap();
        st.tree.invalidate(&root);
        st.tree.wait_idle();
        st.load_workspace(Workspace::new("Other"));
        assert_ne!(
            std::fs::metadata(&cache_file).unwrap().modified().unwrap(),
            past,
            "load_workspace flushed old workspace tree cache"
        );

        st.workspace.add_root(&root);
        st.start_runtime();
        st.tree.wait_idle();
        st.flush_tree_cache_async();
        st.cancel_pending_workspace("Other");
        st.store.delete("Other").unwrap();
        st.wait_persist_idle();
        assert!(!st.store.tree_cache_file("Other").exists());
    }
}
