use crate::dialogs;
use crate::state::AppState;
pub use iron_sheets_app_core::command::*;
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_app_core::layout::Area;
use iron_sheets_app_core::platform::Platform;
use iron_sheets_core::config::ViewMode;

pub fn collect_shortcuts(ctx: &egui::Context, state: &mut AppState) {
    let (handled, changed) = crate::settings::handle_recording(
        ctx,
        &mut state.settings,
        (&mut state.config, &mut state.keymap),
        state.palette.rebind.is_some(),
    );
    if changed {
        state.touch_config();
    }
    if handled {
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
    let waits = opens_palette(&state.commands) || (state.palette.open && !state.ui.modal_shown);
    let is_text = |e: &egui::Event| typed(e).is_some();
    let later = ctx.input(|i| {
        let ctrl = |e: &egui::Event| {
            matches!(e, egui::Event::Key { pressed: true, modifiers, .. } if modifiers.command)
        };
        let at = i.events.iter().rposition(ctrl).unwrap_or(i.events.len());
        i.events[at..].iter().filter(|e| is_text(e)).count()
    });
    let hits = crate::keys_egui::dispatch_with(&state.keymap, ctx, |h| {
        !in_terminal || crate::keys_egui::passes_terminal(&h.binding)
    });
    for idx in hits {
        if all_commands()[idx].id == "file.rename"
            && let Some(path) = crate::sidebar::files::focused_row(ctx)
        {
            state.commands.push(
                match state.workspace.roots.iter().position(|r| *r == path) {
                    Some(i) => Command::RenameRoot(i),
                    None => Command::Rename { path },
                },
            );
            continue;
        }
        if let Some(c) = (all_commands()[idx].make)(&state.tabs) {
            state.commands.push(c);
        }
    }
    if waits || opens_palette(&state.commands) {
        ctx.input_mut(|i| {
            let all = i.events.iter().filter(|e| is_text(e)).count();
            let mut stay = if waits { 0 } else { all - later.min(all) };
            i.events.retain(|e| match typed(e) {
                Some(t) if stay == 0 => {
                    let early = &mut state.ui.typed_early;
                    early.extend(t.chars().map(|c| if c.is_control() { ' ' } else { c }));
                    false
                }
                Some(_) => {
                    stay -= 1;
                    true
                }
                None => true,
            });
        });
    }
}

fn typed(e: &egui::Event) -> Option<&str> {
    match e {
        egui::Event::Paste(t) => Some(t),
        _ => typed_text(e),
    }
}

pub(crate) fn typed_text(e: &egui::Event) -> Option<&str> {
    match e {
        egui::Event::Text(t) | egui::Event::Ime(egui::ImeEvent::Commit(t)) => Some(t),
        _ => None,
    }
}

fn opens_palette(commands: &[Command]) -> bool {
    commands.iter().any(|c| {
        matches!(
            c,
            Command::QuickOpen | Command::SearchAll | Command::CommandPalette
        )
    })
}

pub(crate) fn not_here(state: &mut AppState, key: &str) {
    if let Some(e) = state.keymap.index_of(key) {
        state.status.info(fill(
            tr("{command} is not available here"),
            &[("command", tr(crate::keymap::id_and_title(e).1))],
        ));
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
    if crate::sidebar::trees::take_command(state, &cmd) {
        return;
    }
    #[cfg(feature = "d2")]
    if state.ui.d2_export.running() && !state.has_pending_copies() {
        match cmd {
            Command::Quit => {
                return state.dialogs.confirm_safe(
                    tr("Not finished yet"),
                    tr("A diagram is still being exported. If you quit now, the export is stopped.").into(),
                    tr("Quit anyway"),
                    vec![Command::LeaveJobs, Command::Quit],
                );
            }
            Command::LeaveJobs => return state.ui.d2_export.finish(),
            _ => {}
        }
    }
    let reveal = match &cmd {
        Command::SetSidebarView(v) => Some(*v),
        Command::GlobalSearch { .. } => Some(crate::state::SidebarView::Search),
        _ => None,
    };
    let fronts = matches!(
        cmd,
        Command::ActivateTab(_)
            | Command::OpenPath { .. }
            | Command::OpenHit { .. }
            | Command::OpenLink { .. }
    );
    let left = state.config.sidebar_visible;
    let cmd = iron_sheets_app_core::command::execute(state, platform, cmd);
    if fronts {
        state.ui.dock.front_active();
    }
    if let Some(v) = reveal {
        state.ui.dock.reveal = Some(v);
        match state.ui.dock.layout.area_of(v.tab_id()) {
            None | Some(Area::Left) => {}
            at => {
                state.config.sidebar_visible = left;
                state.config.right_sidebar_visible |= at == Some(Area::Right);
            }
        }
    }
    let Some(cmd) = cmd else {
        return;
    };
    let w = platform.waker();
    if matches!(cmd, Command::AddRootDialog | Command::OpenFileDialog) && !state.dialogs.picking {
        state.status.info(tr("Opening the system dialog..."));
    }
    match cmd {
        Command::AddRootDialog => dialogs::pick_folder(&mut state.dialogs, &w),
        #[cfg(feature = "collab")]
        Command::Collab(op) => crate::collab::frontend(state, platform, &w, op),
        Command::OpenFileDialog => dialogs::pick_files(&mut state.dialogs, &w),
        Command::ExportSettings => dialogs::transfer_settings(state, &w, true),
        Command::ImportSettings => dialogs::transfer_settings(state, &w, false),
        Command::RegexHelp => state.ui.regex_help = true,
        #[cfg(feature = "plugins")]
        Command::ReplacePlugin { id, src } => {
            state.ui.plugin_replace.push((id, src));
            w.wake();
        }
        Command::EditorKey(key) => {
            let at = state.ui.focus_tab;
            let tab = (state.tabs.active_tab()).filter(|t| at == Some((t.id, t.nav_gen)));
            let entry = state.keymap.index_of(key);
            let fits = entry.is_some_and(|e| crate::keymap::command_of(e, &state.tabs).is_some());
            if let Some(tab) = tab.filter(|_| fits) {
                let right = state.ui.split_shadows.get(&tab.id);
                let right = right.filter(|_| tab.view == ViewMode::Split);
                let focus = state.ui.return_focus;
                state.ui.editor.run_key(key, focus, tab, right);
            } else {
                not_here(state, key);
            }
        }
        #[cfg(feature = "graph")]
        Command::OpenGraph if state.config.module_graph => {
            let dock = &mut state.ui.dock;
            match dock
                .layout
                .area_of(crate::state::SidebarView::Graph.tab_id())
            {
                Some(a) if !a.is_sidebar() => dock.show_view(crate::state::SidebarView::Graph),
                _ => dock.dock_view(crate::state::SidebarView::Graph, Area::Main),
            }
        }
        Command::Dock(op) => crate::dock::run(state, op),
        #[cfg(feature = "spell")]
        Command::SpellFix => state.ui.editor_features.spell_fix.requested = true,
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
        #[cfg(feature = "d2")]
        Command::ExportD2 => crate::d2_export::open(state),
        #[cfg(feature = "d2")]
        Command::Export if crate::d2_export::handles(state) => crate::d2_export::open(state),
        Command::ExportPdf => crate::preview::typst::export_pdf(state, &w),
        Command::Export => crate::preview::typst::export_dialog(state),
        Command::CopyAsFile(p) => match crate::os_clip::copy_files(&[p]) {
            Ok(()) => {
                state.ui.md_preview.rich.cancel();
                state.status.info(tr("Copied as file"));
            }
            Err(e) => state.status.error(fill(
                tr("Cannot copy to the clipboard: {error}"),
                &[("error", &e)],
            )),
        },
        _ => {}
    }
}
