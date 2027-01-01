use crate::command::Command;
use crate::icons::Icon;
use crate::state::AppState;
use crate::theme::{ControlStyle, focus_ring, tokens};
use egui::{Color32, Id, Rect, Sense, Stroke, UiBuilder, WidgetInfo, pos2, vec2};
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_app_core::layout::is_view;
use iron_sheets_core::FileKind;
use iron_sheets_core::config::ViewMode;

fn title_of(p: &std::path::Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub fn insert_slot(rects: &[Rect], x: f32) -> usize {
    rects
        .iter()
        .position(|r| x < r.center().x)
        .unwrap_or(rects.len())
}

pub(crate) fn tip_with_key(keymap: &crate::keymap::Keymap, title: &str, id: &str) -> String {
    match keymap.index_of(id).map(|i| keymap.hint(i)) {
        Some(h) if !h.is_empty() => format!("{title} ({h})"),
        _ => title.to_string(),
    }
}

pub(crate) const SYNC_GAP: f32 = 2.0;

pub(crate) fn hide_menu(r: &egui::Response, more: impl FnOnce(&mut egui::Ui)) -> bool {
    let mut hide = false;
    let close = if r.secondary_clicked() {
        egui::PopupCloseBehavior::IgnoreClicks
    } else {
        egui::PopupCloseBehavior::CloseOnClick
    };
    egui::Popup::context_menu(r)
        .id(r.id.with("hide_menu"))
        .close_behavior(close)
        .show(|ui| {
            if ui.button(tr("Hide button")).clicked() {
                hide = true;
                ui.close();
            }
            more(ui);
        });
    hide
}

pub(crate) fn hide_button_menu(r: &egui::Response, label: &'static str, out: &mut Vec<Command>) {
    if hide_menu(r, |_| {}) {
        out.push(Command::HideButton(label));
    }
}

pub fn shown_title<'a>(
    state: &AppState,
    t: &'a iron_sheets_app_core::tabs::Tab,
) -> std::borrow::Cow<'a, str> {
    #[cfg(feature = "plugins")]
    if let Some(title) = t
        .pane
        .as_deref()
        .and_then(|k| crate::plugin_pane::title(state, k))
    {
        return title.into();
    }
    #[cfg(feature = "terminal")]
    if t.term.is_some()
        && let Some(title) = state
            .terms
            .get(t.id)
            .and_then(iron_sheets_app_core::terminal::Session::title)
    {
        return title.into();
    }
    tab_title(&state.tabs, t)
}

pub fn tab_title<'a>(
    tabs: &iron_sheets_app_core::tabs::Tabs,
    t: &'a iron_sheets_app_core::tabs::Tab,
) -> std::borrow::Cow<'a, str> {
    if t.term.is_some() {
        return tr("Terminal").into();
    }
    if let Some(p) = &t.pane {
        return p.rsplit('/').next().unwrap_or(p).into();
    }
    if let Some(w) = &t.web {
        let host = w.url.split_once("://").map_or(w.url.as_str(), |(_, r)| {
            r.split(['/', '?', '#']).next().unwrap_or(r)
        });
        return if !w.title.is_empty() {
            w.title.as_str()
        } else if host.is_empty() {
            tr("Browser")
        } else {
            host
        }
        .into();
    }
    if t.is_empty() {
        tr("New tab").into()
    } else if tabs.is_untitled(&t.path) {
        iron_sheets_app_core::command::untitled_title(&t.path).into()
    } else {
        t.path
            .file_name()
            .map(|n| n.to_string_lossy())
            .unwrap_or_default()
    }
}

pub(crate) fn nav_arrows(ui: &mut egui::Ui, state: &AppState, i: usize, out: &mut Vec<Command>) {
    let (can_back, can_fwd) = state
        .tabs
        .tabs
        .get(i)
        .map_or((false, false), |t| (t.can_back(), t.can_forward()));
    if !state.config.toolbar_nav_buttons {
        return;
    }
    let controls = state.ui.theme.controls;
    for (left, enabled, cmd, title, id) in [
        (true, can_back, Command::HistoryBack, tr("Back"), "nav.back"),
        (
            false,
            can_fwd,
            Command::HistoryForward,
            tr("Forward"),
            "nav.forward",
        ),
    ] {
        let r = nav_button(ui, &controls, left, enabled, title, id, &state.keymap);
        if r.clicked() && enabled {
            out.push(cmd);
        }
        hide_button_menu(&r, "Back and forward buttons", out);
    }
}

pub(crate) fn new_tab_button(ui: &mut egui::Ui, state: &AppState, out: &mut Vec<Command>) {
    if state.config.toolbar_new_tab {
        let plus = crate::icons::flat_button(ui, Icon::Plus, tr("New tab")).on_hover_ui(|ui| {
            ui.label(tip_with_key(&state.keymap, tr("New tab"), "tab.new"));
        });
        if plus.clicked() {
            out.push(Command::NewTab);
        }
        hide_button_menu(&plus, "New tab button", out);
    }
}

pub(crate) fn view_controls(
    ui: &mut egui::Ui,
    state: &AppState,
    i: usize,
    compact: bool,
    out: &mut Vec<Command>,
) {
    let Some(t) = state.tabs.tabs.get(i).filter(|t| !t.is_empty()) else {
        return;
    };
    let show_modes = state.config.toolbar_view_buttons;
    let kind = FileKind::from_path(&t.path);
    let show_sync = state.config.toolbar_sync_button
        && t.view == ViewMode::Split
        && !matches!(
            kind,
            FileKind::Excalidraw | FileKind::Svg | FileKind::Html | FileKind::D2
        );
    if !matches!(
        kind,
        FileKind::Markdown
            | FileKind::Typst
            | FileKind::Excalidraw
            | FileKind::Svg
            | FileKind::Html
            | FileKind::D2
    ) || !(show_modes || show_sync)
    {
        return;
    }
    let controls = state.ui.theme.controls;
    let view = t.view;
    let all: [(&str, ViewMode, &str, Icon); 4] = [
        (tr("Source"), ViewMode::Source, "", Icon::Source),
        (
            tr("Live"),
            ViewMode::Live,
            tr("Editor with the Markdown rendered outside the caret line"),
            Icon::Live,
        ),
        (
            tr("Split"),
            ViewMode::Split,
            tr("Editor and preview side by side"),
            Icon::Split,
        ),
        (tr("Preview"), ViewMode::Preview, "", Icon::Preview),
    ];
    let c = &state.config;
    let wanted = |m: ViewMode| match m {
        ViewMode::Source => c.toolbar_mode_source,
        ViewMode::Live => c.toolbar_mode_live,
        ViewMode::Split => c.toolbar_mode_split,
        ViewMode::Preview => c.toolbar_mode_preview,
    };
    let modes: Vec<(&str, ViewMode, &str, Icon)> = all
        .into_iter()
        .filter(|m| c.view_allowed(kind, m.1) && wanted(m.1))
        .collect();
    let modes = &modes[..];
    if compact {
        let current = modes
            .iter()
            .find(|&&m| m.1 == view)
            .map_or(Icon::Source, |m| m.3);
        let (vm, _) = crate::anim::icon_menu(
            ui,
            ui.scope_id().with("view_menu"),
            current,
            tr("Mode"),
            egui::PopupCloseBehavior::CloseOnClick,
            |ui| {
                if show_modes {
                    for &(label, m, tip, _) in modes {
                        let r = ui.selectable_label(view == m, label);
                        let r = if tip.is_empty() {
                            r
                        } else {
                            r.on_hover_text(tip)
                        };
                        if r.clicked() {
                            out.push(Command::SetViewMode(m));
                            ui.close();
                        }
                    }
                    let cycle_hint = hint_of(state, "view.cycle");
                    let cycle_btn = egui::Button::new(tr("Cycle view mode"));
                    let cycle_btn = if cycle_hint.is_empty() {
                        cycle_btn
                    } else {
                        cycle_btn.shortcut_text(cycle_hint)
                    };
                    if ui.add(cycle_btn).clicked() {
                        out.push(Command::CycleViewMode);
                        ui.close();
                    }
                }
                if show_sync
                    && ui
                        .selectable_label(state.config.sync_scroll, tr("Sync scrolling"))
                        .clicked()
                {
                    out.push(Command::ToggleSyncScroll);
                    ui.close();
                }
            },
        );
        if hide_menu(&vm, |_| {}) {
            if show_modes {
                out.push(Command::HideButton("View mode buttons"));
            }
            if show_sync {
                out.push(Command::HideButton("Sync button"));
            }
        }
        vm.on_hover_text(tip_with_key(&state.keymap, tr("View mode"), "view.cycle"));
    } else {
        if show_modes {
            if let Some(m) = segmented(ui, modes, view, controls.seg_hover_fill, &state.keymap, out)
            {
                out.push(Command::SetViewMode(m));
            }
        }
        if show_sync {
            ui.add_space(SYNC_GAP);
        }
        if show_sync {
            let r = toggle_icon(
                ui,
                &controls,
                Icon::Sync,
                tr("Sync"),
                tr("Synchronized scrolling"),
                state.config.sync_scroll,
            );
            if r.clicked() {
                out.push(Command::ToggleSyncScroll);
            }
            hide_button_menu(&r, "Sync button", out);
        }
    }
}

pub(crate) fn tab_menu(
    ui: &mut egui::Ui,
    state: &AppState,
    i: usize,
    group: &[u64],
    closing: &mut Vec<u64>,
    out: &mut Vec<Command>,
) {
    let Some(t) = state.tabs.tabs.get(i) else {
        return;
    };
    let at = group.iter().position(|id| *id == t.id).unwrap_or(0);
    let (before, after) = (&group[..at], group.get(at + 1..).unwrap_or_default());
    let close = egui::Button::new(tr("Close")).shortcut_text(key_hint(&state.keymap, "tab.close"));
    if ui.add(close).clicked() {
        out.push(Command::CloseTab(i));
        ui.close();
    }
    for (label, left, own, right) in [
        (tr("Close others"), before, false, after),
        (tr("Close tabs to the right"), &[][..], false, after),
        (tr("Close all"), before, true, after),
    ] {
        let any = own || !left.is_empty() || !right.is_empty();
        if ui.add_enabled(any, egui::Button::new(label)).clicked() {
            let ids = left.iter().chain(own.then_some(&t.id)).chain(right);
            let (views, notes) = ids.copied().partition(|id| is_view(*id));
            *closing = views;
            out.push(Command::CloseTabs(notes));
            ui.close();
        }
    }
}

pub(crate) fn tab_file_menu(ui: &mut egui::Ui, state: &AppState, i: usize, out: &mut Vec<Command>) {
    let Some(t) = state.tabs.tabs.get(i) else {
        return;
    };
    if t.is_empty() || state.tabs.is_untitled(&t.path) {
        return;
    }
    ui.separator();
    let tree = egui::Button::new(tr("Reveal in file tree"))
        .shortcut_text(key_hint(&state.keymap, "file.reveal_tree"));
    if ui.add(tree).clicked() {
        out.push(Command::RevealInTree(t.path.clone()));
        ui.close();
    }
    if ui.button(tr("Reveal in file manager")).clicked() {
        out.push(Command::RevealInFileManager(t.path.clone()));
        ui.close();
    }
    ui.separator();
    if ui.button(tr("Copy path")).clicked() {
        out.push(Command::CopyPath(t.path.clone()));
        ui.close();
    }
    let linkable =
        iron_sheets_core::applink::AppLink::for_file(&state.workspace.roots, &t.path).is_some();
    if ui
        .add_enabled(linkable, egui::Button::new(tr("Copy iron-sheets link")))
        .clicked()
    {
        out.push(Command::CopyAppLink {
            path: t.path.clone(),
            at_caret: false,
        });
        ui.close();
    }
    #[cfg(feature = "collab")]
    if t.path.is_file() {
        crate::collab::share_items(
            ui,
            &crate::collab::marks(state),
            (&t.path, false),
            tr("Share this note"),
            out,
        );
    }
}

fn key_hint<'a>(keymap: &'a crate::keymap::Keymap, id: &str) -> &'a str {
    crate::command::all_commands()
        .iter()
        .position(|c| c.id == id)
        .map_or("", |i| keymap.hint(i))
}

pub(crate) fn open_tabs_menu<'a>(
    ui: &mut egui::Ui,
    tabs: impl Iterator<Item = (u64, &'a str)>,
    shown: Option<u64>,
) -> Option<u64> {
    let color = ui.visuals().text_color();
    let icon = egui::Atom::paint(vec2(12.0, 12.0), move |ui, args| {
        crate::icons::paint(ui.painter(), args.rect, crate::icons::Icon::Down, color);
    });
    let mut picked = None;
    let (mr, _) = egui::containers::menu::MenuButton::new(icon).ui(ui, |ui| {
        for (id, title) in tabs {
            if ui.selectable_label(shown == Some(id), title).clicked() {
                picked = Some(id);
                ui.close();
            }
        }
    });
    mr.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, tr("Open tabs")));
    mr.on_hover_text(tr("Open tabs"));
    picked
}

fn nav_button(
    ui: &mut egui::Ui,
    c: &ControlStyle,
    left: bool,
    enabled: bool,
    title: &str,
    id: &str,
    keymap: &crate::keymap::Keymap,
) -> egui::Response {
    let size = vec2(ui.spacing().interact_size.y, ui.spacing().interact_size.y);
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    if enabled && r.hovered() {
        ui.painter().rect_filled(rect, tokens::RADIUS, c.hover_fill);
    }
    let color = if enabled {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let icon = if left {
        crate::icons::Icon::Back
    } else {
        crate::icons::Icon::Forward
    };
    crate::icons::paint(ui.painter(), rect, icon, color);
    let r = if r.hovered() {
        r.on_hover_text(tip_with_key(keymap, title, id))
    } else {
        r
    };
    r.widget_info(|| {
        WidgetInfo::labeled(egui::Role::Button, enabled, tip_with_key(keymap, title, id))
    });
    r
}

fn segmented(
    ui: &mut egui::Ui,
    items: &[(&str, ViewMode, &str, Icon)],
    current: ViewMode,
    seg_hover: Color32,
    keymap: &crate::keymap::Keymap,
    out: &mut Vec<Command>,
) -> Option<ViewMode> {
    let mut clicked = None;
    let mut span: Option<Rect> = None;
    let item_gap = std::mem::replace(&mut ui.spacing_mut().item_spacing.x, 0.0);
    for &(label, m, hint, icon) in items {
        let selected = m == current;
        let r = crate::icons::tab(ui, icon, label, selected, Some(seg_hover));
        let r = r.on_hover_ui(|ui| {
            ui.label(tip_with_key(
                keymap,
                label,
                &format!("view.{}", format!("{m:?}").to_lowercase()),
            ));
            if !hint.is_empty() {
                ui.weak(hint);
            }
        });
        span = Some(span.map_or(r.rect, |s| s.union(r.rect)));
        if r.clicked() {
            clicked = Some(m);
        }
        hide_button_menu(
            &r,
            match m {
                ViewMode::Source => "    Source button",
                ViewMode::Live => "    Live button",
                ViewMode::Split => "    Split button",
                ViewMode::Preview => "    Preview button",
            },
            out,
        );
    }
    ui.spacing_mut().item_spacing.x = item_gap;
    if let Some(span) = span {
        ui.painter().rect_stroke(
            span,
            tokens::RADIUS,
            ui.visuals().widgets.noninteractive.bg_stroke,
            egui::StrokeKind::Inside,
        );
    }
    clicked
}

fn toggle_icon(
    ui: &mut egui::Ui,
    c: &ControlStyle,
    icon: Icon,
    label: &str,
    tip: &str,
    on: bool,
) -> egui::Response {
    let side = crate::icons::tab_width(ui);
    let (rect, r) =
        ui.allocate_exact_size(vec2(side, ui.spacing().interact_size.y), Sense::click());
    let (stroke, color) = if on {
        (c.on_stroke, Some(c.on_text))
    } else {
        (c.frame, None)
    };
    let fill = if r.hovered() {
        c.hover_fill
    } else if on {
        c.seg_fill
    } else {
        Color32::TRANSPARENT
    };
    let color = color.unwrap_or_else(|| ui.style().interact(&r).text_color());
    ui.painter()
        .rect(rect, tokens::RADIUS, fill, stroke, egui::StrokeKind::Inside);
    crate::icons::paint(ui.painter(), rect, icon, color);
    let r = r.on_hover_text(tip);
    r.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, true, on, label));
    focus_ring(ui, rect, &r);
    r
}

fn hint_of<'a>(state: &'a AppState, id: &str) -> &'a str {
    state
        .keymap
        .index_of(id)
        .map(|i| state.keymap.hint(i))
        .unwrap_or_default()
}

fn typed_text(ctx: &egui::Context) -> Option<String> {
    if !ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Text(_)))) {
        return None;
    }
    let m = ctx.input(|i| i.modifiers);
    if (m.command || m.mac_cmd) && !m.alt {
        return None;
    }
    let mut text = String::new();
    ctx.input_mut(|i| {
        i.events.retain(|e| match e {
            egui::Event::Text(t) => {
                text.extend(t.chars().filter(|c| !c.is_control() || *c == '\n'));
                false
            }
            _ => true,
        });
    });
    (!text.trim().is_empty()).then_some(text)
}

fn empty_page(ui: &mut egui::Ui, state: &mut AppState) {
    let mut out: Vec<Command> = Vec::new();
    let ctx = ui.ctx().clone();
    let (full, tab_id) = (ui.max_rect(), state.tabs.active_tab().map_or(0, |t| t.id));
    crate::newtab::show(ui, state, tab_id);
    let keyboard_free = !ctx.text_edit_focused()
        && state.dialogs.current.is_none()
        && !state.palette.open
        && !(state.settings.open && ctx.embed_viewports())
        && crate::sidebar::files::focused_row(&ctx).is_none();
    if keyboard_free {
        if let Some(text) = typed_text(&ctx) {
            out.push(Command::StartUntitled { text });
        }
    }
    let recent: Vec<std::path::PathBuf> = {
        let max = state.config.newtab_recent as usize;
        let mut v: Vec<std::path::PathBuf> = Vec::new();
        for p in state
            .tabs
            .recent
            .iter()
            .chain(state.tabs.closed.iter().rev().map(|c| &c.path))
        {
            if v.len() >= max {
                break;
            }
            if !v.contains(p) && !state.tabs.is_open(p) {
                v.push(p.clone());
            }
        }
        v
    };
    let no_roots = state.workspace.roots.is_empty();
    let take_focus = std::mem::take(&mut state.focus_empty_page);
    let rows: Vec<(String, &str, Command)> = if no_roots {
        vec![
            (tr("Add folder...").into(), "", Command::AddRootDialog),
            (
                tr("Add folder by path...").into(),
                "",
                Command::AddRootByPath,
            ),
            (
                tr("Start an untitled note").into(),
                hint_of(state, "file.new_untitled"),
                Command::StartUntitled {
                    text: String::new(),
                },
            ),
        ]
    } else {
        state
            .config
            .newtab_buttons
            .iter()
            .filter_map(|id| {
                let (label, cmd) = iron_sheets_app_core::setting_cmds::newtab_button(
                    id,
                    &state.config,
                    &state.tabs,
                )?;
                Some((label, hint_of(state, id), cmd))
            })
            .collect()
    };
    ui.vertical_centered(|ui| {
        ui.set_max_width(420.0);
        let body = 70.0 + 32.0 * rows.len() as f32;
        ui.add_space(((ui.available_height() - body) * 0.3).clamp(0.0, 120.0));
        ui.label(
            egui::RichText::new(if no_roots {
                tr("Add a folder with your notes")
            } else {
                tr("New tab")
            })
            .heading(),
        );
        if !no_roots {
            ui.add_space(4.0);
            ui.label(egui::RichText::new(tr("Start typing to begin an untitled note.")).weak());
        }
        ui.add_space(10.0);
        for (i, (label, hint, cmd)) in rows.into_iter().enumerate() {
            let mut b = egui::Button::new((label, egui::Atom::grow()));
            if i == 0 {
                b = b.fill(ui.visuals().selection.bg_fill);
            }
            let r = ui.add_sized(
                [260.0, 28.0],
                if hint.is_empty() {
                    b
                } else {
                    b.shortcut_text(hint)
                },
            );
            if i == 0 && take_focus {
                r.request_focus();
            }
            if r.clicked() {
                out.push(cmd);
            }
        }
        if !recent.is_empty() {
            ui.add_space(14.0);
            ui.label(egui::RichText::new(tr("Recent notes")).weak());
            for p in recent {
                if ui
                    .link(title_of(&p))
                    .on_hover_text(p.display().to_string())
                    .clicked()
                {
                    out.push(Command::OpenPath {
                        path: p,
                        new_tab: false,
                        line: None,
                    });
                }
            }
        }
    });
    #[cfg(feature = "quotes")]
    crate::newtab::quote(ui, state, tab_id, full);
    #[cfg(not(feature = "quotes"))]
    let _ = full;
    state.commands.extend(out);
}

pub fn show_content(ui: &mut egui::Ui, state: &mut AppState) {
    if let Some(i) = state
        .tabs
        .active
        .filter(|&i| state.tabs.tabs.get(i).is_some_and(|t| t.pane.is_some()))
    {
        return show_pane(ui, state, i);
    }
    #[cfg(feature = "terminal")]
    if let Some(i) = state
        .tabs
        .active
        .filter(|&i| state.tabs.tabs.get(i).is_some_and(|t| t.term.is_some()))
    {
        crate::terminal::show(ui, state, i, true);
        return;
    }
    if let Some(i) = state
        .tabs
        .active
        .filter(|&i| state.tabs.tabs.get(i).is_some_and(|t| t.web.is_some()))
    {
        #[cfg(feature = "webview")]
        if state.config.module_webview {
            crate::webtab::show(ui, state, i);
            return;
        }
        no_web(ui, state, i);
        return;
    }
    let Some(i) = state
        .tabs
        .active
        .filter(|&i| i < state.tabs.tabs.len() && !state.tabs.tabs[i].is_empty())
    else {
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| empty_page(ui, state));
        return;
    };
    let path = state.tabs.tabs[i].path.clone();
    if let Some(err) = state.tabs.tabs[i].load_error.clone() {
        failed_panel(ui, state, i, &path, &err);
        return;
    }
    let Some(kind) = state.docs.get(&path).map(|d| d.kind) else {
        loading_skeleton(ui, state, i);
        return;
    };
    let view = match kind {
        k if k.is_viewed() => ViewMode::Preview,
        FileKind::Other => ViewMode::Source,
        _ => state.tabs.tabs[i].view,
    };
    match view {
        ViewMode::Source | ViewMode::Live => crate::editor::show(ui, state, i),
        ViewMode::Preview => preview_pane(ui, state, i),
        ViewMode::Split => split(ui, state, i),
    }
}

fn no_web(ui: &mut egui::Ui, state: &mut AppState, i: usize) {
    let url = state.tabs.tabs[i]
        .web
        .as_ref()
        .map(|w| w.url.clone())
        .unwrap_or_default();
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.18).min(120.0));
        let why = if cfg!(feature = "webview") {
            tr("Browser tabs are turned off (Settings > Extensions)")
        } else {
            tr("Browser tabs are not in this build")
        };
        ui.label(egui::RichText::new(why).heading());
        if !url.is_empty() && ui.button(tr("Open in system browser")).clicked() {
            state.commands.push(Command::OpenUrl(url));
        }
    });
}

fn failed_panel(
    ui: &mut egui::Ui,
    state: &mut AppState,
    i: usize,
    path: &std::path::Path,
    err: &str,
) {
    let mut out: Vec<Command> = Vec::new();
    let first = Id::NULL.with(("open_failed_focus", state.tabs.tabs[i].id));
    ui.vertical_centered(|ui| {
        ui.set_max_width(460.0);
        ui.add_space((ui.available_height() * 0.18).min(120.0));
        ui.label(
            egui::RichText::new(fill(tr("Can't open {name}"), &[("name", &title_of(path))]))
                .heading(),
        );
        ui.add_space(4.0);
        ui.label(egui::RichText::new(iron_sheets_app_core::command::error_text(err)).weak());
        ui.add_space(10.0);
        let retry = ui.add_sized([260.0, 28.0], egui::Button::new(tr("Retry")));
        let exists_id = first.with("exists");
        let exists = ui
            .data(|d| d.get_temp::<bool>(exists_id))
            .unwrap_or_else(|| {
                let e = path.exists();
                ui.data_mut(|d| d.insert_temp(exists_id, e));
                e
            });
        let external = exists
            .then(|| ui.add_sized([260.0, 28.0], egui::Button::new(tr("Open in default app"))));
        let reveal = ui.add_sized(
            [260.0, 28.0],
            egui::Button::new(tr("Reveal in file manager")),
        );
        let close = ui.add_sized([260.0, 28.0], egui::Button::new(tr("Close")));
        if !ui.data(|d| d.get_temp::<bool>(first).unwrap_or(false)) {
            retry.request_focus();
            ui.data_mut(|d| d.insert_temp(first, true));
        }
        if retry.clicked() {
            out.push(Command::RetryOpen(i));
        }
        if external.as_ref().is_some_and(egui::Response::clicked) {
            out.push(Command::OpenExternal(path.to_path_buf()));
        }
        if reveal.clicked() {
            out.push(Command::RevealInFileManager(path.to_path_buf()));
        }
        if close.clicked()
            || ([Some(&retry), external.as_ref(), Some(&reveal), Some(&close)]
                .into_iter()
                .flatten()
                .any(egui::Response::lost_focus)
                && ui.input(|inp| inp.key_pressed(egui::Key::Escape)))
        {
            out.push(Command::CloseTab(i));
        }
    });
    if out
        .iter()
        .any(|c| matches!(c, Command::RetryOpen(_) | Command::CloseTab(_)))
    {
        ui.data_mut(|d| {
            d.remove::<bool>(first);
            d.remove::<bool>(first.with("exists"));
        });
    }
    state.commands.extend(out);
}

fn loading_skeleton(ui: &mut egui::Ui, state: &AppState, i: usize) {
    let rect = ui.available_rect_before_wrap();
    let view = state.tabs.tabs[i].view;
    let editor_rect = if view == ViewMode::Split && rect.width() >= SPLIT_MIN_WIDTH {
        let div_w = 7.0;
        let ratio = state.tabs.tabs[i].split_ratio.clamp(0.1, 0.9);
        let x = rect.left() + (rect.width() - div_w) * ratio;
        let left = Rect::from_min_max(rect.min, pos2(x, rect.bottom()));
        let div_x = x + div_w * 0.5;
        let line_color = ui.visuals().widgets.noninteractive.bg_stroke.color;
        ui.painter().line_segment(
            [pos2(div_x, rect.top()), pos2(div_x, rect.bottom())],
            Stroke::new(1.0, line_color),
        );
        left
    } else {
        rect
    };
    let pulse =
        ui.style().animation_time > 0.0 && state.config.animations_on(state.system_animations);
    let fill = crate::skeleton::fill(ui, pulse);
    let max_w = (editor_rect.width() - 32.0).clamp(24.0, 680.0);
    crate::skeleton::text_rows(
        ui,
        editor_rect,
        editor_rect.left() + 16.0,
        max_w,
        16.0,
        fill,
    );
    ui.allocate_rect(rect, Sense::hover());
}

fn preview_pane(ui: &mut egui::Ui, state: &mut AppState, i: usize) {
    #[cfg(feature = "plugins")]
    let rect = ui.available_rect_before_wrap();
    #[cfg(feature = "plugins")]
    paint_preview_layer(
        ui,
        state,
        rect,
        iron_sheets_app_core::plugins::LayerTarget::PreviewUnderlay,
    );
    #[cfg(feature = "kanban")]
    if crate::kanban::show(ui, state, i) {
        #[cfg(feature = "plugins")]
        paint_preview_layer(
            ui,
            state,
            rect,
            iron_sheets_app_core::plugins::LayerTarget::PreviewOverlay,
        );
        return;
    }
    crate::preview::show(ui, state, i);
    #[cfg(feature = "plugins")]
    paint_preview_layer(
        ui,
        state,
        rect,
        iron_sheets_app_core::plugins::LayerTarget::PreviewOverlay,
    );
}

#[cfg(feature = "plugins")]
fn paint_preview_layer(
    ui: &egui::Ui,
    state: &AppState,
    rect: Rect,
    target: iron_sheets_app_core::plugins::LayerTarget,
) {
    if let Some(host) = state
        .modules
        .get::<iron_sheets_app_core::plugins::PluginHost>(iron_sheets_app_core::modules::PLUGINS)
    {
        let painter = ui.painter_at(rect);
        let ctx = crate::plugin_gpu::PluginRenderCtx {
            host,
            assets: &state.ui.plugin_assets,
            gpu: &state.ui.plugin_gpu,
            frame: &state.ui.gpu_frame,
        };
        crate::plugin_gpu::paint_layer(&painter, rect, &target, ctx);
        crate::plugin_draw::paint_layer(&painter, rect, &target, host, &state.ui.plugin_assets);
    }
}

pub const SPLIT_MIN_WIDTH: f32 = 450.0;
const KEY_STEP: f32 = 24.0;

pub fn split_narrow_id() -> Id {
    Id::NULL.with("iron_sheets_split_narrow")
}

fn split(ui: &mut egui::Ui, state: &mut AppState, i: usize) {
    let rect = ui.available_rect_before_wrap();
    let narrow = rect.width() < SPLIT_MIN_WIDTH;
    ui.ctx()
        .data_mut(|d| d.insert_temp(split_narrow_id(), narrow));
    let kind = FileKind::from_path(&state.tabs.tabs[i].path);
    let (l, r) = if state.config.split_each_half {
        state.tabs.tabs[i].split_modes
    } else {
        (ViewMode::Source, ViewMode::Preview)
    };
    let fix = |m: ViewMode| {
        if state.config.view_allowed(kind, m) {
            m
        } else {
            ViewMode::Source
        }
    };
    let (l, r) = (fix(l), fix(r));
    let is_editor = |m: ViewMode| m != ViewMode::Preview;
    let shown = if narrow && l == ViewMode::Preview {
        r
    } else {
        l
    };
    state.tabs.tabs[i].split_shown = if narrow || is_editor(l) == is_editor(r) {
        (is_editor(shown), !is_editor(shown))
    } else {
        (true, true)
    };
    if narrow {
        show_mode(ui, state, i, shown);
        return;
    }
    let div_w = 7.0;
    let ratio = state.tabs.tabs[i].split_ratio.clamp(0.1, 0.9);
    let x = rect.left() + (rect.width() - div_w) * ratio;
    let left = Rect::from_min_max(rect.min, pos2(x, rect.bottom()));
    let div = Rect::from_min_max(pos2(x, rect.top()), pos2(x + div_w, rect.bottom()));
    let right = Rect::from_min_max(pos2(x + div_w, rect.top()), rect.max);
    let tab_id = state.tabs.tabs[i].id;
    let resp = ui.interact(div, Id::NULL.with(("split_divider", tab_id)), Sense::drag());
    let percent = f64::from((ratio * 100.0).round());
    resp.widget_info(|| WidgetInfo::slider(true, percent, tr("Split divider")));
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    if resp.has_focus() {
        let filter = egui::EventFilter {
            horizontal_arrows: true,
            ..Default::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, filter));
        let pressed = |k| f32::from(ui.input(|i| i.key_pressed(k)));
        let step = pressed(egui::Key::ArrowRight) - pressed(egui::Key::ArrowLeft);
        if step != 0.0 {
            state.tabs.tabs[i].split_ratio =
                (ratio + step * KEY_STEP / (rect.width() - div_w)).clamp(0.1, 0.9);
            ui.ctx().request_repaint();
        }
    }
    if resp.dragged() {
        if let Some(p) = ui.ctx().pointer_latest_pos() {
            state.tabs.tabs[i].split_ratio =
                ((p.x - rect.left() - div_w / 2.0) / (rect.width() - div_w)).clamp(0.1, 0.9);
        }
    }
    let line_color = if resp.hovered() || resp.dragged() || resp.has_focus() {
        ui.visuals().widgets.hovered.fg_stroke.color
    } else {
        ui.visuals().widgets.noninteractive.bg_stroke.color
    };
    ui.painter().line_segment(
        [div.center_top(), div.center_bottom()],
        Stroke::new(1.0, line_color),
    );
    if is_editor(l) != is_editor(r) {
        let (editor_rect, preview_rect, editor_mode) = if is_editor(l) {
            (left, right, l)
        } else {
            (right, left, r)
        };
        editor_and_preview(ui, state, i, editor_rect, preview_rect, editor_mode);
    } else {
        half(ui, left, |ui| show_mode(ui, state, i, l));
        let mut shadow = state
            .ui
            .split_shadows
            .remove(&tab_id)
            .filter(|s| s.path == state.tabs.tabs[i].path)
            .unwrap_or_else(|| {
                let mut s = iron_sheets_app_core::tabs::Tab::new(
                    tab_id | 1 << 62,
                    state.tabs.tabs[i].path.clone(),
                );
                s.sel = state.tabs.tabs[i].sel.clone();
                s
            });
        shadow.view = r;
        state.tabs.tabs.push(shadow);
        let j = state.tabs.tabs.len() - 1;
        state.ui.editor.passive = true;
        half(ui, right, |ui| show_mode(ui, state, j, r));
        state.ui.editor.passive = false;
        if let Some(s) = state.tabs.tabs.pop() {
            state.ui.split_shadows.insert(tab_id, s);
        }
    }
    if state.config.split_each_half {
        for (k, half_rect) in [(0, left), (1, right)] {
            if let Some(m) = half_switch(ui, state, i, half_rect, k, kind) {
                let t = &mut state.tabs.tabs[i];
                if k == 0 {
                    t.split_modes.0 = m;
                } else {
                    t.split_modes.1 = m;
                }
            }
        }
    }
    ui.allocate_rect(rect, Sense::hover());
}

fn half(ui: &mut egui::Ui, rect: Rect, f: impl FnOnce(&mut egui::Ui)) {
    ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
        ui.set_clip_rect(rect.intersect(ui.clip_rect()));
        f(ui);
    });
}

fn show_mode(ui: &mut egui::Ui, state: &mut AppState, i: usize, m: ViewMode) {
    if m == ViewMode::Preview {
        preview_pane(ui, state, i);
    } else {
        with_view(state, i, m, |state| crate::editor::show(ui, state, i));
    }
}

fn with_view<R>(
    state: &mut AppState,
    i: usize,
    m: ViewMode,
    f: impl FnOnce(&mut AppState) -> R,
) -> R {
    let old = std::mem::replace(&mut state.tabs.tabs[i].view, m);
    let r = f(state);
    if let Some(t) = state.tabs.tabs.get_mut(i) {
        t.view = old;
    }
    r
}

fn editor_and_preview(
    ui: &mut egui::Ui,
    state: &mut AppState,
    i: usize,
    editor_rect: Rect,
    preview_rect: Rect,
    editor_mode: ViewMode,
) {
    let preview_first = ui.ctx().input(|inp| {
        let over_preview = inp
            .pointer
            .latest_pos()
            .is_some_and(|p| preview_rect.contains(p));
        over_preview && inp.smooth_scroll_delta != egui::Vec2::ZERO
    });
    let sync_on = state.config.sync_scroll
        && !matches!(
            FileKind::from_path(&state.tabs.tabs[i].path),
            FileKind::Html | FileKind::D2
        );
    let sync_align = state.config.sync_align;
    let show_editor = |ui: &mut egui::Ui, state: &mut AppState| {
        state.ui.editor.beside_preview = true;
        half(ui, editor_rect, |ui| show_mode(ui, state, i, editor_mode));
        state.ui.editor.beside_preview = false;
    };
    let show_preview = |ui: &mut egui::Ui, state: &mut AppState| {
        half(ui, preview_rect.shrink2(vec2(4.0, 0.0)), |ui| {
            preview_pane(ui, state, i);
        });
    };
    if preview_first {
        show_preview(ui, state);
        crate::scrollsync::sync(&mut state.tabs.tabs[i], sync_on, sync_align);
        show_editor(ui, state);
    } else {
        show_editor(ui, state);
        crate::scrollsync::sync(&mut state.tabs.tabs[i], sync_on, sync_align);
        show_preview(ui, state);
    }
}

fn half_switch(
    ui: &mut egui::Ui,
    state: &AppState,
    i: usize,
    rect: Rect,
    k: usize,
    kind: FileKind,
) -> Option<ViewMode> {
    let cur = if k == 0 {
        state.tabs.tabs[i].split_modes.0
    } else {
        state.tabs.tabs[i].split_modes.1
    };
    let modes: Vec<(ViewMode, Icon, &str)> = [
        (ViewMode::Source, Icon::Source, tr("Source")),
        (ViewMode::Live, Icon::Live, tr("Live")),
        (ViewMode::Preview, Icon::Preview, tr("Preview")),
    ]
    .into_iter()
    .filter(|m| state.config.view_allowed(kind, m.0))
    .collect();
    let side = ui.spacing().interact_size.y;
    let w = side * modes.len() as f32;
    let at = pos2(rect.right() - w - 14.0, rect.top() + 4.0);
    let mut picked = None;
    let painter = ui.painter_at(rect);
    painter.rect_filled(
        Rect::from_min_size(at, vec2(w, side)).expand(2.0),
        4.0,
        ui.visuals().window_fill.gamma_multiply(0.85),
    );
    for (n, (m, icon, name)) in modes.into_iter().enumerate() {
        let r = Rect::from_min_size(at + vec2(n as f32 * side, 0.0), vec2(side, side));
        let half = if k == 0 {
            tr("Left half")
        } else {
            tr("Right half")
        };
        let resp = ui.interact(
            r,
            Id::NULL.with(("split_half_mode", state.tabs.tabs[i].id, k, n)),
            Sense::click(),
        );
        resp.widget_info(|| {
            WidgetInfo::selected(
                egui::Role::Button,
                true,
                cur == m,
                format!("{half}: {name}"),
            )
        });
        let v = ui.style().interact_selectable(&resp, cur == m);
        if cur == m || resp.hovered() {
            painter.rect_filled(r.shrink(1.0), 3.0, v.weak_bg_fill);
        }
        crate::icons::paint(&painter, r, icon, v.fg_stroke.color);
        if resp.on_hover_text(format!("{half}: {name}")).clicked() {
            picked = Some(m);
        }
    }
    picked
}

fn show_pane(ui: &mut egui::Ui, state: &mut AppState, i: usize) {
    #[cfg(feature = "plugins")]
    crate::plugin_pane::show(ui, state, i);
    #[cfg(not(feature = "plugins"))]
    {
        let _ = (state, i);
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.18).min(120.0));
            ui.weak(tr("Plugins are not in this build"));
        });
    }
}

pub fn show_passive(ui: &mut egui::Ui, state: &mut AppState, i: usize) {
    if state.tabs.tabs[i].pane.is_some() {
        return show_pane(ui, state, i);
    }
    #[cfg(feature = "terminal")]
    if state.tabs.tabs[i].term.is_some() {
        crate::terminal::show(ui, state, i, false);
        return;
    }
    iron_sheets_app_core::command::open_shown(state, i);
    let t = &state.tabs.tabs[i];
    let note = if t.web.is_some() {
        Some(tr("Browser tab: click to show it"))
    } else if t.is_empty() {
        Some(tr("New tab: click to use it"))
    } else if t.load_error.is_some() {
        Some(tr("Can't open this file: click for details"))
    } else {
        match state.docs.get(&t.path).map(|d| d.kind) {
            None => Some(tr("Loading...")),
            Some(FileKind::Other) => Some(tr("Click to edit")),
            #[cfg(not(feature = "excalidraw"))]
            Some(FileKind::Excalidraw) => Some(tr("Click to view")),
            #[cfg(not(feature = "pdf-view"))]
            Some(FileKind::Pdf) => Some(tr("Click to view")),
            Some(_) => None,
        }
    };
    if let Some(note) = note {
        ui.centered_and_justified(|ui| ui.weak(note));
        return;
    }
    let preview_only = state
        .docs
        .get(&state.tabs.tabs[i].path)
        .is_some_and(|d| d.kind.is_viewed());
    let n = state.commands.len();
    state.ui.editor.passive = true;
    match state.tabs.tabs[i].view {
        _ if preview_only => preview_pane(ui, state, i),
        ViewMode::Source | ViewMode::Live if state.config.unfocused_keep_mode => {
            crate::editor::show(ui, state, i);
        }
        ViewMode::Split if state.config.unfocused_keep_mode => split(ui, state, i),
        _ => preview_pane(ui, state, i),
    }
    state.ui.editor.passive = false;
    state.commands.truncate(n);
}
