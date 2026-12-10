use crate::dialogs;
use crate::state::AppState;
pub use iron_sheets_app_core::command::*;
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_app_core::platform::Platform;

pub fn collect_shortcuts(ctx: &egui::Context, state: &mut AppState) {
    if crate::settings::handle_recording(state, ctx) {
        return;
    }
    if state.settings.open && ctx.embed_viewports() {
        crate::settings::nav_keys(ctx, &mut state.settings, state.config.mouse_nav_buttons);
    }
    state.ui.editor_features.consume_wiki_nav(ctx);
    #[cfg(feature = "terminal")]
    let in_terminal = crate::terminal::focused(ctx, state);
    #[cfg(not(feature = "terminal"))]
    let in_terminal = false;
    let hits = crate::keys_egui::dispatch_with(&state.keymap, ctx, |h| {
        !in_terminal || crate::keys_egui::passes_terminal(&h.binding)
    });
    for idx in hits {
        if let Some(c) = (all_commands()[idx].make)(&state.tabs) {
            state.commands.push(c);
        }
    }
}

pub fn execute(state: &mut AppState, platform: &mut dyn Platform, cmd: Command) {
    if let (Command::Save, Some(p)) = (
        &cmd,
        state
            .ui
            .editor
            .focused_embed()
            .map(std::path::Path::to_path_buf),
    ) {
        return iron_sheets_app_core::command::save_one(state, &p);
    }
    let reveal = match &cmd {
        Command::SetSidebarView(v) => Some(*v),
        Command::GlobalSearch { .. } => Some(crate::state::SidebarView::Search),
        _ => None,
    };
    let shown = state.config.sidebar_visible;
    let cmd = iron_sheets_app_core::command::execute(state, platform, cmd);
    if let Some(v) = reveal {
        state.ui.dock.reveal = Some(v);
        if state.ui.dock.in_main(v) {
            state.config.sidebar_visible = shown;
        }
    }
    let Some(cmd) = cmd else {
        return;
    };
    let w = platform.waker();
    match cmd {
        Command::AddRootDialog => dialogs::pick_folder(&mut state.dialogs, &w),
        #[cfg(feature = "collab")]
        Command::Collab(op) => crate::collab::frontend(state, platform, &w, op),
        Command::OpenFileDialog => dialogs::pick_files(&mut state.dialogs, &w),
        Command::SaveAsDialog { path, after } => {
            let name = suggested_name(state, &path);
            dialogs::pick_save(&mut state.dialogs, &w, path, after, &name, None);
        }
        Command::RegexHelp => state.ui.regex_help = true,
        #[cfg(feature = "graph")]
        Command::OpenGraph => {
            state
                .ui
                .dock
                .dock_view(crate::state::SidebarView::Graph.tab_id(), false, None);
        }
        #[cfg(all(feature = "excalidraw", feature = "typst"))]
        Command::ExcalidrawToMath => {
            if let Some(p) = state.tabs.active_path().map(std::path::Path::to_path_buf) {
                state.ui.to_math.begin(&p, crate::to_math::Mode::All);
                if let Some(t) = state.tabs.active_tab_mut()
                    && t.view == iron_sheets_core::config::ViewMode::Source
                {
                    t.view = iron_sheets_core::config::ViewMode::Preview;
                }
            }
        }
        Command::ExportPdf => crate::preview::typst::export_pdf(state, &w),
        Command::Export => crate::preview::typst::export_dialog(state),
        Command::CopyAsFile(p) => match crate::os_clip::copy_files(&[p]) {
            Ok(()) => state.status.info(tr("Copied as file")),
            Err(e) => state.status.error(fill(
                tr("Cannot copy to the clipboard: {error}"),
                &[("error", &e)],
            )),
        },
        _ => {}
    }
}
