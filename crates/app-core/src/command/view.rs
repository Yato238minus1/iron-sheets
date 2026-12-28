use super::*;
use crate::scrollsync::Part;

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
            let shown = state.tree.focuses();
            if !shown.is_empty() && !shown.iter().any(|f| p.starts_with(f)) {
                state.tree.set_focus(None);
            }
            state.tree.set_expanded(&p, true);
            *state.reveal_request = Some(p);
        }
        ShowOnlyFolder(p) => {
            *state.sidebar_view = SidebarView::Files;
            state.config.sidebar_visible = true;
            state.touch_config();
            state.tree.set_focus(Some(p));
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
        SearchAll => state.palette.begin(PaletteMode::Search),
        CommandPalette => state.palette.begin(PaletteMode::Commands),
        GlobalSearch { query } => {
            *state.sidebar_view = SidebarView::Search;
            state.config.sidebar_visible = true;
            *state.search_request = Some(query.unwrap_or_default());
        }
        FindInNote => (*state.find_request, *state.find_replace) = (true, false),
        ReplaceInNote => (*state.find_request, *state.find_replace) = (true, true),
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
                .info(tr("Appearance is fixed while professional mode is on"));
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
        OpenThemesFolder => {
            open_folder(
                state,
                iron_sheets_core::themes::themes_dir(state.dirs),
                tr("Cannot open themes folder: {error}"),
            );
            state.settings.theme_live.rewatch = true;
        }
        OpenSnippetsFolder => {
            open_folder(
                state,
                iron_sheets_core::themes::snippets_dir(state.dirs),
                tr("Cannot open snippets folder: {error}"),
            );
            state.settings.theme_live.rewatch = true;
        }
        ReloadThemes => crate::theme_load::reload(state),
        OpenSettings => {
            state.settings.open = true;
        }
        OpenSettingsAt(s) => {
            state.settings.open = true;
            state.settings.go(s, None, 0.0);
        }
        SetSetting { label, value } => crate::setting_cmds::run(state, label, value),
        About => {
            let version = env!("CARGO_PKG_VERSION");
            state.dialogs.confirm_alt(
                tr("About iron sheets"),
                fill(
                    tr("iron sheets {version}\nLicense: GPL-3.0-only."),
                    &[("version", version)],
                ),
                tr("Open README"),
                vec![Command::OpenUrl(crate::readme_url())],
                tr("Copy version"),
                vec![Command::CopyText(format!("iron sheets {version}"))],
            );
            let file = "THIRD-PARTY-LICENSES.txt";
            let local = std::env::current_exe()
                .ok()
                .and_then(|e| Some(e.parent()?.join(file)))
                .filter(|p| p.is_file());
            let open = match local {
                Some(p) => Command::OpenExternal(p),
                None => Command::OpenUrl(format!(
                    "https://github.com/{}/blob/main/{file}",
                    crate::REPO
                )),
            };
            state.dialogs.set_link(
                &fill(tr("Third-party licenses: {file}"), &[("file", file)]),
                vec![open],
            );
            state.dialogs.cancel_label(tr("Close"));
        }
        _ => {}
    }
}

pub(crate) fn open_folder(state: &mut CoreMut<'_>, dir: std::path::PathBuf, failed: &str) {
    match std::fs::create_dir_all(&dir).and_then(|()| std::path::absolute(&dir)) {
        Ok(abs) => open_in_background(state, abs.into_os_string(), failed),
        Err(e) => state
            .status
            .error(fill(failed, &[("error", &e.to_string())])),
    }
}

pub(crate) fn open_in_background(
    state: &mut CoreMut<'_>,
    target: std::ffi::OsString,
    failed: &str,
) {
    in_background(state, failed, None, move || crate::opener::launch(&target));
}

pub(super) fn in_background(
    state: &mut CoreMut<'_>,
    failed: &str,
    copy: Option<Command>,
    job: impl FnOnce() -> std::io::Result<()> + Send + 'static,
) {
    let tx = state.copies.open_errors.0.clone();
    let waker = state.waker.clone();
    let msg = failed.to_string();
    let spawned = std::thread::Builder::new()
        .name("iron-sheets-open".into())
        .spawn(move || {
            if let Err(e) = job() {
                let _ = tx.send((fill(&msg, &[("error", &e.to_string())]), copy));
                waker.wake();
            }
        });
    if let Err(e) = spawned {
        state
            .status
            .error(fill(failed, &[("error", &e.to_string())]));
    }
}

pub(super) fn poll_open_errors(state: &mut CoreMut<'_>) {
    while let Ok((msg, copy)) = state.copies.open_errors.1.try_recv() {
        match copy {
            Some(cmd) => state
                .status
                .error_with(msg, crate::tr_noop!("Copy link"), cmd),
            None => state.status.error(msg),
        }
    }
}

fn set_view_mode(state: &mut CoreMut<'_>, m: ViewMode) {
    let config = &*state.config;
    if let Some(t) = state.tabs.active_tab_mut() {
        let old = t.view;
        t.view = config.view_for(iron_sheets_core::FileKind::from_path(&t.path), m);
        keep_top_line(t, old, config.sync_scroll);
    }
}

fn top_line(p: &crate::scrollsync::PaneScroll) -> Option<f32> {
    p.restore_line
        .filter(|_| p.restore_y.is_nan())
        .or_else(|| (!p.map.is_empty()).then(|| p.map.line_for_y(p.force.unwrap_or(p.offset))))
}

fn keep_top_line(t: &mut crate::tabs::Tab, old: ViewMode, sync: bool) {
    if old == t.view {
        return;
    }
    let (editor_shown, preview_shown) = match old {
        ViewMode::Split => t.split_shown,
        ViewMode::Preview => (false, true),
        _ => (true, false),
    };
    if old == ViewMode::Split {
        let (e, p) = t.split_lines;
        t.split_lines = (
            if editor_shown {
                top_line(&t.editor_scroll)
            } else {
                e
            },
            if preview_shown {
                top_line(&t.preview_scroll)
            } else {
                p
            },
        );
    }
    let from_preview = match t.view {
        ViewMode::Source => !editor_shown,
        _ => preview_shown,
    };
    let p = &t.preview_scroll;
    let nowhere = p.part == Part::Nowhere;
    let follows = sync && !from_preview && !nowhere;
    let preview_stays = !p.shows_part() && !follows;
    let line = top_line(if from_preview && !nowhere {
        &t.preview_scroll
    } else {
        &t.editor_scroll
    });
    t.editor_scroll.restore_line = None;
    t.preview_scroll.restore_line = None;
    let (editor, preview) = match (t.view, sync) {
        (ViewMode::Split, false) if from_preview => (t.split_lines.0.or(line), line),
        (ViewMode::Split, false) => (line, t.split_lines.1.or(line)),
        _ => (line, line),
    };
    if let Some(l) = editor.filter(|_| t.view != ViewMode::Preview) {
        t.editor_scroll.restore(l);
    }
    let shown = matches!(t.view, ViewMode::Preview | ViewMode::Split);
    if let Some(l) = preview.filter(|_| shown && !preview_stays) {
        t.preview_scroll.restore(l);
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
        let old = t.view;
        t.view = next(c.cycle_skips_hidden)
            .or_else(|| next(false))
            .unwrap_or(t.view);
        keep_top_line(t, old, c.sync_scroll);
    }
}

pub(crate) fn keep_top_lines(tabs: &mut crate::tabs::Tabs) {
    for t in &mut tabs.tabs {
        for s in [&mut t.editor_scroll, &mut t.preview_scroll] {
            if !s.map.is_empty() && s.shows_part() {
                let line = s.restore_line.unwrap_or_else(|| s.map.line_for_y(s.offset));
                s.restore(line);
            }
        }
    }
}

fn zoom(state: &mut CoreMut<'_>, step: Option<f32>) {
    keep_top_lines(state.tabs);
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
    keep_top_lines(state.tabs);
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
