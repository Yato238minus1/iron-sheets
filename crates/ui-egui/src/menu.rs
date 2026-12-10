use crate::command::{Command, MENU_GROUPS, all_commands};
use crate::state::AppState;
use iron_sheets_app_core::i18n::tr;
use iron_sheets_app_core::tr_noop;

pub fn show(ui: &mut egui::Ui, state: &mut AppState) {
    let mut out: Vec<Command> = Vec::new();
    egui::MenuBar::new().ui(ui, |ui| {
        if state.config.status_sidebar_button && !state.config.sidebar_visible {
            sidebar_button(ui, state, &mut out);
        }
        for menu in [
            tr_noop!("File"),
            tr_noop!("Edit"),
            tr_noop!("View"),
            tr_noop!("Workspace"),
            #[cfg(feature = "collab")]
            tr_noop!("Collaboration"),
            tr_noop!("Help"),
        ] {
            crate::anim::menu_button(
                ui,
                egui::Id::NULL.with(("menu_bar_menu", menu)),
                tr(menu),
                false,
                |ui| {
                    if menu == "Workspace" {
                        ui.menu_button(tr("Switch workspace"), |ui| {
                            let cur_ws = state.workspace.name.clone();
                            for n in state.workspace_list() {
                                let cur = *n == cur_ws;
                                if ui.selectable_label(cur, n).clicked() {
                                    out.push(Command::SwitchWorkspace(n.clone()));
                                    ui.close();
                                }
                            }
                        });
                        ui.menu_button(tr("Remove folder"), |ui| {
                            for i in 0..state.workspace.roots.len() {
                                if ui.button(state.workspace.root_label(i)).clicked() {
                                    out.push(Command::RemoveRoot(i));
                                    ui.close();
                                }
                            }
                            if state.workspace.roots.is_empty() {
                                ui.label(tr("No folders"));
                            }
                        });
                        ui.separator();
                    }
                    let mut item =
                        |ui: &mut egui::Ui, ci: usize, info: &crate::command::CommandInfo| {
                            if iron_sheets_app_core::command::hidden(&state.config, info.id) {
                                return;
                            }
                            let cmd = (info.make)(&state.tabs);
                            let mut b = match checked(state, info.id) {
                                Some(on) => egui::Button::selectable(on, tr(info.title)),
                                None => egui::Button::new(tr(info.title)),
                            };
                            let hint = state.keymap.hint(ci);
                            if !hint.is_empty() {
                                b = b.shortcut_text(hint);
                            }
                            if ui.add_enabled(cmd.is_some(), b).clicked() {
                                out.extend(cmd);
                                ui.close();
                            }
                        };
                    let cmds = all_commands()
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| c.menu == Some(menu));
                    for group in MENU_GROUPS {
                        let mut entries = cmds.clone().filter(|(_, c)| c.group == Some(*group));
                        if let Some(first) = entries.next() {
                            ui.menu_button(tr(group), |ui| {
                                for (ci, info) in std::iter::once(first).chain(entries) {
                                    item(ui, ci, info);
                                }
                            });
                        }
                    }
                    for (ci, info) in cmds.filter(|(_, c)| c.group.is_none()) {
                        item(ui, ci, info);
                    }
                    if menu == "View" {
                        ui.separator();
                        ui.menu_button(tr("Preview font"), |ui| {
                            let cur = if state.config.professional && state.config.pro_fonts {
                                ""
                            } else {
                                state.config.preview_font.as_str()
                            };
                            for (id, label) in iron_sheets_app_core::settings_model::PREVIEW_FONTS {
                                if ui.selectable_label(cur == *id, *label).clicked() {
                                    out.push(Command::SetPreviewFont(id.to_string()));
                                    ui.close();
                                }
                            }
                        });
                    }
                },
            );
        }
        if state.config.custom_title_bar {
            crate::titlebar::show(ui, &mut out);
        }
    });
    state.commands.extend(out);
}

pub(crate) const SIDEBAR_BUTTON: &str = "Menu bar: sidebar button";

pub(crate) fn sidebar_button(ui: &mut egui::Ui, state: &AppState, out: &mut Vec<Command>) {
    let (icon, tip) = if state.config.sidebar_visible {
        (crate::icons::Icon::Left, tr("Hide sidebar"))
    } else {
        (crate::icons::Icon::Right, tr("Show sidebar"))
    };
    let r = crate::icons::flat_button(ui, icon, tip).on_hover_text(crate::tab_ui::tip_with_key(
        &state.keymap,
        tip,
        "view.sidebar",
    ));
    if r.clicked() {
        out.push(Command::ToggleSidebar);
    }
    crate::tab_ui::hide_button_menu(&r, SIDEBAR_BUTTON, out);
}

fn checked(state: &AppState, id: &str) -> Option<bool> {
    use crate::state::SidebarView::*;
    use iron_sheets_core::config::ThemePref;
    use iron_sheets_core::config::ViewMode;
    let mode = |m| state.tabs.active_tab().map(|t| t.view == m);
    let theme = |t| Some(state.config.theme == t);
    match id {
        "view.files" => Some(state.sidebar_view == Files),
        "view.search" => Some(state.sidebar_view == Search),
        "view.outline" => Some(state.sidebar_view == Outline),
        "view.links" => Some(state.sidebar_view == Links),
        "view.symbols" => Some(state.sidebar_view == Symbols),
        #[cfg(feature = "git")]
        "view.git" => Some(state.sidebar_view == Git),
        #[cfg(feature = "calendar")]
        "view.calendar" => Some(state.sidebar_view == Calendar),
        "view.history" => Some(state.sidebar_view == History),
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

    #[test]
    fn every_view_menu_group_has_entries_and_wrap_stays_flat() {
        let mut grouped = std::collections::BTreeMap::<&str, usize>::new();
        for c in all_commands().iter().filter(|c| c.menu == Some("View")) {
            if let Some(g) = c.group {
                *grouped.entry(g).or_default() += 1;
            }
        }
        for g in MENU_GROUPS {
            assert!(
                grouped.get(g).copied().unwrap_or(0) >= 3,
                "{g} has entries: {grouped:?}"
            );
        }
        let wrap = all_commands().iter().find(|c| c.id == "view.wrap");
        assert_eq!(wrap.and_then(|c| c.group), None);
        assert!(
            all_commands()
                .iter()
                .all(|c| c.group.is_none() || c.menu.is_some())
        );
    }
}
