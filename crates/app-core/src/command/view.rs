use super::*;

pub(super) fn execute(state: &mut CoreMut<'_>, cmd: Command) {
    use Command::*;
    match cmd {
        ToggleWrap => {
            state.config.editor_wrap = !state.config.editor_wrap;
            state.touch_config();
        }
        ToggleTypewriter => {
            state.config.typewriter = !state.config.typewriter;
            state.status.info(if state.config.typewriter {
                tr("Typewriter mode on")
            } else {
                tr("Typewriter mode off")
            });
            state.touch_config();
        }
        ToggleSidebar => {
            state.config.sidebar_visible = !state.config.sidebar_visible;
            state.touch_config();
        }
        FocusSidebar => {
            state.config.sidebar_visible = true;
            *state.focus_sidebar = true;
            state.touch_config();
        }
        RevealInTree(p) => {
            *state.sidebar_view = SidebarView::Files;
            state.config.sidebar_visible = true;
            *state.focus_sidebar = true;
            state.touch_config();
            if state.tree.focus().is_some_and(|f| !p.starts_with(f)) {
                state.tree.set_focus(None);
            }
            state.tree.set_expanded(&p, true);
            *state.reveal_request = Some(p);
        }
        SetSidebarView(v) => {
            *state.sidebar_view = v;
            state.config.sidebar_visible = true;
            *state.focus_sidebar = true;
            state.touch_config();
        }
        SetViewMode(m) => set_view_mode(state, m),
        CycleViewMode => cycle_view_mode(state),
        ToggleSyncScroll => {
            state.config.sync_scroll = !state.config.sync_scroll;
            for t in &mut state.tabs.tabs {
                t.resync = state.config.sync_scroll;
            }
            state.touch_config();
        }
        TogglePreviewFullWidth => {
            state.config.preview_full_width = !state.config.preview_full_width;
            state.touch_config();
        }
        QuickOpen => state.palette.begin(PaletteMode::Files),
        CommandPalette => state.palette.begin(PaletteMode::Commands),
        GlobalSearch { query } => {
            *state.sidebar_view = SidebarView::Search;
            state.config.sidebar_visible = true;
            *state.search_request = Some(query.unwrap_or_default());
        }
        FindInNote => *state.find_request = true,
        SetTheme(p) => {
            state.config.theme = p;
            state.touch_config();
            crate::settings_model::apply_inner(state, false);
        }
        ZoomReset | FontZoom(_) | SetPreviewFont(_)
            if state.config.professional && state.config.pro_fonts =>
        {
            state
                .status
                .info(tr("Appearance is fixed while professional mode is on"))
        }
        ZoomIn => zoom(state, Some(0.1)),
        ZoomOut => zoom(state, Some(-0.1)),
        ZoomReset => zoom(state, None),
        FontZoom(steps) => font_zoom(state, steps),
        SetPreviewFont(id) => {
            if state.config.preview_font != id {
                state.config.preview_font = id;
                state.touch_config();
                crate::settings_model::apply_inner(state, false);
            }
        }
        TogglePerfOverlay => state.perf.overlay = !state.perf.overlay,
        ToggleProfessional => {
            state.config.professional = !state.config.professional;
            state.touch_config();
            crate::settings_model::apply_inner(state, false);
        }
        OpenGalaxy => {
            if state.config.galaxy_active() {
                state.tabs.open_galaxy(false);
            } else if state.config.module_larp
                && state.config.professional
                && state.config.pro_larp
            {
                state
                    .status
                    .info(tr("Larp mode is off while professional mode is on"));
            } else {
                state
                    .status
                    .info(tr("Turn on Larp mode in Settings > Extensions"));
            }
        }
        ToggleLarpTypewriter => {
            if !state.config.larp_active() {
                if state.config.module_larp
                    && state.config.professional
                    && state.config.pro_larp
                {
                    state
                        .status
                        .info(tr("Larp mode is off while professional mode is on"));
                } else {
                    state
                        .status
                        .info(tr("Turn on Larp mode in Settings > Extensions"));
                }
            } else {
                state.config.larp_typewriter = !state.config.larp_typewriter;
                state.touch_config();
                if state.config.larp_typewriter {
                    let active_is_doc = state
                        .tabs
                        .active_tab()
                        .is_some_and(|t| !t.is_empty() && !t.galaxy && t.web.is_none());
                    if !active_is_doc {
                        if let Some(i) = state
                            .tabs
                            .tabs
                            .iter()
                            .position(|t| !t.is_empty() && !t.galaxy && t.web.is_none())
                        {
                            state.tabs.active = Some(i);
                        } else {
                            let _ = state.start_untitled("");
                        }
                    }
                }
            }
        }
        OpenThemesFolder => open_folder(
            state,
            iron_sheets_core::themes::themes_dir(state.dirs),
            tr("Cannot open themes folder: {error}"),
        ),
        OpenSnippetsFolder => open_folder(
            state,
            iron_sheets_core::themes::snippets_dir(state.dirs),
            tr("Cannot open snippets folder: {error}"),
        ),
        ReloadThemes => crate::theme_load::reload(state),
        OpenSettings => {
            state.settings.open = true;
        }
        About => state.notify(
            format!("iron sheets {}", env!("CARGO_PKG_VERSION")),
            Some((tr("README"), Command::OpenUrl(crate::readme_url()))),
            10,
        ),
        _ => {}
    }
}

pub(crate) fn open_folder(state: &mut CoreMut<'_>, dir: std::path::PathBuf, failed: &str) {
    if let Err(e) = std::fs::create_dir_all(&dir)
        .map_err(|e| e.to_string())
        .and_then(|_| open::that_detached(&dir).map_err(|e| e.to_string()))
    {
        state.status.error(fill(failed, &[("error", &e)]));
    }
}

fn set_view_mode(state: &mut CoreMut<'_>, m: ViewMode) {
    let config = &*state.config;
    if let Some(t) = state.tabs.active_tab_mut() {
        t.view = if config.view_allowed(iron_sheets_core::FileKind::from_path(&t.path), m) {
            m
        } else {
            ViewMode::Source
        };
    }
}

fn cycle_view_mode(state: &mut CoreMut<'_>) {
    let c = &*state.config;
    if let Some(t) = state.tabs.active_tab_mut() {
        let kind = iron_sheets_core::FileKind::from_path(&t.path);
        const ORDER: [ViewMode; 4] = [
            ViewMode::Source,
            ViewMode::Live,
            ViewMode::Split,
            ViewMode::Preview,
        ];
        let shown = [
            c.toolbar_mode_source,
            c.toolbar_mode_live,
            c.toolbar_mode_split,
            c.toolbar_mode_preview,
        ];
        let at = ORDER.iter().position(|&m| m == t.view).unwrap_or(0);
        let next = |skip: bool| {
            (1..=4)
                .map(|k| (at + k) % 4)
                .find(|&i| c.view_allowed(kind, ORDER[i]) && (!skip || shown[i]))
                .map(|i| ORDER[i])
        };
        t.view = next(c.cycle_skips_hidden)
            .or_else(|| next(false))
            .unwrap_or(t.view);
    }
}

fn zoom(state: &mut CoreMut<'_>, step: Option<f32>) {
    let z = step.map_or(1.0, |s| state.config.ui_zoom + s);
    state.config.ui_zoom = ((z * 10.0).round() / 10.0).clamp(0.5, 3.0);
    if step.is_none() {
        let d = iron_sheets_core::config::AppConfig::default();
        state.config.editor_font_size = d.editor_font_size;
        state.config.preview_font_size = d.preview_font_size;
    }
    state.status.info(fill(
        tr("Zoom {percent} %"),
        &[("percent", &format!("{:.0}", state.config.ui_zoom * 100.0))],
    ));
    state.touch_config();
}

fn font_zoom(state: &mut CoreMut<'_>, steps: i32) {
    let c = &mut state.config;
    let ed = (c.editor_font_size + steps as f32)
        .round()
        .clamp(FONT_MIN, FONT_MAX);
    let pv = (c.preview_font_size + steps as f32)
        .round()
        .clamp(FONT_MIN, FONT_MAX);
    if ed != c.editor_font_size || pv != c.preview_font_size {
        (c.editor_font_size, c.preview_font_size) = (ed, pv);
        state
            .status
            .info(fill(tr("Font {size} pt"), &[("size", &format!("{ed:.0}"))]));
        state.touch_config();
    }
}
