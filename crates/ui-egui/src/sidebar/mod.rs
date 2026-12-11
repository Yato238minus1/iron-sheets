#[cfg(feature = "calendar")]
pub mod calendar;
pub mod files;
#[cfg(feature = "git")]
pub mod git;
pub mod history;
pub mod links;
pub mod outline;
#[cfg(feature = "plugins")]
pub mod plugins;
pub mod search;
pub mod symbols;
pub use iron_sheets_app_core::sidebar::{links_model, outline_model, search_model};

use crate::command::Command;
use crate::state::{AppState, SidebarView};
use iron_sheets_app_core::i18n::tr;
use iron_sheets_app_core::tr_noop;

pub fn show(ui: &mut egui::Ui, state: &mut AppState, shift: f32) {
    let rect = ui.max_rect();
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_max(
        rect.min - egui::vec2(shift, 0.0),
        rect.max,
    )));
    child.shrink_clip_rect(rect);
    show_views(&mut child, state);
    ui.allocate_rect(rect, egui::Sense::hover());
}

type View = (&'static str, &'static str, SidebarView);

const ALL_VIEWS: &[View] = &[
    (tr_noop!("Files"), tr_noop!("File tree"), SidebarView::Files),
    (
        tr_noop!("Search"),
        tr_noop!("Search the workspace"),
        SidebarView::Search,
    ),
    (
        tr_noop!("Outline"),
        tr_noop!("Headings of the open note"),
        SidebarView::Outline,
    ),
    (
        tr_noop!("Links"),
        tr_noop!("Links and backlinks of the open note"),
        SidebarView::Links,
    ),
    (
        tr_noop!("Symbols"),
        tr_noop!("Find a Typst symbol"),
        SidebarView::Symbols,
    ),
    #[cfg(feature = "git")]
    (
        tr_noop!("Git"),
        tr_noop!("Changes, commit, push and pull"),
        SidebarView::Git,
    ),
    #[cfg(feature = "calendar")]
    (
        tr_noop!("Calendar"),
        tr_noop!("Month grid and daily notes"),
        SidebarView::Calendar,
    ),
    (
        tr_noop!("History"),
        tr_noop!("Undo steps of the open note and file changes"),
        SidebarView::History,
    ),
    #[cfg(feature = "plugins")]
    (
        tr_noop!("Plugins"),
        tr_noop!("Panels of your plugins"),
        SidebarView::Plugins,
    ),
    #[cfg(feature = "collab")]
    (
        tr_noop!("Live collaboration"),
        tr_noop!("Share notes live, join shares, follow people"),
        SidebarView::Collab,
    ),
    #[cfg(feature = "graph")]
    (
        tr_noop!("Graph"),
        tr_noop!("Notes and their links, coloured by tag"),
        SidebarView::Graph,
    ),
];

fn views(ui: &egui::Ui, state: &AppState) -> std::sync::Arc<[View]> {
    let git = {
        #[cfg(feature = "git")]
        {
            iron_sheets_app_core::git::GitModule::panel_shown(state)
        }
        #[cfg(not(feature = "git"))]
        false
    };
    let cal = {
        #[cfg(feature = "calendar")]
        {
            state
                .modules
                .enabled(iron_sheets_app_core::modules::CALENDAR)
        }
        #[cfg(not(feature = "calendar"))]
        false
    };
    let plugins = {
        #[cfg(feature = "plugins")]
        {
            state
                .modules
                .enabled(iron_sheets_app_core::modules::PLUGINS)
        }
        #[cfg(not(feature = "plugins"))]
        false
    };
    type Cached = ((u64, SidebarView, bool, bool, bool), std::sync::Arc<[View]>);
    let (id, key) = (
        egui::Id::NULL.with("sidebar_views"),
        (state.config_gen, state.sidebar_view, git, cal, plugins),
    );
    if let Some((k, v)) = ui.data(|d| d.get_temp::<Cached>(id)) {
        if k == key {
            return v;
        }
    }
    let v: std::sync::Arc<[View]> =
        iron_sheets_app_core::settings_model::sidebar_layout(&state.config.sidebar_views)
            .into_iter()
            .filter(|&(v, shown)| {
                (shown || v == state.sidebar_view)
                    && match v {
                        #[cfg(feature = "git")]
                        SidebarView::Git => git,
                        #[cfg(feature = "calendar")]
                        SidebarView::Calendar => cal,
                        #[cfg(feature = "plugins")]
                        SidebarView::Plugins => plugins,
                        _ => true,
                    }
            })
            .filter_map(|(v, _)| ALL_VIEWS.iter().find(|a| a.2 == v).copied())
            .collect();
    ui.data_mut(|d| d.insert_temp(id, (key, v.clone())));
    v
}
pub fn label(v: SidebarView) -> &'static str {
    ALL_VIEWS.iter().find(|a| a.2 == v).map_or("", |a| tr(a.0))
}

fn icon(v: SidebarView) -> crate::icons::Icon {
    use crate::icons::Icon;
    match v {
        SidebarView::Files => Icon::Folder,
        SidebarView::Search => Icon::Search,
        SidebarView::Outline => Icon::List,
        SidebarView::Links => Icon::Link,
        SidebarView::Symbols => Icon::Sigma,
        #[cfg(feature = "git")]
        SidebarView::Git => Icon::GitBranch,
        #[cfg(feature = "calendar")]
        SidebarView::Calendar => Icon::Calendar,
        SidebarView::History => Icon::Clock,
        #[cfg(feature = "plugins")]
        SidebarView::Plugins => Icon::Plus,
        #[cfg(feature = "collab")]
        SidebarView::Collab => Icon::Sync,
        #[cfg(feature = "graph")]
        SidebarView::Graph => Icon::Graph,
        #[allow(unreachable_patterns)]
        _ => Icon::Folder,
    }
}

const TAB_GAP: f32 = 1.0;
const MORE: &str = tr_noop!("More views");

pub fn fit_views(avail: f32, widths: &[f32], gap: f32, more: f32, cur: usize) -> u32 {
    let all = widths.iter().sum::<f32>() + gap * widths.len().saturating_sub(1) as f32;
    if all <= avail {
        return (1u32 << widths.len()) - 1;
    }
    let mut mask = 1u32 << cur;
    let mut used = more + gap + widths[cur];
    for (i, &w) in widths.iter().enumerate().filter(|&(i, _)| i != cur) {
        if used + gap + w > avail {
            break;
        }
        used += gap + w;
        mask |= 1 << i;
    }
    mask
}

fn show_views(ui: &mut egui::Ui, state: &mut AppState) {
    let mut chosen = None;
    let mut hide = None;
    let views = views(ui, state);
    let views = &views[..];
    let cur = views
        .iter()
        .position(|v| v.2 == state.sidebar_view)
        .unwrap_or(0);
    let (w, gap) = (crate::icons::tab_width(ui), TAB_GAP);
    let button = state.config.status_sidebar_button;
    let mask = fit_views(
        ui.available_width() - if button { w + gap } else { 0.0 },
        &[w; ALL_VIEWS.len()][..views.len()],
        gap,
        w,
        cur,
    );
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(gap, 2.0);
        let id = |v: SidebarView| format!("view.{}", v.id());
        for &(label, hint, v) in views
            .iter()
            .enumerate()
            .filter(|&(i, _)| mask >> i & 1 == 1)
            .map(|(_, v)| v)
        {
            let r = crate::icons::tab(ui, icon(v), tr(label), state.sidebar_view == v, None);
            #[cfg(feature = "collab")]
            if v == SidebarView::Collab {
                crate::collab::badge(ui.painter(), r.rect, state.collab.unread());
            }
            ui.ctx()
                .accesskit_node_builder(r.id, |b| b.set_description(tr(hint)));
            let r = r.on_hover_ui(|ui| {
                ui.label(crate::tab_ui::tip_with_key(
                    &state.keymap,
                    tr(label),
                    &id(v),
                ));
                ui.weak(tr(hint));
                #[cfg(feature = "collab")]
                if let Some(t) = crate::collab::unread_tip(state).filter(|_| v == SidebarView::Collab) {
                    ui.strong(t);
                }
            });
            if r.clicked() {
                chosen = Some(v);
            }
            if r.interact(egui::Sense::drag()).dragged() {
                state.ui.dock.strip_drag = Some(v.tab_id());
            }
            if crate::tab_ui::hide_menu(&r) {
                hide = Some((v, label));
            }
        }
        if mask.count_ones() < views.len() as u32 {
            crate::anim::icon_menu(
                ui,
                egui::Id::NULL.with("sidebar_view_menu"),
                crate::icons::Icon::More,
                tr(MORE),
                egui::PopupCloseBehavior::CloseOnClick,
                |ui| {
                    for &(label, hint, v) in views
                        .iter()
                        .enumerate()
                        .filter(|&(i, _)| mask >> i & 1 == 0)
                        .map(|(_, v)| v)
                    {
                        if ui
                            .selectable_label(state.sidebar_view == v, tr(label))
                            .on_hover_ui(|ui| {
                                ui.label(crate::tab_ui::tip_with_key(
                                    &state.keymap,
                                    tr(hint),
                                    &id(v),
                                ));
                            })
                            .clicked()
                        {
                            chosen = Some(v);
                            ui.close();
                        }
                    }
                },
            )
            .0
            .on_hover_text(tr(MORE));
        }
        if button {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut out = Vec::new();
                crate::menu::sidebar_button(ui, state, &mut out);
                state.commands.extend(out);
            });
        }
    });
    if let Some(v) = chosen {
        state.commands.push(Command::SetSidebarView(v));
    }
    if let Some((v, label)) = hide {
        let gen0 = state.config_gen;
        iron_sheets_app_core::settings_model::hide_sidebar_view(state, v, tr(label));
        if state.config_gen != gen0 {
            state.ui.dock.close_side(v);
        }
    }
    ui.separator();
    crate::dock::show_side(ui, state);
}

pub fn show_view(ui: &mut egui::Ui, state: &mut AppState, v: SidebarView) {
    let other = state.focus_sidebar && v != state.sidebar_view;
    state.focus_sidebar &= !other;
    view(ui, state, v);
    state.focus_sidebar |= other;
}

fn view(ui: &mut egui::Ui, state: &mut AppState, v: SidebarView) {
    match v {
        SidebarView::Files => files::show(ui, state),
        SidebarView::Search => {
            let mut p = std::mem::take(&mut state.ui.search);
            p.show(ui, state);
            state.ui.search = p;
        }
        SidebarView::Outline => {
            let mut p = std::mem::take(&mut state.ui.outline);
            p.show(ui, state);
            state.ui.outline = p;
        }
        SidebarView::Links => {
            let mut p = std::mem::take(&mut state.ui.links);
            p.show(ui, state);
            state.ui.links = p;
        }
        SidebarView::Symbols => {
            let mut p = std::mem::take(&mut state.ui.symbols);
            p.show(ui, state);
            state.ui.symbols = p;
        }
        #[cfg(feature = "git")]
        SidebarView::Git => {
            let mut p = std::mem::take(&mut state.ui.git);
            p.show(ui, state);
            state.ui.git = p;
        }
        #[cfg(feature = "calendar")]
        SidebarView::Calendar => calendar::show(ui, state),
        SidebarView::History => {
            let mut p = std::mem::take(&mut state.ui.history);
            p.show(ui, state);
            state.ui.history = p;
        }
        #[cfg(feature = "plugins")]
        SidebarView::Plugins => {
            let mut p = std::mem::take(&mut state.ui.plugins);
            p.show(ui, state);
            state.ui.plugins = p;
        }
        #[cfg(feature = "collab")]
        SidebarView::Collab => crate::collab::panel(ui, state),
        #[cfg(feature = "graph")]
        SidebarView::Graph => crate::graph::show(ui, state),
        #[allow(unreachable_patterns)]
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::fit_views;

    #[test]
    fn everything_fits() {
        assert_eq!(fit_views(200.0, &[50.0, 50.0, 50.0], 1.0, 20.0, 0), 0b111);
    }

    #[test]
    fn overflow_keeps_the_front_and_the_current_view() {
        let w = [50.0; 4];
        assert_eq!(fit_views(120.0, &w, 1.0, 20.0, 0), 0b0001);
        assert_eq!(fit_views(130.0, &w, 1.0, 20.0, 0), 0b0011);
        assert_eq!(fit_views(130.0, &w, 1.0, 20.0, 3), 0b1001);
        assert_eq!(
            fit_views(40.0, &w, 1.0, 20.0, 2),
            0b0100,
            "too narrow for anything else"
        );
    }
}
