use crate::keymap::{Captured, FIXED_KEYS, Keymap};
use crate::keys::Shortcut;
use crate::keys::shortcut_label;
pub use crate::settings_model::*;
use crate::state::AppState;
use crate::theme_model::{Rgba, contrast_ratio, format_hex};
use egui::{Color32, RichText};
use iron_sheets_app_core::command::Command;
use iron_sheets_app_core::i18n::{fill, tr, trn};
use iron_sheets_app_core::tr_noop;
use iron_sheets_core::config::{AppConfig, AuxWindowGeom, MathSyntax, ViewMode};
use iron_sheets_core::themes::ThemeFile;
use iron_sheets_core::workspace::Workspace;
use parking_lot::{Mutex, RwLock};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

pub fn handle_recording(
    ctx: &egui::Context,
    settings: &mut SettingsUi,
    (config, keymap): (&mut AppConfig, &mut Keymap),
    from_palette: bool,
) -> (bool, bool) {
    let waiting = kb_search(ctx).waiting;
    if settings.recording.is_none() && !waiting {
        if crate::keys_egui::capture_pending(ctx).is_some() {
            crate::keys_egui::reset_capture(ctx);
        }
        return (false, false);
    }
    if crate::aux_window::is_native(ctx)
        && (ctx.viewport_id() == egui::ViewportId::ROOT) != from_palette
    {
        return (false, false);
    }
    if waiting {
        match crate::keys_egui::capture(ctx) {
            Captured::Nothing => {}
            Captured::Cancelled => set_kb_search(ctx, KbSearch::default()),
            Captured::Key(sc) => set_kb_search(
                ctx,
                KbSearch {
                    waiting: false,
                    found: Some(sc),
                },
            ),
        }
        return (true, false);
    }
    capture_into(settings, config, keymap, crate::keys_egui::capture(ctx))
}

#[derive(Clone, Copy, Default)]
struct KbSearch {
    waiting: bool,
    found: Option<Shortcut>,
}

fn kb_search_id() -> egui::Id {
    egui::Id::unique("settings_kb_search")
}

fn kb_search(ctx: &egui::Context) -> KbSearch {
    ctx.data(|d| d.get_temp(kb_search_id())).unwrap_or_default()
}

fn set_kb_search(ctx: &egui::Context, s: KbSearch) {
    ctx.data_mut(|d| d.insert_temp(kb_search_id(), s));
}

fn opened_key() -> egui::Id {
    egui::Id::unique("settings_opened")
}

const SPEC: crate::aux_window::AuxSpec<'static> = crate::aux_window::AuxSpec {
    id: "settings",
    title: tr_noop!("Settings"),
    default_size: egui::vec2(760.0, 560.0),
    min_size: egui::vec2(520.0, 320.0),
};

pub struct Lent {
    config: AppConfig,
    config_global: AppConfig,
    workspace: Workspace,
    keymap: Keymap,
    settings: SettingsUi,
    modules: iron_sheets_app_core::modules::Registry,
    status: iron_sheets_app_core::state::Status,
    commands: Vec<Command>,
    session_dirty_at: Option<Instant>,
    dirs: iron_sheets_core::paths::AppDirs,
    index: Arc<RwLock<iron_sheets_core::index::Index>>,
    active_path: Option<PathBuf>,
    system_contrast: bool,
    quotes: Arc<[String]>,
    images: Arc<[String]>,
    palette_rebind: bool,
    app_links: (bool, bool, Option<String>),
    changed: bool,
    wants_lists: bool,
    lists_fed: bool,
    status_seen: Option<Instant>,
    shows_live: bool,
    focus_search: bool,
    placed: Option<crate::aux_window::Placed>,
    geom: AuxWindowGeom,
    closed: bool,
    geom_changed: bool,
    sig: u64,
    index_gen: u64,
    saved_git: iron_sheets_core::workspace::WorkspaceGit,
    lent: bool,
}

pub type SettingsWindow = Arc<Mutex<Lent>>;

impl Lent {
    fn new(state: &AppState) -> Lent {
        Lent {
            config: AppConfig::default(),
            config_global: AppConfig::default(),
            workspace: Workspace::default(),
            keymap: Keymap::build(&Default::default()),
            settings: SettingsUi::default(),
            modules: Default::default(),
            status: Default::default(),
            commands: Vec::new(),
            session_dirty_at: None,
            dirs: state.dirs.clone(),
            index: state.indexer.index(),
            active_path: None,
            system_contrast: false,
            quotes: Arc::new([]),
            images: Arc::new([]),
            palette_rebind: false,
            app_links: (false, false, None),
            changed: false,
            wants_lists: false,
            lists_fed: false,
            status_seen: None,
            shows_live: false,
            focus_search: false,
            placed: None,
            geom: AuxWindowGeom::default(),
            closed: false,
            geom_changed: false,
            sig: 0,
            index_gen: 0,
            saved_git: state.workspace.git.clone(),
            lent: false,
        }
    }

    fn route_config(&mut self, to_workspace: bool) -> bool {
        let changed = self.config.route(
            &mut self.config_global,
            &mut self.workspace.settings,
            to_workspace,
        );
        if changed {
            self.session_dirty_at = Some(Instant::now());
        }
        changed
    }

    fn outbox(&self) -> bool {
        self.changed
            || self.closed
            || self.geom_changed
            || !self.commands.is_empty()
            || self.status.msgs.last().map(|m| m.until) != self.status_seen
            || (self.wants_lists && !self.lists_fed)
    }
}

fn exchange(state: &mut AppState, l: &mut Lent) {
    use std::mem::swap;
    swap(&mut state.config, &mut l.config);
    swap(&mut state.config_global, &mut l.config_global);
    swap(&mut state.workspace, &mut l.workspace);
    swap(&mut state.keymap, &mut l.keymap);
    swap(&mut state.settings, &mut l.settings);
    swap(&mut state.modules, &mut l.modules);
    swap(&mut state.status, &mut l.status);
    swap(&mut state.commands, &mut l.commands);
    swap(&mut state.session_dirty_at, &mut l.session_dirty_at);
    l.lent = !l.lent;
}

pub fn lend(ctx: &egui::Context, state: &mut AppState) {
    let Some(m) = state.ui.settings_win.clone() else {
        return;
    };
    let mut l = m.lock();
    if crate::aux_window::is_native(ctx) && !l.lent {
        l.status_seen = state.status.msgs.last().map(|m| m.until);
        exchange(state, &mut l);
    }
}

pub fn reclaim(state: &mut AppState) {
    let Some(m) = state.ui.settings_win.clone() else {
        return;
    };
    let mut l = m.lock();
    if !l.lent {
        return;
    }
    exchange(state, &mut l);
    state.commands.append(&mut l.commands);
    state.status.msgs.append(&mut l.status.msgs);
    if std::mem::take(&mut l.changed) {
        after_edit(state, &mut l.saved_git);
    }
}

pub fn with_lent<R>(state: &mut AppState, f: impl FnOnce(&mut AppState) -> R) -> R {
    let m = state.ui.settings_win.clone();
    let mut l = m.as_ref().map(|m| m.lock()).filter(|l| l.lent);
    if let Some(l) = l.as_mut() {
        exchange(state, l);
    }
    let r = f(state);
    if let Some(l) = l.as_mut() {
        exchange(state, l);
    }
    r
}

fn after_edit(state: &mut AppState, saved_git: &mut iron_sheets_core::workspace::WorkspaceGit) {
    state.touch_config();
    apply(state, false);
    state.route_config(state.settings.scope_workspace);
    state.settings.routed_gen = state.config_gen;
    if *saved_git != state.workspace.git {
        state.flush_session_async();
        *saved_git = state.workspace.git.clone();
    }
}

fn sync_open(state: &mut AppState, open: bool) {
    let cur = state.config.settings_window;
    if cur.is_some_and(|g| g.open) != open {
        let mut g = cur.unwrap_or_default();
        g.open = open;
        state.config.settings_window = Some(g);
        state.touch_config();
    }
}

fn view_sig(state: &AppState, l: &Lent) -> u64 {
    let mut h = rustc_hash::FxHasher::default();
    let s = &state.settings;
    (state.config_gen, state.settings_gen, s.section, &s.search).hash(&mut h);
    (
        s.recording,
        s.record_replaces,
        &s.note,
        state.palette.rebind,
    )
        .hash(&mut h);
    let ws = &state.workspace;
    (
        &ws.name,
        &ws.roots,
        ws.settings.len(),
        &state.tabs.active_path(),
    )
        .hash(&mut h);
    l.app_links.hash(&mut h);
    state.system_contrast.hash(&mut h);
    (Arc::as_ptr(&l.quotes) as *const () as usize).hash(&mut h);
    (Arc::as_ptr(&l.images) as *const () as usize).hash(&mut h);
    if l.shows_live {
        l.index_gen.hash(&mut h);
        live_sig(state, &mut h);
    }
    h.finish()
}

#[cfg_attr(
    not(any(feature = "spell", feature = "plugins")),
    allow(unused_variables)
)]
fn live_sig(state: &AppState, h: &mut impl Hasher) {
    #[cfg(feature = "spell")]
    if let Some(sp) = state
        .modules
        .get::<iron_sheets_app_core::spell::SpellModule>(iron_sheets_app_core::modules::SPELL)
    {
        for l in sp.langs().unwrap_or_default() {
            (&l.id, std::mem::discriminant(&l.state)).hash(h);
        }
        #[cfg(feature = "spell-download")]
        for (id, f) in sp.fetches() {
            (id, std::mem::discriminant(f)).hash(h);
        }
        use iron_sheets_app_core::spell::WordList;
        for l in [WordList::Everywhere, WordList::Workspace] {
            sp.words(l).hash(h);
        }
    }
    #[cfg(feature = "plugins")]
    if let Some(host) = state
        .modules
        .get::<iron_sheets_app_core::plugins::PluginHost>(iron_sheets_app_core::modules::PLUGINS)
    {
        use iron_sheets_app_core::plugins::SettingKind;
        for p in host.plugins().unwrap_or_default() {
            (p.id(), host.state(p), p.log.len(), p.settings.len()).hash(h);
            for s in &p.settings {
                (&s.group, &s.label, &s.cmd, &s.description).hash(h);
                std::mem::discriminant(&s.kind).hash(h);
                match &s.kind {
                    SettingKind::Toggle { checked } => checked.hash(h),
                    SettingKind::Slider {
                        value,
                        min,
                        max,
                        step,
                        suffix,
                    } => {
                        (
                            value.to_bits(),
                            min.to_bits(),
                            max.to_bits(),
                            step.map(f32::to_bits),
                            suffix,
                        )
                            .hash(h);
                    }
                    SettingKind::Select { value, options } => (value, options).hash(h),
                    SettingKind::Text { value, placeholder } => (value, placeholder).hash(h),
                    SettingKind::Color { value } => value.hash(h),
                    SettingKind::Button { text } | SettingKind::Label { text } => text.hash(h),
                }
            }
        }
    }
    #[cfg(feature = "git")]
    if let Some(g) = iron_sheets_app_core::git::GitModule::of(state) {
        for r in &g.snapshot().repos {
            r.repo_root.hash(h);
        }
    }
}

pub fn show(ctx: &egui::Context, state: &mut AppState) {
    if !state.settings.open {
        if commit_text_edits(state) {
            state.touch_config();
            apply(state, false);
        }
        state.settings.browse = None;
        sync_open(state, false);
        crate::aux_window::reset(ctx, &SPEC);
        if ctx.data(|d| d.get_temp::<bool>(opened_key())).is_some() {
            ctx.data_mut(|d| d.remove::<bool>(opened_key()));
        }
        if kb_search(ctx).waiting || kb_search(ctx).found.is_some() {
            set_kb_search(ctx, KbSearch::default());
        }
        state.ui.settings_win = None;
        return;
    }
    sync_open(state, true);
    let just_opened = ctx.data(|d| d.get_temp::<bool>(opened_key())).is_none();
    if just_opened {
        ctx.data_mut(|d| d.insert_temp(opened_key(), true));
        state.settings.snippet_list = None;
    }
    let focus = std::mem::take(&mut state.settings.focus_request);
    if state.settings.routed_gen != state.config_gen {
        state.route_config(false);
        state.settings.routed_gen = state.config_gen;
    }
    if state.ui.settings_win.is_none() {
        state.ui.settings_win = Some(Arc::new(Mutex::new(Lent::new(state))));
    }
    let Some(m) = state.ui.settings_win.clone() else {
        return;
    };
    let mut l = m.lock();
    let ix = state.indexer.index();
    if !Arc::ptr_eq(&l.index, &ix) {
        l.index = ix;
    }
    if l.dirs != state.dirs {
        l.dirs = state.dirs.clone();
    }
    if l.active_path.as_deref() != state.tabs.active_path() {
        l.active_path = state.tabs.active_path().map(PathBuf::from);
    }
    l.system_contrast = state.system_contrast;
    l.palette_rebind = state.palette.rebind.is_some();
    l.app_links = (
        state.link_registration.is_some(),
        matches!(
            state.link_state,
            Some(Ok(iron_sheets_app_core::applink::LinkState::Here))
        ),
        iron_sheets_app_core::applink::status_line(state),
    );
    if l.wants_lists {
        #[cfg(feature = "quotes")]
        {
            l.quotes = crate::newtab::quote_lines(ctx, state);
        }
        l.images = crate::newtab::image_lines(ctx, state);
    }
    l.lists_fed = l.wants_lists;
    let main = ctx.content_rect().size();
    let spec = crate::aux_window::AuxSpec {
        title: tr(SPEC.title),
        default_size: SPEC.default_size.max(main * egui::vec2(0.7, 0.8)),
        ..SPEC
    };
    let mut changed = false;
    let close = if crate::aux_window::is_native(ctx) {
        if std::mem::take(&mut l.geom_changed) {
            state.config.settings_window = Some(l.geom);
            state.config_dirty_at = Some(Instant::now());
        }
        l.geom = state.config.settings_window.unwrap_or_default();
        let close = std::mem::take(&mut l.closed);
        l.focus_search |= just_opened;
        let index = state.indexer.index();
        l.index_gen = index.try_read().map_or(l.index_gen, |i| i.generation());
        let sig = view_sig(state, &l);
        let placed = crate::aux_window::prepare(ctx, &spec, &l.geom, focus);
        if let Some((builder, p)) = placed.filter(|_| !close) {
            let p = l.placed.map_or(p, |old| old.merge(p));
            l.placed = Some(p);
            if sig != l.sig || p.pending() {
                l.sig = sig;
                ctx.request_repaint_of(p.viewport());
            }
            let w = m.clone();
            ctx.show_viewport_deferred(p.viewport(), builder, move |ui, class| {
                window(ui, class, &w);
            });
        }
        close
    } else {
        exchange(state, &mut l);
        let mut ui_state = std::mem::take(&mut l.settings);
        let shown = crate::aux_window::show_embedded(ctx, &spec, focus, |ui| {
            content(ui, &mut l, &mut ui_state, &mut changed, just_opened);
        });
        l.settings = ui_state;
        exchange(state, &mut l);
        changed |= std::mem::take(&mut l.changed);
        shown.close
    };
    if close {
        state.settings.open = false;
        state.settings.recording = None;
        changed = true;
        ctx.request_repaint();
    }
    if changed {
        after_edit(state, &mut l.saved_git);
    }
}

fn window(ui: &mut egui::Ui, class: egui::ViewportClass, m: &Mutex<Lent>) {
    let mut guard = m.lock();
    let l = &mut *guard;
    let Some(placed) = l.placed.filter(|_| l.lent) else {
        ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
        return;
    };
    let mut geom = l.geom;
    let mut ui_state = std::mem::take(&mut l.settings);
    let mut changed = false;
    let focus_search = std::mem::take(&mut l.focus_search);
    let shown = crate::aux_window::window_ui(ui, class, &placed, &mut geom, |ui| {
        let (_, ch) = handle_recording(
            ui.ctx(),
            &mut ui_state,
            (&mut l.config, &mut l.keymap),
            l.palette_rebind,
        );
        changed |= ch;
        content(ui, l, &mut ui_state, &mut changed, focus_search);
    });
    l.settings = ui_state;
    if let Some(p) = l.placed.as_mut() {
        p.consumed();
    }
    l.geom = geom;
    l.changed |= changed;
    l.closed |= shown.close;
    l.geom_changed |= shown.geom_changed;
    if l.outbox() {
        ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
    }
}

fn reset_focus_id() -> egui::Id {
    egui::Id::NULL.with("settings_reset_all_focus")
}

fn confirm_reset(ctx: &egui::Context, ui_state: &mut SettingsUi) -> bool {
    let mut ok = false;
    let r = egui::Modal::new(egui::Id::NULL.with("settings_reset_all")).show(ctx, |ui| {
        ui.set_max_width(420.0);
        ui.heading(tr("Reset all"));
        ui.separator();
        ui.label(tr(
            "Reset every option and shortcut to its default and clear this workspace's own values? This cannot be undone.",
        ));
        ui.horizontal(|ui| {
            let cancel = ui.button(tr("Cancel"));
            if cancel
                .ctx
                .data_mut(|d| d.remove_temp::<bool>(reset_focus_id()).is_some())
            {
                cancel.request_focus();
            }
            ok = ui.button(tr("Reset")).clicked();
            if cancel.clicked() || ok {
                ui_state.confirm_reset = false;
            }
        });
    });
    if r.should_close() {
        ui_state.confirm_reset = false;
    }
    ok
}

fn content(
    ui: &mut egui::Ui,
    state: &mut Lent,
    ui_state: &mut SettingsUi,
    changed: &mut bool,
    focus_search: bool,
) {
    ui.visuals_mut().text_cursor.blink = false;
    state.shows_live = false;
    state.wants_lists = false;
    if !ui.ctx().embed_viewports() {
        nav_keys(ui.ctx(), ui_state, state.config.mouse_nav_buttons);
    }
    if focus_search {
        ui_state.path_states.clear();
    }
    match poll_browse(ui_state, &mut state.config, &mut state.workspace) {
        Ok(c) => *changed |= c,
        Err(e) => state.status.error(e),
    }
    let asking = ui_state.confirm_reset;
    #[cfg(feature = "plugins")]
    let asking = asking
        || ui
            .data(|d| d.get_temp::<PluginInstallUi>(plugin_install_id()))
            .is_some_and(|p| p.uninstall.is_some());
    if !asking
        && ui_state.editing.is_some()
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        ui_state.editing = None;
    }
    let clear_on_esc = !asking
        && !ui_state.search.is_empty()
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if clear_on_esc {
        ui_state.search.clear();
    }
    if state.config.professional {
        ui.label(
            RichText::new(tr(
                "Professional mode is on: appearance settings apply when you turn it off",
            ))
            .weak(),
        );
    }
    ui.horizontal(|ui| {
        let keyboard = ui_state.section == Section::Keyboard && !ui_state.changed_only;
        let l = ui.label(if keyboard {
            tr("Filter commands")
        } else {
            tr("Search settings")
        });
        let r = ui.add(
            egui::TextEdit::singleline(&mut ui_state.search)
                .id(search_id())
                .hint_text(if keyboard {
                    tr("Command name")
                } else {
                    tr("Search all settings")
                })
                .desired_width((ui.available_width() - 280.0).clamp(80.0, 260.0)),
        );
        let r = r.labelled_by(l.id);
        if focus_search || clear_on_esc {
            r.request_focus();
        }
        if !ui_state.search.is_empty()
            && crate::icons::icon_button(ui, crate::icons::Icon::Close, tr("Clear"))
                .on_hover_text(tr("Clear the search"))
                .clicked()
        {
            ui_state.search.clear();
        }
        ui.checkbox(&mut ui_state.changed_only, tr("Changed only"))
            .on_hover_text(tr("Show only options that differ from their default"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .button(tr("Reset all"))
                .on_hover_text(tr("Reset every option and shortcut to its default"))
                .clicked()
            {
                ui_state.confirm_reset = true;
                ui.data_mut(|d| d.insert_temp(reset_focus_id(), true));
            }
        });
    });
    if ui_state.confirm_reset && confirm_reset(ui.ctx(), ui_state) {
        if reset_all_of(
            &mut state.config,
            &mut state.config_global,
            &mut state.workspace.settings,
            &mut state.keymap,
        ) {
            state.session_dirty_at = Some(Instant::now());
        }
        ui_state.lines_text.clear();
        *changed = true;
    }
    ui.horizontal(|ui| {
        ui.label(tr("Changes apply to:"));
        ui.selectable_value(&mut ui_state.scope_workspace, false, tr("All workspaces"));
        ui.selectable_value(
            &mut ui_state.scope_workspace,
            true,
            fill(
                tr("This workspace ({name})"),
                &[("name", &state.workspace.name)],
            ),
        );
    });
    ui.separator();
    egui::Panel::left("settings_sections")
        .resizable(false)
        .exact_size(140.0)
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("settings_sections_scroll")
                .auto_shrink(false)
                .show(ui, |ui| sections_list(ui, ui_state));
        });
    egui::CentralPanel::default().show(ui, |ui| {
        let keyboard = !ui_state.changed_only && ui_state.section == Section::Keyboard;
        let searching = !keyboard && !ui_state.search.trim().is_empty();
        nav_bar(ui, ui_state, searching);
        if !keyboard && kb_search(ui.ctx()).waiting {
            set_kb_search(ui.ctx(), KbSearch::default());
        }
        if keyboard {
            *changed |= keyboard_section(ui, state, ui_state);
            return;
        }
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                let mut shown = 0;
                let view_top = ui.clip_rect().top() + 8.0;
                let mut current: Option<&'static str> = None;
                let now = ui.input(|i| i.time);
                let (mut last, mut last_head): (Option<Section>, Option<&str>) = (None, None);
                let sel_section = ui_state.section;
                let changed_only = ui_state.changed_only;
                let cross = searching || changed_only;
                let mut visible = if !searching && changed_only {
                    Section::ALL
                        .iter()
                        .flat_map(|s| visible_items(ui_state, *s))
                        .collect()
                } else {
                    visible_items(ui_state, sel_section)
                };
                visible.retain(|(_, it)| !row_off(&state.config, it.label));
                if changed_only {
                    visible.retain(|(_, it)| differs(state, ui_state, it));
                }
                if !searching && !changed_only {
                    visible.retain(|(_, it)| {
                        iron_sheets_app_core::settings_model::parent_switch(it.label)
                            .is_none_or(|f| *f(&mut state.config))
                    });
                }
                let mut idx = 0;
                while idx < visible.len() {
                    let (head, it) = visible[idx];
                    if cross && last != Some(it.section) {
                        ui.add_space(6.0);
                        ui.heading(tr(it.section.title()));
                        last = Some(it.section);
                        last_head = None;
                    }
                    if last_head != Some(head) {
                        ui.add_space(if last_head.is_some() { 12.0 } else { 4.0 });
                        let flash_bg = ui.painter().add(egui::Shape::Noop);
                        let r = if head == it.label {
                            ui.separator()
                        } else {
                            let r =
                                ui.label(egui::RichText::new(tr(head)).strong().size(
                                    ui.style().text_styles[&egui::TextStyle::Body].size * 1.15,
                                ));
                            ui.separator();
                            r
                        };
                        if ui_state.jump == Some(head) {
                            r.scroll_to_me(Some(egui::Align::TOP));
                            ui_state.jump = None;
                        }
                        if current.is_none() || r.rect.top() <= view_top {
                            current = Some(head);
                        }
                        if let Some((_, t)) = ui_state.flash.filter(|f| f.0 == head) {
                            let k = (1.0 - (now - t) / FLASH_SECS).clamp(0.0, 1.0) as f32;
                            if k > 0.0 {
                                let bottom = r
                                    .rect
                                    .bottom()
                                    .max(r.rect.top() + 1.6 * ui.spacing().interact_size.y);
                                let band = egui::Rect::from_x_y_ranges(
                                    ui.max_rect().x_range(),
                                    r.rect.top() - 4.0..=bottom + 4.0,
                                );
                                let fill = ui.visuals().selection.bg_fill.gamma_multiply(0.6 * k);
                                ui.painter()
                                    .set(flash_bg, egui::Shape::rect_filled(band, 4.0, fill));
                                ui.ctx().request_repaint();
                            } else {
                                ui_state.flash = None;
                            }
                        }
                        last_head = Some(head);
                    }
                    let sec = if cross { it.section } else { sel_section };
                    if !cross && in_more(sec, head, it.label) {
                        let end = visible[idx..]
                            .iter()
                            .position(|(h, _)| *h != head)
                            .map_or(visible.len(), |n| idx + n);
                        let group = &visible[idx..end];
                        let open = group.iter().any(|(_, it)| differs(state, ui_state, it));
                        let title = if sec == Section::Extensions {
                            tr("Options ({n})")
                        } else {
                            tr("More ({n})")
                        };
                        egui::CollapsingHeader::new(fill(
                            title,
                            &[("n", &group.len().to_string())],
                        ))
                        .id_salt(("settings_more", sec, head))
                        .default_open(open)
                        .show(ui, |ui| {
                            for (_, it) in group {
                                *changed |= item_row(ui, state, ui_state, it);
                            }
                        });
                        shown += group.len();
                        idx = end;
                        continue;
                    }
                    shown += 1;
                    *changed |= item_row(ui, state, ui_state, it);
                    idx += 1;
                }
                if ui.rect_contains_pointer(ui.clip_rect())
                    && ui.input(|i| i.smooth_scroll_delta != egui::Vec2::ZERO)
                {
                    ui_state.hold = false;
                }
                if ui_state.jump.is_none() && !ui_state.hold && !cross {
                    ui_state.current = current;
                }
                if changed_only && shown == 0 {
                    ui.label(tr("No option differs from its default"));
                }
                if searching {
                    let whole = means_keyboard(&ui_state.search);
                    let words = shortcut_words(&ui_state.search);
                    let kb = matching_commands(&state.keymap, &words);
                    if shown == 0 && !changed_only && !whole && kb == 0 {
                        ui.label(tr("No matching option"));
                    }
                    let link = if whole {
                        let page = tr(Section::Keyboard.title());
                        fill(tr("Open settings: {page}"), &[("page", page)])
                    } else {
                        trn(
                            "{n} matching shortcut in Keyboard",
                            "{n} matching shortcuts in Keyboard",
                            kb,
                        )
                    };
                    if (kb > 0 || whole) && ui.link(link).clicked() {
                        let q = if whole { String::new() } else { words };
                        ui_state.go(Section::Keyboard, None, ui.input(|i| i.time));
                        ui_state.search = q;
                    }
                }
            });
    });
    ui_state.edits_done.clear();
}

fn sections_list(ui: &mut egui::Ui, ui_state: &mut SettingsUi) {
    let sec_focus_id = egui::Id::NULL.with("settings_pending_sec_focus");
    let pending_focus: Option<usize> = ui.data_mut(|d| d.remove_temp(sec_focus_id));
    let mut any_focused = None;
    for (idx, s) in Section::ALL.iter().copied().enumerate() {
        let sel =
            (ui_state.search.trim().is_empty() || s == Section::Keyboard) && ui_state.section == s;
        let resp = ui.selectable_label(sel, tr(s.title()));
        if pending_focus == Some(idx) {
            resp.request_focus();
        }
        if resp.has_focus() {
            any_focused = Some(idx);
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    resp.id,
                    egui::EventFilter {
                        vertical_arrows: true,
                        ..Default::default()
                    },
                );
            });
        }
        if resp.clicked() {
            ui_state.go(s, None, ui.input(|i| i.time));
            resp.request_focus();
        }
        if sel && s != Section::Keyboard {
            for h in iron_sheets_app_core::settings_model::headings(s) {
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    let here = ui_state.current == Some(h);
                    let r = ui.add(
                        egui::Button::selectable(here, egui::RichText::new(tr(h)).small())
                            .frame_when_inactive(false)
                            .wrap(),
                    );
                    r.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Link,
                            true,
                            fill(tr("Jump to {heading}"), &[("heading", tr(h))]),
                        )
                    });
                    if r.clicked() {
                        ui_state.go(s, Some(h), ui.input(|i| i.time));
                    }
                });
            }
        }
    }
    if let Some(cur) = any_focused {
        let n = Section::ALL.len();
        let (down, up, home, end) = ui.input_mut(|i| {
            let mut k = |key| i.consume_key(egui::Modifiers::NONE, key);
            (
                k(egui::Key::ArrowDown),
                k(egui::Key::ArrowUp),
                k(egui::Key::Home),
                k(egui::Key::End),
            )
        });
        let next = if down {
            Some((cur + 1).min(n - 1))
        } else if up {
            Some(cur.saturating_sub(1))
        } else if home {
            Some(0)
        } else if end {
            Some(n - 1)
        } else {
            None
        };
        if let Some(target) = next {
            ui_state.section = Section::ALL[target];
            ui_state.search.clear();
            ui.data_mut(|d| d.insert_temp(sec_focus_id, target));
        }
    }
}

const FLASH_SECS: f64 = 1.0;

fn search_id() -> egui::Id {
    egui::Id::unique("settings_search")
}

pub fn nav_keys(ctx: &egui::Context, ui_state: &mut SettingsUi, mouse: bool) {
    let (side_back, side_fwd) = ctx.input(|i| {
        (
            mouse && i.pointer.button_pressed(egui::PointerButton::Extra1),
            mouse && i.pointer.button_pressed(egui::PointerButton::Extra2),
        )
    });
    let typing = ctx.text_edit_focused()
        && !(ui_state.search.is_empty() && ctx.memory(egui::Memory::focused) == Some(search_id()));
    if ui_state.recording.is_some() || kb_search(ctx).waiting {
        return;
    }
    let (back, fwd, now) = ctx.input_mut(|i| {
        (
            side_back || !typing && i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowLeft),
            side_fwd || !typing && i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowRight),
            i.time,
        )
    });
    if back {
        ui_state.go_back(now);
    } else if fwd {
        ui_state.go_forward(now);
    }
}

fn nav_bar(ui: &mut egui::Ui, ui_state: &mut SettingsUi, searching: bool) {
    ui.horizontal(|ui| {
        let now = ui.input(|i| i.time);
        let arrow = |ui: &mut egui::Ui, on: bool, icon, name, hint| {
            ui.add_enabled_ui(on, |ui| {
                crate::icons::icon_button(ui, icon, tr(name)).on_hover_text(tr(hint))
            })
            .inner
            .clicked()
        };
        let (b, f) = (!ui_state.back.is_empty(), !ui_state.fwd.is_empty());
        if arrow(
            ui,
            b,
            crate::icons::Icon::Left,
            tr_noop!("Back"),
            tr_noop!("Back (Alt+Left)"),
        ) {
            ui_state.go_back(now);
        }
        if arrow(
            ui,
            f,
            crate::icons::Icon::Right,
            tr_noop!("Forward"),
            tr_noop!("Forward (Alt+Right)"),
        ) {
            ui_state.go_forward(now);
        }
        if ui_state.changed_only && !searching {
            ui.label(RichText::new(tr("Changed settings")).strong());
        } else if !searching {
            let place = match ui_state.current {
                Some(h) if ui_state.section != Section::Keyboard => {
                    format!("{} › {}", tr(ui_state.section.title()), tr(h))
                }
                _ => tr(ui_state.section.title()).to_string(),
            };
            ui.label(RichText::new(place).strong());
        }
    });
}

const ZOOM_LABEL: &str = "UI zoom";

fn lenient_number(s: &str) -> Option<f64> {
    let t: String = s
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            ',' => '.',
            '−' => '-',
            c => c,
        })
        .collect();
    let end = t
        .char_indices()
        .find(|&(i, c)| !(c.is_ascii_digit() || c == '.' || (i == 0 && (c == '-' || c == '+'))))
        .map_or(t.len(), |(i, _)| i);
    t[..end].parse().ok()
}

fn zoom_value(
    ui: &mut egui::Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    label: egui::Id,
) -> bool {
    let buf_id = ui.scope_id().with("ui_zoom_drag");
    let held: Option<f32> = ui.data(|d| d.get_temp(buf_id));
    let mut v = held.unwrap_or(*value);
    let r = ui
        .add(
            egui::DragValue::new(&mut v)
                .range(range)
                .speed(0.005)
                .fixed_decimals(2)
                .custom_parser(lenient_number),
        )
        .labelled_by(label);
    let mut changed = false;
    if r.dragged() {
        ui.data_mut(|d| d.insert_temp(buf_id, v));
    } else {
        if held.is_some() {
            ui.data_mut(|d| d.remove::<f32>(buf_id));
        }
        if held.is_some() || r.changed() {
            let v = (v * 100.0).round() / 100.0;
            if (v - *value).abs() > f32::EPSILON {
                *value = v;
                changed = true;
            }
        }
    }
    changed
}

fn view_label(v: ViewMode) -> &'static str {
    match v {
        ViewMode::Source => tr("Source"),
        ViewMode::Live => tr("Live"),
        ViewMode::Split => tr("Split"),
        ViewMode::Preview => tr("Preview"),
    }
}

pub fn rgb_row(ui: &mut egui::Ui, value: &mut String, auto: Color32, label: egui::Id) -> bool {
    let set = iron_sheets_app_core::settings_model::parse_rgb(value)
        .map(|[r, g, b]| Color32::from_rgb(r, g, b));
    let mut c = set.unwrap_or(auto);
    let r =
        egui::color_picker::color_edit_button_srgba(ui, &mut c, egui::color_picker::Alpha::Opaque)
            .labelled_by(label);
    let mut changed = false;
    if r.changed() {
        *value = format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
        changed = true;
    }
    if set.is_none() {
        ui.weak(tr("automatic"));
    } else if ui
        .small_button(tr("Automatic"))
        .on_hover_text(tr("Use a colour picked for you"))
        .clicked()
    {
        value.clear();
        changed = true;
    }
    changed
}

fn newtab_buttons(ui: &mut egui::Ui, cfg: &mut AppConfig, label: egui::Id) -> bool {
    use iron_sheets_app_core::setting_cmds::{entry_command, entry_off, newtab_label};
    let pick_id = egui::Id::NULL.with("newtab_button_pick");
    let mut query: String = ui.data_mut(|d| d.get_temp(pick_id).unwrap_or_default());
    let found: Vec<(&'static str, String)> = if query.trim().is_empty() {
        Vec::new()
    } else {
        let all: Vec<_> = iron_sheets_app_core::setting_cmds::newtab_entries(cfg)
            .filter(|(id, _)| !cfg.newtab_buttons.iter().any(|b| b == id))
            .collect();
        iron_sheets_core::fuzzy::fuzzy_rank(
            &query,
            all.iter().enumerate().map(|(i, e)| (i, e.1.as_str())),
            8,
        )
        .into_iter()
        .map(|(i, _)| all[i].clone())
        .collect()
    };
    let empty = iron_sheets_app_core::tabs::Tabs::default();
    let cmds = cfg.newtab_buttons.iter();
    let state: Vec<(bool, bool)> = cmds
        .map(|id| (entry_off(id, cfg), entry_command(id, cfg, &empty).is_some()))
        .collect();
    let list = &mut cfg.newtab_buttons;
    let (mut moved, mut removed, mut added) = (None, None, None);
    let mut rows = Vec::new();
    let mut dragged = None;
    ui.vertical(|ui| {
        let n = list.len();
        for (i, id) in list.iter().enumerate() {
            let (off, shown) = state[i];
            if off {
                rows.push(rows.last().copied().unwrap_or(f32::NEG_INFINITY));
                continue;
            }
            let name = newtab_label(id).unwrap_or_else(|| id.clone());
            let row = ui.horizontal_wrapped(|ui| {
                for (delta, icon, tip, ok) in [
                    (-1, crate::icons::Icon::Up, tr("Move {name} up"), i > 0),
                    (
                        1,
                        crate::icons::Icon::Down,
                        tr("Move {name} down"),
                        i + 1 < n,
                    ),
                ] {
                    let tip = fill(tip, &[("name", &name)]);
                    if ui
                        .add_enabled(ok, |ui: &mut egui::Ui| crate::icons::button(ui, icon, &tip))
                        .clicked()
                    {
                        moved = Some((i, i.saturating_add_signed(delta)));
                    }
                }
                let r = ui
                    .add(
                        egui::Label::new(&name)
                            .selectable(false)
                            .sense(egui::Sense::drag()),
                    )
                    .on_hover_cursor(egui::CursorIcon::Grab);
                if r.drag_stopped() {
                    dragged = Some(i);
                }
                if !shown {
                    ui.weak(tr("not available on the new-tab page"));
                }
                let tip = fill(tr("Remove {item}"), &[("item", &name)]);
                if crate::icons::button(ui, crate::icons::Icon::Close, &tip).clicked() {
                    removed = Some(i);
                }
            });
            rows.push(row.response.rect.bottom());
        }
        ui.horizontal_wrapped(|ui| {
            let r = ui
                .add(
                    egui::TextEdit::singleline(&mut query)
                        .hint_text(tr("Add a button: search the palette commands"))
                        .desired_width(260.0),
                )
                .labelled_by(label);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if enter && let Some((id, _)) = found.first() {
                added = Some(*id);
                r.request_focus();
            }
        });
        for (id, title) in &found {
            if ui.button(title).clicked() {
                added = Some(*id);
            }
        }
    });
    if let (Some(from), Some(p)) = (dragged, ui.ctx().pointer_interact_pos()) {
        let to = rows
            .iter()
            .position(|&b| p.y < b)
            .unwrap_or(rows.len().saturating_sub(1));
        moved = Some((from, to));
    }
    let mut changed = false;
    if let Some((from, to)) = moved.filter(|(f, t)| f != t && *t < list.len()) {
        let id = list.remove(from);
        list.insert(to, id);
        changed = true;
    }
    if let Some(i) = removed {
        list.remove(i);
        changed = true;
    }
    if let Some(id) = added {
        list.push(id.to_string());
        query.clear();
        changed = true;
    }
    ui.data_mut(|d| d.insert_temp(pick_id, query));
    changed
}

fn pick_row(
    ui: &mut egui::Ui,
    id: &'static str,
    cur: &mut String,
    list: &[String],
    label: egui::Id,
    commands: &mut Vec<iron_sheets_app_core::command::Command>,
) -> bool {
    let short = |s: &str| {
        if s.chars().count() > 48 {
            format!("{}\u{2026}", s.chars().take(47).collect::<String>())
        } else {
            s.to_string()
        }
    };
    let mut changed = false;
    let shown = if cur.is_empty() {
        tr("Random").to_string()
    } else {
        short(cur)
    };
    egui::ComboBox::from_id_salt(id)
        .icon(combo_icon(id))
        .selected_text(shown)
        .show_ui(ui, |ui| {
            if ui.selectable_label(cur.is_empty(), tr("Random")).clicked() {
                cur.clear();
                changed = true;
            }
            let row = egui::vec2(0.0, ui.spacing().interact_size.y);
            for s in list {
                let at = egui::Rect::from_min_size(ui.cursor().min, row);
                if !ui.is_rect_visible(at.expand2(egui::vec2(1.0, row.y))) {
                    ui.allocate_space(row);
                    continue;
                }
                let text = short(s);
                let r = ui.selectable_label(cur == s, &text);
                let r = if text == *s { r } else { r.on_hover_text(s) };
                if r.clicked() {
                    *cur = s.clone();
                    changed = true;
                }
            }
        })
        .response
        .labelled_by(label);
    if ui
        .button(tr("Preview"))
        .on_hover_text(tr("Open a new tab to see the new-tab page"))
        .clicked()
    {
        commands.push(iron_sheets_app_core::command::Command::NewTab);
    }
    changed
}

fn math_syntax_name(v: MathSyntax) -> &'static str {
    match v {
        MathSyntax::Auto => tr("Auto"),
        MathSyntax::Typst => "Typst",
        MathSyntax::Latex => "LaTeX",
    }
}

fn color_row(
    ui: &mut egui::Ui,
    cfg: &mut AppConfig,
    key: &'static str,
    (theme, snippets): (Option<&ThemeFile>, &[ThemeFile]),
    system_contrast: bool,
) -> bool {
    let mut changed = false;
    let hc = cfg.high_contrast || system_contrast;
    for dark in [true, false] {
        let name = if dark { tr("Dark") } else { tr("Light") };
        let eff = iron_sheets_app_core::effective::effective(cfg, theme, snippets);
        let model = crate::theme::Theme::model_for(&eff, dark, hc);
        drop(eff);
        let Some(shown) = model.color_of(key) else {
            continue;
        };
        let pend_id = ui.scope_id().with(("color_pending", key, dark));
        let pending: Option<Color32> = ui.data(|d| d.get_temp(pend_id));
        let mut c = pending.unwrap_or_else(|| crate::theme::color32(shown));
        ui.label(name);
        let r = egui::color_picker::color_edit_button_srgba(
            ui,
            &mut c,
            egui::color_picker::Alpha::Opaque,
        );
        r.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                fill(tr("{theme} colour"), &[("theme", name)]),
            )
        });
        if r.changed() {
            ui.data_mut(|d| d.insert_temp(pend_id, c));
        } else if pending.is_some() && !ui.input(|i| i.pointer.any_down()) {
            ui.data_mut(|d| d.remove::<Color32>(pend_id));
            let hex = format_hex(Rgba::rgb(c.r(), c.g(), c.b()));
            let map = if dark {
                &mut cfg.colors_dark
            } else {
                &mut cfg.colors_light
            };
            if map.get(key) != Some(&hex) {
                map.insert(key.to_string(), hex);
                changed = true;
            }
        }
        let map = if dark {
            &mut cfg.colors_dark
        } else {
            &mut cfg.colors_light
        };
        if map.contains_key(key)
            && ui
                .small_button(tr("Reset"))
                .on_hover_text(fill(
                    tr("Back to the {theme} theme's own colour"),
                    &[("theme", name)],
                ))
                .clicked()
        {
            map.remove(key);
            changed = true;
        }
        if !matches!(key, "accent" | "editor_bg") {
            let ratio = contrast_ratio(shown, model.ui.panel_fill);
            if ratio < 3.0 {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    fill(
                        tr("low contrast ({ratio}:1)"),
                        &[("ratio", &format!("{ratio:.1}"))],
                    ),
                );
            }
        }
        ui.add_space(8.0);
    }
    changed
}

fn combo_icon(
    id: &'static str,
) -> impl FnOnce(&egui::Ui, egui::Rect, &egui::style::WidgetVisuals, bool) + 'static {
    move |ui, rect, visuals, open| {
        let t = crate::anim::bool_t(
            ui,
            egui::Id::NULL.with(("combo_chevron", id)),
            open,
            crate::anim::Group::Menus,
        );
        crate::anim::arrow(ui.painter(), rect.center(), t, visuals.fg_stroke.color);
    }
}

fn differs(state: &mut Lent, ui_state: &mut SettingsUi, it: &Item) -> bool {
    let def = ui_state.defaults.get_or_insert_with(Default::default);
    iron_sheets_app_core::settings_model::reset_item(
        &it.kind,
        (&mut state.config, def),
        &mut state.workspace,
        false,
    )
}

fn item_row(ui: &mut egui::Ui, state: &mut Lent, ui_state: &mut SettingsUi, it: &Item) -> bool {
    let parent_off = iron_sheets_app_core::settings_model::parent_switch(it.label)
        .is_some_and(|f| !*f(&mut state.config));
    if parent_off
        || iron_sheets_app_core::settings_model::needs_professional(it.label)
            && !state.config.professional
    {
        return ui
            .add_enabled_ui(false, |ui| item_row_inner(ui, state, ui_state, it))
            .inner;
    }
    item_row_inner(ui, state, ui_state, it)
}

fn help_inline(it: &Item) -> bool {
    let typed = matches!(
        it.kind,
        Kind::Lines(..)
            | Kind::WsLines(..)
            | Kind::WsText(_)
            | Kind::Path(..)
            | Kind::Text(_)
            | Kind::DailyRoot
    );
    typed
        || it.section == Section::Extensions
            && matches!(it.kind, Kind::Bool(_))
            && !it.label.starts_with(' ')
}

fn item_row_inner(
    ui: &mut egui::Ui,
    state: &mut Lent,
    ui_state: &mut SettingsUi,
    it: &Item,
) -> bool {
    let mut changed = false;
    state.shows_live |= live_row(&it.kind);
    let inline = help_inline(it) && !it.help.is_empty();
    let tip = |r: egui::Response| {
        if inline || it.help.is_empty() {
            r
        } else {
            r.on_hover_text(tr(it.help))
        }
    };
    ui.horizontal_wrapped(|ui| {
        (|ui: &mut egui::Ui| {
            let cfg = &mut state.config;
            let label = if it.restart {
                fill(
                    tr("{label} (applies after restart)"),
                    &[("label", tr(it.label))],
                )
            } else {
                tr(it.label).to_string()
            };
            let lab = match &it.kind {
                Kind::Bool(f) => {
                    let r = tip(ui.checkbox(f(cfg), label));
                    changed |= r.changed();
                    None
                }
                _ => Some(ui.label(label)),
            };
            let Some(lab) = lab else { return };
            let lab = tip(lab);
            match &it.kind {
                Kind::Bool(_) => {}
                Kind::F32(f, lo, hi) if it.label == ZOOM_LABEL => {
                    changed |= zoom_value(ui, f(cfg), *lo..=*hi, lab.id);
                }
                Kind::F32(f, lo, hi) => {
                    let r = ui
                        .add(
                            egui::DragValue::new(f(cfg))
                                .range(*lo..=*hi)
                                .speed(((*hi - *lo) / 200.0).max(0.005))
                                .max_decimals(2)
                                .custom_parser(lenient_number),
                        )
                        .labelled_by(lab.id);
                    changed |= r.changed();
                }
                Kind::U32(f, lo, hi) => {
                    let speed = (f64::from(*hi - *lo) / 200.0).max(1.0);
                    let r = ui
                        .add(
                            egui::DragValue::new(f(cfg))
                                .range(*lo..=*hi)
                                .speed(speed)
                                .custom_parser(lenient_number),
                        )
                        .labelled_by(lab.id);
                    changed |= r.changed();
                }
                Kind::Slider(f, lo, hi) => {
                    let r = ui
                        .add(egui::Slider::new(f(cfg), *lo..=*hi))
                        .labelled_by(lab.id);
                    changed |= r.drag_stopped() || (r.changed() && !r.dragged());
                }
                Kind::DailyRoot => {
                    let cur = if cfg.daily_root.is_empty() {
                        tr("First folder").to_string()
                    } else {
                        let ws = &state.workspace;
                        ws.roots
                            .iter()
                            .position(|r| *r.to_string_lossy() == cfg.daily_root)
                            .map_or_else(|| cfg.daily_root.clone(), |i| ws.root_label(i))
                    };
                    egui::ComboBox::from_id_salt("opt_dailyroot")
                        .icon(combo_icon("opt_dailyroot"))
                        .selected_text(cur)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(cfg.daily_root.is_empty(), tr("First folder"))
                                .clicked()
                            {
                                cfg.daily_root.clear();
                                changed = true;
                            }
                            for (i, r) in state.workspace.roots.iter().enumerate() {
                                let s = r.to_string_lossy();
                                if ui
                                    .selectable_label(
                                        cfg.daily_root == *s,
                                        state.workspace.root_label(i),
                                    )
                                    .on_hover_text(s.as_ref())
                                    .clicked()
                                {
                                    cfg.daily_root = s.into_owned();
                                    changed = true;
                                }
                            }
                        })
                        .response
                        .labelled_by(lab.id);
                }
                Kind::Theme => {
                    let cur = if cfg.theme_file.is_empty() {
                        tr("Default").to_string()
                    } else {
                        ui_state
                            .theme
                            .as_ref()
                            .map_or_else(|| cfg.theme_file.clone(), |t| t.name.clone())
                    };
                    let r = egui::ComboBox::from_id_salt("opt_theme")
                        .icon(combo_icon("opt_theme"))
                        .selected_text(cur)
                        .show_ui(ui, |ui| {
                            let list = ui_state
                                .theme_list
                                .get_or_insert_with(|| iron_sheets_core::themes::list(&state.dirs));
                            if ui
                                .selectable_label(cfg.theme_file.is_empty(), tr("Default"))
                                .clicked()
                            {
                                cfg.theme_file.clear();
                                changed = true;
                            }
                            for (id, name) in list.iter() {
                                if ui.selectable_label(cfg.theme_file == *id, name).clicked() {
                                    cfg.theme_file = id.clone();
                                    changed = true;
                                }
                            }
                        });
                    if r.inner.is_none() {
                        ui_state.theme_list = None;
                    }
                    r.response.labelled_by(lab.id);
                    if ui
                        .small_button(tr("Themes"))
                        .on_hover_text(tr(
                            "Open the folder with your theme files in the file manager",
                        ))
                        .clicked()
                    {
                        state
                            .commands
                            .push(iron_sheets_app_core::command::Command::OpenThemesFolder);
                    }
                }
                Kind::Snippets => {
                    let list = ui_state.snippet_list.get_or_insert_with(|| {
                        iron_sheets_core::themes::list_snippets(&state.dirs)
                    });
                    let missing: Vec<String> = cfg
                        .snippets
                        .iter()
                        .filter(|id| !list.contains(id))
                        .cloned()
                        .collect();
                    if list.is_empty() && missing.is_empty() {
                        ui.weak(tr("none in the snippets folder"));
                    }
                    for id in list.iter().chain(&missing) {
                        let mut on = cfg.snippets.contains(id);
                        let label = if missing.contains(id) {
                            fill(tr("{id} (missing)"), &[("id", &id.clone())])
                        } else {
                            id.clone()
                        };
                        if ui.checkbox(&mut on, label).changed() {
                            cfg.snippets.retain(|s| s != id);
                            if on {
                                cfg.snippets.push(id.clone());
                                cfg.snippets.sort();
                            }
                            changed = true;
                        }
                    }
                    if ui
                        .small_button(tr("Snippets"))
                        .on_hover_text(tr(
                            "Open the folder with your snippet files in the file manager",
                        ))
                        .clicked()
                    {
                        state
                            .commands
                            .push(iron_sheets_app_core::command::Command::OpenSnippetsFolder);
                    }
                    if ui
                        .small_button(tr("Reload"))
                        .on_hover_text(tr("Read the theme and snippet files again"))
                        .clicked()
                    {
                        state
                            .commands
                            .push(iron_sheets_app_core::command::Command::ReloadThemes);
                    }
                }
                Kind::View => {
                    let (cur, live) = (cfg.default_view, cfg.module_live);
                    egui::ComboBox::from_id_salt("opt_view")
                        .icon(combo_icon("opt_view"))
                        .selected_text(view_label(cur))
                        .show_ui(ui, |ui| {
                            for v in [
                                ViewMode::Source,
                                ViewMode::Live,
                                ViewMode::Split,
                                ViewMode::Preview,
                            ]
                            .into_iter()
                            .filter(|&v| v != ViewMode::Live || live)
                            {
                                changed |= ui
                                    .selectable_value(&mut cfg.default_view, v, view_label(v))
                                    .changed();
                            }
                        })
                        .response
                        .labelled_by(lab.id);
                }
                Kind::MathSyntax => {
                    egui::ComboBox::from_id_salt("opt_mathsyntax")
                        .icon(combo_icon("opt_mathsyntax"))
                        .selected_text(math_syntax_name(cfg.math_syntax))
                        .show_ui(ui, |ui| {
                            for v in [MathSyntax::Auto, MathSyntax::Typst, MathSyntax::Latex] {
                                changed |= ui
                                    .selectable_value(&mut cfg.math_syntax, v, math_syntax_name(v))
                                    .changed();
                            }
                        })
                        .response
                        .labelled_by(lab.id);
                }
                Kind::Choice(f, list) => {
                    let cur = f(cfg).id().to_owned();
                    let list: Vec<_> = list
                        .iter()
                        .filter(|(id, _)| {
                            iron_sheets_app_core::setting_cmds::choice_offered(id, cfg)
                        })
                        .collect();
                    let (shown, text) =
                        **list.iter().find(|(id, _)| *id == cur).unwrap_or(&list[0]);
                    let cur = if cur.is_empty() { shown } else { cur.as_str() };
                    egui::ComboBox::from_id_salt(it.label)
                        .icon(combo_icon(it.label))
                        .selected_text(tr(text))
                        .show_ui(ui, |ui| {
                            for (id, label) in list.iter().copied() {
                                if ui.selectable_label(cur == *id, tr(label)).clicked()
                                    && cur != *id
                                {
                                    f(cfg).set_id(id);
                                    changed = true;
                                }
                            }
                        })
                        .response
                        .labelled_by(lab.id);
                }
                Kind::Text(f) => {
                    changed |= text_field(ui, &mut ui_state.text_edits, it.label, f(cfg), lab.id).1;
                }
                Kind::Path(f, k) => {
                    let (r, commit) =
                        text_field(ui, &mut ui_state.text_edits, it.label, f(cfg), lab.id);
                    changed |= commit;
                    browse_button(
                        ui,
                        ui_state,
                        it.label,
                        *k,
                        &state.workspace.roots,
                        &mut state.status,
                    );
                    let cur = f(cfg).clone();
                    let at = Places {
                        base: &state.dirs.config,
                        roots: &state.workspace.roots,
                        index: &state.index,
                    };
                    let preset = cur == *f(&mut AppConfig::default());
                    if let Some(n) = (!r.has_focus() && !preset)
                        .then(|| path_hint(ui, ui_state, &at, &cur, *k))
                        .flatten()
                    {
                        *f(cfg) = n;
                        changed = true;
                    }
                    content_hint(ui, ui_state, it.label, &cur, (*k, at.base));
                }
                Kind::Action(button, cmd) => {
                    if ui.button(tr(button)).labelled_by(lab.id).clicked() {
                        state.commands.push(cmd());
                    }
                }
                Kind::AppLinks => app_links_row(ui, state),
                Kind::Rgb(f) => {
                    #[cfg(feature = "collab")]
                    let auto = {
                        changed |= iron_sheets_app_core::collab::session::ensure_seed(cfg);
                        let [r, g, b] = iron_sheets_app_core::collab::session::auto_color(cfg);
                        Color32::from_rgb(r, g, b)
                    };
                    #[cfg(not(feature = "collab"))]
                    let auto = Color32::GRAY;
                    changed |= rgb_row(ui, f(cfg), auto, lab.id);
                }
                Kind::Color(key) => {
                    let files = (ui_state.theme.as_ref(), ui_state.snippets.as_slice());
                    changed |= color_row(ui, cfg, key, files, state.system_contrast);
                }
                Kind::NewtabQuote => {
                    #[cfg(feature = "quotes")]
                    {
                        state.wants_lists = true;
                        let list = state.quotes.clone();
                        let cur = &mut state.config.newtab_quote;
                        changed |= pick_row(ui, it.label, cur, &list, lab.id, &mut state.commands);
                    }
                }
                Kind::NewtabButtons => {
                    changed |= newtab_buttons(ui, cfg, lab.id);
                }
                Kind::NewtabImage => {
                    state.wants_lists = true;
                    let list = state.images.clone();
                    let cur = &mut state.config.newtab_image_pick;
                    changed |= pick_row(ui, it.label, cur, &list, lab.id, &mut state.commands);
                }
                Kind::SidebarViews => {
                    ui.vertical(|ui| {
                        let layout = iron_sheets_app_core::settings_model::sidebar_layout(
                            &cfg.sidebar_views,
                        );
                        let on: Vec<(usize, bool)> = layout
                            .iter()
                            .map(|o| !iron_sheets_app_core::modules::view_off(cfg, o.0))
                            .enumerate()
                            .filter(|o| o.1)
                            .collect();
                        for (n, &(i, _)) in on.iter().enumerate() {
                            let (v, shown) = layout[i];
                            let to = |k: Option<usize>| Some(on.get(k?)?.0 as isize - i as isize);
                            let (up, down) = (to(n.checked_sub(1)), to(Some(n + 1)));
                            let name = crate::sidebar::label(v);
                            ui.horizontal(|ui| {
                                for (delta, icon, dir) in [
                                    (up, crate::icons::Icon::Up, tr("Move {name} up")),
                                    (down, crate::icons::Icon::Down, tr("Move {name} down")),
                                ] {
                                    let r = ui
                                        .add_enabled_ui(delta.is_some(), |ui| {
                                            crate::icons::button(
                                                ui,
                                                icon,
                                                &fill(dir, &[("name", name)]),
                                            )
                                        })
                                        .inner;
                                    if r.clicked() {
                                        iron_sheets_app_core::settings_model::move_sidebar_view(
                                            &mut cfg.sidebar_views,
                                            v,
                                            delta.unwrap_or(0),
                                        );
                                        changed = true;
                                    }
                                }
                                let mut on = shown;
                                if ui.checkbox(&mut on, name).changed() {
                                    iron_sheets_app_core::settings_model::set_sidebar_view_shown(
                                        &mut cfg.sidebar_views,
                                        v,
                                        on,
                                    );
                                    changed = true;
                                }
                            });
                        }
                    });
                }
                Kind::Lines(f, pk) => {
                    let at = Places {
                        base: &state.dirs.config,
                        roots: &state.workspace.roots,
                        index: &state.index,
                    };
                    let hints = match_hints(ui.ctx(), it.label, (cfg, &state.modules), &at);
                    changed |= lines_row(
                        ui,
                        (ui_state, &mut state.status),
                        (it.label, lab.id, *pk),
                        (&at, &hints),
                        f(cfg),
                    );
                }
                Kind::WsLines(f, pk) => {
                    let roots = state.workspace.roots.clone();
                    let at = Places {
                        base: &state.dirs.config,
                        roots: &roots,
                        index: &state.index,
                    };
                    changed |= lines_row(
                        ui,
                        (ui_state, &mut state.status),
                        (it.label, lab.id, *pk),
                        (&at, &[]),
                        f(&mut state.workspace),
                    );
                }
                Kind::WsText(f) => {
                    let r = ui
                        .add(
                            egui::TextEdit::singleline(f(&mut state.workspace))
                                .hint_text(tr("none"))
                                .desired_width(260.0),
                        )
                        .labelled_by(lab.id);
                    if r.lost_focus() {
                        changed = true;
                    }
                }
                #[cfg(feature = "git")]
                Kind::GitRepos => {
                    changed |= git_repos_row(ui, state);
                }
                #[cfg(feature = "spell")]
                Kind::SpellLangs => {
                    use iron_sheets_app_core::spell::{LangState, SpellModule};
                    let langs = state
                        .modules
                        .get::<SpellModule>(iron_sheets_app_core::modules::SPELL)
                        .map(|m| m.langs().map(<[_]>::to_vec));
                    ui.vertical(|ui| match langs {
                        None => {
                            ui.weak(tr("Turn Spell check on to see the dictionaries."));
                        }
                        Some(None) => {
                            ui.weak(tr("Searching the folders..."));
                        }
                        Some(Some(l)) if l.is_empty() => {
                            ui.weak(tr("No dictionary found in these folders."));
                        }
                        Some(Some(l)) => {
                            for lang in l {
                                let mut on = lang.state != LangState::Off;
                                let note = match &lang.state {
                                    LangState::Failed(e) => {
                                        fill(tr(" (not usable: {error})"), &[("error", &e.clone())])
                                    }
                                    LangState::Loaded { ms } if *ms > 0 => {
                                        fill(tr(" ({ms} ms to load)"), &[("ms", &ms.to_string())])
                                    }
                                    _ => String::new(),
                                };
                                if ui.checkbox(&mut on, format!("{}{note}", lang.id)).changed() {
                                    let off = &mut cfg.spell_langs_off;
                                    off.retain(|i| *i != lang.id);
                                    if !on {
                                        off.push(lang.id.clone());
                                    }
                                    changed = true;
                                }
                            }
                        }
                    });
                }
                #[cfg(feature = "spell-download")]
                Kind::SpellDownload => {
                    changed |= spell_download_row(
                        ui,
                        &mut state.modules,
                        &mut state.commands,
                        &mut cfg.spell_langs_off,
                        lab.id,
                    );
                }
                #[cfg(feature = "spell")]
                Kind::SpellWords => {
                    spell_words_row(
                        ui,
                        &mut state.modules,
                        &mut state.commands,
                        (ui_state, it.label),
                        lab.id,
                    );
                }
                #[cfg(feature = "plugins")]
                Kind::Plugins => {
                    changed |= plugins_row(
                        ui,
                        cfg,
                        &state.modules,
                        &mut state.commands,
                        &state.dirs,
                        &mut state.status,
                    );
                }
            }
        })(ui);
        let cfg = &mut state.config;
        let def = ui_state.defaults.get_or_insert_with(Default::default);
        if iron_sheets_app_core::settings_model::reset_item(
            &it.kind,
            (cfg, def),
            &mut state.workspace,
            false,
        ) && crate::icons::button(ui, crate::icons::Icon::Undo, tr("Reset to default")).clicked()
        {
            iron_sheets_app_core::settings_model::reset_item(
                &it.kind,
                (cfg, def),
                &mut state.workspace,
                true,
            );
            changed = true;
        }
        if changed {
            state.route_config(ui_state.scope_workspace);
        }
        changed |= scope_mark(ui, state, ui_state, it);
    });
    if inline {
        ui.label(RichText::new(tr(it.help)).small().weak());
    }
    match iron_sheets_app_core::settings_model::example(it.label, &state.config)
        .or_else(|| attachment_example(it.label, state).map(Ok))
    {
        Some(Ok(ex)) => {
            ui.label(RichText::new(ex).small());
        }
        Some(Err(e)) => {
            ui.colored_label(ui.visuals().warn_fg_color, RichText::new(e).small());
        }
        None => {}
    }
    ui.add_space(4.0);
    changed
}

fn live_row(kind: &Kind) -> bool {
    match kind {
        Kind::Lines(..) | Kind::WsLines(..) | Kind::Path(..) => true,
        #[cfg(feature = "git")]
        Kind::GitRepos => true,
        #[cfg(feature = "spell")]
        Kind::SpellLangs | Kind::SpellWords => true,
        #[cfg(feature = "spell-download")]
        Kind::SpellDownload => true,
        #[cfg(feature = "plugins")]
        Kind::Plugins => true,
        _ => false,
    }
}

fn scope_mark(ui: &mut egui::Ui, state: &mut Lent, ui_state: &mut SettingsUi, it: &Item) -> bool {
    use iron_sheets_app_core::settings_model::{keys_scope, row_keys};
    let keys = ui_state
        .row_keys
        .entry(it.label)
        .or_insert_with(|| row_keys(&it.kind));
    let pinned = keys
        .iter()
        .any(|k| state.workspace.settings.contains_key(k));
    if pinned {
        ui.label(RichText::new(tr("Set for this workspace")).small().strong());
        let reset = ui
            .small_button(tr("Use the value for all workspaces"))
            .on_hover_text(tr("Follow the setting for all workspaces again"))
            .clicked();
        if reset {
            state
                .config
                .unpin(&state.config_global, &mut state.workspace.settings, keys);
            state.session_dirty_at = Some(Instant::now());
        }
        return reset;
    }
    if ui_state.scope_workspace && keys_scope(keys) == Some(false) {
        ui.label(
            RichText::new(tr("Applies to all workspaces"))
                .small()
                .weak(),
        );
    }
    false
}

fn text_field(
    ui: &mut egui::Ui,
    edits: &mut std::collections::HashMap<&'static str, String>,
    label: &'static str,
    value: &mut String,
    lab: egui::Id,
) -> (egui::Response, bool) {
    let mut text = edits.get(label).unwrap_or(value).clone();
    let r = ui
        .add(
            egui::TextEdit::singleline(&mut text)
                .hint_text(tr("none"))
                .desired_width(260.0),
        )
        .labelled_by(lab);
    if r.has_focus() {
        edits.insert(label, text);
        return (r, false);
    }
    let commit = edits.remove(label).is_some();
    if commit {
        *value = text;
    }
    (r, commit)
}

#[cfg(feature = "spell")]
fn word_list(ui_state: &SettingsUi) -> iron_sheets_app_core::spell::WordList {
    use iron_sheets_app_core::spell::WordList;
    if ui_state.scope_workspace {
        WordList::Workspace
    } else {
        WordList::Everywhere
    }
}

fn commit_line_edits(state: &mut AppState) -> bool {
    state.settings.finish_edit();
    let edits = std::mem::take(&mut state.settings.edits_done);
    let typed = std::mem::take(&mut state.settings.lines_text);
    let kind = |label: &str| ITEMS.iter().find(|it| it.label == label).map(|it| &it.kind);
    let mut changed = false;
    for e in &edits {
        changed |= match kind(e.label) {
            Some(Kind::Lines(f, _)) => commit_line(f(&mut state.config), e),
            Some(Kind::WsLines(f, _)) => commit_line(f(&mut state.workspace), e),
            _ => false,
        };
    }
    for (label, text) in &typed {
        changed |= match kind(label) {
            Some(Kind::Lines(f, _)) => add_line(f(&mut state.config), text),
            Some(Kind::WsLines(f, _)) => add_line(f(&mut state.workspace), text),
            #[cfg(feature = "spell")]
            Some(Kind::SpellWords) => {
                let list = word_list(&state.settings);
                if let Some(sp) = spell_module(&mut state.modules) {
                    text.split_whitespace().for_each(|w| sp.add_word(list, w));
                }
                false
            }
            _ => false,
        };
    }
    if changed {
        state.session_dirty_at = Some(Instant::now());
    }
    changed
}

pub fn commit_text_edits(state: &mut AppState) -> bool {
    let lines = commit_line_edits(state);
    let edits = std::mem::take(&mut state.settings.text_edits);
    for (label, text) in &edits {
        if let Some(Kind::Text(f) | Kind::Path(f, _)) = ITEMS
            .iter()
            .find(|it| it.label == *label)
            .map(|it| &it.kind)
        {
            *f(&mut state.config) = text.clone();
        }
    }
    let changed = lines || !edits.is_empty();
    if changed {
        state.route_config(state.settings.scope_workspace);
    }
    changed
}

fn lines_row(
    ui: &mut egui::Ui,
    (ui_state, status): (&mut SettingsUi, &mut iron_sheets_app_core::state::Status),
    (label, lab_id, pk): (&'static str, egui::Id, Option<PathKind>),
    (at, hints): (&Places, &[Option<(String, bool)>]),
    list: &mut Vec<String>,
) -> bool {
    let mut changed = false;
    ui.vertical(|ui| {
        let (mut remove, mut hint) = (None, None);
        for (i, e) in list.iter().enumerate() {
            ui.horizontal_wrapped(|ui| {
                if ui_state.editing.as_ref().is_some_and(|x| x.is(label, e)) {
                    let lost = edit_text(ui, &mut ui_state.editing, e);
                    let browsed =
                        pk.is_some_and(|k| browse_button(ui, ui_state, label, k, at.roots, status));
                    if lost && !browsed && ui_state.browse.is_none() {
                        ui_state.finish_edit();
                    }
                    return;
                }
                if item_text(ui, e) {
                    ui_state.start_edit(label, e);
                }
                let tip = fill(tr("Remove {item}"), &[("item", e)]);
                if crate::icons::button(ui, crate::icons::Icon::Close, &tip).clicked() {
                    remove = Some(e.clone());
                }
                if let Some(n) = pk.and_then(|k| path_hint(ui, ui_state, at, e, k)) {
                    hint = Some(LineEdit {
                        text: n,
                        ..LineEdit::new(label, e)
                    });
                }
                if let Some(k) = pk {
                    content_hint(ui, ui_state, label, e, (k, at.base));
                }
                let missing = pk.is_some_and(|k| {
                    matches!(
                        ui_state.path_states.get(&(e.clone(), k)),
                        Some(PathState::Missing | PathState::Outside(_))
                    )
                });
                if let Some(Some((text, warn))) = hints.get(i).filter(|_| !missing) {
                    let text = RichText::new(text).small();
                    if *warn {
                        ui.colored_label(ui.visuals().warn_fg_color, text);
                    } else {
                        ui.weak(text);
                    }
                }
            });
        }
        for e in ui_state.take_done(label).iter().chain(&hint) {
            changed |= commit_line(list, e);
        }
        if let Some(r) = remove {
            changed |= remove_line(list, &r);
        }
        ui.horizontal_wrapped(|ui| {
            let text = ui_state.lines_text.entry(label).or_default();
            let r = ui
                .add(
                    egui::TextEdit::singleline(text)
                        .hint_text(tr("Add, then press Enter"))
                        .desired_width(220.0),
                )
                .labelled_by(lab_id);
            if r.lost_focus() {
                let text = std::mem::take(text);
                let (enter, esc) = ui.input(|i| {
                    (
                        i.key_pressed(egui::Key::Enter),
                        i.key_pressed(egui::Key::Escape),
                    )
                });
                if !esc {
                    changed |= add_line(list, &text);
                }
                if enter {
                    r.request_focus();
                }
            }
            if let Some(k) = pk {
                browse_button(ui, ui_state, label, k, at.roots, status);
            }
        });
    });
    changed
}

#[cfg(feature = "git")]
fn git_repos_row(ui: &mut egui::Ui, state: &mut Lent) -> bool {
    use iron_sheets_app_core::git::GitModule;
    let mut changed = false;
    let Some(git) = state
        .modules
        .get::<GitModule>(iron_sheets_app_core::modules::GIT)
    else {
        ui.weak(tr("Turn Git integration on to see the repositories."));
        return false;
    };
    let roots: Vec<_> = git
        .snapshot()
        .repos
        .iter()
        .map(|r| r.repo_root.clone())
        .collect();
    let hidden = &mut state.workspace.git.hidden_repos;
    ui.vertical(|ui| {
        if roots.is_empty() {
            ui.weak(tr("No repository found in this workspace."));
        }
        for root in roots {
            let mut on = !hidden.contains(&root);
            let name = crate::sidebar::git::repo_label(&root, &state.workspace.roots);
            if ui
                .checkbox(&mut on, name)
                .on_hover_text(root.display().to_string())
                .changed()
            {
                hidden.retain(|h| *h != root);
                if !on {
                    hidden.push(root);
                }
                changed = true;
            }
        }
    });
    changed
}

fn item_text(ui: &mut egui::Ui, text: &str) -> bool {
    let r = ui.add(egui::Label::new(text).sense(egui::Sense::click()));
    let tip = fill(tr("Edit {item}"), &[("item", text)]);
    r.clicked() || crate::icons::button(ui, crate::icons::Icon::Edit, &tip).clicked()
}

fn edit_text(ui: &mut egui::Ui, editing: &mut Option<LineEdit>, old: &str) -> bool {
    let Some(e) = editing.as_mut() else {
        return false;
    };
    let r = ui.add(egui::TextEdit::singleline(&mut e.text).desired_width(260.0));
    r.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::TextInput,
            true,
            fill(tr("Edit {item}"), &[("item", old)]),
        )
    });
    if e.fresh {
        r.request_focus();
        e.fresh = false;
    }
    r.lost_focus()
}

fn browse_button(
    ui: &mut egui::Ui,
    ui_state: &mut SettingsUi,
    label: &'static str,
    kind: PathKind,
    roots: &[std::path::PathBuf],
    status: &mut iron_sheets_app_core::state::Status,
) -> bool {
    let free = ui_state.browse.is_none();
    let mut folder = matches!(kind, PathKind::Folder | PathKind::WsFolder);
    let mut clicked = ui
        .add_enabled(free, egui::Button::new(tr("Browse…")))
        .clicked();
    if kind == PathKind::FileOrFolder
        && ui
            .add_enabled(free, egui::Button::new(tr("Browse folder…")))
            .clicked()
    {
        (clicked, folder) = (true, true);
    }
    if !clicked {
        return false;
    }
    let start = matches!(kind, PathKind::WsFile | PathKind::WsFolder)
        .then(|| roots.first().cloned())
        .flatten();
    let tx = ui_state.start_browse(label);
    let title = tr(label).trim().to_string();
    if let Err(e) = crate::dialogs::pick_path(folder, title, start, ui.ctx().clone(), tx) {
        ui_state.browse = None;
        status.error(fill(
            tr("Cannot open the file dialog: {error}"),
            &[("error", &e.to_string())],
        ));
    }
    true
}

struct Places<'a> {
    base: &'a std::path::Path,
    roots: &'a [std::path::PathBuf],
    index: &'a Arc<RwLock<iron_sheets_core::index::Index>>,
}

fn refresh_folders(ui_state: &mut SettingsUi, index: &Arc<RwLock<iron_sheets_core::index::Index>>) {
    let Some(ix) = index.try_read() else { return };
    let g = ix.generation();
    if ui_state.folders.as_ref().is_some_and(|(old, _)| *old == g) {
        return;
    }
    ui_state.folders = Some((g, note_folders(ix.notes().map(|m| m.rel.as_str()))));
    ui_state.path_states.clear();
}

fn path_hint(
    ui: &mut egui::Ui,
    ui_state: &mut SettingsUi,
    at: &Places<'_>,
    entry: &str,
    kind: PathKind,
) -> Option<String> {
    if kind == PathKind::WsFolder {
        refresh_folders(ui_state, at.index);
    }
    let folders = ui_state
        .folders
        .as_ref()
        .map_or(&[][..], |(_, f)| f.as_slice());
    let st = ui_state
        .path_states
        .entry((entry.to_string(), kind))
        .or_insert_with(|| path_state(entry, kind, at.base, at.roots, folders))
        .clone();
    let warn = ui.visuals().warn_fg_color;
    match st {
        PathState::Ok => None,
        PathState::Missing => {
            ui.colored_label(warn, RichText::new(tr("does not exist")).small());
            None
        }
        PathState::Outside(near) => {
            ui.colored_label(warn, RichText::new(tr("not in this workspace")).small());
            let near = near?;
            let text = fill(tr("Did you mean {folder}?"), &[("folder", &near)]);
            ui.link(RichText::new(text).small())
                .clicked()
                .then_some(near)
        }
    }
}

const COUNT_LIMIT: usize = 200_000;

fn match_hints(
    ctx: &egui::Context,
    label: &str,
    (cfg, modules): (&AppConfig, &iron_sheets_app_core::modules::Registry),
    at: &Places,
) -> Vec<Option<(String, bool)>> {
    #[cfg(not(feature = "spell"))]
    let _ = modules;
    let hint = |text: &str, warn: bool| Some((text.to_string(), warn));
    match label.trim() {
        #[cfg(feature = "spell")]
        "Dictionary folders" => {
            use iron_sheets_app_core::settings_model::expand_home;
            let Some(langs) = modules
                .get::<iron_sheets_app_core::spell::SpellModule>(
                    iron_sheets_app_core::modules::SPELL,
                )
                .and_then(|m| m.langs())
            else {
                return Vec::new();
            };
            cfg.spell_dirs
                .iter()
                .map(|d| {
                    let dir = expand_home(d);
                    if langs.iter().any(|l| l.dic.parent() == Some(dir.as_path())) {
                        None
                    } else {
                        hint(tr("no dictionary used from this folder"), true)
                    }
                })
                .collect()
        }
        "Exclude patterns" => {
            let (roots, pats) = (at.roots.to_vec(), cfg.exclude_globs.clone());
            let key = (roots.clone(), pats.clone());
            let Some(Some(counts)) = crate::file_check::cached(ctx, key, None, move || {
                iron_sheets_core::glob::count_matches(&roots, &pats, COUNT_LIMIT)
            }) else {
                return Vec::new();
            };
            cfg.exclude_globs
                .iter()
                .zip(counts)
                .map(|(p, n)| match (p.trim(), n) {
                    ("", _) => None,
                    (p, _) if p.starts_with('#') => None,
                    (p, 0) if iron_sheets_core::config::DEFAULT_EXCLUDES.contains(&p) => None,
                    (_, 0) => hint(tr("matches nothing"), false),
                    _ => hint(
                        &trn("hides {n} file or folder", "hides {n} files or folders", n),
                        false,
                    ),
                })
                .collect()
        }
        "Excluded words" => {
            let index = at.index.clone();
            let generation = index.try_read().map(|i| i.link_generation());
            let o = iron_sheets_app_core::vlinks::Opts::of(cfg);
            let key = (
                o.exclude.clone(),
                o.folders.clone(),
                o.exclude_folders.clone(),
                o.min_len,
                o.headings,
            );
            let Some(unused) = crate::file_check::cached(ctx, key, generation, move || {
                iron_sheets_app_core::vlinks::unused_excludes(index.read().notes(), &o)
            }) else {
                return Vec::new();
            };
            cfg.vlinks_exclude
                .iter()
                .map(|w| {
                    if unused.contains(w) {
                        hint(tr("matches no note name"), true)
                    } else {
                        None
                    }
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

fn content_hint(
    ui: &mut egui::Ui,
    ui_state: &SettingsUi,
    label: &str,
    entry: &str,
    (kind, config_dir): (PathKind, &std::path::Path),
) {
    use crate::file_check::{Check, result};
    let Some(check) = Check::of_row(label).filter(|_| !entry.trim().is_empty()) else {
        return;
    };
    if matches!(
        ui_state.path_states.get(&(entry.to_string(), kind)),
        Some(PathState::Missing | PathState::Outside(_))
    ) {
        return;
    }
    match result(ui.ctx(), &check.path(entry, config_dir), check) {
        Some(Ok(())) => {}
        Some(Err(e)) => {
            ui.colored_label(ui.visuals().warn_fg_color, RichText::new(e).small());
        }
        None => {
            ui.weak(RichText::new(tr("checking…")).small());
        }
    }
}

fn attachment_example(label: &str, state: &Lent) -> Option<String> {
    if !label.starts_with("Attachment") {
        return None;
    }
    let note = state.active_path.as_deref().filter(|p| {
        iron_sheets_core::FileKind::from_path(p) == iron_sheets_core::FileKind::Markdown
    })?;
    let roots = &state.workspace.roots;
    let (dir, warn) =
        crate::editor::features::paste_image::attachment_dir(&state.config, note, roots);
    let rel = |p: &std::path::Path| {
        roots
            .iter()
            .find_map(|r| p.strip_prefix(r).ok())
            .unwrap_or(p)
            .display()
            .to_string()
    };
    let mut out = fill(
        tr("Pasting into {note} saves {path}"),
        &[
            ("note", &rel(note)),
            ("path", &rel(&dir.join("Pasted image 20261206120000.png"))),
        ],
    );
    if let Some(w) = warn {
        out.push_str(" (");
        out.push_str(w);
        out.push(')');
    }
    Some(out)
}

#[cfg(feature = "plugins")]
#[derive(Clone)]
enum PickedPlugin {
    File(std::path::PathBuf),
    Unavailable,
    Cancelled,
}

#[cfg(feature = "plugins")]
#[derive(Clone, Default)]
struct PluginInstallUi {
    rx: Option<crossbeam_channel::Receiver<PickedPlugin>>,
    replace_id: Option<String>,
    feedback: Option<Result<String, String>>,
    uninstall: Option<(String, String)>,
}

#[cfg(feature = "plugins")]
fn plugin_install_id() -> egui::Id {
    egui::Id::NULL.with("plugins_install_ui")
}

#[cfg(feature = "plugins")]
const SLOW_INSTALL: std::time::Duration = std::time::Duration::from_secs(60);

#[cfg(feature = "plugins")]
enum Installed {
    Done(Box<iron_sheets_core::plugins::Replaced>),
    Asks(Box<iron_sheets_core::plugins::Update>, PathBuf),
}

#[cfg(feature = "plugins")]
type PluginOutcome = Result<Installed, String>;

#[cfg(feature = "plugins")]
#[derive(Clone)]
struct PluginJob {
    replace: Option<String>,
    rx: crossbeam_channel::Receiver<PluginOutcome>,
    since: Instant,
    slow: bool,
}

#[cfg(feature = "plugins")]
fn plugin_jobs_id() -> egui::Id {
    egui::Id::NULL.with("plugin_jobs")
}

#[cfg(feature = "plugins")]
fn plugin_jobs(ctx: &egui::Context) -> Vec<PluginJob> {
    ctx.data(|d| d.get_temp(plugin_jobs_id()))
        .unwrap_or_default()
}

#[cfg(feature = "plugins")]
fn repaint_all(ctx: &egui::Context) {
    let all: Vec<egui::ViewportId> = ctx.input(|i| i.raw.viewports.keys().copied().collect());
    for id in all {
        ctx.request_repaint_of(id);
    }
}

#[cfg(feature = "plugins")]
fn install_failed(status: &mut iron_sheets_app_core::state::Status, error: &str) -> String {
    let msg = fill(tr("Cannot install plugin: {error}"), &[("error", error)]);
    status.error(msg.clone());
    msg
}

#[cfg(feature = "plugins")]
pub fn start_plugin_job(
    ctx: &egui::Context,
    dirs: &iron_sheets_core::paths::AppDirs,
    src: PathBuf,
    replace: Option<String>,
) {
    let (tx, rx) = crossbeam_channel::bounded(1);
    let (dirs, old, wake) = (dirs.clone(), replace.clone(), ctx.clone());
    let _ = std::thread::Builder::new()
        .name("iron-sheets-plugin-install".into())
        .spawn(move || {
            let work = || {
                use iron_sheets_core::plugins::{
                    Replaced, install_plugin, replace_plugin, update_of,
                };
                if let Some(old) = &old {
                    return replace_plugin(old, &src, &dirs).map(|r| Installed::Done(Box::new(r)));
                }
                if let Some(update) = update_of(&src, &dirs)? {
                    return Ok(Installed::Asks(Box::new(update), src.clone()));
                }
                install_plugin(&src, &dirs).map(|manifest| {
                    Installed::Done(Box::new(Replaced {
                        manifest,
                        old_left: None,
                    }))
                })
            };
            if let Ok(done) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)) {
                let _ = tx.send(done);
            }
            drop(tx);
            wake.request_repaint_of(egui::ViewportId::ROOT);
        });
    let mut jobs = plugin_jobs(ctx);
    jobs.push(PluginJob {
        replace,
        rx,
        since: Instant::now(),
        slow: false,
    });
    ctx.data_mut(|d| d.insert_temp(plugin_jobs_id(), jobs));
    repaint_all(ctx);
}

#[cfg(feature = "plugins")]
pub(crate) fn poll_plugin_jobs(state: &mut AppState, ctx: &egui::Context) {
    use crossbeam_channel::TryRecvError;
    for (id, src) in std::mem::take(&mut state.ui.plugin_replace) {
        start_plugin_job(ctx, &state.dirs, src, Some(id));
    }
    let mut jobs = plugin_jobs(ctx);
    if jobs.is_empty() || state.dialogs.current.is_some() {
        return;
    }
    let mut feedback = None;
    jobs.retain_mut(|job| {
        if state.dialogs.current.is_some() {
            return true;
        }
        let done = match job.rx.try_recv() {
            Ok(Ok(Installed::Asks(update, src))) => {
                ask_to_replace(state, ctx, &update, src);
                return false;
            }
            Ok(Ok(Installed::Done(done))) => Ok(*done),
            Ok(Err(e)) => Err(e),
            Err(TryRecvError::Disconnected) => {
                Err(tr("the installation stopped unexpectedly").to_string())
            }
            Err(TryRecvError::Empty) => {
                let waited = job.since.elapsed();
                if !job.slow && waited >= SLOW_INSTALL {
                    job.slow = true;
                    let msg = tr("Installing the plugin takes too long; it may still finish");
                    state.status.error(msg);
                    feedback = Some(Err(msg.to_string()));
                } else if !job.slow {
                    ctx.request_repaint_after(SLOW_INSTALL.saturating_sub(waited));
                }
                return true;
            }
        };
        feedback = Some(plugin_job_done(state, job.replace.take(), done));
        false
    });
    if jobs.len() < plugin_jobs(ctx).len() {
        repaint_all(ctx);
    }
    ctx.data_mut(|d| d.insert_temp(plugin_jobs_id(), jobs));
    if let Some(feedback) = feedback {
        let mut ui: PluginInstallUi = ctx
            .data(|d| d.get_temp(plugin_install_id()))
            .unwrap_or_default();
        ui.feedback = Some(feedback);
        ctx.data_mut(|d| d.insert_temp(plugin_install_id(), ui));
    }
}

#[cfg(feature = "plugins")]
fn ask_to_replace(
    state: &mut AppState,
    ctx: &egui::Context,
    update: &iron_sheets_core::plugins::Update,
    src: PathBuf,
) {
    let named = |m: &iron_sheets_core::plugins::Manifest| {
        format!("{} {}", m.name, m.version).trim_end().to_string()
    };
    let (id, new) = (update.new.id.clone(), named(&update.new));
    let old = update.old.as_ref().map_or_else(|| id.clone(), named);
    let replace = Command::ReplacePlugin { id, src };
    if !state.config.confirm_plugin_replace {
        state.commands.push(replace);
        return;
    }
    state.dialogs.current = Some(iron_sheets_app_core::dialogs::Dialog::Confirm {
        title: fill(tr("Replace plugin {name}"), &[("name", &old)]),
        message: fill(
            tr(
                "{old} is already installed. Replace it with {new}? Its saved data and permissions are kept.",
            ),
            &[("old", &old), ("new", &new)],
        ),
        ok_label: tr("Replace").into(),
        on_ok: vec![replace],
        alt: Vec::new(),
        dont_ask: Some((
            false,
            vec![Command::SetConfirmPluginReplace(false)],
            vec![Vec::new()],
        )),
        details: String::new(),
        details_rows: 0,
        focus: true,
        safe: false,
        cancel_label: String::new(),
        link: None,
    });
    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
}

#[cfg(feature = "plugins")]
fn plugin_job_done(
    state: &mut AppState,
    replaced: Option<String>,
    done: Result<iron_sheets_core::plugins::Replaced, String>,
) -> Result<String, String> {
    let done = done.map_err(|e| install_failed(&mut state.status, &e))?;
    let m = done.manifest;
    let host = state
        .modules
        .get::<iron_sheets_app_core::plugins::PluginHost>(iron_sheets_app_core::modules::PLUGINS)
        .is_some();
    if let Some(old) = &replaced
        && *old != m.id
        && state.config.plugins.remove(old).is_some()
    {
        state.touch_config();
    }
    if host {
        state.commands.push(Command::Plugin {
            id: "@reload".into(),
            arg: String::new(),
        });
    }
    if let (Some(old), Some(error)) = (&replaced, &done.old_left) {
        let msg = fill(
            tr("Installed plugin {name}, but {old} is still installed: {error}"),
            &[("name", &m.name), ("old", old), ("error", error)],
        );
        state.status.error(msg.clone());
        return Err(msg);
    }
    let msg = match &replaced {
        Some(old) => fill(
            tr("Replaced plugin {old} with {name}"),
            &[("old", old), ("name", &m.name)],
        ),
        None if host => fill(tr("Installed plugin {name}"), &[("name", &m.name)]),
        None => fill(
            tr("Installed plugin {name}; turn Plugins on in Settings > Plugins"),
            &[("name", &m.name)],
        ),
    };
    state.status.info(msg.clone());
    Ok(msg)
}

#[cfg(feature = "plugins")]
fn confirm_uninstall(ctx: &egui::Context, asked: &mut Option<(String, String)>) -> Option<String> {
    let (id, name) = asked.clone()?;
    let mut ok = false;
    let r = egui::Modal::new(egui::Id::NULL.with("plugin_uninstall")).show(ctx, |ui| {
        ui.set_max_width(420.0);
        ui.heading(tr("Uninstall plugin"));
        ui.separator();
        ui.label(fill(
            tr("Uninstall {name}? Its folder, with the data the plugin saved, goes to the trash."),
            &[("name", &name)],
        ));
        ui.horizontal(|ui| {
            let cancel = ui.button(tr("Cancel"));
            if ui.memory(|m| m.focused().is_none()) {
                cancel.request_focus();
            }
            ok = ui.button(tr("Uninstall")).clicked();
            if cancel.clicked() || ok {
                *asked = None;
            }
        });
    });
    if r.should_close() {
        *asked = None;
    }
    ok.then_some(id)
}

#[cfg(feature = "plugins")]
fn spawn_plugin_picker(
    ctx: &egui::Context,
    title: String,
) -> Result<crossbeam_channel::Receiver<PickedPlugin>, std::io::Error> {
    let (tx, rx) = crossbeam_channel::bounded(1);
    let ctx = ctx.clone();
    let vid = ctx.viewport_id();
    let filter_all = tr("Plugin (plugin.toml, *.wasm)").to_string();
    let dialog = crate::dialogs::file_dialog();
    std::thread::Builder::new()
        .name("iron-sheets-plugin-pick".into())
        .spawn(move || {
            let started = std::time::Instant::now();
            let picked = dialog
                .set_title(title)
                .add_filter(filter_all, &["toml", "wasm"])
                .add_filter("plugin.toml", &["toml"])
                .add_filter("WebAssembly", &["wasm"])
                .pick_file();
            let msg = match picked {
                Some(p) => PickedPlugin::File(p),
                None if started.elapsed().as_millis() < 150 => PickedPlugin::Unavailable,
                None => PickedPlugin::Cancelled,
            };
            let _ = tx.send(msg);
            ctx.request_repaint_of(vid);
        })?;
    Ok(rx)
}

#[cfg(feature = "spell")]
pub(crate) fn spell_module(
    modules: &mut iron_sheets_app_core::modules::Registry,
) -> Option<&mut iron_sheets_app_core::spell::SpellModule> {
    modules.get_mut(iron_sheets_app_core::modules::SPELL)
}

#[cfg(feature = "spell")]
fn path_actions(
    ui: &mut egui::Ui,
    commands: &mut Vec<crate::command::Command>,
    path: &std::path::Path,
    open: bool,
) {
    use crate::command::Command;
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(path.display().to_string())
                .small()
                .monospace(),
        );
        if open && ui.button(tr("Open file")).clicked() {
            commands.push(Command::OpenExternal(path.to_path_buf()));
        }
        if ui.button(tr("Reveal in file manager")).clicked() {
            commands.push(Command::RevealInFileManager(path.to_path_buf()));
        }
    });
}

fn app_links_row(ui: &mut egui::Ui, state: &mut Lent) {
    use iron_sheets_app_core::applink::LinkJob;
    let (busy, here, line) = state.app_links.clone();
    if line.is_none() {
        state.commands.push(Command::AppLinks(LinkJob::Check));
    }
    ui.vertical(|ui| {
        ui.horizontal_wrapped(|ui| {
            for (text, job, on) in [
                (tr("Register iron-sheets links"), LinkJob::Register, true),
                (tr("Unregister"), LinkJob::Unregister, here),
            ] {
                if ui
                    .add_enabled(!busy && on, egui::Button::new(text))
                    .clicked()
                {
                    state.commands.push(Command::AppLinks(job));
                }
            }
        });
        ui.label(RichText::new(line.as_deref().unwrap_or(tr("checking…"))).small());
    });
}

#[cfg(feature = "spell-download")]
fn spell_download_row(
    ui: &mut egui::Ui,
    modules: &mut iron_sheets_app_core::modules::Registry,
    commands: &mut Vec<crate::command::Command>,
    off: &mut Vec<String>,
    label: egui::Id,
) -> bool {
    use iron_sheets_app_core::spell::{Fetching, download};
    let mut changed = false;
    ui.vertical(|ui| {
        let Some(sp) = spell_module(modules) else {
            ui.weak(tr("Turn Spell check on to download dictionaries."));
            return;
        };
        let Some(dir) = sp.dict_dir() else { return };
        let own =
            |l: &&iron_sheets_app_core::spell::LangInfo| l.dic.parent() == Some(dir.as_path());
        path_actions(ui, commands, &dir, false);
        let langs = sp.langs().unwrap_or_default().to_vec();
        let busy: Vec<String> = sp.fetches().iter().map(|(id, _)| id.clone()).collect();
        let mut install = None;
        let mut remove = None;
        egui::ComboBox::from_id_salt("spell_download")
            .selected_text(tr("Choose a language…"))
            .height(320.0)
            .show_ui(ui, |ui| {
                for e in download::CATALOG {
                    let have = langs.iter().filter(own).any(|l| l.id == e.id)
                        || busy.iter().any(|b| b == e.id);
                    let r = ui.add_enabled(
                        !have,
                        egui::Button::selectable(false, format!("{} ({})", e.name, e.id)),
                    );
                    if r.clicked() {
                        install = Some(e.id.to_string());
                    }
                }
            })
            .response
            .labelled_by(label);
        for (id, f) in sp.fetches() {
            ui.horizontal_wrapped(|ui| match f {
                Fetching::Running => {
                    ui.spinner();
                    ui.label(fill(tr("Downloading {id}…"), &[("id", id)]));
                }
                Fetching::Removing => {
                    ui.spinner();
                    ui.label(fill(tr("Removing {id}…"), &[("id", id)]));
                }
                Fetching::Failed(e) => {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        fill(
                            tr("Download of {id} failed: {error}"),
                            &[("id", id), ("error", e)],
                        ),
                    );
                    if ui.button(tr("Retry")).clicked() {
                        install = Some(id.clone());
                    }
                }
            });
        }
        for l in langs.iter().filter(own) {
            ui.horizontal(|ui| {
                ui.label(fill(tr("{id} (downloaded)"), &[("id", &l.id)]));
                let idle = !busy.contains(&l.id);
                if ui
                    .add_enabled(idle, egui::Button::new(tr("Remove")))
                    .clicked()
                {
                    remove = Some(l.id.clone());
                }
            });
        }
        if let Some(id) = install {
            changed = off.contains(&id);
            off.retain(|i| *i != id);
            sp.install(&id);
        }
        if let Some(id) = remove {
            sp.uninstall(&id);
        }
    });
    changed
}

#[cfg(feature = "spell")]
fn spell_words_row(
    ui: &mut egui::Ui,
    modules: &mut iron_sheets_app_core::modules::Registry,
    commands: &mut Vec<crate::command::Command>,
    (ui_state, item): (&mut SettingsUi, &'static str),
    label: egui::Id,
) {
    let list = word_list(ui_state);
    ui.vertical(|ui| {
        let Some(sp) = spell_module(modules) else {
            ui.weak(tr("Turn Spell check on to edit the word list."));
            return;
        };
        if let Some(p) = sp.words_path(list) {
            let exists = sp.words(list).is_some_and(|w| !w.is_empty());
            path_actions(ui, commands, p, exists);
        }
        let mut remove: Option<String> = None;
        match sp.words(list) {
            None => {
                ui.weak(tr("Reading the word list..."));
            }
            Some([]) => {
                ui.weak(tr("No words added yet."));
            }
            Some(words) => {
                let row_h = ui.spacing().interact_size.y;
                egui::ScrollArea::vertical()
                    .id_salt("spell_words")
                    .max_height(row_h * 8.0)
                    .show_rows(ui, row_h, words.len(), |ui, rows| {
                        for w in &words[rows] {
                            ui.horizontal(|ui| {
                                if ui_state.editing.as_ref().is_some_and(|x| x.is(item, w)) {
                                    if edit_text(ui, &mut ui_state.editing, w) {
                                        ui_state.finish_edit();
                                    }
                                    return;
                                }
                                if item_text(ui, w) {
                                    ui_state.start_edit(item, w);
                                }
                                let tip = fill(tr("Remove {item}"), &[("item", w)]);
                                if crate::icons::button(ui, crate::icons::Icon::Close, &tip)
                                    .clicked()
                                {
                                    remove = Some(w.clone());
                                }
                            });
                        }
                    });
            }
        }
        for e in ui_state.take_done(item) {
            if e.orig != e.text.trim() {
                sp.remove_word(list, &e.orig);
                for w in e.text.split_whitespace() {
                    sp.add_word(list, w);
                }
            }
        }
        if let Some(w) = remove {
            sp.remove_word(list, &w);
        }
        let text = ui_state.lines_text.entry(item).or_default();
        let r = ui
            .add(
                egui::TextEdit::singleline(text)
                    .hint_text(tr("Add, then press Enter"))
                    .desired_width(220.0),
            )
            .labelled_by(label);
        if r.lost_focus() {
            let (enter, esc) = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::Enter),
                    i.key_pressed(egui::Key::Escape),
                )
            });
            if !esc {
                for w in std::mem::take(text).split_whitespace() {
                    sp.add_word(list, w);
                }
            }
            text.clear();
            if enter {
                r.request_focus();
            }
        }
        ui.weak(tr(
            "With forms: the word, a slash and the endings, e.g. zeilenbasiert/e,es,en,er,em",
        ));
    });
}

#[cfg(feature = "plugins")]
fn plugins_row(
    ui: &mut egui::Ui,
    cfg: &mut AppConfig,
    modules: &iron_sheets_app_core::modules::Registry,
    commands: &mut Vec<crate::command::Command>,
    dirs: &iron_sheets_core::paths::AppDirs,
    status: &mut iron_sheets_app_core::state::Status,
) -> bool {
    use iron_sheets_app_core::plugins::{PluginHost, PluginState};
    use iron_sheets_core::config::PluginGrant;
    let run = |id: String| crate::command::Command::Plugin {
        id: id.into(),
        arg: String::new(),
    };
    let mut changed = false;
    let install_id = plugin_install_id();
    let mut install: PluginInstallUi = ui
        .ctx()
        .data(|d| d.get_temp(install_id))
        .unwrap_or_default();
    let host = modules.get::<PluginHost>(iron_sheets_app_core::modules::PLUGINS);
    if let Some(rx) = &install.rx {
        match rx.try_recv() {
            Ok(PickedPlugin::File(path)) => {
                install.rx = None;
                install.feedback = None;
                let replacing = install.replace_id.take();
                start_plugin_job(ui.ctx(), dirs, path, replacing);
            }
            Ok(PickedPlugin::Unavailable) => {
                install.rx = None;
                install.replace_id = None;
                let msg = tr(
                    "No native file dialog available; drop plugin.toml or .wasm onto the window",
                )
                .to_string();
                status.info(msg.clone());
                install.feedback = Some(Err(msg));
            }
            Ok(PickedPlugin::Cancelled) | Err(crossbeam_channel::TryRecvError::Disconnected) => {
                install.rx = None;
                install.replace_id = None;
            }
            Err(crossbeam_channel::TryRecvError::Empty) => {}
        }
    }

    let dir = iron_sheets_core::plugins::plugins_dir(dirs);
    let busy = plugin_jobs(ui.ctx()).iter().any(|j| !j.slow);
    let idle = install.rx.is_none() && !busy;
    ui.vertical(|ui| {
        if let Some(host) = host {
            match host.plugins() {
                None => {
                    ui.weak(tr("Reading the plugins folder..."));
                }
                Some([]) => {
                    let path = dir.display().to_string();
                    ui.add(
                        egui::Label::new(
                            RichText::new(fill(tr("No plugins in {path}"), &[("path", &path)]))
                                .weak(),
                        )
                        .wrap_mode(egui::TextWrapMode::Wrap),
                    )
                    .on_hover_text(path);
                }
                Some(list) => {
                    for p in list {
                        let id = p.id();
                        let plugin_state = host.state(p);
                        ui.separator();
                        ui.horizontal(|ui| {
                            let version = p.manifest.as_ref().map_or("", |m| m.version.as_str());
                            ui.strong(format!("{} {version}", p.name()));
                            let what = match &plugin_state {
                                PluginState::New => tr("not approved").to_string(),
                                PluginState::Enabled => tr("enabled").to_string(),
                                PluginState::Disabled => tr("disabled").to_string(),
                                PluginState::Failed(e) => {
                                    fill(tr("failed: {reason}"), &[("reason", e)])
                                }
                                PluginState::Slow(ms) => {
                                    fill(tr("slow: {ms} ms per call"), &[("ms", &ms.to_string())])
                                }
                            };
                            ui.label(what);
                        });
                        ui.horizontal_wrapped(|ui| {
                            if let Ok(m) = &p.manifest {
                                let want = &m.permissions;
                                let g = cfg.plugins.get(&id).cloned();
                                if plugin_state == PluginState::New {
                                    let net_label = if want.network {
                                        let doms = want.network_domains.join(", ");
                                        Some(fill(tr("network ({domains})"), &[("domains", &doms)]))
                                    } else {
                                        None
                                    };
                                    let mut asks: Vec<&str> = [
                                        (want.read, tr("read")),
                                        (want.write, tr("write")),
                                        (want.visual, tr("visual")),
                                        (want.theme, tr("theme")),
                                        (want.input, tr("input")),
                                    ]
                                    .into_iter()
                                    .filter_map(|(on, s)| on.then_some(s))
                                    .collect();
                                    if let Some(ref nl) = net_label {
                                        asks.push(nl);
                                    }
                                    let asks = asks.join(", ");
                                    if !asks.is_empty() {
                                        ui.label(fill(
                                            tr("wants: {permissions}"),
                                            &[("permissions", &asks)],
                                        ));
                                    }
                                    if ui.button(tr("Enable")).clicked() {
                                        let grant = PluginGrant {
                                            enabled: true,
                                            read: want.read,
                                            write: want.write,
                                            visual: want.visual,
                                            theme: want.theme,
                                            input: want.input,
                                            network: want.network,
                                            network_domains: want.network_domains.clone(),
                                        };
                                        cfg.plugins.insert(id.clone(), grant);
                                        changed = true;
                                    }
                                    if ui.button(tr("Ignore")).clicked() {
                                        let old = g.unwrap_or_default();
                                        cfg.plugins.insert(
                                            id.clone(),
                                            PluginGrant {
                                                enabled: false,
                                                ..old
                                            },
                                        );
                                        changed = true;
                                    }
                                } else if let Some(g) = g {
                                    let mut n = g.clone();
                                    ui.checkbox(&mut n.enabled, tr("Enabled"));
                                    if want.read || n.read {
                                        ui.checkbox(&mut n.read, tr("read notes"));
                                    }
                                    if want.write || n.write {
                                        ui.checkbox(&mut n.write, tr("write notes"));
                                    }
                                    if want.visual || n.visual {
                                        ui.checkbox(&mut n.visual, tr("visual effects"));
                                    }
                                    if want.theme || n.theme {
                                        ui.checkbox(&mut n.theme, tr("theme overrides"));
                                    }
                                    if want.input || n.input {
                                        ui.checkbox(&mut n.input, tr("input & tick events"));
                                    }
                                    if want.network || n.network {
                                        let shown = if n.network {
                                            &n.network_domains
                                        } else {
                                            &want.network_domains
                                        };
                                        let doms = shown.join(", ");
                                        let label =
                                            fill(tr("network ({domains})"), &[("domains", &doms)]);
                                        if ui.checkbox(&mut n.network, label).changed() {
                                            if n.network {
                                                n.network_domains = want.network_domains.clone();
                                            } else {
                                                n.network_domains.clear();
                                            }
                                        }
                                        if n.network {
                                            let extra: Vec<&str> = want
                                                .network_domains
                                                .iter()
                                                .filter(|d| !n.network_domains.contains(d))
                                                .map(String::as_str)
                                                .collect();
                                            if !extra.is_empty()
                                                && ui
                                                    .small_button(format!("+ {}", extra.join(", ")))
                                                    .clicked()
                                            {
                                                for d in extra {
                                                    n.network_domains.push(d.to_string());
                                                }
                                            }
                                        }
                                    }
                                    if n != g {
                                        cfg.plugins.insert(id.clone(), n);
                                        changed = true;
                                    }
                                }
                            }
                            if p.failed.is_some() && ui.button(tr("Retry")).clicked() {
                                commands.push(run(format!("{id}/@retry")));
                            }
                            if ui
                                .add_enabled(idle, egui::Button::new(tr("Replace (.wasm)…")))
                                .on_hover_text(tr(
                                    "Replace this plugin with another .wasm or plugin.toml",
                                ))
                                .clicked()
                            {
                                match spawn_plugin_picker(
                                    ui.ctx(),
                                    fill(tr("Replace plugin {name}"), &[("name", &p.name())]),
                                ) {
                                    Ok(rx) => {
                                        install.replace_id = Some(id.clone());
                                        install.rx = Some(rx);
                                    }
                                    Err(e) => {
                                        install.feedback =
                                            Some(Err(install_failed(status, &e.to_string())));
                                        install.replace_id = None;
                                    }
                                }
                            }
                            if ui.button(tr("Open folder")).clicked() {
                                commands.push(crate::command::Command::OpenExternal(p.dir.clone()));
                            }
                            if p.dir.parent() == Some(dir.as_path())
                                && ui
                                    .add_enabled(idle, egui::Button::new(tr("Uninstall…")))
                                    .clicked()
                            {
                                install.uninstall = Some((id.clone(), p.name()));
                                ui.memory_mut(|m| {
                                    if let Some(f) = m.focused() {
                                        m.surrender_focus(f);
                                    }
                                });
                            }
                        });
                        if matches!(plugin_state, PluginState::Enabled | PluginState::Slow(_))
                            && !p.settings.is_empty()
                        {
                            plugin_settings_ui(ui, &id, &p.settings, commands);
                        }
                        for line in &p.log {
                            ui.label(RichText::new(line).small().monospace().weak());
                        }
                    }
                    ui.separator();
                }
            }
        } else {
            ui.weak(tr("Turn Plugins on to load them."));
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(idle, egui::Button::new(tr("Install plugin…")))
                .clicked()
            {
                match spawn_plugin_picker(ui.ctx(), tr("Install plugin").to_string()) {
                    Ok(rx) => {
                        install.replace_id = None;
                        install.rx = Some(rx);
                    }
                    Err(e) => {
                        install.feedback = Some(Err(install_failed(status, &e.to_string())));
                        install.replace_id = None;
                    }
                }
            }
            if host.is_some() && ui.button(tr("Reload")).clicked() {
                commands.push(run("@reload".into()));
            }
            if ui.button(tr("Open plugins folder")).clicked() {
                commands.push(run("@folder".into()));
            }
        });
        if busy {
            ui.weak(tr("Installing…"));
        } else if let Some(fb) = &install.feedback {
            match fb {
                Ok(msg) => {
                    ui.label(RichText::new(msg).small());
                }
                Err(msg) => {
                    ui.colored_label(ui.visuals().error_fg_color, RichText::new(msg).small());
                }
            }
        }
    });
    if let Some(id) = confirm_uninstall(ui.ctx(), &mut install.uninstall) {
        changed |= cfg.plugins.remove(&id).is_some();
        install.feedback = None;
        commands.push(run(format!("{id}/@uninstall")));
    }
    ui.ctx().data_mut(|d| d.insert_temp(install_id, install));
    changed
}

#[cfg(feature = "plugins")]
fn plugin_settings_ui(
    ui: &mut egui::Ui,
    plugin_id: &str,
    controls: &[iron_sheets_app_core::plugins::SettingControl],
    commands: &mut Vec<crate::command::Command>,
) {
    use iron_sheets_app_core::plugins::SettingKind;
    let send = |commands: &mut Vec<crate::command::Command>, cmd: &str, arg: String| {
        commands.push(crate::command::Command::Plugin {
            id: format!("{plugin_id}/{cmd}").into(),
            arg,
        });
    };
    egui::CollapsingHeader::new(tr("Plugin settings"))
        .id_salt(("plugin_settings", plugin_id))
        .default_open(true)
        .show(ui, |ui| {
            let mut last_group: Option<&str> = None;
            for (idx, c) in controls.iter().enumerate() {
                if !c.group.is_empty() && last_group != Some(c.group.as_str()) {
                    if last_group.is_some() {
                        ui.add_space(4.0);
                    }
                    ui.strong(&c.group);
                    last_group = Some(c.group.as_str());
                }
                ui.push_id(("plugin_set_row", plugin_id, idx), |ui| {
                    ui.horizontal(|ui| {
                        let lbl = ui.label(&c.label);
                        if let Some(desc) = &c.description {
                            lbl.on_hover_text(desc);
                        }
                        match &c.kind {
                            SettingKind::Toggle { checked } => {
                                let mut val = *checked;
                                if ui.checkbox(&mut val, "").changed() {
                                    send(commands, &c.cmd, val.to_string());
                                }
                            }
                            SettingKind::Slider {
                                value,
                                min,
                                max,
                                step,
                                suffix,
                            } => {
                                let sid = egui::Id::NULL.with(("plugin_set_sld", plugin_id, idx));
                                let host_val = value.clamp(*min, *max);
                                let (mut val, mut last_host, mut last_sent, was_dragged): (
                                    f32,
                                    f32,
                                    f32,
                                    bool,
                                ) = ui
                                    .data(|d| d.get_temp(sid))
                                    .unwrap_or((host_val, host_val, host_val, false));
                                if !was_dragged && (host_val - last_host).abs() > 1e-5 {
                                    val = host_val;
                                    last_host = host_val;
                                    last_sent = host_val;
                                }
                                let mut sl = egui::Slider::new(&mut val, *min..=*max)
                                    .clamping(egui::SliderClamping::Edits);
                                if let Some(st) = step {
                                    sl = sl.step_by(f64::from(*st));
                                }
                                if let Some(suf) = suffix {
                                    sl = sl.suffix(suf);
                                }
                                let resp = ui.add(sl);
                                if resp.changed() && (val - last_sent).abs() > 1e-6 {
                                    last_sent = val;
                                    send(commands, &c.cmd, format!("{val}"));
                                }
                                let dragged = resp.dragged();
                                ui.data_mut(|d| {
                                    d.insert_temp(sid, (val, last_host, last_sent, dragged));
                                });
                            }
                            SettingKind::Select { value, options } => {
                                egui::ComboBox::from_id_salt(("plugin_set_sel", plugin_id, idx))
                                    .selected_text(value)
                                    .show_ui(ui, |ui| {
                                        for opt in options {
                                            if ui.selectable_label(opt == value, opt).clicked() {
                                                send(commands, &c.cmd, opt.clone());
                                            }
                                        }
                                    });
                            }
                            SettingKind::Text { value, placeholder } => {
                                let tid = egui::Id::NULL.with(("plugin_set_txt", plugin_id, idx));
                                let mut buf: String = ui
                                    .data(|d| d.get_temp(tid))
                                    .unwrap_or_else(|| value.clone());
                                let mut te =
                                    egui::TextEdit::singleline(&mut buf).desired_width(160.0);
                                if let Some(ph) = placeholder {
                                    te = te.hint_text(ph);
                                }
                                let resp = ui.add(te);
                                if resp.lost_focus()
                                    && (buf != *value
                                        || ui.input(|i| i.key_pressed(egui::Key::Enter)))
                                {
                                    send(commands, &c.cmd, buf.clone());
                                }
                                if resp.has_focus() {
                                    ui.data_mut(|d| d.insert_temp(tid, buf));
                                } else {
                                    ui.data_mut(|d| d.insert_temp(tid, value.clone()));
                                }
                            }
                            SettingKind::Color { value } => {
                                let mut rgba =
                                    iron_sheets_app_core::plugins::abi::color_rgba(value)
                                        .unwrap_or([255, 255, 255, 255]);
                                let mut col = Color32::from_rgba_unmultiplied(
                                    rgba[0], rgba[1], rgba[2], rgba[3],
                                );
                                if egui::color_picker::color_edit_button_srgba(
                                    ui,
                                    &mut col,
                                    egui::color_picker::Alpha::OnlyBlend,
                                )
                                .changed()
                                {
                                    rgba = col.to_srgba_unmultiplied();
                                    let hex = if rgba[3] == 255 {
                                        format!("#{:02x}{:02x}{:02x}", rgba[0], rgba[1], rgba[2])
                                    } else {
                                        format!(
                                            "#{:02x}{:02x}{:02x}{:02x}",
                                            rgba[0], rgba[1], rgba[2], rgba[3]
                                        )
                                    };
                                    send(commands, &c.cmd, hex);
                                }
                            }
                            SettingKind::Button { text } => {
                                if ui.button(text).clicked() {
                                    send(commands, &c.cmd, String::new());
                                }
                            }
                            SettingKind::Label { text } => {
                                ui.weak(text);
                            }
                        }
                    });
                });
            }
        });
}

const COL_CMD: f32 = 220.0;
const COL_KEYS: f32 = 250.0;
const COL_REC: f32 = 170.0;

fn cell(ui: &mut egui::Ui, w: f32, h: f32, add: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(
        egui::vec2(w, h),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_size(egui::vec2(w, h));
            add(ui);
        },
    );
}

fn keyboard_section(ui: &mut egui::Ui, state: &mut Lent, ui_state: &mut SettingsUi) -> bool {
    let mut changed = false;
    let mut search = kb_search(ui.ctx());
    let gaps = 2.0 * ui.spacing().item_spacing.x;
    let k = ((ui.available_width() - gaps) / (COL_CMD + COL_KEYS + COL_REC)).clamp(0.3, 1.0);
    let (col_cmd, col_keys, col_rec) = (COL_CMD * k, COL_KEYS * k, COL_REC * k);
    ui.horizontal(|ui| {
        let pending = search
            .waiting
            .then(|| crate::keys_egui::capture_pending(ui.ctx()))
            .flatten()
            .map(|sc| format!("{}…", shortcut_label(&sc)));
        let text = match &pending {
            Some(p) => p.as_str(),
            None if search.waiting => tr("Press a shortcut (Esc cancels)"),
            None => tr("Find by shortcut"),
        };
        if ui
            .add(egui::Button::new(text).selected(search.waiting))
            .on_hover_text(tr("Press keys to find their command"))
            .clicked()
        {
            crate::keys_egui::reset_capture(ui.ctx());
            search = KbSearch {
                waiting: !search.waiting,
                found: None,
            };
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(tr("Reset all shortcuts")).clicked() {
                reset_all_bindings_of(&mut state.config, &mut state.keymap);
                changed = true;
                ui_state.note = tr("All shortcuts reset to their defaults").into();
            }
        });
    });
    ui.horizontal(|ui| {
        let searching = !ui_state.search.trim().is_empty();
        ui.add_enabled_ui(!searching, |ui| {
            ui.label(tr("Show"));
            for (v, t) in [
                (KbShow::Bound, tr("Bound")),
                (KbShow::Unbound, tr("Unbound")),
                (KbShow::All, tr("All")),
            ] {
                ui.selectable_value(&mut ui_state.kb_show, v, t);
            }
        });
        if searching {
            ui.weak(tr("The filter searches all commands"));
            let n = matching_items(&state.config, &ui_state.search);
            if n > 0
                && ui
                    .link(trn(
                        "{n} matching option in other pages",
                        "{n} matching options in other pages",
                        n,
                    ))
                    .clicked()
            {
                let q = std::mem::take(&mut ui_state.search);
                ui_state.go(Section::General, None, ui.input(|i| i.time));
                ui_state.search = q;
            }
        }
    });
    if let Some(sc) = search.found {
        ui.horizontal_wrapped(|ui| {
            ui.label(fill(
                tr("Commands bound to {shortcut}"),
                &[("shortcut", &shortcut_label(&sc))],
            ));
            if ui.small_button(tr("Clear")).clicked() {
                search.found = None;
            }
        });
    }
    set_kb_search(ui.ctx(), search);
    if !state.keymap.conflicts.is_empty() {
        let km = &state.keymap;
        for (sc, ids) in &km.conflicts {
            let names: Vec<&str> = ids.iter().map(|&i| tr(km.entries[i].title)).collect();
            ui.colored_label(
                Color32::from_rgb(220, 140, 30),
                fill(
                    tr("Conflict: {shortcut} is used by {commands}"),
                    &[("shortcut", &sc.clone()), ("commands", &names.join(", "))],
                ),
            );
        }
    }
    if !ui_state.note.is_empty() {
        ui.label(RichText::new(&ui_state.note).small());
    }
    egui::CollapsingHeader::new(fill(
        tr("Fixed keys ({n})"),
        &[("n", &FIXED_KEYS.len().to_string())],
    ))
    .default_open(false)
    .show(ui, |ui| {
        for (k, what) in FIXED_KEYS {
            ui.label(
                RichText::new(fill(
                    tr("{key} - {action}"),
                    &[("key", k), ("action", tr(what))],
                ))
                .small()
                .weak(),
            );
        }
    });
    ui.separator();
    let rows: Vec<KbRow> = match search.found {
        Some(sc) => state
            .keymap
            .others_with(&sc, usize::MAX)
            .into_iter()
            .map(KbRow::Cmd)
            .collect(),
        None if ui_state.search.trim().is_empty() => fold_groups(
            keyboard_groups(&state.keymap, "", ui_state.kb_show),
            &ui_state.kb_closed,
        ),
        None => keyboard_groups(&state.keymap, &ui_state.search, ui_state.kb_show),
    };
    let row_h = ui.spacing().interact_size.y + 6.0;
    ui.horizontal(|ui| {
        let h = ui.spacing().interact_size.y;
        cell(ui, col_cmd, h, |ui| {
            ui.label(RichText::new(tr("Command")).strong());
        });
        cell(ui, col_keys, h, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(tr("Shortcut")).strong());
            });
        });
    });
    if rows.is_empty() {
        ui.label(tr("No matching command"));
    }
    let mut remove: Option<(usize, usize)> = None;
    let mut reset: Option<usize> = None;
    let mut record: Option<usize> = None;
    egui::ScrollArea::vertical().auto_shrink(false).show_rows(
        ui,
        row_h,
        rows.len(),
        |ui, range| {
            for &r in &rows[range] {
                let i = match r {
                    KbRow::Cmd(i) => i,
                    KbRow::Group(g) => {
                        let open = !ui_state.kb_closed.contains(&g);
                        let r = ui
                            .horizontal(|ui| {
                                ui.set_min_height(row_h);
                                let (a, _) = ui.allocate_exact_size(
                                    egui::vec2(12.0, 12.0),
                                    egui::Sense::hover(),
                                );
                                crate::anim::arrow(
                                    ui.painter(),
                                    a.center(),
                                    if open { 1.0 } else { 0.0 },
                                    ui.visuals().text_color(),
                                );
                                ui.add(
                                    egui::Label::new(RichText::new(tr(g)).strong())
                                        .selectable(false),
                                );
                            })
                            .response
                            .interact(egui::Sense::click());
                        r.widget_info(|| {
                            egui::WidgetInfo::selected(egui::Role::Button, true, open, tr(g))
                        });
                        if r.clicked() {
                            if open {
                                ui_state.kb_closed.push(g);
                            } else {
                                ui_state.kb_closed.retain(|c| *c != g);
                            }
                        }
                        continue;
                    }
                };
                let e = &state.keymap.entries[i];
                ui.horizontal(|ui| {
                    ui.set_min_height(row_h);
                    cell(ui, col_cmd, row_h, |ui| {
                        ui.add(egui::Label::new(tr(e.title)).truncate());
                    });
                    let conflict = state.keymap.in_conflict(i);
                    cell(ui, col_keys, row_h, |ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            for (bi, b) in state.keymap.bindings[i].iter().enumerate().rev() {
                                let t = shortcut_label(b);
                                let txt = if conflict {
                                    RichText::new(&t).color(Color32::from_rgb(220, 140, 30))
                                } else {
                                    RichText::new(&t)
                                };
                                if crate::icons::button(
                                    ui,
                                    crate::icons::Icon::Close,
                                    &fill(
                                        tr("Remove {shortcut} from {command}"),
                                        &[("shortcut", &t), ("command", tr(e.title))],
                                    ),
                                )
                                .clicked()
                                {
                                    remove = Some((i, bi));
                                }
                                ui.label(txt);
                            }
                            if state.keymap.bindings[i].is_empty() {
                                ui.label(RichText::new(tr("unbound")).weak());
                            }
                        });
                    });
                    cell(ui, col_rec, row_h, |ui| {
                        let recording = ui_state.recording == Some(i);
                        let pending = recording
                            .then(|| crate::keys_egui::capture_pending(ui.ctx()))
                            .flatten()
                            .map(|sc| format!("{}…", shortcut_label(&sc)));
                        let rb = ui.selectable_label(
                            recording,
                            match &pending {
                                Some(p) => p.as_str(),
                                None if recording => tr("Press keys (Esc cancels)"),
                                None => tr("Record"),
                            },
                        );
                        if rb
                            .on_hover_text(fill(
                                tr("Record a shortcut for {command}"),
                                &[("command", tr(e.title))],
                            ))
                            .clicked()
                        {
                            record = Some(i);
                        }
                        if !state.keymap.is_default(i)
                            && ui
                                .small_button(tr("Reset"))
                                .on_hover_text(fill(
                                    tr("Reset {command} to its default"),
                                    &[("command", tr(e.title))],
                                ))
                                .clicked()
                        {
                            reset = Some(i);
                        }
                    });
                });
            }
        },
    );
    if let Some(i) = record {
        crate::keys_egui::reset_capture(ui.ctx());
        toggle_recording(ui_state, i);
    }
    if let Some((i, bi)) = remove {
        remove_binding_of(&mut state.config, &mut state.keymap, i, bi);
        changed = true;
    }
    if let Some(i) = reset {
        reset_binding_of(&mut state.config, &mut state.keymap, i);
        changed = true;
    }
    changed
}

#[cfg(test)]
mod lenient_tests {
    #[test]
    fn numbers_are_read_as_people_type_them() {
        let n = super::lenient_number;
        assert_eq!(
            [
                n("1,5"),
                n(" 1.25 "),
                n("100 ms"),
                n("1.5x"),
                n("14pt"),
                n("−2"),
                n("1 000")
            ],
            [
                Some(1.5),
                Some(1.25),
                Some(100.0),
                Some(1.5),
                Some(14.0),
                Some(-2.0),
                Some(1000.0)
            ]
        );
        assert_eq!([n("abc"), n(""), n("ms")], [None, None, None]);
    }
}
