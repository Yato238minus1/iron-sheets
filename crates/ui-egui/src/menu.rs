use crate::command::{Command, all_commands};
use crate::state::AppState;
use iron_sheets_app_core::i18n::tr;
use iron_sheets_app_core::keys::{Key, Mods, Shortcut};
use iron_sheets_app_core::tr_noop;

#[derive(Clone, Copy)]
pub enum E {
    C(&'static str),
    L(&'static str, &'static str),
    Sep,
    Sub(&'static str, &'static [E]),
    Workspaces,
    RemoveFolder,
    PreviewFont,
}

use E::{C, L, Sep, Sub};

const EXPORT: &[E] = &[
    L("file.export_pdf", tr_noop!("PDF...")),
    L("file.export", tr_noop!("Other formats...")),
    L("d2.export", tr_noop!("D2 diagram...")),
];
const ACTIVE_NOTE: &[E] = &[
    L("file.rename", tr_noop!("Rename...")),
    L("file.move", tr_noop!("Move to folder...")),
    C("file.duplicate"),
    C("file.copy_path"),
    C("file.copy_app_link"),
    Sep,
    L("file.reveal_tree", tr_noop!("Reveal in file tree")),
    L(
        "file.show_only_folder",
        tr_noop!("Show only its folder in the file tree"),
    ),
    C("file.reveal"),
    C("file.open_external"),
    Sep,
    L("file.trash", tr_noop!("Move to trash")),
];
const SETTINGS_IO: &[E] = &[C("app.import_settings"), C("app.export_settings")];
const FILE: &[E] = &[
    C("file.new_note"),
    C("file.new_untitled"),
    C("file.new_folder"),
    C("tab.new"),
    C("web.new"),
    Sep,
    C("file.quick_open"),
    C("file.open"),
    C("calendar.today"),
    C("tab.reopen"),
    Sep,
    C("file.save"),
    C("file.save_as"),
    C("file.save_all"),
    Sub(tr_noop!("Export"), EXPORT),
    Sep,
    Sub(tr_noop!("Active note"), ACTIVE_NOTE),
    Sep,
    C("tab.close"),
    Sep,
    C("app.settings"),
    Sub(tr_noop!("Import / export settings"), SETTINGS_IO),
    Sep,
    C("app.restart"),
    C("app.quit"),
];
const EDIT: &[E] = &[
    C("edit.undo"),
    C("edit.redo"),
    Sep,
    C("edit.cut"),
    C("edit.copy"),
    C("edit.copy_rich"),
    C("edit.paste"),
    C("edit.select_all"),
    Sep,
    C("edit.find"),
    C("edit.replace"),
    C("edit.go_to_line"),
    C("edit.search"),
    C("file.search_all"),
    Sep,
    C("edit.spell_fix"),
    C("excalidraw.to_math"),
    C("git.hunk"),
    C("git.hunk_next"),
    C("git.hunk_prev"),
    C("history.clear"),
];
const GO: &[E] = &[
    C("nav.back"),
    C("nav.forward"),
    Sep,
    C("tab.next"),
    C("tab.prev"),
    Sep,
    C("pane.next"),
    C("pane.previous"),
];
const EDITOR_MODE: &[E] = &[
    L("view.source", tr_noop!("Source")),
    L("view.live", tr_noop!("Live preview")),
    L("view.split", tr_noop!("Split")),
    L("view.preview", tr_noop!("Preview")),
    Sep,
    C("view.cycle"),
    Sep,
    C("view.sync"),
    C("view.full_width"),
];
const SIDEBAR: &[E] = &[
    C("view.sidebar"),
    C("view.focus_sidebar"),
    Sep,
    L("view.files", tr_noop!("Files")),
    L("view.search", tr_noop!("Search")),
    L("view.outline", tr_noop!("Outline")),
    L("view.links", tr_noop!("Links")),
    L("view.tags", tr_noop!("Tags")),
    L("view.symbols", tr_noop!("Symbols")),
    L("view.calendar", tr_noop!("Calendar")),
    L("view.history", tr_noop!("History")),
    L("view.git", tr_noop!("Git")),
    L("view.plugins", tr_noop!("Plugins")),
    Sep,
    C("view.another_tree"),
];
const MOVE_TAB: &[E] = &[
    L("pane.tab_left", tr_noop!("One place to the left")),
    L("pane.tab_right", tr_noop!("One place to the right")),
    Sep,
    L("pane.move_next", tr_noop!("Next pane")),
    L("pane.move_previous", tr_noop!("Previous pane")),
    L("pane.to_main", tr_noop!("Main area")),
    L("pane.to_left", tr_noop!("Sidebar")),
    L("pane.to_right", tr_noop!("Right sidebar")),
    L("pane.to_window", tr_noop!("New window")),
];
const PANES: &[E] = &[
    C("pane.split_right"),
    C("pane.split_down"),
    C("pane.split_left"),
    C("pane.split_up"),
    Sep,
    Sub(tr_noop!("Move tab to"), MOVE_TAB),
    Sep,
    C("pane.reset"),
];
const APPEARANCE: &[E] = &[
    L("view.theme_system", tr_noop!("Follow the system")),
    L("view.theme_light", tr_noop!("Light")),
    L("view.theme_dark", tr_noop!("Dark")),
    Sep,
    E::PreviewFont,
    C("view.professional"),
    Sep,
    C("view.themes_folder"),
    C("view.snippets_folder"),
    C("view.reload_themes"),
];
const ZOOM: &[E] = &[C("view.zoom_in"), C("view.zoom_out"), C("view.zoom_reset")];
const VIEW: &[E] = &[
    C("edit.palette"),
    Sep,
    Sub(tr_noop!("Editor mode"), EDITOR_MODE),
    C("view.wrap"),
    C("view.typewriter"),
    Sep,
    Sub(tr_noop!("Sidebar"), SIDEBAR),
    C("pane.toggle_right"),
    Sub(tr_noop!("Panes"), PANES),
    C("view.graph"),
    C("term.new"),
    Sep,
    Sub(tr_noop!("Appearance"), APPEARANCE),
    Sub(tr_noop!("Zoom"), ZOOM),
    C("view.fullscreen"),
    Sep,
    C("view.perf"),
];
const WORKSPACE: &[E] = &[
    E::Workspaces,
    Sep,
    C("ws.add_folder"),
    C("ws.add_folder_path"),
    E::RemoveFolder,
    C("ws.undo_remove"),
    C("ws.rescan"),
    Sep,
    C("ws.switch"),
    C("ws.new_window"),
    C("ws.new"),
    C("ws.rename"),
    C("ws.delete"),
];
const HELP: &[E] = &[
    C("help.keys"),
    C("help.regex"),
    C("help.readme"),
    Sep,
    C("help.check_updates"),
    C("help.about"),
];
#[cfg(feature = "collab")]
const COLLAB: &[E] = &[
    C("collab.share"),
    C("collab.share_note_folder"),
    C("collab.share_folder"),
    Sep,
    C("collab.join"),
    Sep,
    C("collab.comment"),
    Sep,
    C("collab.window"),
    Sep,
    C("collab.stop"),
];

pub const MENUS: &[(&str, &[E])] = &[
    (tr_noop!("File"), FILE),
    (tr_noop!("Edit"), EDIT),
    (tr_noop!("View"), VIEW),
    (tr_noop!("Go"), GO),
    (tr_noop!("Workspace"), WORKSPACE),
    #[cfg(feature = "collab")]
    (tr_noop!("Collaboration"), COLLAB),
    (tr_noop!("Help"), HELP),
];

const FIXED_KEYS: &[(&str, Shortcut)] = {
    const C: Mods = Mods::COMMAND;
    &[
        ("edit.undo", Shortcut::new(C, Key::Z)),
        ("edit.redo", Shortcut::new(C.plus(Mods::SHIFT), Key::Z)),
        ("edit.cut", Shortcut::new(C, Key::X)),
        ("edit.copy", Shortcut::new(C, Key::C)),
        ("edit.paste", Shortcut::new(C, Key::V)),
        ("edit.select_all", Shortcut::new(C, Key::A)),
    ]
};

struct Ctx<'a> {
    state: &'a mut AppState,
    fullscreen: bool,
    out: Vec<Command>,
}

#[derive(PartialEq)]
enum Mark {
    None,
    Check(bool),
    Radio(bool),
}

fn mark(cx: &Ctx<'_>, id: &str) -> Mark {
    match checked(cx.state, cx.fullscreen, id) {
        None => Mark::None,
        Some(on) if radio(id) => Mark::Radio(on),
        Some(on) => Mark::Check(on),
    }
}

fn radio(id: &str) -> bool {
    id.starts_with("view.theme_")
        || matches!(
            id,
            "view.source"
                | "view.live"
                | "view.split"
                | "view.preview"
                | "view.files"
                | "view.search"
                | "view.outline"
                | "view.links"
                | "view.tags"
                | "view.symbols"
                | "view.git"
                | "view.calendar"
                | "view.history"
                | "view.plugins"
        )
}

fn find(id: &str) -> Option<(usize, &'static crate::command::CommandInfo)> {
    all_commands().iter().enumerate().find(|(_, c)| c.id == id)
}

fn has_marks(list: &[E], cx: &Ctx<'_>) -> bool {
    list.iter().any(|e| match e {
        C(id) | L(id, _) => mark(cx, id) != Mark::None,
        _ => false,
    })
}

fn row<'a>(gutter: bool, m: &Mark, label: String) -> egui::Button<'a> {
    use egui::AtomExt;
    let sign = match m {
        Mark::Check(true) => "✓",
        Mark::Radio(true) => "•",
        _ => "",
    };
    if gutter {
        egui::Button::new((sign.atom_size(egui::vec2(14.0, 0.0)), label))
    } else {
        egui::Button::new(label)
    }
}

fn undo_remove_label(state: &AppState) -> Option<String> {
    state
        .removed_root
        .as_ref()
        .filter(|r| r.workspace == state.workspace.name)
        .map(|r| {
            let name = r.path.file_name().map_or_else(
                || r.path.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
            iron_sheets_app_core::i18n::fill(tr("Undo remove folder '{name}'"), &[("name", &name)])
        })
}

fn command_row(
    ui: &mut egui::Ui,
    cx: &mut Ctx<'_>,
    gutter: bool,
    id: &str,
    label: Option<&'static str>,
) {
    let Some((ci, info)) = find(id) else {
        return;
    };
    let state: &AppState = cx.state;
    if !row_shown(state, info) {
        return;
    }
    let mut cmd = (info.make)(&state.tabs);
    let mut text = tr(label.unwrap_or(info.title)).to_string();
    match id {
        "ws.undo_remove" => match undo_remove_label(state) {
            Some(l) => text = l,
            None => cmd = None,
        },
        #[cfg(feature = "collab")]
        "collab.stop" => match iron_sheets_app_core::collab::session::active_session(state) {
            Some(s) if s.host => text = tr("Stop sharing").to_string(),
            _ => text = tr("Leave share").to_string(),
        },
        _ if edit_op(id) && edit_target(ui.ctx(), state).is_none() => cmd = None,
        _ => {}
    }
    let m = mark(cx, id);
    let mut b = row(gutter, &m, text.clone());
    let hint = FIXED_KEYS.iter().find(|(k, _)| *k == id).map_or_else(
        || state.keymap.hint(ci).to_string(),
        |(_, k)| iron_sheets_app_core::keys::shortcut_label(k),
    );
    if !hint.is_empty() {
        b = b.shortcut_text(hint);
    }
    let mut r = ui.add_enabled(cmd.is_some(), b);
    if label.is_some() && text != tr(info.title) {
        r = r.on_hover_text(tr(info.title));
    }
    if let Mark::Check(on) | Mark::Radio(on) = m {
        let role = if matches!(m, Mark::Radio(_)) {
            egui::Role::RadioButton
        } else {
            egui::Role::CheckBox
        };
        r.widget_info(|| egui::WidgetInfo::selected(role, r.enabled(), on, &text));
    } else if gutter {
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, r.enabled(), &text));
    }
    if r.clicked() {
        cx.out.extend(cmd);
        ui.close();
    }
}

fn entries(ui: &mut egui::Ui, cx: &mut Ctx<'_>, list: &[E]) {
    let gutter = has_marks(list, cx);
    let mut sep = false;
    let mut drawn = false;
    for e in list {
        if matches!(e, Sep) {
            sep = drawn;
            continue;
        }
        if !shown(cx, e) {
            continue;
        }
        if sep {
            ui.separator();
            sep = false;
        }
        drawn = true;
        match *e {
            C(id) => command_row(ui, cx, gutter, id, None),
            L(id, label) => command_row(ui, cx, gutter, id, Some(label)),
            Sub(label, sub) => sub_menu(ui, gutter, label, |ui| entries(ui, cx, sub)),
            E::Workspaces => {
                sub_menu(ui, gutter, tr_noop!("Switch workspace"), |ui| {
                    let cur_ws = cx.state.workspace.name.clone();
                    for n in cx.state.workspace_list() {
                        let on = *n == cur_ws;
                        let r = ui.add(row(true, &Mark::Radio(on), n.clone()));
                        r.widget_info(|| {
                            egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, n)
                        });
                        if r.clicked() {
                            cx.out.push(Command::SwitchWorkspace(n.clone()));
                            ui.close();
                        }
                    }
                });
            }
            E::RemoveFolder => {
                sub_menu(ui, gutter, tr_noop!("Remove folder"), |ui| {
                    for i in 0..cx.state.workspace.roots.len() {
                        if ui.button(cx.state.workspace.root_label(i)).clicked() {
                            cx.out
                                .push(Command::RemoveRoot(cx.state.workspace.roots[i].clone()));
                            ui.close();
                        }
                    }
                    if cx.state.workspace.roots.is_empty() {
                        ui.label(tr("No folders"));
                    }
                });
            }
            E::PreviewFont => {
                sub_menu(ui, gutter, tr_noop!("Preview font"), |ui| {
                    preview_fonts(ui, cx);
                });
            }
            Sep => {}
        }
    }
}

fn sub_menu(ui: &mut egui::Ui, gutter: bool, label: &'static str, add: impl FnOnce(&mut egui::Ui)) {
    use egui::AtomExt;
    let text = tr(label);
    let r = if gutter {
        ui.menu_button(("".atom_size(egui::vec2(14.0, 0.0)), text), add)
    } else {
        ui.menu_button(text, add)
    };
    r.response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
}

fn row_shown(state: &AppState, info: &crate::command::CommandInfo) -> bool {
    !iron_sheets_app_core::command::hidden(&state.config, info.id)
        && match info.id {
            "file.save_as" => (info.make)(&state.tabs).is_some(),
            #[cfg(feature = "collab")]
            "collab.stop" => iron_sheets_app_core::collab::session::active_session(state).is_some(),
            _ => true,
        }
}

fn shown(cx: &Ctx<'_>, e: &E) -> bool {
    match e {
        C(id) | L(id, _) => find(id).is_some_and(|(_, c)| row_shown(cx.state, c)),
        Sub(_, list) => list.iter().any(|e| shown(cx, e)),
        _ => true,
    }
}

fn preview_fonts(ui: &mut egui::Ui, cx: &mut Ctx<'_>) {
    let state: &AppState = cx.state;
    let cur = if state.config.professional && state.config.pro_fonts {
        ""
    } else {
        state.config.preview_font.as_str()
    };
    let fonts = iron_sheets_app_core::settings_model::PREVIEW_FONTS
        .iter()
        .filter(|(id, _)| iron_sheets_app_core::setting_cmds::choice_offered(id, &state.config));
    let cur = if cur.is_empty() {
        fonts.clone().next().map_or("", |f| f.0)
    } else {
        cur
    };
    for (id, label) in fonts {
        let m = Mark::Radio(cur == *id);
        let r = ui.add(row(true, &m, tr(label).to_string()));
        r.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, true, cur == *id, tr(label))
        });
        if r.clicked() {
            cx.out.push(Command::SetPreviewFont(id.to_string()));
            ui.close();
        }
    }
}

fn edit_target(ctx: &egui::Context, state: &AppState) -> Option<egui::Id> {
    let alive = |id: egui::Id| ctx.read_response(id).is_some();
    state
        .ui
        .menu_focus
        .as_ref()
        .map(|f| f.0)
        .filter(|id| alive(*id))
        .or_else(|| {
            state
                .tabs
                .active_tab()
                .map(crate::editor::features::editor_id)
                .filter(|id| alive(*id))
        })
}

fn edit_op(id: &str) -> bool {
    matches!(
        id,
        "edit.undo" | "edit.redo" | "edit.cut" | "edit.copy" | "edit.paste" | "edit.select_all"
    )
}

pub(crate) fn edit_menu(ctx: &egui::Context, state: &AppState, op: crate::command::EditMenuOp) {
    use crate::command::EditMenuOp as Op;
    let Some(target) = edit_target(ctx, state) else {
        return;
    };
    ctx.memory_mut(|m| m.request_focus(target));
    if let Some((id, Some(text))) = &state.ui.menu_focus
        && *id == target
    {
        text.clone().store(ctx, target);
    }
    let key = |key, modifiers| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    let ev = match op {
        Op::Undo => key(egui::Key::Z, egui::Modifiers::COMMAND),
        Op::Redo => key(
            egui::Key::Z,
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        ),
        Op::SelectAll => key(egui::Key::A, egui::Modifiers::COMMAND),
        Op::Cut => egui::Event::Cut,
        Op::Copy => egui::Event::Copy,
        Op::Paste => return ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste),
    };
    ctx.input_mut(|i| i.events.push(ev));
}

pub(crate) fn remember_focus(ctx: &egui::Context, state: &mut AppState) {
    if !egui::Popup::is_any_open(ctx) && !state.palette.open {
        state.ui.menu_focus = ctx
            .memory(egui::Memory::focused)
            .map(|id| (id, egui::text_edit::TextEditState::load(ctx, id)));
    }
}

pub(crate) fn return_focus(ctx: &egui::Context, state: &mut AppState) {
    let tab = state.tabs.active_tab().map(|t| (t.id, t.nav_gen));
    let focused = ctx.memory(egui::Memory::focused);
    if state.commands.iter().any(|c| {
        matches!(
            c,
            Command::OpenPath { .. } | Command::OpenHit { .. } | Command::OpenLink { .. }
        )
    }) {
        state.ui.return_focus = None;
    }
    if state.palette.open
        || state.dialogs.current.is_some()
        || ctx.memory(|m| m.top_modal_layer().is_some())
    {
        state.ui.modal_shown = true;
        let here = ctx.viewport_id();
        let moved = std::mem::replace(&mut state.ui.modals_at, here) != here;
        if let Some(id) = state.ui.modal_focus.filter(|_| moved) {
            ctx.memory_mut(|m| m.request_focus(id));
            ctx.request_repaint();
        } else {
            state.ui.modal_focus = focused;
        }
    } else if state.ui.modal_shown {
        if !state.commands.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
            return ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
        state.ui.modal_shown = false;
        state.ui.modal_focus = None;
        ctx.request_repaint_of(egui::ViewportId::ROOT);
        let same = state.ui.focus_tab == tab;
        if let Some((id, _)) = tab.filter(|_| !same && ctx.viewport_id() != egui::ViewportId::ROOT)
        {
            let shown = state.ui.dock.window_of(id);
            if shown != ctx.viewport_id() {
                ctx.send_viewport_cmd_to(shown, egui::ViewportCommand::Focus);
            }
        }
        if let Some(id) = state.ui.return_focus.filter(|id| {
            same && focused.is_none() && !state.focus_editor && ctx.read_response(*id).is_some()
        }) {
            ctx.memory_mut(|m| m.request_focus(id));
            ctx.request_repaint();
        }
    } else if !(egui::Popup::is_any_open(ctx)
        || ctx.input(|i| i.pointer.any_down())
        || !state.commands.is_empty())
    {
        (state.ui.return_focus, state.ui.focus_tab) = (focused, tab);
    }
}

pub fn show(ui: &mut egui::Ui, state: &mut AppState) {
    let fullscreen = ui.ctx().input(|i| i.viewport().fullscreen.unwrap_or(false));
    let mut out: Vec<Command> = Vec::new();
    egui::MenuBar::new().ui(ui, |ui| {
        let mut cx = Ctx {
            state,
            fullscreen,
            out: Vec::new(),
        };
        for (menu, list) in MENUS {
            let any = |e: &E| !matches!(e, Sep) && shown(&cx, e);
            if !list.iter().any(any) {
                continue;
            }
            crate::anim::menu_button(
                ui,
                egui::Id::NULL.with(("menu_bar_menu", *menu)),
                tr(menu),
                false,
                |ui| entries(ui, &mut cx, list),
            );
        }
        out = cx.out;
        if state.config.custom_title_bar {
            crate::titlebar::show(ui, &mut out);
        }
        #[cfg(feature = "plugins")]
        if let Some(host) = state
            .modules
            .get::<iron_sheets_app_core::plugins::PluginHost>(
                iron_sheets_app_core::modules::PLUGINS,
            )
        {
            for (plugin, btn) in
                host.toolbar_buttons(iron_sheets_app_core::plugins::ToolbarLocation::MenuBar)
            {
                let mut b = egui::Button::selectable(btn.active, &btn.label);
                if let Some(tip) = &btn.tooltip {
                    let r = ui.add(b).on_hover_text(tip);
                    if r.clicked() {
                        out.push(Command::Plugin {
                            id: format!("{plugin}/{}", btn.cmd).into(),
                            arg: btn.arg.clone(),
                        });
                    }
                } else {
                    b = egui::Button::selectable(btn.active, &btn.label);
                    if ui.add(b).clicked() {
                        out.push(Command::Plugin {
                            id: format!("{plugin}/{}", btn.cmd).into(),
                            arg: btn.arg.clone(),
                        });
                    }
                }
            }
        }
    });
    state.commands.extend(out);
}

pub(crate) const SIDEBAR_BUTTON: &str = "Sidebar button";

pub(crate) fn sidebar_button(ui: &mut egui::Ui, state: &AppState, out: &mut Vec<Command>) {
    let tip = if state.config.sidebar_visible {
        tr("Hide sidebar")
    } else {
        tr("Show sidebar")
    };
    let r = crate::icons::flat_button(ui, crate::icons::Icon::Sidebar, tip).on_hover_text(
        crate::tab_ui::tip_with_key(&state.keymap, tip, "view.sidebar"),
    );
    if r.clicked() {
        out.push(Command::ToggleSidebar);
    }
    crate::tab_ui::hide_button_menu(&r, SIDEBAR_BUTTON, out);
}

fn checked(state: &AppState, fullscreen: bool, id: &str) -> Option<bool> {
    use crate::state::SidebarView::*;
    use iron_sheets_core::config::ThemePref;
    use iron_sheets_core::config::ViewMode;
    let mode = |m| state.tabs.active_tab().map(|t| t.view == m);
    let theme = |t| Some(state.config.theme == t);
    match id {
        "view.sidebar" => Some(state.config.sidebar_visible),
        "view.fullscreen" => Some(fullscreen),
        "view.perf" => Some(state.perf.overlay),
        "view.professional" => Some(state.config.professional),
        "pane.toggle_right" => Some(
            state.config.right_sidebar_visible
                && state
                    .ui
                    .dock
                    .layout
                    .root(iron_sheets_app_core::layout::Area::Right)
                    .is_some(),
        ),
        "view.files" => Some(state.sidebar_view == Files),
        "view.search" => Some(state.sidebar_view == Search),
        "view.outline" => Some(state.sidebar_view == Outline),
        "view.links" => Some(state.sidebar_view == Links),
        "view.tags" => Some(state.sidebar_view == Tags),
        "view.symbols" => Some(state.sidebar_view == Symbols),
        #[cfg(feature = "git")]
        "view.git" => Some(state.sidebar_view == Git),
        #[cfg(feature = "calendar")]
        "view.calendar" => Some(state.sidebar_view == Calendar),
        "view.history" => Some(state.sidebar_view == History),
        #[cfg(feature = "plugins")]
        "view.plugins" => Some(state.sidebar_view == Plugins),
        "view.source" => mode(ViewMode::Source),
        "view.live" => mode(ViewMode::Live),
        "view.split" => mode(ViewMode::Split),
        "view.preview" => mode(ViewMode::Preview),
        "view.sync" => Some(state.config.sync_scroll),
        "view.full_width" => Some(state.config.preview_full_width),
        "view.wrap" => Some(state.config.editor_wrap),
        "view.typewriter" => Some(state.config.typewriter),
        "view.theme_system" => theme(ThemePref::System),
        "view.theme_light" => theme(ThemePref::Light),
        "view.theme_dark" => theme(ThemePref::Dark),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &[E], into: &mut Vec<&'static str>) {
        for e in list {
            match *e {
                C(id) | L(id, _) => into.push(id),
                Sub(_, sub) => ids(sub, into),
                _ => {}
            }
        }
    }

    #[test]
    fn every_menu_command_is_in_its_menu_once_and_nowhere_else() {
        for (menu, list) in MENUS {
            let mut listed = Vec::new();
            ids(list, &mut listed);
            let mut sorted = listed.clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(sorted.len(), listed.len(), "{menu}: duplicates");
            let mut expected: Vec<&str> = all_commands()
                .iter()
                .filter(|c| c.menu == Some(*menu))
                .map(|c| c.id)
                .collect();
            expected.sort_unstable();
            let present: Vec<&str> = sorted.into_iter().filter(|id| find(id).is_some()).collect();
            assert_eq!(present, expected, "{menu}");
        }
    }

    #[test]
    fn no_menu_group_is_longer_than_seven_rows() {
        fn check(name: &str, list: &[E]) {
            for chunk in list.split(|e| matches!(e, Sep)) {
                let choices = chunk
                    .iter()
                    .all(|e| matches!(e, C(id) | L(id, _) if radio(id)));
                assert!(
                    choices || chunk.len() <= 7,
                    "{name}: {} rows in a group",
                    chunk.len()
                );
            }
            for e in list {
                if let Sub(n, sub) = e {
                    check(n, sub);
                }
            }
        }
        for (menu, list) in MENUS {
            check(menu, list);
        }
    }
}
