use crate::command::{self, Command};
use crate::dialogs::{self, Pick};
use crate::state::{AppOptions, AppState};
use crate::{menu, sidebar, statusbar, theme};
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_core::config::WindowGeom;
use iron_sheets_core::watch::FsEvent;
use std::path::PathBuf;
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

#[cfg(feature = "plugins")]
fn install_dropped_plugin(st: &mut AppState, path: &std::path::Path) {
    match iron_sheets_core::plugins::install_plugin(path, &st.dirs) {
        Ok(m) => {
            if st
                .modules
                .get::<iron_sheets_app_core::plugins::PluginHost>(
                    iron_sheets_app_core::modules::PLUGINS,
                )
                .is_some()
            {
                st.status
                    .info(fill(tr("Installed plugin {name}"), &[("name", &m.name)]));
                st.commands.push(Command::Plugin {
                    id: Arc::from("@reload"),
                    arg: String::new(),
                });
            } else {
                st.status.info(fill(
                    tr("Installed plugin {name}; turn Plugins on in Settings > Plugins"),
                    &[("name", &m.name)],
                ));
            }
        }
        Err(e) => {
            st.status
                .error(fill(tr("Cannot install plugin: {error}"), &[("error", &e)]));
        }
    }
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
    zoom_acc: f32,
    md_shown: u64,
    zoom_last: f64,
    pending_anchor: Option<(ScrollAnchor, u8)>,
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

pub fn sidebar_width_range(window_w: f32) -> (f32, f32) {
    let max = (window_w - MIN_CENTRAL_WIDTH).max(80.0);
    (140.0_f32.min(max), max)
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

impl App {
    pub fn new(ctx: &egui::Context, opts: AppOptions) -> App {
        ctx.add_plugin(AtlasSide);
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let mut state =
            crate::state::new_state(Arc::new(crate::platform_egui::EguiWaker(ctx.clone())), opts);
        let saved_window = state.config.window;
        #[cfg(feature = "mermaid")]
        crate::preview::markdown::mermaid_cache::set_dir(state.dirs.cache.join("mermaid"));
        let choice = theme::FontChoice::of(&iron_sheets_app_core::effective::effective(
            &state.config,
            state.settings.theme.as_ref(),
            &state.settings.snippets,
        ));
        let font_errors = theme::install_fonts(ctx, &choice);
        state.ui.theme.fonts_installed(choice, font_errors);
        let font_missing = crate::sysfont::install(ctx);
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
            zoom_acc: 0.0,
            md_shown: 0,
            zoom_last: 0.0,
            pending_anchor: None,
        }
    }

    fn handle_fs(state: &mut AppState, evs: Vec<FsEvent>) {
        state.modules.on_fs_event(&evs);
        iron_sheets_app_core::change_history::on_fs(state, &evs);
        for ev in evs {
            match &ev {
                FsEvent::Rescan => {
                    state.ui.editor.embed_changed(None);
                    state.indexer.rescan();
                    state.tree.invalidate_all();
                    state.docs.prefetch.invalidate_all();
                }
                FsEvent::Changed(p) | FsEvent::Removed(p) => {
                    let removed = matches!(ev, FsEvent::Removed(_));
                    let p = p.clone();
                    state.ui.editor.embed_changed(Some(&p));
                    state.ui.md_preview.file_changed(&p);
                    #[cfg(feature = "pdf-view")]
                    state.ui.pdf_preview.invalidate(&p);
                    state.docs.prefetch.invalidate(&p);
                    if let Some(parent) = p.parent() {
                        state.tree.invalidate(parent);
                    }
                    state.tree.invalidate(&p);
                    let mut dirty = false;
                    if let Some(d) = state.docs.get_mut(&p) {
                        d.deleted = !p.exists();
                    }
                    if removed && !p.exists() {
                        state.tabs.forget(&p);
                    }
                    #[cfg(feature = "collab")]
                    if !removed {
                        iron_sheets_app_core::collab::session::fs_changed(state, &p);
                    }
                    if !removed && state.docs.changed_on_disk(&p) {
                        if let Some(d) = state.docs.get_mut(&p).filter(|d| d.is_dirty()) {
                            d.external_change = true;
                            dirty = true;
                        } else {
                            state.docs.reload_async(&p, state.waker.clone());
                        }
                    } else if state.docs.get(&p).is_some_and(|d| d.is_dirty()) {
                        dirty = true;
                    }
                    if !dirty {
                        state.indexer.file_changed(p);
                    }
                }
            }
        }
    }

    fn tick_timers(&mut self, ctx: &egui::Context) {
        let st = &mut self.state;
        let now = Instant::now();
        let delay = Duration::from_millis(st.config.autosave_delay_ms as u64);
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
            if st.config.autosave && !d.read_only && !d.autosave_blocked() {
                let backoff = Duration::from_secs(5);
                let since_fail = d.last_save_fail.map(|t| now.saturating_duration_since(t));
                if let Some(sf) = since_fail.filter(|sf| *sf < backoff) {
                    soonest(backoff - sf);
                } else if el >= delay {
                    to_save.push(d.path.clone())
                } else {
                    soonest(delay - el)
                }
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
                    to_index.push(d.path.clone())
                } else {
                    soonest(idx_delay - el)
                }
            }
        }
        for p in to_index {
            if let Some(d) = st.docs.get_mut(&p) {
                d.indexed_version = d.version;
                st.indexer.update_from_text(&p, &d.text);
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
                st.save_config_async()
            } else {
                soonest(Duration::from_millis(500))
            }
        }
        if let Some(w) = wait {
            ctx.request_repaint_after(w + Duration::from_millis(5));
        }
    }

    pub fn frame(&mut self, ui: &mut egui::Ui) {
        let t0 = Instant::now();
        let ctx = ui.ctx().clone();
        self.frames += 1;
        self.refresh_theme(&ctx);
        Self::poll_background(&mut self.state, &ctx);
        let root_focused = self.window_input(&ctx);
        Self::poll_modules(&mut self.state, &ctx);
        self.run_commands(&ctx);
        self.update_title(&ctx);
        self.panels(ui, &ctx, root_focused);
        self.tick_timers(&ctx);
        self.after_panels(&ctx);
        self.finish_frame(&ctx, t0);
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
        let eff = st.ui.eff.get(
            &st.config,
            st.settings.theme.as_ref(),
            &st.settings.snippets,
            (st.config_gen, st.settings_gen),
        );
        let theme_glow = st.settings.theme.as_ref().and_then(|t| {
            let blocked = st.config.professional && (st.config.pro_colors || st.config.pro_effects);
            (t.glow && !blocked).then(|| {
                t.glow_color
                    .as_deref()
                    .and_then(iron_sheets_app_core::theme_model::parse_hex)
                    .map(crate::theme::color32)
                    .unwrap_or_else(|| crate::theme::color32(st.ui.theme.model.ui.focus_ring))
            })
        });
        #[cfg(feature = "plugins")]
        let (tw_font, tw_lig, color_glow, ui_glow) = {
            let blocked = st.config.professional && st.config.pro_effects;
            st.modules
                .get::<iron_sheets_app_core::plugins::PluginHost>(
                    iron_sheets_app_core::modules::PLUGINS,
                )
                .map(|h| {
                    let fx = h.visual_effects(blocked);
                    let sp = fx.focus_spotlight;
                    let cg = fx.color_glow.enabled.then_some(fx.color_glow.intensity);
                    let ug = (fx.color_glow.enabled && fx.color_glow.include_ui)
                        .then_some(fx.color_glow.intensity);
                    (sp.enabled && sp.typewriter_font, sp.ligatures, cg, ug)
                })
                .unwrap_or((false, None, None, None))
        };
        #[cfg(not(feature = "plugins"))]
        let (tw_font, tw_lig, color_glow, ui_glow) = (false, None, None, None);
        crate::theme::set_ui_glow(ui_glow);
        st.ui.theme.refresh(
            ctx,
            eff,
            st.settings_gen,
            crate::theme::ThemeVisualOverrides {
                theme_glow,
                typewriter_font: tw_font,
                typewriter_ligatures: tw_lig,
                color_glow,
            },
        );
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
        iron_sheets_app_core::sidebar::moves::poll(st);
        command::poll_trash(st);
        command::poll_copies(st);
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
        iron_sheets_app_core::terminal::poll(st);
        #[cfg(feature = "updater")]
        iron_sheets_app_core::update::poll(st);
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
        while let Ok(evs) = st.fs_rx.try_recv() {
            Self::handle_fs(st, evs);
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
        for p in dropped {
            if p.is_dir() {
                st.commands.push(Command::AddRoot(p));
            } else {
                #[cfg(feature = "plugins")]
                if is_plugin_drop(&p) {
                    install_dropped_plugin(st, &p);
                    continue;
                }
                st.commands.push(Command::OpenPath {
                    path: p,
                    new_tab: true,
                    line: None,
                });
            }
        }
        if !st.config.middle_click_paste {
            ctx.input_mut(|i| {
                i.events
                    .retain(|e| !matches!(e, egui::Event::MiddleClickPaste { .. }))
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
        iron_sheets_app_core::applink::poll(st);
        #[cfg(feature = "pdf-view")]
        {
            st.ui.pdf_preview.professional = st.config.professional;
            st.ui.pdf_preview.poll(ctx);
        }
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
            iron_sheets_app_core::plugins::report(st);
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
        for _ in 0..8 {
            if st.commands.is_empty() {
                break;
            }
            let mut platform = crate::platform_egui::EguiPlatform::new(ctx, st.waker.clone());
            for c in std::mem::take(&mut st.commands) {
                if matches!(c, Command::OpenSettings) && st.settings.open {
                    st.settings.focus_request = true;
                }
                command::execute(st, &mut platform, c);
            }
        }
        st.ui.editor.commands_ran();
        if let Some(a) =
            anchor.filter(|_| sizes0 != (st.config.editor_font_size, st.config.preview_font_size))
        {
            self.pending_anchor = Some((a, 4));
        }
        if st.ui.editor.cached_tabs() > st.tabs.tabs.len() {
            let ids: Vec<u64> = st.tabs.tabs.iter().map(|t| t.id).collect();
            st.ui.editor.prune(&ids);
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
        #[cfg(feature = "plugins")]
        let win_rect = ui.max_rect();
        let st = &mut self.state;
        #[cfg(feature = "plugins")]
        let visual_fx = {
            let blocked = st.config.professional && st.config.pro_effects;
            st.modules
                .get::<iron_sheets_app_core::plugins::PluginHost>(
                    iron_sheets_app_core::modules::PLUGINS,
                )
                .map(|h| h.visual_effects(blocked))
        };
        #[cfg(feature = "plugins")]
        let focus_tab = visual_fx
            .as_ref()
            .filter(|fx| fx.focus_spotlight.enabled && fx.focus_spotlight.hide_chrome)
            .and_then(|_| {
                let i = st.tabs.active?;
                let t = st.tabs.tabs.get(i)?;
                (t.pane.is_none() && st.docs.get(&t.path).is_some()).then_some(i)
            });
        crate::preview::popup::PagePopup::take_escape(ctx, st);
        #[cfg(feature = "plugins")]
        if let Some(idx) = focus_tab {
            if st.config.custom_title_bar {
                crate::titlebar::resize_zones(ctx);
            }
            let bg = crate::plugin_visual::spotlight::background_fill(ui.visuals());
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::central_panel(ui.style())
                        .fill(bg)
                        .inner_margin(0.0),
                )
                .show(ui, |ui| {
                    crate::editor::show(ui, st, idx);
                    if let Some(fx) = visual_fx.as_ref() {
                        let modal_open = st.settings.open
                            || st.palette.open
                            || st.dialogs.current.is_some()
                            || st.ui.regex_help;
                        crate::plugin_visual::spotlight::show_overlay(
                            ui,
                            ctx,
                            &fx.focus_spotlight,
                            &mut st.ui.plugin_visual.spotlight,
                            st.ui.has_gl,
                            st.config.animations,
                            st.ui.theme.editor.glow_color,
                            modal_open,
                            ctx.cumulative_frame_nr(),
                            &mut st.commands,
                        );
                    }
                });
        } else {
            let chrome = egui::Frame::side_top_panel(ui.style())
                .fill(theme::chrome_fill(ui.visuals(), st.ui.theme.high_contrast));
            egui::Panel::top("menu_bar")
                .frame(chrome)
                .show(ui, |ui| menu::show(ui, st));
            if st.config.custom_title_bar {
                crate::titlebar::resize_zones(ctx);
            }
            egui::Panel::bottom("status_bar")
                .frame(chrome)
                .show(ui, |ui| statusbar::show(ui, st));
            Self::sidebar(ui, ctx, st);
            egui::CentralPanel::default().show(ui, |ui| {
                crate::dock::show(ui, st);
                if let Some(fx) = visual_fx.as_ref() {
                    let modal_open = st.settings.open
                        || st.palette.open
                        || st.dialogs.current.is_some()
                        || st.ui.regex_help;
                    crate::plugin_visual::spotlight::show_overlay(
                        ui,
                        ctx,
                        &fx.focus_spotlight,
                        &mut st.ui.plugin_visual.spotlight,
                        st.ui.has_gl,
                        st.config.animations,
                        st.ui.theme.editor.glow_color,
                        modal_open,
                        ctx.cumulative_frame_nr(),
                        &mut st.commands,
                    );
                }
            });
        }
        #[cfg(not(feature = "plugins"))]
        {
            let chrome = egui::Frame::side_top_panel(ui.style())
                .fill(theme::chrome_fill(ui.visuals(), st.ui.theme.high_contrast));
            egui::Panel::top("menu_bar")
                .frame(chrome)
                .show(ui, |ui| menu::show(ui, st));
            if st.config.custom_title_bar {
                crate::titlebar::resize_zones(ctx);
            }
            egui::Panel::bottom("status_bar")
                .frame(chrome)
                .show(ui, |ui| statusbar::show(ui, st));
            Self::sidebar(ui, ctx, st);
            egui::CentralPanel::default().show(ui, |ui| {
                crate::dock::show(ui, st);
            });
        }
        st.ui.md_preview.show_viewers(ctx, &mut st.commands);
        let focused = root_focused || st.ui.dock.any_window_focused();
        if !focused && st.had_focus && st.config.autosave {
            command::save_all_async(st);
        }
        if focused && !st.had_focus && st.modules.any() {
            st.modules.on_focus_gained();
        }
        st.had_focus = focused;
        #[cfg(feature = "git")]
        {
            let mut gd = std::mem::take(&mut st.ui.git_dialogs);
            gd.show(ctx, st);
            st.ui.git_dialogs = gd;
            crate::git_hunk::show(ctx, st);
        }
        dialogs::show(ctx, &mut st.dialogs, &mut st.commands);
        crate::regex_help::show(ctx, &mut st.ui.regex_help);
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
        let mut pal = std::mem::take(&mut st.ui.palette);
        pal.show(ctx, st);
        st.ui.palette = pal;
        crate::preview::popup::PagePopup::show(ctx, st);
        #[cfg(feature = "plugins")]
        if let Some(fx) = visual_fx.as_ref() {
            crate::plugin_visual::crt::show(
                ctx,
                win_rect,
                fx.crt_boot.as_ref(),
                &fx.crt_screen,
                &mut st.ui.plugin_visual.crt,
                st.ui.has_gl,
                st.config.animations,
            );
        }
        if st.perf.overlay && !(st.config.professional && st.config.pro_overlay) {
            crate::perf::collect_inflight(st);
            crate::perf::show_overlay(&st.perf, ctx);
        }
    }

    fn sidebar(ui: &mut egui::Ui, ctx: &egui::Context, st: &mut AppState) {
        let slide = crate::anim::bool_t(
            ui,
            egui::Id::NULL.with("sidebar_slide_t"),
            st.config.sidebar_visible,
            crate::anim::Group::Slide,
        );
        if slide > 0.0 {
            let w0 = st.config.sidebar_width;
            let (min_w, max_w) = sidebar_width_range(ctx.content_rect().width());
            let handle = ui.scope_id().with("sidebar").with("__resize");
            let dragging = ui
                .read_response(handle)
                .is_some_and(|r| r.dragged() || r.drag_stopped());
            let full = w0.clamp(min_w, max_w);
            let shift = full * (1.0 - slide);
            let panel = egui::Panel::left("sidebar")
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
            let r = panel.show(ui, |ui| sidebar::show(ui, st, shift));
            let w = r.response.rect.width();
            if dragging && (w - w0).abs() > 0.5 {
                st.config.sidebar_width = w;
                st.touch_config();
            }
        } else if !st.ui.dock.in_main(crate::state::SidebarView::Files) {
            sidebar::files::finish_close(st);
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
                    && d.kind != iron_sheets_core::FileKind::Excalidraw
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
        if st.tree.has_pending_loads()
            && crate::anim::enabled(crate::anim::Group::Tree)
            && ctx.global_style().animation_time > 0.0
        {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }

    fn finish_frame(&mut self, ctx: &egui::Context, t0: Instant) {
        let n = self.frames;
        if n == 3 {
            self.state.indexer.start_now();
            #[cfg(feature = "updater")]
            iron_sheets_app_core::update::on_start(&mut self.state);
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
                    let bytes: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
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
            !st.tree.has_pending_loads(),
            st.watcher.as_ref().is_none_or(|w| w.registered()),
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
        let st = &mut self.state;
        if st.config.autosave {
            command::save_all(st);
        }
        st.flush_session();
        st.flush_tree_cache();
        if let Some(g) = self.geom {
            st.config.window = Some(g);
        }
        st.save_config_now();
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        crate::aux_window::activate(ui.ctx(), frame);
        self.frame(ui);
        #[cfg(all(feature = "webview", windows))]
        crate::webtab_win::end_frame(frame, ui.ctx(), &mut self.state);
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.ime_filter.filter(&mut raw_input.events);
        #[cfg(windows)]
        crate::os_drag::fix_input(_ctx, raw_input);
    }

    fn on_exit(&mut self, #[cfg_attr(not(feature = "plugins"), allow(unused_variables))] gl: Option<&eframe::glow::Context>) {
        #[cfg(feature = "plugins")]
        if let Some(gl) = gl {
            self.state.ui.plugin_visual.destroy(gl);
        }
        self.on_quit();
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
    let options = eframe::NativeOptions {
        viewport,
        system_font_fallback: false,
        ..Default::default()
    };
    if bench {
        println!(
            "MILESTONE before run_native {:.1}",
            opts.start.elapsed().as_secs_f32() * 1000.0
        );
    }
    eframe::run_native(
        "iron-sheets",
        options,
        Box::new(move |cc| {
            let mut app = App::new(&cc.egui_ctx, opts);
            app.state.ui.has_gl = cc.gl.is_some();
            app.state.ui.editor.clip_html = Some(crate::os_clip::html);
            app.bench = bench;
            app.bench_full = bench_full;
            app.screenshot = screenshot;
            app.state.settings.open |= open_settings;
            #[cfg(feature = "updater")]
            {
                app.state.update.startup = !bench && app.screenshot.is_none();
            }
            Ok(Box::new(app))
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
            ctx.fonts(|f| f.font_image_resolution())[0],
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
