use crate::command::{self, Command};
use crate::dialogs::{self, Pick};
use crate::state::{AppOptions, AppState};
use crate::{menu, sidebar, statusbar, theme};
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_app_core::layout::Area;
use iron_sheets_core::config::WindowGeom;
use iron_sheets_core::watch::FsEvent;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[cfg(feature = "plugins")]
fn is_plugin_drop(path: &std::path::Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case(iron_sheets_core::plugins::MANIFEST))
        || path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("wasm"))
}

pub struct App {
    pub state: AppState,
    font_missing: crate::sysfont::Missing,
    pub frames: u32,
    pub bench: bool,
    pub bench_full: bool,
    bench_marks: [bool; 5],
    pub screenshot: Option<PathBuf>,
    shot_requested: bool,
    shot_done: Arc<AtomicBool>,
    last_title: String,
    geom: Option<WindowGeom>,
    settings_milestone: bool,
    bench_closed: bool,
    index_failed: bool,
    ime_filter: crate::ime_filter::ImeFilter,
    #[cfg(windows)]
    pastes: crate::keys_egui::PasteWatch,
    zoom_acc: f32,
    md_shown: u64,
    zoom_last: f64,
    pending_anchor: Option<(ScrollAnchor, u8)>,
}

static RESCUED: parking_lot::Mutex<String> = parking_lot::Mutex::new(String::new());

pub fn take_rescued() -> String {
    std::mem::take(&mut *RESCUED.lock())
}

impl Drop for App {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.rescue();
        }
    }
}

impl App {
    pub fn end(&mut self) {
        self.on_quit();
        if !self.state.quit_ok {
            self.rescue();
        }
    }

    fn rescue(&mut self) {
        let kept = catch_unwind(AssertUnwindSafe(|| command::rescue(&mut self.state)));
        *RESCUED.lock() =
            kept.unwrap_or_else(|_| tr("Unsaved text could not be kept.").to_string());
    }
}

pub type Host = std::sync::Weak<parking_lot::Mutex<Option<App>>>;

pub type HostCell = Arc<parking_lot::Mutex<Option<App>>>;

pub fn host(app: &mut App) -> HostCell {
    let cell = Arc::new(parking_lot::Mutex::new(None));
    app.state.ui.dock.host = Some(Arc::downgrade(&cell));
    cell
}

pub(crate) fn window_pass(host: &Host, ui: &mut egui::Ui, id: u32) {
    let cell = host.upgrade();
    let mut app = cell.as_ref().and_then(|c| c.try_lock());
    match app.as_mut().and_then(|a| a.as_mut()) {
        Some(app) => app.window_pass(ui, id),
        None => ui.ctx().request_repaint_of(egui::ViewportId::ROOT),
    }
}

pub(crate) const APP_ID: &str = "iron-sheets";
const APP_ICON_PNG: &[u8] = include_bytes!("../../../assets/icon.png");

#[derive(Debug, Clone, Copy)]
struct ScrollAnchor {
    tab: u64,
    editor: Option<f32>,
    preview: Option<f32>,
}

const WHEEL_STEP: f32 = 0.18;
#[cfg(feature = "typst")]
const EXPORT_EXIT: std::time::Duration = std::time::Duration::from_secs(2);

pub fn wheel_owner_id() -> egui::Id {
    egui::Id::NULL.with("iron_sheets_wheel_zoom_owner")
}

fn wheel_font_steps(ctx: &egui::Context, acc: &mut f32, last: &mut f64) -> i32 {
    let (zd, now, ptr) = ctx.input(|i| (i.zoom_delta(), i.time, i.pointer.latest_pos()));
    if (zd - 1.0).abs() < 1e-5 {
        return 0;
    }
    if now - *last > 0.4 {
        *acc = 0.0;
    }
    if let (Some(p), Some((r, frame))) = (
        ptr,
        ctx.data(|d| d.get_temp::<(egui::Rect, u64)>(wheel_owner_id())),
    ) {
        if frame + 1 >= ctx.cumulative_frame_nr() && r.contains(p) {
            return 0;
        }
    }
    *last = now;
    *acc += zd.ln();
    let steps = (*acc / WHEEL_STEP).trunc();
    *acc -= steps * WHEEL_STEP;
    steps as i32
}

fn capture_anchor(st: &AppState) -> Option<ScrollAnchor> {
    let t = st.tabs.active_tab().filter(|t| !t.is_empty())?;
    let line = |p: &iron_sheets_app_core::scrollsync::PaneScroll| {
        (!p.map.is_empty() && p.offset > 0.5).then(|| p.map.line_for_y(p.offset))
    };
    Some(ScrollAnchor {
        tab: t.id,
        editor: line(&t.editor_scroll),
        preview: line(&t.preview_scroll),
    })
}

pub const MIN_CENTRAL_WIDTH: f32 = 300.0;
const MIN_SIDEBAR_WIDTH: f32 = 140.0;

pub fn sidebar_width_range(window_w: f32) -> (f32, f32) {
    let max = (window_w - MIN_CENTRAL_WIDTH).max(80.0);
    (MIN_SIDEBAR_WIDTH.min(max), max)
}

pub(crate) const ATLAS_SIDE: usize = 4096;

struct AtlasSide;

impl egui::Plugin for AtlasSide {
    fn debug_name(&self) -> &'static str {
        "atlas_side"
    }

    fn input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        if let Some(side) = input.max_texture_side.as_mut() {
            *side = (*side).min(ATLAS_SIDE);
        }
    }
}

#[derive(Default)]
struct HeldKeys(Vec<(egui::Key, Option<egui::Id>)>);

impl egui::Plugin for HeldKeys {
    fn debug_name(&self) -> &'static str {
        "held_keys"
    }

    fn on_begin_pass(&mut self, ui: &mut egui::Ui) {
        let focus = ui.memory(egui::Memory::focused);
        ui.input_mut(|i| {
            i.events.retain(|e| match e {
                egui::Event::Key {
                    key: key @ (egui::Key::Enter | egui::Key::Backspace | egui::Key::Delete),
                    pressed: true,
                    repeat,
                    ..
                } => {
                    let began = self.0.iter().find(|h| h.0 == *key).map(|h| h.1);
                    if *repeat {
                        return began.is_none_or(|b| b == focus);
                    }
                    self.0.retain(|h| h.0 != *key);
                    self.0.push((*key, focus));
                    true
                }
                _ => true,
            });
        });
    }
}

impl App {
    pub fn new(ctx: &egui::Context, opts: AppOptions) -> App {
        ctx.add_plugin(AtlasSide);
        ctx.add_plugin(HeldKeys::default());
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        iron_sheets_app_core::setting_cmds::set_lilex_available(cfg!(feature = "font-lilex"));
        let mut state =
            crate::state::new_state(Arc::new(crate::platform_egui::EguiWaker(ctx.clone())), opts);
        let saved_window = state.config.window;
        #[cfg(feature = "mermaid")]
        crate::preview::markdown::mermaid_cache::set_dir(state.dirs.cache.join("mermaid"));
        crate::preview::markdown::images::set_shared_dir(state.dirs.shared_dir());
        let choice = theme::FontChoice::of(&iron_sheets_app_core::effective::effective(
            &state.config,
            state.settings.theme.as_ref(),
            &state.settings.snippets,
        ));
        let font_errors = theme::install_fonts(ctx, &choice);
        state.ui.theme.fonts_installed(choice, font_errors);
        let font_missing = crate::sysfont::install(ctx, state.ui.fonts_loading.clone());
        state.perf.milestone("app created");
        if state.config.settings_window.is_some_and(|g| g.open) {
            state.settings.open = true;
        }
        App {
            state,
            font_missing,
            frames: 0,
            bench: false,
            bench_full: false,
            bench_marks: [false; 5],
            screenshot: None,
            shot_requested: false,
            shot_done: Arc::new(AtomicBool::new(false)),
            last_title: String::new(),
            geom: saved_window,
            settings_milestone: false,
            bench_closed: false,
            index_failed: false,
            ime_filter: Default::default(),
            #[cfg(windows)]
            pastes: Default::default(),
            zoom_acc: 0.0,
            md_shown: 0,
            zoom_last: 0.0,
            pending_anchor: None,
        }
    }

    pub fn handle_fs(state: &mut AppState, evs: Vec<FsEvent>) {
        if evs.is_empty() {
            return;
        }
        state.modules.on_fs_event(&evs);
        #[cfg(feature = "typst")]
        state.ui.typst_preview.fs_changed();
        for ev in &evs {
            let path = match ev {
                FsEvent::Changed(p) | FsEvent::Removed(p) => Some(p.as_path()),
                FsEvent::Rescan => None,
            };
            state.ui.newtab.fs_changed(path);
            state.ui.page_popup.fs_changed(path);
        }
        iron_sheets_app_core::change_history::on_fs(state, &evs);
        let gone = evs.iter().filter_map(|ev| match ev {
            FsEvent::Removed(p) => Some(p.as_path()),
            _ => None,
        });
        let gone: rustc_hash::FxHashSet<&Path> = gone.collect();
        if !gone.is_empty() {
            let below = |p: &Path| p.ancestors().any(|a| gone.contains(a));
            let mut back = Vec::new();
            for d in state.docs.iter_mut().filter(|d| below(&d.path)) {
                d.deleted = !d.path.exists();
                if !d.deleted {
                    back.push(d.path.clone());
                }
            }
            for p in back {
                state.docs.verify(&p);
            }
            let held = state.tabs.remembered().filter(|p| below(p));
            let held = held.cloned().collect();
            state.journal.check(held, &state.waker);
        }
        for ev in evs {
            match &ev {
                FsEvent::Rescan => {
                    state.ui.editor.embed_changed(None);
                    state.ui.md_preview.files_changed();
                    #[cfg(any(feature = "excalidraw", feature = "svg"))]
                    state.ui.excalidraw_preview.files_changed(None, true);
                    #[cfg(feature = "collab")]
                    iron_sheets_app_core::collab::session::fs_rescan(state);
                    state.indexer.rescan();
                    state.tree.invalidate_all();
                    state.docs.prefetch.invalidate_all();
                    state.docs.verify_all();
                }
                FsEvent::Changed(p) | FsEvent::Removed(p) => {
                    let removed = matches!(ev, FsEvent::Removed(_));
                    let p = p.clone();
                    state.ui.editor.embed_changed(Some(&p));
                    state.ui.md_preview.file_changed(&p);
                    #[cfg(any(feature = "excalidraw", feature = "svg"))]
                    state.ui.excalidraw_preview.files_changed(Some(&p), removed);
                    #[cfg(feature = "pdf-view")]
                    state.ui.pdf_preview.invalidate(&p);
                    state.docs.prefetch.invalidate(&p);
                    if let Some(parent) = p.parent() {
                        state.tree.invalidate(parent);
                    }
                    state.tree.invalidate(&p);
                    #[cfg(feature = "collab")]
                    if !removed {
                        iron_sheets_app_core::collab::session::fs_changed(state, &p);
                    }
                    if !removed && state.docs.get(&p).is_some() {
                        state.docs.verify(&p);
                    }
                    if !state
                        .docs
                        .get(&p)
                        .is_some_and(iron_sheets_app_core::docs::Doc::is_dirty)
                    {
                        state.indexer.file_changed(p);
                    }
                }
            }
        }
    }

    fn tick_timers(&mut self, ctx: &egui::Context) {
        let st = &mut self.state;
        let now = Instant::now();
        let delay = Duration::from_millis(u64::from(st.config.autosave_delay_ms));
        let idx_delay = Duration::from_millis(300);
        let mut to_save = Vec::new();
        let mut to_index = Vec::new();
        let mut wait: Option<Duration> = None;
        let mut soonest = |d: Duration| wait = Some(wait.map_or(d, |w| w.min(d)));
        for d in st.docs.iter() {
            if !d.is_dirty() {
                continue;
            }
            let el = now.saturating_duration_since(d.last_edit);
            let may_save = st.config.autosave && !st.docs.is_saving(&d.path);
            match d.autosave_wait(delay, now).filter(|_| may_save) {
                Some(w) if w.is_zero() => to_save.push(d.path.clone()),
                Some(w) => soonest(w),
                None => {}
            }
            if d.indexed_version != d.version
                && matches!(
                    d.kind,
                    iron_sheets_core::FileKind::Markdown
                        | iron_sheets_core::FileKind::Typst
                        | iron_sheets_core::FileKind::Excalidraw
                )
            {
                if el >= idx_delay {
                    to_index.push(d.path.clone());
                } else {
                    soonest(idx_delay.saturating_sub(el));
                }
            }
        }
        for p in to_index {
            if let Some(d) = st.docs.get_mut(&p) {
                d.indexed_version = d.version;
                st.indexer.update_from_text(&p, d.shared_text());
            }
        }
        for p in to_save {
            command::autosave_async(st, &p);
        }
        st.tabs.touch_recent();
        let sig = st.compute_session_sig();
        if sig != st.session_sig {
            st.session_sig = sig;
            st.session_dirty_at = Some(now);
        }
        if let Some(t) = st.session_dirty_at {
            if now.saturating_duration_since(t) >= Duration::from_secs(1) {
                st.flush_session_async();
                st.flush_tree_cache_async();
            } else {
                soonest(Duration::from_secs(1));
            }
        }
        if let Some(t) = st.config_dirty_at {
            if now.saturating_duration_since(t) >= Duration::from_millis(500) {
                st.save_config_async();
            } else {
                soonest(Duration::from_millis(500));
            }
        }
        #[cfg(feature = "plugins")]
        {
            if let Some(fps) = st
                .modules
                .get::<iron_sheets_app_core::plugins::PluginHost>(
                    iron_sheets_app_core::modules::PLUGINS,
                )
                .map(|h| h.active_tick_hz().max(h.any_animated_fps()))
                .filter(|&fps| fps > 0)
            {
                soonest(Duration::from_secs_f64(1.0 / f64::from(fps)));
            }
        }
        if let Some(w) = wait {
            ctx.request_repaint_after(w + Duration::from_millis(5));
        }
    }

    pub fn frame(&mut self, ui: &mut egui::Ui) {
        let t0 = Instant::now();
        let ctx = ui.ctx().clone();
        crate::settings::reclaim(&mut self.state);
        self.frames += 1;
        if ctx.input(|i| {
            !i.keys_down.contains(&egui::Key::AltRight) && crate::keys_egui::learn_labels(&i.events)
        }) {
            self.state.keymap.relabel();
        }
        ctx.input_mut(|i| crate::keys_egui::typing_presses(&mut i.events));
        self.refresh_theme(&ctx);
        self.state.ui.dock.wakes_polled = crate::platform_egui::wakes(&ctx);
        Self::poll_background(&mut self.state, &ctx);
        let root_focused = self.window_input(&ctx);
        Self::poll_modules(&mut self.state, &ctx);
        let st = &mut self.state;
        st.ui.md_preview.rich.poll(&ctx, &mut st.status);
        self.run_commands(&ctx);
        if let Some(wait) = command::tell_stuck(&mut self.state) {
            ctx.request_repaint_after(wait);
        }
        if iron_sheets_app_core::sidebar::moves::waits_for_index(&self.state) {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        #[cfg(feature = "remote-images")]
        {
            let st = &mut self.state;
            st.ui
                .md_preview
                .sync_remote(&st.remote_images, &st.config, &st.dirs);
        }
        self.update_title(&ctx);
        let st = &self.state;
        if st.ui.dock.asks_elsewhere(st, egui::ViewportId::ROOT) {
            ui.disable();
        }
        self.panels(ui, &ctx, root_focused);
        #[cfg(all(feature = "webview", target_os = "linux"))]
        iron_sheets_app_core::webview::run_embeds(&mut self.state);
        #[cfg(feature = "spell")]
        {
            self.state.ui.editor_features.spell_fix.requested = false;
        }
        self.tick_timers(&ctx);
        self.after_panels(&ctx);
        if !self.state.commands.is_empty() && ctx.input(|i| i.pointer.any_click()) {
            ctx.request_discard("a click queued commands");
        }
        self.finish_frame(&ctx, t0);
        crate::settings::lend(&ctx, &mut self.state);
    }

    fn window_pass(&mut self, ui: &mut egui::Ui, id: u32) {
        let ctx = ui.ctx().clone();
        crate::settings::reclaim(&mut self.state);
        ctx.input_mut(|i| crate::keys_egui::typing_presses(&mut i.events));
        let st = &mut self.state;
        let asks = st.ui.dock.asks_elsewhere(st, ctx.viewport_id());
        st.ui.dock.take_keyboard(&ctx, asks);
        let here = st.ui.dock.keyboard_at == ctx.viewport_id();
        let waits = st.palette.open || st.dialogs.current.is_some();
        if here && waits && !st.ui.modal_shown {
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
        if st.ui.dock.asks_elsewhere(st, ctx.viewport_id()) {
            ui.disable();
        }
        crate::dock::window_pass(ui, st, id);
        if here {
            Self::questions(&ctx, st);
            Self::palette(&ctx, st);
            menu::return_focus(&ctx, st);
            if !st.commands.is_empty() {
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
        }
        crate::settings::lend(&ctx, &mut self.state);
    }

    fn questions(ctx: &egui::Context, st: &mut AppState) {
        #[cfg(feature = "git")]
        {
            let mut gd = std::mem::take(&mut st.ui.git_dialogs);
            gd.show(ctx, st);
            st.ui.git_dialogs = gd;
        }
        statusbar::recent_messages(ctx, st);
        dialogs::show(ctx, &mut st.dialogs, &mut st.commands);
    }

    fn palette(ctx: &egui::Context, st: &mut AppState) {
        let mut pal = std::mem::take(&mut st.ui.palette);
        pal.show(ctx, st);
        st.ui.palette = pal;
    }

    fn refresh_theme(&mut self, ctx: &egui::Context) {
        let st = &mut self.state;
        let preview_shown = st.ui.md_preview.frames_shown != self.md_shown;
        self.md_shown = st.ui.md_preview.frames_shown;
        st.ui.theme.zoom_instant = (preview_shown && st.ui.md_preview.textures_painted > 0)
            || st
                .tabs
                .active_tab()
                .and_then(|t| st.docs.get(&t.path))
                .is_some_and(|d| d.text.len() > crate::theme::ZOOM_ANIM_MAX_BYTES);
        st.ui.theme.system_animations = st.system_animations;
        st.ui.theme.system_contrast = st.system_contrast;
        let eff = st.ui.eff.get(
            &st.config,
            st.settings.theme.as_ref(),
            &st.settings.snippets,
            (st.config_gen, st.settings_gen),
        );
        #[cfg(feature = "plugins")]
        {
            let host = st.modules.get::<iron_sheets_app_core::plugins::PluginHost>(
                iron_sheets_app_core::modules::PLUGINS,
            );
            st.ui
                .theme
                .refresh_with_plugins(ctx, eff, st.settings_gen, host);
        }
        #[cfg(not(feature = "plugins"))]
        st.ui.theme.refresh(ctx, eff, st.settings_gen);
        let speed = 40.0 * st.config.scroll_speed;
        if ctx.options(|o| o.input_options.line_scroll_speed) != speed {
            ctx.options_mut(|o| o.input_options.line_scroll_speed = speed);
        }
        for e in std::mem::take(&mut st.ui.theme.font_errors) {
            st.status.error(e);
        }
    }

    fn poll_background(st: &mut AppState, ctx: &egui::Context) {
        if st.rename_restart {
            st.rename_restart = false;
            st.start_runtime();
        }
        st.poll_persist();
        iron_sheets_app_core::settings_model::poll_transfer(st);
        iron_sheets_app_core::sidebar::moves::poll(st);
        command::poll_trash(st);
        command::poll_copies(st);
        iron_sheets_app_core::command::poll_note_jobs(st);
        #[cfg(feature = "calendar")]
        iron_sheets_app_core::calendar::poll(st);
        command::poll_saves(st);
        iron_sheets_app_core::change_history::poll(st);
        if iron_sheets_app_core::theme_load::poll(st) {
            ctx.request_repaint();
        }
        #[cfg(feature = "webview")]
        iron_sheets_app_core::webview::poll(st);
        #[cfg(feature = "terminal")]
        {
            iron_sheets_app_core::terminal::poll(st);
            let layout = &st.ui.dock.layout;
            st.terms.release_hidden(|tab| layout.is_shown(tab));
        }
        #[cfg(feature = "updater")]
        iron_sheets_app_core::update::poll(st);
        iron_sheets_app_core::restart::poll(st);
        #[cfg(feature = "collab")]
        if let Some(d) = iron_sheets_app_core::collab::session::poll(st) {
            ctx.request_repaint_after(d);
        }
        #[cfg(not(feature = "collab"))]
        let _ = ctx;
        let had_pending_tree = st.tree.has_pending_loads();
        if st.tree.poll_loads() && had_pending_tree && !st.tree.has_pending_loads() {
            st.flush_tree_cache_async();
        }
        crate::sidebar::trees::poll(st);
        while let Ok(evs) = st.fs_rx.try_recv() {
            Self::handle_fs(st, evs);
        }
        if (st.watcher.as_ref()).is_some_and(iron_sheets_core::watch::Watcher::take_now_watched) {
            st.tree.recheck_shown();
            st.docs.verify_all();
            st.indexer.rescan_if_begun();
        }
        let stale = st.docs.prefetch.take_stale();
        if !stale.is_empty() {
            Self::handle_fs(st, stale.into_iter().map(FsEvent::Changed).collect());
        }
        while let Ok(p) = st.dialogs.rx.try_recv() {
            st.dialogs.picking = false;
            match p {
                Pick::Folder(f) => st.commands.push(Command::AddRoot(f)),
                Pick::Files(v) => st
                    .commands
                    .extend(v.into_iter().map(|path| Command::OpenPath {
                        path,
                        new_tab: true,
                        line: None,
                    })),
                Pick::Unavailable => {
                    st.status.info(tr(
                        "No native file dialog available; using the built-in folder browser",
                    ));
                    st.commands.push(Command::AddRootByPath);
                }
                Pick::FilesUnavailable => {
                    st.dialogs.native_ok = false;
                    if !st.workspace.roots.is_empty() {
                        st.status
                            .info(tr("No native file dialog available; using Quick Open"));
                        st.commands.push(Command::QuickOpen);
                    } else {
                        st.status.info(tr(
                            "No native file dialog available; using the built-in folder browser",
                        ));
                        st.commands.push(Command::AddRootByPath);
                    }
                }
                Pick::Cancelled => {}
            }
        }
    }

    fn window_input(&mut self, ctx: &egui::Context) -> bool {
        let st = &mut self.state;
        let zoom = ctx.zoom_factor();
        let tree_drop = st.ui.files.takes_os_drop(ctx);
        let (close_req, focused, mut dropped, geom) = ctx.input(|i| {
            let v = i.viewport();
            let g = Some(v.inner_rect.unwrap_or_else(|| i.viewport_rect()) * zoom)
                .filter(|r| r.width() > 0.0)
                .map(|r| WindowGeom {
                    width: r.width(),
                    height: r.height(),
                    maximized: v.maximized.unwrap_or(false),
                    fullscreen: v.fullscreen.unwrap_or(false),
                });
            (
                v.close_requested(),
                v.focused.unwrap_or(true),
                i.raw
                    .dropped_files
                    .iter()
                    .filter(|_| !tree_drop)
                    .map(|f| f.path().to_path_buf())
                    .collect::<Vec<_>>(),
                g,
            )
        });
        if let Some(g) = geom {
            self.geom = Some(track_window(self.geom, g));
        }
        if close_req && !st.quit_ok {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            st.commands.push(Command::Quit);
        }
        if let Some((linked, edit)) = st.ui.editor.take_os_drop(ctx, &dropped) {
            st.commands.push(edit);
            dropped.retain(|p| !linked.contains(p));
        }
        let (dirs, dropped): (Vec<_>, Vec<_>) = dropped.into_iter().partition(|p| p.is_dir());
        if !dirs.is_empty() {
            st.commands.push(Command::DropFolders(dirs));
        }
        for p in dropped {
            #[cfg(feature = "plugins")]
            if is_plugin_drop(&p) {
                crate::settings::start_plugin_job(ctx, &st.dirs, p, None);
                continue;
            }
            st.commands.push(Command::OpenPath {
                path: p,
                new_tab: true,
                line: None,
            });
        }
        if !st.config.middle_click_paste {
            ctx.input_mut(|i| {
                i.events
                    .retain(|e| !matches!(e, egui::Event::MiddleClickPaste { .. }));
            });
        }
        #[cfg(all(feature = "excalidraw", feature = "typst"))]
        crate::to_math::keys(ctx, st);
        command::collect_shortcuts(ctx, st);
        let (back, fwd) = ctx.input(|i| {
            (
                i.pointer.button_pressed(egui::PointerButton::Extra1),
                i.pointer.button_pressed(egui::PointerButton::Extra2),
            )
        });
        let modal = st.settings.open || st.palette.open || st.dialogs.current.is_some();
        if let Some(t) = st
            .tabs
            .active_tab()
            .filter(|_| !modal && st.config.mouse_nav_buttons)
        {
            if back && t.can_back() {
                st.commands.push(Command::HistoryBack);
            } else if fwd && t.can_forward() {
                st.commands.push(Command::HistoryForward);
            }
        }
        focused
    }

    fn poll_modules(st: &mut AppState, ctx: &egui::Context) {
        crate::preview::typst::poll(st, ctx);
        #[cfg(feature = "plugins")]
        crate::settings::poll_plugin_jobs(st, ctx);
        if iron_sheets_app_core::applink::poll(st) {
            use egui::{UserAttentionType::Informational, ViewportCommand as Cmd};
            for cmd in [Cmd::Focus, Cmd::RequestUserAttention(Informational)] {
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, cmd);
            }
        }
        iron_sheets_app_core::instances::poll(st);
        #[cfg(feature = "pdf-view")]
        {
            st.ui.pdf_preview.professional = st.config.professional;
            st.ui.pdf_preview.poll(ctx);
        }
        #[cfg(feature = "office")]
        st.ui.sheets.poll(&st.docs, &mut st.tabs, &mut st.status);
        #[cfg(all(windows, feature = "office", feature = "pdf-view"))]
        st.ui.office_exact.prune(&st.tabs);
        if st.modules.any() {
            iron_sheets_app_core::vlinks::feed(st);
            let doc = st
                .tabs
                .active_path()
                .and_then(|p| st.docs.get(p))
                .map(|d| (d.path.as_path(), d.version));
            if st.modules.frame(doc) {
                ctx.request_repaint();
            }
            for n in st.modules.take_notices() {
                st.status.error(n);
            }
            #[cfg(feature = "git")]
            iron_sheets_app_core::git::report(st);
            #[cfg(feature = "plugins")]
            {
                let theme_snap = (st.ui.theme.generation != st.ui.last_theme_sent_gen).then(|| {
                    st.ui.last_theme_sent_gen = st.ui.theme.generation;
                    let (id, name, extra) = match &st.settings.theme {
                        Some(t) => (t.id.clone(), t.name.clone(), Some(&t.extra)),
                        None => (
                            st.config.theme_file.clone(),
                            if st.ui.theme.dark {
                                "Dark".to_string()
                            } else {
                                "Light".to_string()
                            },
                            None,
                        ),
                    };
                    iron_sheets_app_core::plugins::ThemeSnapshot::from_parts(
                        id,
                        name,
                        st.ui.theme.dark,
                        st.ui.theme.high_contrast,
                        st.ui.theme.base_model.all_colors(),
                        extra,
                    )
                });
                if let Some(host) = st
                    .modules
                    .get_mut::<iron_sheets_app_core::plugins::PluginHost>(
                        iron_sheets_app_core::modules::PLUGINS,
                    )
                {
                    host.set_dark_mode(st.ui.theme.dark);
                    if let Some(snap) = theme_snap {
                        host.set_theme(snap);
                    }
                }
                Self::forward_plugin_inputs(st, ctx);
                let mut assets = std::mem::take(&mut st.ui.plugin_assets);
                assets.sync(
                    ctx,
                    st.modules.get::<iron_sheets_app_core::plugins::PluginHost>(
                        iron_sheets_app_core::modules::PLUGINS,
                    ),
                );
                for err in std::mem::take(&mut assets.errors) {
                    st.status.error(err);
                }
                st.ui.plugin_assets = assets;
                let shader_errs = st.ui.plugin_gpu.lock().take_errors();
                if !shader_errs.is_empty()
                    && let Some(host) = st.modules.get::<iron_sheets_app_core::plugins::PluginHost>(
                        iron_sheets_app_core::modules::PLUGINS,
                    )
                {
                    for (plugin, shader, err) in shader_errs {
                        host.report_shader_error(&plugin, &shader, &err);
                    }
                }
                Self::update_gpu_frame(st, ctx);
                iron_sheets_app_core::plugins::report(st);
            }
        }
    }

    fn run_commands(&mut self, ctx: &egui::Context) {
        let st = &mut self.state;
        let steps = wheel_font_steps(ctx, &mut self.zoom_acc, &mut self.zoom_last);
        if steps != 0 {
            st.commands.push(Command::FontZoom(steps));
        }
        let sizes0 = (st.config.editor_font_size, st.config.preview_font_size);
        let anchor = if st.commands.is_empty() {
            None
        } else {
            capture_anchor(st)
        };
        st.ui.dock.commands_ran |= !st.commands.is_empty();
        for _ in 0..8 {
            if st.commands.is_empty() {
                break;
            }
            let mut platform = crate::platform_egui::EguiPlatform::new(ctx, st.waker.clone());
            for c in std::mem::take(&mut st.commands) {
                if matches!(c, Command::OpenSettings | Command::OpenSettingsAt(_))
                    && st.settings.open
                {
                    st.settings.focus_request = true;
                }
                if let Command::EditMenu(op) = c {
                    crate::menu::edit_menu(ctx, st, op);
                    continue;
                }
                if matches!(c, Command::CopyRich) {
                    if let Some(p) = st.tabs.active_path().map(std::path::Path::to_path_buf) {
                        let mut preview = std::mem::take(&mut st.ui.md_preview);
                        if !preview.copy_note(ctx, st, &p) {
                            st.status.info(tr("Nothing to copy: the note is empty"));
                        }
                        st.ui.md_preview = preview;
                    }
                    continue;
                }
                command::execute(st, &mut platform, c);
            }
        }
        if !st.palette.open {
            st.ui.typed_early.clear();
        }
        crate::menu::remember_focus(ctx, st);
        if let Some(key) = st.ui.editor.commands_ran(st.tabs.active_tab()) {
            command::not_here(st, key);
        }
        if let Some(a) =
            anchor.filter(|_| sizes0 != (st.config.editor_font_size, st.config.preview_font_size))
        {
            self.pending_anchor = Some((a, 4));
        }
        if st.ui.editor.cached_tabs() > st.tabs.tabs.len() {
            let ids: Vec<u64> = st.tabs.tabs.iter().map(|t| t.id).collect();
            st.ui.editor.prune(&ids);
        }
        #[cfg(feature = "pdf-view")]
        if st.ui.dock.commands_ran || st.ui.pdf_preview.prune_again {
            let frame = ctx.cumulative_frame_nr_for(egui::ViewportId::ROOT);
            st.ui.pdf_preview.prune(&st.tabs, frame);
        }
        if st.ui.dock.commands_ran {
            st.ui.image_preview.retain(|p| st.tabs.visits(p));
            #[cfg(any(feature = "excalidraw", feature = "svg"))]
            st.ui.excalidraw_preview.retain(&st.tabs);
        }
        if iron_sheets_app_core::command::poll_open(st) {
            ctx.request_repaint();
        }
        if st.pending_link.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
        if self.frames > 3 && iron_sheets_app_core::command::prefetch_restored_tabs(st) {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
        if iron_sheets_app_core::command::prefetch_link_targets(st) {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let st = &mut self.state;
        let title = match st.tabs.active_path() {
            Some(p) if st.tabs.is_untitled(p) => {
                format!(
                    "{} - {} - iron sheets",
                    iron_sheets_app_core::command::untitled_title(p),
                    st.workspace.name
                )
            }
            Some(p) => match p.file_name() {
                Some(n) => format!(
                    "{} - {} - iron sheets",
                    n.to_string_lossy(),
                    st.workspace.name
                ),
                None => format!("{} - iron sheets", st.workspace.name),
            },
            None => format!("{} - iron sheets", st.workspace.name),
        };
        if title != self.last_title {
            crate::platform::Platform::set_title(
                &mut crate::platform_egui::EguiPlatform::new(ctx, st.waker.clone()),
                &title,
            );
            self.last_title = title;
        }
    }

    fn panels(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, root_focused: bool) {
        let st = &mut self.state;
        #[cfg(feature = "plugins")]
        {
            st.ui.plugin_rt.dragging_camera_pane = false;
        }
        crate::preview::popup::PagePopup::take_escape(ctx, st);
        let hide_chrome = {
            #[cfg(feature = "plugins")]
            {
                st.modules
                    .get::<iron_sheets_app_core::plugins::PluginHost>(
                        iron_sheets_app_core::modules::PLUGINS,
                    )
                    .and_then(|h| h.editor_style().hide_chrome)
                    .unwrap_or(false)
            }
            #[cfg(not(feature = "plugins"))]
            {
                false
            }
        };
        let chrome = egui::Frame::side_top_panel(ui.style())
            .fill(theme::chrome_fill(ui.visuals(), st.ui.theme.high_contrast));
        #[cfg(feature = "plugins")]
        if let Some(host) = st.modules.get::<iron_sheets_app_core::plugins::PluginHost>(
            iron_sheets_app_core::modules::PLUGINS,
        ) {
            let bg = ctx.layer_painter(egui::LayerId::background());
            let rect = ctx.content_rect();
            let target = iron_sheets_app_core::plugins::LayerTarget::WindowBg;
            let pctx = crate::plugin_gpu::PluginRenderCtx {
                host,
                assets: &st.ui.plugin_assets,
                gpu: &st.ui.plugin_gpu,
                frame: &st.ui.gpu_frame,
            };
            crate::plugin_gpu::paint_layer(&bg, rect, &target, pctx);
            crate::plugin_draw::paint_layer(&bg, rect, &target, host, &st.ui.plugin_assets);
        }
        if !hide_chrome {
            egui::Panel::top("menu_bar")
                .frame(chrome)
                .show(ui, |ui| menu::show(ui, st));
            if st.config.custom_title_bar {
                crate::titlebar::resize_zones(ctx);
            }
            egui::Panel::bottom("status_bar")
                .frame(chrome)
                .show(ui, |ui| statusbar::show(ui, st));
            Self::sidebar(ui, ctx, st, Area::Left);
            Self::sidebar(ui, ctx, st, Area::Right);
        }
        #[cfg(feature = "d2")]
        st.ui.md_preview.images_mut().set_d2(&st.config);
        egui::CentralPanel::default().show(ui, |ui| {
            crate::dock::show(ui, st);
        });
        st.ui
            .md_preview
            .show_viewers(ctx, st.config_gen, &mut st.commands);
        let focused = root_focused || st.ui.dock.any_window_focused();
        if !focused && st.had_focus && st.config.autosave {
            command::save_all_async(st);
        }
        if focused && !st.had_focus {
            iron_sheets_app_core::instances::focused(st);
            let system = ((st.read_system_animations)(), (st.read_system_contrast)());
            if system != (st.system_animations, st.system_contrast) {
                (st.system_animations, st.system_contrast) = system;
                ctx.request_repaint();
            }
        }
        if focused && !st.had_focus && st.modules.any() {
            st.modules.on_focus_gained();
        }
        st.had_focus = focused;
        st.ui.dock.find_keyboard(ctx);
        let asks = st.ui.dock.asks_elsewhere(st, egui::ViewportId::ROOT);
        if st.ui.dock.unanswered(ctx, asks) {
            st.ui.dock.find_keyboard(ctx);
        }
        let here = st.ui.dock.keyboard_at == egui::ViewportId::ROOT;
        if here {
            Self::questions(ctx, st);
        }
        #[cfg(feature = "git")]
        crate::git_hunk::show(ctx, st);
        crate::regex_help::show(ctx, &mut st.ui.regex_help);
        #[cfg(feature = "d2")]
        crate::d2_export::show(ctx, st);
        #[cfg(all(feature = "excalidraw", feature = "typst"))]
        crate::to_math::show(ctx, st);
        #[cfg(feature = "collab")]
        crate::collab::popups(ctx, st);
        if self.frames > 3 || !crate::aux_window::is_native(ctx) {
            let was_shown = st.settings.open;
            crate::settings::show(ctx, st);
            if was_shown && !self.settings_milestone {
                self.settings_milestone = true;
                st.perf.milestone("settings window built");
            }
        }
        if self.frames > 3 {
            crate::newtab::prefetch(ctx, st);
        }
        if here {
            Self::palette(ctx, st);
        }
        crate::preview::popup::PagePopup::show(ctx, st);
        if here {
            menu::return_focus(ctx, st);
        }
        if st.perf.overlay && !(st.config.professional && st.config.pro_overlay) {
            crate::perf::collect_inflight(st);
            crate::perf::show_overlay(&st.perf, ctx);
        }
        #[cfg(feature = "plugins")]
        {
            crate::plugin_draw::show_huds(ctx, st);
            if let Some(host) = st.modules.get::<iron_sheets_app_core::plugins::PluginHost>(
                iron_sheets_app_core::modules::PLUGINS,
            ) {
                let fg = ctx.layer_painter(crate::plugin_draw::window_overlay_layer());
                let rect = ctx.content_rect();
                let target = iron_sheets_app_core::plugins::LayerTarget::WindowOverlay;
                let pctx = crate::plugin_gpu::PluginRenderCtx {
                    host,
                    assets: &st.ui.plugin_assets,
                    gpu: &st.ui.plugin_gpu,
                    frame: &st.ui.gpu_frame,
                };
                crate::plugin_gpu::paint_layer(&fg, rect, &target, pctx);
                crate::plugin_draw::paint_layer(&fg, rect, &target, host, &st.ui.plugin_assets);
            }
        }
    }

    fn sidebar(ui: &mut egui::Ui, ctx: &egui::Context, st: &mut AppState, area: Area) {
        let left = area == Area::Left;
        let right_visible =
            st.config.right_sidebar_visible && st.ui.dock.layout.root(Area::Right).is_some();
        let (name, visible, w0, room) = if left {
            let room = ctx.content_rect().width();
            let other = if right_visible {
                MIN_SIDEBAR_WIDTH
            } else {
                0.0
            };
            (
                "sidebar",
                st.config.sidebar_visible,
                st.config.sidebar_width,
                room - other,
            )
        } else {
            (
                "right_sidebar",
                right_visible,
                st.config.right_sidebar_width,
                ui.available_width(),
            )
        };
        let slide = crate::anim::bool_t(
            ui,
            egui::Id::NULL.with((name, "slide_t")),
            visible,
            crate::anim::Group::Slide,
        );
        if slide <= 0.0 {
            return;
        }
        let (min_w, max_w) = sidebar_width_range(room);
        let handle = ui.scope_id().with(name).with("__resize");
        let dragging = ui
            .read_response(handle)
            .is_some_and(|r| r.dragged() || r.drag_stopped());
        let full = w0.clamp(min_w, max_w);
        let shift = full * (1.0 - slide);
        let panel = if left {
            egui::Panel::left(name)
        } else {
            egui::Panel::right(name)
        };
        let panel = panel
            .frame(
                egui::Frame::side_top_panel(ui.style())
                    .fill(theme::chrome_fill(ui.visuals(), st.ui.theme.high_contrast)),
            )
            .resizable(shift == 0.0);
        let panel = if dragging {
            panel.default_size(full).size_range(min_w..=max_w)
        } else {
            panel.exact_size(full - shift)
        };
        let r = panel.show(ui, |ui| sidebar::show(ui, st, area, shift));
        let w = r.response.rect.width();
        if dragging && (w - w0).abs() > 0.5 {
            if left {
                st.config.sidebar_width = w;
            } else {
                st.config.right_sidebar_width = w;
            }
            st.touch_config();
        }
    }

    fn after_panels(&mut self, ctx: &egui::Context) {
        let st = &mut self.state;
        #[cfg(feature = "collab")]
        if let Some(d) = iron_sheets_app_core::collab::session::poll(st) {
            ctx.request_repaint_after(d);
        }
        if let Some(t) = st.tabs.active_tab_mut().filter(|t| !t.is_empty()) {
            if let Some(d) = st.docs.get(&t.path) {
                let narrow = ctx
                    .data(|d| d.get_temp::<bool>(crate::tab_ui::split_narrow_id()))
                    .unwrap_or(false);
                if t.view == iron_sheets_core::config::ViewMode::Split
                    && !narrow
                    && !matches!(
                        d.kind,
                        iron_sheets_core::FileKind::Excalidraw
                            | iron_sheets_core::FileKind::Svg
                            | iron_sheets_core::FileKind::Html
                            | iron_sheets_core::FileKind::D2
                    )
                {
                    crate::scrollsync::sync(t, st.config.sync_scroll, st.config.sync_align);
                    if t.editor_scroll.force.is_some() || t.preview_scroll.force.is_some() {
                        ctx.request_repaint();
                    }
                }
            }
        }
        if let Some((a, left)) = self.pending_anchor.take() {
            if let Some(t) = st.tabs.active_tab_mut().filter(|t| {
                t.id == a.tab && !t.editor_scroll.user_scrolled && !t.preview_scroll.user_scrolled
            }) {
                for (line, p) in [
                    (a.editor, &mut t.editor_scroll),
                    (a.preview, &mut t.preview_scroll),
                ] {
                    if let Some(l) = line.filter(|_| !p.map.is_empty()) {
                        p.force = Some(p.map.y_for_line(l).min(p.max_offset()));
                    }
                }
                ctx.request_repaint();
                if left > 1 {
                    self.pending_anchor = Some((a, left - 1));
                }
            }
        }
        if let Some(t) = st.tabs.active_tab_mut()
            && let Some(mut r) = t.restore.take()
        {
            let touched = ctx.input(|i| {
                i.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::MouseWheel { .. }
                            | egui::Event::Text(_)
                            | egui::Event::Ime(_)
                            | egui::Event::Touch { .. }
                            | egui::Event::Zoom(_)
                            | egui::Event::Key { pressed: true, .. }
                            | egui::Event::PointerButton { pressed: true, .. }
                    )
                })
            });
            if (r.fresh || !touched) && r.frames > 0 {
                let mut ready = false;
                for (line, p) in [
                    (r.editor, &mut t.editor_scroll),
                    (r.preview, &mut t.preview_scroll),
                ] {
                    ready |= line.is_some() && !p.map.is_empty();
                    if let Some(l) = line.filter(|_| !p.map.is_empty() && p.max_offset() > 0.0) {
                        let y = p.map.y_for_line(l).min(p.max_offset());
                        if (y - p.force.unwrap_or(p.offset)).abs() > 0.5 {
                            p.force = Some(y);
                            ctx.request_repaint();
                        }
                    }
                }
                r.frames -= u16::from(ready || r.editor.or(r.preview).is_none());
                r.fresh = false;
                t.restore = Some(r);
            }
        }
        let missing = std::mem::take(&mut *self.font_missing.lock());
        for script in &missing {
            st.status.info(fill(
                tr("No system font for {script} installed"),
                &[("script", script)],
            ));
        }
        if !st.commands.is_empty() || !missing.is_empty() {
            ctx.request_repaint();
        }
        if (st.tree.has_pending_loads() || st.ui.trees.has_pending_loads())
            && crate::anim::enabled(crate::anim::Group::Tree)
            && ctx.global_style().animation_time > 0.0
        {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        #[cfg(feature = "plugins")]
        Self::forward_plugin_viewport_and_tick(st, ctx);
    }

    #[cfg(feature = "plugins")]
    fn update_gpu_frame(st: &mut AppState, ctx: &egui::Context) {
        let now = Instant::now();
        let (dt_s, pointer, pointer_down, scroll_delta) = ctx.input(|inp| {
            (
                inp.stable_dt,
                inp.pointer.latest_pos().map(|p| [p.x, p.y]),
                inp.pointer.any_down(),
                [inp.smooth_scroll_delta.x, inp.smooth_scroll_delta.y],
            )
        });
        let c4 = |c: egui::Color32| {
            let [r, g, b, a] = c.to_array();
            [
                f32::from(r) / 255.0,
                f32::from(g) / 255.0,
                f32::from(b) / 255.0,
                f32::from(a) / 255.0,
            ]
        };
        let rgba4 = |c: iron_sheets_app_core::theme_model::Rgba| {
            [
                f32::from(c.0[0]) / 255.0,
                f32::from(c.0[1]) / 255.0,
                f32::from(c.0[2]) / 255.0,
                f32::from(c.0[3]) / 255.0,
            ]
        };
        let vis = ctx.global_style().visuals.clone();
        let scroll_off = st.tabs.active_tab().map_or(0.0, |t| t.editor_scroll.offset);
        st.ui.gpu_frame = crate::plugin_gpu::GpuFrameInfo {
            time_s: now
                .saturating_duration_since(st.ui.plugin_rt.app_start)
                .as_secs_f64(),
            dt_s,
            frame: st.ui.plugin_rt.frame_count,
            pointer,
            pointer_down,
            scroll: [scroll_off, scroll_delta[1]],
            idle_s: now
                .saturating_duration_since(st.ui.plugin_rt.last_activity)
                .as_secs_f32(),
            dark: st.ui.theme.dark,
            caret_rect: crate::plugin_decos::caret(st, ctx.cumulative_pass_nr()),
            theme_bg: c4(vis.panel_fill),
            theme_panel: c4(theme::chrome_fill(&vis, st.ui.theme.high_contrast)),
            theme_text: c4(vis.text_color()),
            theme_accent: c4(vis.selection.bg_fill),
            theme_heading: c4(st.ui.theme.editor.heading),
            theme_link: c4(vis.hyperlink_color),
            theme_focus: rgba4(st.ui.theme.base_model.ui.focus_ring),
            editor_edit: [0.0; 4],
            camera_3d: None,
        };
    }

    #[cfg(feature = "plugins")]
    fn forward_plugin_inputs(st: &mut AppState, ctx: &egui::Context) {
        use iron_sheets_app_core::plugins::{Event, PluginHost};
        let now = Instant::now();
        let active_tab = st.tabs.active_tab().map(|t| {
            (
                t.id,
                (!t.is_empty() && !t.path.as_os_str().is_empty()).then(|| t.path.clone()),
            )
        });
        let tab_changed = if active_tab != st.ui.plugin_rt.last_tab {
            let from = st.ui.plugin_rt.last_tab.as_ref().and_then(|x| x.1.clone());
            st.ui.plugin_rt.last_tab = active_tab.clone();
            active_tab.map(|(tab_id, to)| Event::TabSwitch { from, to, tab_id })
        } else {
            None
        };
        let focus_changed = if st.had_focus != st.ui.plugin_rt.last_focus {
            st.ui.plugin_rt.last_focus = st.had_focus;
            Some(Event::Focus {
                focused: st.had_focus,
            })
        } else {
            None
        };
        let wants_input = st
            .modules
            .get::<PluginHost>(iron_sheets_app_core::modules::PLUGINS)
            .is_some_and(PluginHost::wants_input);
        if !wants_input && tab_changed.is_none() && focus_changed.is_none() {
            return;
        }
        let mut activity = false;
        let mut events = Vec::new();
        if wants_input {
            ctx.input(|inp| {
                for ev in &inp.events {
                    match ev {
                        egui::Event::Key {
                            key,
                            modifiers,
                            pressed,
                            repeat,
                            ..
                        } => {
                            activity = true;
                            events.push(Event::Key {
                                key: format!("{key:?}"),
                                text: None,
                                ctrl: modifiers.ctrl,
                                alt: modifiers.alt,
                                shift: modifiers.shift,
                                meta: modifiers.mac_cmd || modifiers.command,
                                pressed: *pressed,
                                repeat: *repeat,
                            });
                        }
                        egui::Event::Text(_) | egui::Event::Touch { .. } | egui::Event::Zoom(_) => {
                            activity = true;
                        }
                        egui::Event::PointerButton {
                            pos,
                            button,
                            pressed,
                            ..
                        } => {
                            activity = true;
                            events.push(Event::Pointer {
                                kind: if *pressed { "down" } else { "up" }.to_string(),
                                pos: [pos.x, pos.y],
                                delta: [0.0, 0.0],
                                button: Some(format!("{button:?}").to_lowercase()),
                                pane: None,
                                norm: None,
                            });
                        }
                        egui::Event::PointerMoved(pos) => {
                            activity = true;
                            if st.ui.plugin_rt.dragging_camera_pane {
                                continue;
                            }
                            let allow_move = st.ui.plugin_rt.last_pointer_sent.is_none_or(|t| {
                                now.saturating_duration_since(t) >= Duration::from_millis(16)
                            });
                            if allow_move {
                                st.ui.plugin_rt.last_pointer_sent = Some(now);
                                events.push(Event::Pointer {
                                    kind: "move".to_string(),
                                    pos: [pos.x, pos.y],
                                    delta: [inp.pointer.delta().x, inp.pointer.delta().y],
                                    button: None,
                                    pane: None,
                                    norm: None,
                                });
                            }
                        }
                        egui::Event::MouseWheel { delta, .. } => {
                            activity = true;
                            let pos = inp.pointer.latest_pos().unwrap_or(egui::Pos2::ZERO);
                            events.push(Event::Pointer {
                                kind: "scroll".to_string(),
                                pos: [pos.x, pos.y],
                                delta: [delta.x, delta.y],
                                button: None,
                                pane: None,
                                norm: None,
                            });
                        }
                        _ => {}
                    }
                }
            });
        } else {
            activity = ctx.input(|inp| !inp.events.is_empty());
        }
        if activity {
            st.ui.plugin_rt.last_activity = now;
        }
        if let Some(host) = st
            .modules
            .get_mut::<PluginHost>(iron_sheets_app_core::modules::PLUGINS)
        {
            if let Some(ev) = tab_changed {
                host.send_input_event(ev);
            }
            if let Some(ev) = focus_changed {
                host.send_input_event(ev);
            }
            for ev in events {
                host.send_input_event(ev);
            }
        }
    }

    #[cfg(feature = "plugins")]
    fn forward_plugin_viewport_and_tick(st: &mut AppState, ctx: &egui::Context) {
        use iron_sheets_app_core::plugins::{EditorSnapshot, PluginHost, TabSnapshot, TickData};
        st.ui.plugin_rt.frame_count = st.ui.plugin_rt.frame_count.wrapping_add(1);
        let (wants_input, wants_viewport) = st
            .modules
            .get::<PluginHost>(iron_sheets_app_core::modules::PLUGINS)
            .map_or((false, false), |h| (h.wants_input(), h.wants_viewport()));
        if !wants_input && !wants_viewport {
            return;
        }
        let now = Instant::now();
        let (vp_size, dt_s, pointer, pointer_down, scroll_delta) = ctx.input(|inp| {
            let r = inp.viewport_rect();
            (
                [r.width(), r.height()],
                inp.stable_dt,
                inp.pointer.latest_pos().map(|p| [p.x, p.y]),
                inp.pointer.any_down(),
                [inp.smooth_scroll_delta.x, inp.smooth_scroll_delta.y],
            )
        });
        let pass = ctx.cumulative_pass_nr();
        let tick = wants_input.then(|| TickData {
            time_s: now
                .saturating_duration_since(st.ui.plugin_rt.app_start)
                .as_secs_f64(),
            dt_s,
            frame: st.ui.plugin_rt.frame_count,
            viewport: vp_size,
            pointer,
            pointer_down,
            scroll_delta,
            idle_ms: now
                .saturating_duration_since(st.ui.plugin_rt.last_activity)
                .as_millis()
                .min(u128::from(u64::MAX)) as u64,
            focused: st.had_focus,
            caret: crate::plugin_decos::caret(st, pass),
        });
        let snap = wants_viewport.then(|| {
            let surfaces = st.tabs.active_tab().map_or_else(Vec::new, |t| {
                crate::plugin_decos::surfaces_of(
                    t.id,
                    pass,
                    [
                        st.ui.editor.plugin_snap.as_ref(),
                        st.ui.md_preview.plugin_snap.as_ref(),
                    ],
                )
            });
            let hovered_link = st
                .ui
                .editor
                .plugin_snap
                .as_ref()
                .filter(|e| surfaces.iter().any(|s| s.surface == e.surface))
                .and_then(|e| e.hovered_link.clone());
            let esnap = surfaces.first().cloned();
            let active_idx = st.tabs.active;
            let open_tabs = st
                .tabs
                .tabs
                .iter()
                .enumerate()
                .map(|(idx, t)| {
                    let path =
                        (!t.is_empty() && !t.path.as_os_str().is_empty()).then(|| t.path.clone());
                    let dirty = path
                        .as_ref()
                        .and_then(|p| st.docs.get(p))
                        .is_some_and(iron_sheets_app_core::docs::Doc::is_dirty);
                    TabSnapshot {
                        id: t.id,
                        path,
                        title: crate::tab_ui::shown_title(st, t).into_owned(),
                        active: Some(idx) == active_idx,
                        dirty,
                        pane: t.pane.clone(),
                    }
                })
                .collect();
            let active = st.tabs.active_tab();
            let active_path = active
                .filter(|t| !t.is_empty() && !t.path.as_os_str().is_empty())
                .map(|t| t.path.clone());
            let doc = active_path.as_ref().and_then(|p| st.docs.get(p));
            let sel = active.map(|t| {
                let r = t.sel.primary_range();
                [r.start, r.end]
            });
            let carets = active
                .map(|t| t.sel.ranges().iter().map(|s| [s.anchor, s.head]).collect())
                .unwrap_or_default();
            let view_mode = active
                .map_or("", |t| match t.view {
                    iron_sheets_core::config::ViewMode::Source => "source",
                    iron_sheets_core::config::ViewMode::Live => "live",
                    iron_sheets_core::config::ViewMode::Split => "split",
                    iron_sheets_core::config::ViewMode::Preview => "preview",
                })
                .to_string();
            EditorSnapshot {
                active_tab_id: active.map(|t| t.id),
                path: active_path,
                version: doc.map(|d| d.version),
                view_mode,
                dirty: doc.is_some_and(iron_sheets_app_core::docs::Doc::is_dirty),
                read_only: doc.is_some_and(|d| d.read_only),
                selection: sel,
                carets,
                caret_rect: esnap.as_ref().and_then(|s| s.caret_rect),
                editor_rect: esnap.as_ref().map(|s| s.rect),
                window_size: vp_size,
                scroll_offset: esnap.as_ref().map_or_else(
                    || active.map_or(0.0, |t| t.editor_scroll.offset),
                    |s| s.scroll_offset,
                ),
                scroll_delta,
                viewport_h: esnap.as_ref().map_or(0.0, |s| s.viewport_h),
                content_h: esnap.as_ref().map_or(0.0, |s| s.content_h),
                visible_lines: esnap.as_ref().map_or([0, 0], |s| s.visible_lines),
                visible_headings: esnap
                    .as_ref()
                    .map(|s| s.visible_headings.clone())
                    .unwrap_or_default(),
                visible_code_blocks: esnap
                    .as_ref()
                    .map(|s| s.visible_code_blocks.clone())
                    .unwrap_or_default(),
                visible_callouts: esnap
                    .as_ref()
                    .map(|s| s.visible_callouts.clone())
                    .unwrap_or_default(),
                hovered_link,
                open_tabs,
                surface: esnap.as_ref().map(|s| s.surface).unwrap_or_default(),
                surfaces,
                heading_jump: active.and_then(|t| t.heading_jump.map(|(s, l)| [s, l as u64])),
                pane_rect: st
                    .ui
                    .plugin_rt
                    .active_pane_rect
                    .filter(|(p, _)| *p + 1 >= pass)
                    .map(|(_, r)| r),
            }
        });
        if let Some(host) = st
            .modules
            .get_mut::<PluginHost>(iron_sheets_app_core::modules::PLUGINS)
        {
            if let Some(s) = snap {
                host.send_editor_snap(s);
            }
            if let Some(t) = tick {
                host.send_tick(t);
            }
        }
    }

    fn finish_frame(&mut self, ctx: &egui::Context, t0: Instant) {
        let n = self.frames;
        if n == 3 {
            self.state.indexer.start_now();
            #[cfg(feature = "updater")]
            iron_sheets_app_core::update::on_start(&mut self.state);
            iron_sheets_app_core::instances::check_idle_notes(&mut self.state);
            self.state.check_remembered();
        }
        let failed = self.state.indexer.status().failed;
        if failed && !self.index_failed {
            self.state.notify(
                tr("Indexing could not start: no threads available"),
                Some((tr("Rescan"), Command::Rescan)),
                30,
            );
        }
        self.index_failed = failed;
        if n == 1 {
            let st = &mut self.state;
            st.modules
                .go_live(&mut iron_sheets_app_core::modules::ModuleCx {
                    waker: &st.waker,
                    commands: &mut st.commands,
                });
        }
        if n <= 3 {
            self.state.perf.milestone(match n {
                1 => "frame 1",
                2 => "frame 2",
                _ => "frame 3",
            });
            if n < 3 || (n == 3 && self.state.settings.open) {
                ctx.request_repaint();
            }
        }
        if self.bench_full && n >= 3 && !self.bench_closed {
            self.bench_usable(ctx);
        } else if self.bench
            && n >= 3
            && !self.bench_closed
            && (!self.state.settings.open || self.settings_milestone)
        {
            self.bench_closed = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            self.state.quit_ok = true;
        }
        if let Some(path) = self.screenshot.clone() {
            if n >= 5 && !self.shot_requested {
                self.shot_requested = true;
                let done = self.shot_done.clone();
                ctx.request_screenshot(move |img| {
                    let [w, h] = img.resolution();
                    let bytes: Vec<u8> = img
                        .pixels()
                        .iter()
                        .flat_map(egui::Color32::to_array)
                        .collect();
                    match image::RgbaImage::from_raw(w as u32, h as u32, bytes) {
                        Some(i) => match i.save(&path) {
                            Ok(()) => eprintln!("screenshot saved: {}", path.display()),
                            Err(e) => eprintln!("screenshot failed: {e}"),
                        },
                        None => eprintln!("screenshot: bad buffer"),
                    }
                    done.store(true, Ordering::SeqCst);
                });
            }
            if n < 5 || (self.shot_requested && !self.shot_done.load(Ordering::SeqCst)) {
                ctx.request_repaint();
            }
            if self.shot_done.load(Ordering::SeqCst) {
                self.state.quit_ok = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        self.state.perf.frame_done(t0.elapsed());
    }

    fn bench_usable(&mut self, ctx: &egui::Context) {
        let st = &mut self.state;
        let scanning = st.indexer.status().scanning;
        let queryable = st.indexer.index().try_read().is_some_and(|g| !g.is_empty());
        let conds = [
            queryable || !scanning,
            !scanning,
            !st.tree.has_pending_loads() && !st.ui.trees.has_pending_loads(),
            st.watcher
                .as_ref()
                .is_none_or(iron_sheets_core::watch::Watcher::registered),
            !scanning && st.indexer.wait_idle(Duration::from_millis(1)),
        ];
        for (i, name) in [
            "index queryable",
            "index done",
            "tree loaded",
            "watch registered",
            "index cache written",
        ]
        .into_iter()
        .enumerate()
        {
            if conds[i] && !self.bench_marks[i] {
                self.bench_marks[i] = true;
                st.perf.milestone(name);
            }
        }
        if self.bench_marks.iter().all(|m| *m) || st.perf.start.elapsed() > Duration::from_secs(120)
        {
            self.bench_closed = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            st.quit_ok = true;
        } else {
            ctx.request_repaint();
        }
    }

    pub fn on_quit(&mut self) {
        self.state.instance.stop_showing();
        crate::settings::reclaim(&mut self.state);
        let st = &mut self.state;
        crate::settings::commit_text_edits(st);
        for wait in [true, false] {
            if st.config.autosave {
                command::save_all(st);
            }
            if wait {
                command::finish_jobs(st);
            }
        }
        st.docs.flush();
        st.flush_session();
        st.flush_tree_cache();
        if let Some(g) = self.geom {
            st.config.window = Some(g);
        }
        st.save_config_now();
        #[cfg(feature = "spell")]
        if let Some(sp) = crate::settings::spell_module(&mut st.modules) {
            sp.finish(iron_sheets_app_core::spell::EXIT_BUDGET);
        }
        #[cfg(feature = "typst")]
        st.typst.finish_exports(EXPORT_EXIT);
        #[cfg(feature = "d2")]
        st.ui.d2_export.finish();
        #[cfg(feature = "collab")]
        iron_sheets_app_core::collab::session::shutdown(
            st,
            iron_sheets_app_core::collab::session::EXIT_BUDGET,
        );
    }
}

impl eframe::App for App {
    #[cfg(target_os = "linux")]
    fn logic(&mut self, _: &egui::Context, _: &mut eframe::Frame) {
        if let Some(signal) = crate::os_signal::asked() {
            self.end();
            std::process::exit(128 + signal);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        crate::aux_window::activate(ui.ctx(), frame);
        crate::dialogs::set_parent_window(frame);
        #[cfg(windows)]
        crate::os_session::attach(frame, ui.ctx());
        self.frame(ui);
        #[cfg(windows)]
        {
            let st = &mut self.state;
            let unsaved = !st.docs.dirty_paths().is_empty() || st.writes_running();
            if crate::os_session::end_asked(unsaved) {
                #[cfg(feature = "terminal")]
                {
                    st.terms.system_ends = true;
                }
                st.commands.push(Command::Quit);
                ui.ctx().request_repaint();
            }
        }
        #[cfg(all(feature = "webview", windows))]
        crate::settings::with_lent(&mut self.state, |st| {
            crate::webtab_win::end_frame(frame, ui.ctx(), st);
        });
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.ime_filter.filter(&mut raw_input.events);
        #[cfg(windows)]
        crate::keys_egui::recover_ctrl_alt_text(&mut raw_input.events);
        #[cfg(windows)]
        crate::os_drag::fix_input(_ctx, raw_input);
        #[cfg(windows)]
        if self.pastes.swallowed(&raw_input.events) && crate::keys_egui::clipboard_has_content() {
            self.state
                .status
                .error(tr("Another program is using the clipboard. Paste again"));
        }
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        #[cfg(feature = "plugins")]
        if let Some(gl) = gl {
            self.state.ui.plugin_gpu.lock().destroy(gl);
        }
        #[cfg(not(feature = "plugins"))]
        let _ = gl;
        self.end();
    }
}

struct Shell(HostCell);

impl eframe::App for Shell {
    #[cfg(target_os = "linux")]
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if let Some(app) = self.0.lock().as_mut() {
            app.logic(ctx, frame);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if let Some(app) = self.0.lock().as_mut() {
            app.ui(ui, frame);
        }
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if let Some(app) = self.0.lock().as_mut() {
            app.raw_input_hook(ctx, raw_input);
        }
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let Some(app) = self.0.lock().as_mut() {
            app.on_exit(gl);
        }
    }
}

pub struct RunArgs {
    pub opts: AppOptions,
    pub bench: bool,
    pub bench_full: bool,
    pub screenshot: Option<PathBuf>,
    pub open_settings: bool,
}

pub type RunResult = eframe::Result;

#[cfg(target_os = "linux")]
fn prefer_nvidia_egl() {
    use std::{env, fs, path::Path};
    if env::var_os("IRON_NO_NVIDIA_EGL").is_some()
        || env::var_os("__EGL_VENDOR_LIBRARY_FILENAMES").is_some()
        || env::var_os("__EGL_VENDOR_LIBRARY_DIRS").is_some()
        || !Path::new("/proc/driver/nvidia/version").exists()
    {
        return;
    }
    let render_nodes = fs::read_dir("/dev/dri").map_or(0, |d| {
        d.flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("renderD"))
            .count()
    });
    if render_nodes != 1 {
        return;
    }
    for dir in ["/etc/glvnd/egl_vendor.d", "/usr/share/glvnd/egl_vendor.d"] {
        let Ok(rd) = fs::read_dir(dir) else { continue };
        for e in rd.flatten() {
            if fs::read_to_string(e.path()).is_ok_and(|s| s.contains("libEGL_nvidia")) {
                // SAFETY: called first thing in `run`, before this process starts any thread.
                unsafe { env::set_var("__EGL_VENDOR_LIBRARY_FILENAMES", e.path()) };
                return;
            }
        }
    }
}

fn track_window(prev: Option<WindowGeom>, now: WindowGeom) -> WindowGeom {
    match prev {
        Some(p) if now.maximized || now.fullscreen => WindowGeom {
            maximized: now.maximized,
            fullscreen: now.fullscreen,
            ..p
        },
        _ => now,
    }
}

fn app_icon() -> Option<egui::IconData> {
    eframe::icon_data::from_png_bytes(APP_ICON_PNG).ok()
}

pub fn run(args: RunArgs) -> RunResult {
    #[cfg(target_os = "linux")]
    prefer_nvidia_egl();
    let RunArgs {
        opts,
        bench,
        bench_full,
        screenshot,
        open_settings,
    } = args;
    let geom = opts.config.window.unwrap_or_default();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("iron sheets")
        .with_app_id(APP_ID)
        .with_inner_size([geom.width, geom.height])
        .with_maximized(geom.maximized)
        .with_fullscreen(geom.fullscreen)
        .with_decorations(!opts.config.custom_title_bar);
    if let Some(icon) = app_icon() {
        viewport = viewport.with_icon(icon);
    }
    let mut options = eframe::NativeOptions {
        viewport,
        system_font_fallback: false,
        ..Default::default()
    };
    if std::env::var_os("IRON_NO_VSYNC").is_some() {
        options.glow_options.vsync = false;
    }
    if bench {
        println!(
            "MILESTONE before run_native {:.1}",
            opts.start.elapsed().as_secs_f32() * 1000.0
        );
    }
    iron_sheets_core::window_thread::prefer_this_thread();
    eframe::run_native(
        "iron-sheets",
        options,
        Box::new(move |cc| {
            #[cfg(target_os = "linux")]
            let _ = crate::os_signal::watch(cc.egui_ctx.clone());
            let mut app = App::new(&cc.egui_ctx, opts);
            iron_sheets_app_core::keys::set_key_labels(crate::keys_egui::layout_labels());
            app.state.keymap.relabel();
            app.state.ui.editor.clip_html = Some(crate::os_clip::html);
            app.state.ui.md_preview.rich.sink = Some(crate::preview::markdown::rich::Sink {
                room: crate::os_clip::rich_room,
                upgrade: std::sync::Arc::new(crate::os_clip::copy_rich),
            });
            app.bench = bench;
            app.bench_full = bench_full;
            app.screenshot = screenshot;
            app.state.settings.open |= open_settings;
            #[cfg(feature = "updater")]
            {
                app.state.update.startup = !bench && app.screenshot.is_none();
            }
            let cell = host(&mut app);
            *cell.lock() = Some(app);
            Ok(Box::new(Shell(cell)))
        }),
    )
}

#[cfg(test)]
mod atlas_tests {
    #[test]
    fn glyph_atlas_is_capped() {
        let ctx = egui::Context::default();
        ctx.add_plugin(super::AtlasSide);
        let input = egui::RawInput {
            max_texture_side: Some(16384),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            ui.label("x");
        });
        out.textures_delta.clear();
        assert_eq!(
            ctx.fonts(|f| {
                let [width, _] = f.font_image_resolution();
                width
            }),
            super::ATLAS_SIDE
        );
        assert_eq!(ctx.input(|i| i.max_texture_side), super::ATLAS_SIDE);
    }
}

#[cfg(test)]
mod window_tests {
    use super::{WindowGeom, track_window};

    #[test]
    fn a_maximized_or_fullscreen_window_is_saved_with_its_normal_size() {
        let normal = WindowGeom {
            width: 900.0,
            height: 600.0,
            maximized: false,
            fullscreen: false,
        };
        let full = WindowGeom {
            width: 2560.0,
            height: 1440.0,
            fullscreen: true,
            ..normal
        };
        assert_eq!(
            track_window(Some(normal), full),
            WindowGeom {
                fullscreen: true,
                ..normal
            }
        );
        let max = WindowGeom {
            maximized: true,
            fullscreen: false,
            ..full
        };
        assert_eq!(
            track_window(
                Some(WindowGeom {
                    fullscreen: true,
                    ..normal
                }),
                max
            ),
            WindowGeom {
                maximized: true,
                ..normal
            }
        );
        assert_eq!(
            track_window(
                Some(WindowGeom {
                    fullscreen: true,
                    ..normal
                }),
                normal
            ),
            normal,
            "back to the normal window"
        );
        assert_eq!(track_window(None, full), full);
    }

    #[test]
    fn embedded_app_icon_decodes_to_256_rgba() {
        let icon = super::app_icon().expect("embedded icon.png should decode");
        assert_eq!((icon.width, icon.height), (256, 256));
        assert_eq!(icon.rgba.len(), 256 * 256 * 4);
    }
}
