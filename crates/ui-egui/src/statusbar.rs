use crate::command::Command;
use crate::state::AppState;
use crate::statusbar_model::{
    DocBadge, WATCH_LIMIT_LABEL, WATCH_LIMIT_TIP, activity_text, message_text,
};
use egui::{Align, Color32, Layout, Rect, Ui, UiBuilder, pos2, vec2};
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_app_core::tr_noop;
use rustc_hash::FxHashMap;
use std::cell::RefCell;

const GAP: f32 = crate::theme::tokens::STATUS_GAP;
const DOT_W: f32 = 11.0;
const SAVING_CUE_AFTER: std::time::Duration = std::time::Duration::from_millis(150);
const PRO_LABEL: &str = tr_noop!("Professional mode");

fn item(ui: &mut Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    let r = ui.add(egui::Label::new(text).selectable(false));
    ui.interact(r.rect, r.id.with("menu"), egui::Sense::CLICK)
}

#[derive(Default)]
struct TextWCache {
    key: (u64, u32),
    widths: FxHashMap<String, f32>,
}

thread_local! {
    static TEXT_W_CACHE: RefCell<TextWCache> = RefCell::new(TextWCache::default());
}

fn text_w_cached(ui: &Ui, font_gen: u64, text: &str) -> f32 {
    let key = (font_gen, ui.ctx().pixels_per_point().to_bits());
    TEXT_W_CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.key != key || c.widths.len() > 512 {
            c.key = key;
            c.widths.clear();
        }
        if let Some(&w) = c.widths.get(text) {
            return w;
        }
        let w = text_w_uncached(ui, text);
        c.widths.insert(text.to_string(), w);
        w
    })
}

fn text_w_uncached(ui: &Ui, text: &str) -> f32 {
    let font = egui::TextStyle::Body.resolve(ui.style());
    ui.painter()
        .layout_no_wrap(text.to_string(), font, Color32::WHITE)
        .size()
        .x
}

pub fn fit_optional(avail: f32, fixed: f32, optional: &[f32]) -> usize {
    let mut used = fixed;
    let mut kept = 0;
    for &w in optional {
        if used + GAP + w > avail {
            break;
        }
        used += GAP + w;
        kept += 1;
    }
    kept
}

fn badge_label(b: DocBadge) -> &'static str {
    if b.is_error() {
        tr("Save failed – retry")
    } else {
        b.text()
    }
}

fn dot_color(ui: &Ui, b: DocBadge) -> Option<Color32> {
    match b {
        DocBadge::Saved => Some(crate::theme::git_green(ui.visuals())),
        DocBadge::Unsaved => Some(ui.visuals().warn_fg_color),
        _ => None,
    }
}

pub fn show(ui: &mut egui::Ui, state: &mut AppState) {
    let mut out: Vec<Command> = Vec::new();
    let ctx = ui.ctx().clone();
    ui.style_mut().interaction.selectable_labels = false;
    let pad = ui.spacing().button_padding.x * 2.0;
    let total = ui.available_width();
    let font_gen = state.ui.theme.generation;
    let text_w = |ui: &Ui, text: &str| text_w_cached(ui, font_gen, text);

    let mut right_ext: Option<(std::path::PathBuf, f32)> = None;
    let mut ext_compact = false;
    let mut ext_deleted = false;
    let mut badge: Option<(DocBadge, f32)> = None;
    let mut counts: Option<(String, f32)> = None;
    let mut pos: Option<(String, f32)> = None;
    let ws_floor = 90.0_f32.min(text_w(ui, &state.workspace.name) + pad + 14.0);
    if let Some(path) = state
        .active_path()
        .filter(|p| !iron_sheets_core::kind::FileKind::from_path(p).is_viewed())
    {
        if let Some(doc) = state.docs.get_mut(&path) {
            state.stats.update(
                &path,
                doc,
                state
                    .tabs
                    .active_tab()
                    .and_then(|t| t.cursor.as_ref())
                    .map(|c| c.start),
            );
            let sel = state
                .tabs
                .active_tab()
                .filter(|t| t.view != iron_sheets_core::config::ViewMode::Preview)
                .map_or(&[][..], |t| t.sel.ranges());
            if state.config.status_counts && state.stats.update_selection(doc, sel) {
                ui.ctx().request_repaint();
            }
        }
        if let Some(doc) = state.docs.get(&path) {
            let slow = match state.docs.saving_for(&path) {
                Some(d) if d >= SAVING_CUE_AFTER => true,
                Some(d) => {
                    ui.ctx()
                        .request_repaint_after(SAVING_CUE_AFTER.saturating_sub(d));
                    false
                }
                None => false,
            };
            let b = DocBadge::of_note(doc, state.tabs.is_untitled(&path)).saving(slow);
            if state.config.status_badge || b.is_error() {
                let extra = if matches!(b, DocBadge::Saved | DocBadge::Unsaved) {
                    DOT_W
                } else {
                    0.0
                };
                badge = Some((b, text_w(ui, badge_label(b)) + extra));
            }
            if state.config.status_counts {
                let t = state.stats.counts_text();
                counts = Some((t.to_string(), text_w(ui, t)));
            }
            if state.config.status_position {
                let t = state.stats.position_text();
                pos = Some((t.to_string(), text_w(ui, t)));
            }
            if doc.external_change || doc.deleted {
                ext_deleted = doc.deleted;
                let (msg, a, b, b_short) = if ext_deleted {
                    (
                        tr("Deleted on disk"),
                        tr("Save again"),
                        tr("Close"),
                        tr("Close"),
                    )
                } else {
                    (
                        tr("Changed on disk"),
                        tr("Reload"),
                        tr("Keep mine"),
                        tr("Keep"),
                    )
                };
                let a_short = if ext_deleted {
                    tr("Save")
                } else {
                    tr("Reload")
                };
                let sp = ui.spacing().item_spacing.x;
                let full =
                    text_w(ui, msg) + text_w(ui, a) + text_w(ui, b) + 2.0 * pad + 2.0 * sp * 2.0;
                let compact = text_w(ui, "!")
                    + text_w(ui, a_short)
                    + text_w(ui, b_short)
                    + 2.0 * pad
                    + 2.0 * sp * 2.0;
                ext_compact = ws_floor + GAP + full > total;
                right_ext = Some((path.clone(), if ext_compact { compact } else { full }));
            }
        }
    }
    if let Some(t) = state.active_path().and_then(|p| media_text(state, &p)) {
        counts = Some((t.clone(), text_w(ui, &t)));
    }
    let ws_name = state.workspace.name.clone();
    let ws_text = if state.instance.unread {
        fill(tr("{name} (not read)"), &[("name", &ws_name)])
    } else if state.instance.session_elsewhere {
        fill(tr("{name} (second window)"), &[("name", &ws_name)])
    } else {
        ws_name.clone()
    };
    let show_ws = state.config.status_workspace;
    let ws_full = if show_ws {
        text_w(ui, &ws_text) + pad + 14.0
    } else {
        0.0
    };
    let git_seg = git_seg::GitSeg::build(ui, state, &text_w);
    let idx_status = state.indexer.status();
    let show_idx = state.config.status_notes || idx_status.scanning || idx_status.failed;
    let idx_text = if show_idx {
        state.stats.index_text(idx_status).to_string()
    } else {
        String::new()
    };
    let idx_w = if show_idx { text_w(ui, &idx_text) } else { 0.0 };
    let notice = state.status.current().is_some();
    let msg = state
        .status
        .current()
        .map(|m| (cut(&message_text(m)), m.error))
        .or_else(|| {
            #[cfg(feature = "typst")]
            let typst = state.typst.warming();
            #[cfg(not(feature = "typst"))]
            let typst = None;
            let syntax = crate::preview::markdown::codehl::SyntectHighlighter::shared(&state.waker)
                .is_loading();
            activity_text(state.pending_link.is_some(), typst, syntax)
                .map(|t| (t.to_string(), false))
        })
        .or_else(|| {
            let restoring = state.journal.restoring > 0;
            restoring.then(|| (tr("Restoring from the trash…").to_string(), false))
        })
        .or_else(|| state.copies.progress_text().map(|t| (t, false)));
    #[cfg(feature = "typst")]
    let msg = msg.or_else(|| {
        let exporting = state.ui.typst_preview.exports_running();
        let text = match state.ui.typst_preview.export_stopping() {
            true => tr("Stopping the export..."),
            false => tr("Exporting..."),
        };
        exporting.then(|| (text.to_string(), false))
    });
    let action = state
        .status
        .current()
        .and_then(|m| m.action.as_ref())
        .map(|(l, c)| (tr(l), c.clone()));
    let action_w = action.as_ref().map_or(0.0, |(l, _)| {
        text_w(ui, l) + 2.0 * ui.spacing().button_padding.x + GAP
    });
    #[cfg(feature = "typst")]
    let cancel = {
        let preview = &state.ui.typst_preview;
        preview.exports_running() && !preview.export_stopping()
    };
    #[cfg(not(feature = "typst"))]
    let cancel = false;
    let cancel_w = if cancel {
        text_w(ui, tr("Cancel export")) + pad + ui.spacing().item_spacing.x
    } else {
        0.0
    };
    let msg_w = msg.as_ref().map_or(0.0, |(t, err)| {
        text_w(ui, t) + if *err { 22.0 } else { 0.0 }
    }) + action_w;
    let msg_min = msg_w.min(120.0) + cancel_w;
    let watch_limit = state.watch_limit_hit();
    let watch_w = if watch_limit {
        text_w(ui, tr(WATCH_LIMIT_LABEL))
            + ui.spacing().interact_size.y
            + ui.spacing().item_spacing.x
    } else {
        0.0
    };
    let pro_w = if state.config.professional {
        text_w(ui, tr(PRO_LABEL)) + pad
    } else {
        0.0
    };
    #[cfg(feature = "collab")]
    let collab: Option<(String, String)> = {
        let mut peers: Vec<(u64, &str)> = state
            .collab
            .sessions
            .iter()
            .flat_map(|s| s.peers.iter())
            .map(|r| (r.id, r.name.as_str()))
            .collect();
        peers.sort_unstable();
        peers.dedup_by_key(|p| p.0);
        let names: Vec<&str> = peers.into_iter().map(|p| p.1).collect();
        match &state.collab.follow {
            Some(f) => Some((
                fill(tr("Following {name}"), &[("name", &f.name)]),
                tr("Click, scroll or press Esc to stop following").to_string(),
            )),
            None => (!names.is_empty()).then(|| {
                (
                    iron_sheets_app_core::i18n::trn("{n} person", "{n} people", names.len() + 1),
                    fill(
                        tr("Editing with you: {names}"),
                        &[("names", &names.join(", "))],
                    ),
                )
            }),
        }
    };
    #[cfg(not(feature = "collab"))]
    let collab: Option<(String, String)> = None;
    let collab_w = collab.as_ref().map_or(0.0, |(l, _)| text_w(ui, l) + pad);

    #[cfg(feature = "typst")]
    let errors = (state.ui.typst_preview.first_error(state)).map(|(n, go)| {
        (
            iron_sheets_app_core::i18n::trn("{n} error", "{n} errors", n),
            go,
        )
    });
    #[cfg(feature = "typst")]
    let errors_w = errors.as_ref().map_or(0.0, |(l, _)| text_w(ui, l) + pad);

    #[derive(Clone, Copy, PartialEq)]
    enum Seg {
        #[cfg(feature = "typst")]
        Errors,
        Ext,
        Badge,
        Watch,
        Pro,
        Collab,
        Msg,
        Git,
        Pos,
        Index,
        Counts,
    }
    let mut order: Vec<(Seg, f32)> = Vec::new();
    if let Some((_, w)) = &badge {
        order.push((Seg::Badge, *w));
    }
    #[cfg(feature = "typst")]
    if errors.is_some() {
        order.push((Seg::Errors, errors_w));
    }
    if watch_limit {
        order.push((Seg::Watch, watch_w));
    }
    if msg.is_some() {
        order.push((Seg::Msg, msg_min));
    }
    if state.config.professional {
        order.push((Seg::Pro, pro_w));
    }
    if collab.is_some() {
        order.push((Seg::Collab, collab_w));
    }
    if let Some((_, w)) = &git_seg {
        order.push((Seg::Git, *w));
    }
    if let Some((_, w)) = &pos {
        order.push((Seg::Pos, *w));
    }
    if show_idx {
        order.push((Seg::Index, idx_w));
    }
    if let Some((_, w)) = &counts {
        order.push((Seg::Counts, *w));
    }
    let ws_min = if show_ws { ws_full.min(90.0) } else { 0.0 };
    let ext_w = right_ext.as_ref().map_or(0.0, |r| r.1 + GAP);
    let kept = fit_optional(
        (total - ext_w).max(0.0),
        ws_min,
        &order.iter().map(|o| o.1).collect::<Vec<_>>(),
    );
    let shown = |s: Seg| {
        if s == Seg::Ext {
            right_ext.is_some()
        } else {
            order[..kept].iter().any(|o| o.0 == s)
        }
    };
    #[cfg(feature = "plugins")]
    let (plugin_left, plugin_right) = {
        use iron_sheets_app_core::plugins::{PluginHost, StatusItem, StatusSide};
        let mut l: Vec<(String, StatusItem)> = Vec::new();
        let mut r: Vec<(String, StatusItem)> = Vec::new();
        if let Some(host) = state
            .modules
            .get::<PluginHost>(iron_sheets_app_core::modules::PLUGINS)
        {
            for (plugin, it) in host.status_items() {
                match it.side {
                    StatusSide::Left => l.push((plugin.to_string(), it.clone())),
                    StatusSide::Right => r.push((plugin.to_string(), it.clone())),
                }
            }
        }
        (l, r)
    };
    #[cfg(feature = "plugins")]
    let plugin_right_w: f32 = plugin_right
        .iter()
        .map(|(_, it)| text_w(ui, &it.text) + GAP)
        .sum();
    #[cfg(not(feature = "plugins"))]
    let plugin_right_w = 0.0_f32;
    let right_w: f32 = [
        (Seg::Ext, right_ext.as_ref().map(|r| r.1)),
        (Seg::Badge, badge.as_ref().map(|r| r.1)),
        (Seg::Pos, pos.as_ref().map(|r| r.1)),
        (Seg::Counts, counts.as_ref().map(|r| r.1)),
    ]
    .iter()
    .filter(|(s, w)| shown(*s) && w.is_some())
    .map(|(_, w)| w.unwrap_or(0.0) + GAP)
    .sum::<f32>()
        + plugin_right_w;

    let bar = ui.available_rect_before_wrap();
    let left_rect = Rect::from_min_max(
        bar.min,
        pos2((bar.right() - right_w).max(bar.left()), bar.bottom()),
    );
    let right_rect = Rect::from_min_max(pos2(left_rect.right(), bar.top()), bar.max);

    let mut dismiss_error = false;
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(left_rect)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            ui.set_clip_rect(left_rect.intersect(ui.clip_rect()));
            let idx_shown = shown(Seg::Index);
            let git_shown = shown(Seg::Git);
            let git_reserve = if git_shown {
                git_seg.as_ref().map_or(0.0, |(_, w)| *w + GAP)
            } else {
                0.0
            };
            let reserve = if idx_shown { idx_w + GAP } else { 0.0 };
            let watch_reserve = if shown(Seg::Watch) {
                watch_w + GAP
            } else {
                0.0
            };
            let msg_reserve = if shown(Seg::Msg) { msg_min + GAP } else { 0.0 };
            let badge_reserve = [
                #[cfg(feature = "typst")]
                (Seg::Errors, errors_w),
                (Seg::Pro, pro_w),
                (Seg::Collab, collab_w),
            ]
            .iter()
            .filter(|(s, _)| shown(*s))
            .map(|(_, w)| w + GAP)
            .sum::<f32>();
            let ws_avail = (left_rect.width()
                - reserve
                - git_reserve
                - watch_reserve
                - msg_reserve
                - badge_reserve)
                .max(ws_min);
            let mut need_gap = false;
            if show_ws {
                need_gap = true;
                let ws_label =
                    crate::elide::elide_end(&ws_text, (ws_avail - pad - 14.0).max(20.0), |t| {
                        text_w_cached(ui, font_gen, t)
                    });
                let ws = ui.menu_button(ws_label, |ui| {
                    for n in state.workspace_list() {
                        if ui.selectable_label(n == &ws_name, n).clicked() {
                            out.push(Command::SwitchWorkspace(n.clone()));
                            ui.close();
                        }
                    }
                    ui.separator();
                    for (t, c) in [
                        (
                            tr("Open workspace in new window..."),
                            Command::ListWorkspaces { new_window: true },
                        ),
                        (tr("New workspace..."), Command::NewWorkspace),
                        (tr("Rename workspace..."), Command::RenameWorkspace),
                        (tr("Delete workspace..."), Command::DeleteWorkspace),
                        (tr("Add folder..."), Command::AddRootDialog),
                    ] {
                        if ui.button(t).clicked() {
                            out.push(c);
                            ui.close();
                        }
                    }
                });
                crate::tab_ui::hide_button_menu(
                    &ws.response,
                    "Status bar: workspace name",
                    &mut out,
                );
                let mut tip = fill(
                    tr("Workspace \"{name}\": switch or manage workspaces"),
                    &[("name", &ws_name)],
                );
                if state.instance.session_elsewhere {
                    tip = format!("{tip}\n{}", state.instance.elsewhere_note());
                }
                ws.response.on_hover_text(tip);
            }
            if let (true, Some((g, _))) = (git_shown, git_seg.as_ref()) {
                if need_gap {
                    ui.add_space(GAP - ui.spacing().item_spacing.x);
                }
                need_gap = true;
                out.extend(g.show(ui));
            }
            if idx_shown {
                if need_gap {
                    ui.add_space(GAP - ui.spacing().item_spacing.x);
                }
                need_gap = true;
                let r = item(ui, idx_text.as_str());
                if state.config.status_notes {
                    crate::tab_ui::hide_button_menu(&r, "Status bar: note count", &mut out);
                }
            }
            #[cfg(feature = "typst")]
            if let (true, Some((label, go))) = (shown(Seg::Errors), errors) {
                if need_gap {
                    ui.add_space(GAP - ui.spacing().item_spacing.x);
                }
                need_gap = true;
                let color = ui.visuals().error_fg_color;
                if ui
                    .small_button(egui::RichText::new(label).color(color))
                    .on_hover_text(tr("Typst errors: click to go to the first one"))
                    .clicked()
                {
                    match go {
                        Ok(go) => out.push(go),
                        Err(why) => state.status.info(why),
                    }
                }
            }
            if shown(Seg::Watch) {
                if need_gap {
                    ui.add_space(GAP - ui.spacing().item_spacing.x);
                }
                need_gap = true;
                ui.colored_label(ui.visuals().warn_fg_color, tr(WATCH_LIMIT_LABEL))
                    .on_hover_text(tr(WATCH_LIMIT_TIP));
                if crate::icons::icon_button(ui, crate::icons::Icon::Reset, tr("Rescan"))
                    .on_hover_text(tr("Scan the workspace and register the folders again"))
                    .clicked()
                {
                    out.push(Command::Rescan);
                }
            }
            if shown(Seg::Pro) {
                if need_gap {
                    ui.add_space(GAP - ui.spacing().item_spacing.x);
                }
                need_gap = true;
                if ui
                    .small_button(tr(PRO_LABEL))
                    .on_hover_text(tr("Click to turn off"))
                    .clicked()
                {
                    out.push(Command::ToggleProfessional);
                }
            }
            if let (true, Some((label, tip))) = (shown(Seg::Collab), collab.as_ref()) {
                if need_gap {
                    ui.add_space(GAP - ui.spacing().item_spacing.x);
                }
                need_gap = true;
                let clicked = ui.small_button(label).on_hover_text(tip).clicked();
                #[cfg(feature = "collab")]
                if clicked {
                    use iron_sheets_app_core::collab::session::Op;
                    out.push(Command::Collab(if state.collab.follow.is_some() {
                        Op::Unfollow
                    } else {
                        Op::OpenPanel
                    }));
                }
                #[cfg(not(feature = "collab"))]
                let _ = clicked;
            }
            if let (true, Some((text, error))) = (shown(Seg::Msg), msg.as_ref()) {
                if need_gap {
                    ui.add_space(GAP - ui.spacing().item_spacing.x);
                }
                let color = if *error {
                    ui.visuals().error_fg_color
                } else {
                    ui.visuals().text_color()
                };
                let btn_reserve = if *error {
                    ui.spacing().interact_size.y + ui.spacing().item_spacing.x + action_w
                } else {
                    0.0
                } + cancel_w;
                let max_lbl_w = (ui.available_width() - btn_reserve).max(0.0);
                let shown_text =
                    crate::elide::elide_end(text, max_lbl_w, |t| text_w_cached(ui, font_gen, t));
                let elided = shown_text != *text;
                let resp = ui.add(
                    egui::Label::new(egui::RichText::new(shown_text).color(color))
                        .selectable(false)
                        .sense(egui::Sense::hover()),
                );
                if notice {
                    let live = match error {
                        true => egui::accesskit::Live::Assertive,
                        false => egui::accesskit::Live::Polite,
                    };
                    ui.ctx().accesskit_node_builder(resp.id, |b| {
                        b.set_live(live);
                        if elided {
                            b.set_value(text.as_str());
                        }
                    });
                }
                if *error {
                    if elided {
                        resp.on_hover_text(text.as_str());
                    }
                    if let Some((label, cmd)) = &action
                        && ui.small_button(*label).clicked()
                    {
                        out.push(cmd.clone());
                        dismiss_error = true;
                    }
                    if crate::icons::button(ui, crate::icons::Icon::Close, tr("Dismiss error"))
                        .clicked()
                    {
                        dismiss_error = true;
                    }
                }
                #[cfg(feature = "typst")]
                if cancel && ui.small_button(tr("Cancel export")).clicked() {
                    crate::preview::typst::cancel_exports(state);
                }
                if let Some(d) = state.status.next_expiry() {
                    ctx.request_repaint_after(d);
                }
            }
            #[cfg(feature = "plugins")]
            for (plugin, it) in &plugin_left {
                if need_gap {
                    ui.add_space(GAP - ui.spacing().item_spacing.x);
                }
                need_gap = true;
                let mut rt = egui::RichText::new(&it.text);
                if let Some(col) = it
                    .color
                    .as_deref()
                    .and_then(iron_sheets_app_core::plugins::abi::color_rgba)
                {
                    rt = rt.color(Color32::from_rgba_unmultiplied(
                        col[0], col[1], col[2], col[3],
                    ));
                }
                let mut r = item(ui, rt);
                if let Some(tip) = &it.tooltip {
                    r = r.on_hover_text(tip);
                }
                if let Some(cmd) = &it.cmd
                    && r.clicked()
                {
                    out.push(Command::Plugin {
                        id: format!("{plugin}/{cmd}").into(),
                        arg: it.arg.clone(),
                    });
                }
            }
        },
    );
    if dismiss_error {
        state.status.end(|m| m.error);
    }

    let on_stroke = state.ui.theme.controls.on_stroke;
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(right_rect)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            ui.add_space(GAP - ui.spacing().item_spacing.x);
            if let (true, Some((path, _))) = (shown(Seg::Ext), right_ext.as_ref()) {
                let msg = if ext_deleted {
                    tr("Deleted on disk")
                } else {
                    tr("Changed on disk")
                };
                let warn = ui.colored_label(
                    ui.visuals().warn_fg_color,
                    if ext_compact { "!" } else { msg },
                );
                if ext_compact {
                    warn.on_hover_text(if ext_deleted {
                        tr("This file was deleted on disk")
                    } else {
                        tr("This file changed on disk")
                    });
                }
                let shared = state
                    .docs
                    .get(path)
                    .and_then(iron_sheets_app_core::docs::Doc::peer_id)
                    .is_some();
                let (a_label, a_tip, a_cmd) = if ext_deleted {
                    (
                        tr("Save again"),
                        tr("Write the file again from my version"),
                        Command::SaveAgain(path.clone()),
                    )
                } else {
                    (
                        tr("Reload"),
                        if shared {
                            tr("Reload the file from disk and discard my changes")
                        } else {
                            tr("Take the version on disk; undo brings mine back")
                        },
                        Command::ReloadDoc(path.clone()),
                    )
                };
                let first = ui.add(
                    egui::Button::new(if ext_compact && ext_deleted {
                        tr("Save")
                    } else {
                        a_label
                    })
                    .stroke(on_stroke),
                );
                if first.on_hover_text(a_tip).clicked() {
                    out.push(a_cmd);
                }
                let (b_label, b_tip, b_cmd) = if ext_deleted {
                    (tr("Close"), tr("Close the tab"), Command::CloseActiveTab)
                } else {
                    (
                        if ext_compact {
                            tr("Keep")
                        } else {
                            tr("Keep mine")
                        },
                        if shared {
                            tr("Keep my version and ignore the change on disk")
                        } else {
                            tr("Keep my version; undo shows the one on disk")
                        },
                        Command::KeepMine(path.clone()),
                    )
                };
                let second = ui.add(egui::Button::new(b_label).stroke(on_stroke));
                if second.on_hover_text(b_tip).clicked() {
                    out.push(b_cmd);
                }
                ui.add_space(GAP - ui.spacing().item_spacing.x);
            }
            if let (true, Some((b, _))) = (shown(Seg::Badge), badge.as_ref()) {
                if b.is_error() {
                    let retry = ui.add(
                        egui::Button::new(
                            egui::RichText::new(badge_label(*b)).color(ui.visuals().error_fg_color),
                        )
                        .frame(false),
                    );
                    let why = state
                        .active_path()
                        .and_then(|p| state.docs.get(&p)?.save_error.clone())
                        .unwrap_or_default();
                    let tip = format!(
                        "{}\n{}",
                        iron_sheets_app_core::command::write_error_text(&why),
                        tr("Try saving again")
                    );
                    if retry.on_hover_text(tip).clicked() {
                        out.push(Command::Save);
                    }
                } else {
                    let r = if let Some(col) = dot_color(ui, *b) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let (dot_rect, _) = ui.allocate_exact_size(
                                vec2(6.0, ui.available_height().min(14.0)),
                                egui::Sense::hover(),
                            );
                            ui.painter().circle_filled(dot_rect.center(), 3.0, col);
                            item(ui, b.text())
                        })
                        .inner
                    } else {
                        item(ui, b.text())
                    };
                    crate::tab_ui::hide_button_menu(&r, "Status bar: save state", &mut out);
                }
                ui.add_space(GAP - ui.spacing().item_spacing.x);
            }
            if let (true, Some((t, _))) = (shown(Seg::Counts), counts.as_ref()) {
                let r = item(ui, t.as_str());
                crate::tab_ui::hide_button_menu(
                    &r,
                    "Status bar: word and character count",
                    &mut out,
                );
                ui.add_space(GAP - ui.spacing().item_spacing.x);
            }
            if let (true, Some((t, _))) = (shown(Seg::Pos), pos.as_ref()) {
                let label = egui::Label::new(t.as_str()).selectable(false);
                let r = ui.add(label.sense(egui::Sense::CLICK));
                crate::tab_ui::hide_button_menu(&r, "Status bar: cursor position", &mut out);
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t));
                let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
                if r.on_hover_text(tr("Go to line...")).clicked() {
                    out.push(Command::GoToLine);
                }
                #[cfg(feature = "plugins")]
                if !plugin_right.is_empty() {
                    ui.add_space(GAP - ui.spacing().item_spacing.x);
                }
            }
            #[cfg(feature = "plugins")]
            for (idx, (plugin, it)) in plugin_right.iter().enumerate() {
                let mut rt = egui::RichText::new(&it.text);
                if let Some(col) = it
                    .color
                    .as_deref()
                    .and_then(iron_sheets_app_core::plugins::abi::color_rgba)
                {
                    rt = rt.color(Color32::from_rgba_unmultiplied(
                        col[0], col[1], col[2], col[3],
                    ));
                }
                let mut r = item(ui, rt);
                if let Some(tip) = &it.tooltip {
                    r = r.on_hover_text(tip);
                }
                if let Some(cmd) = &it.cmd
                    && r.clicked()
                {
                    out.push(Command::Plugin {
                        id: format!("{plugin}/{cmd}").into(),
                        arg: it.arg.clone(),
                    });
                }
                if idx + 1 < plugin_right.len() {
                    ui.add_space(GAP - ui.spacing().item_spacing.x);
                }
            }
        },
    );
    ui.advance_cursor_after_rect(bar);
    toast(ui, state, &mut out);
    #[cfg(feature = "updater")]
    crate::update::notice(ui, state, &mut out);
    state.commands.extend(out);
}

fn media_text(state: &AppState, p: &std::path::Path) -> Option<String> {
    use iron_sheets_core::kind::FileKind;
    match FileKind::from_path(p) {
        FileKind::Image => {
            let [w, h] = state.ui.image_preview.size_of(p)?;
            let ext = p.extension()?.to_string_lossy().to_uppercase();
            Some(format!("{ext} · {w}×{h}"))
        }
        #[cfg(feature = "pdf-view")]
        FileKind::Pdf => {
            let n = state.ui.pdf_preview.page_count(p)?;
            Some(format!(
                "PDF · {}",
                iron_sheets_app_core::i18n::trn("{n} page", "{n} pages", n)
            ))
        }
        #[cfg(feature = "office")]
        FileKind::Sheet => state.ui.sheets.summary(p),
        _ => None,
    }
}

const NOTICE_REST: std::time::Duration = std::time::Duration::from_secs(2);

fn toast(ui: &Ui, state: &mut AppState, out: &mut Vec<Command>) {
    let Some(n) = &mut state.notice else { return };
    let now = std::time::Instant::now();
    if n.held.is_none() && n.until <= now {
        state.notice = None;
        return;
    }
    let ctx = ui.ctx();
    let mut clicked = false;
    let r = ui.max_rect();
    let right = n
        .held
        .unwrap_or_else(|| state.status.current().is_some_and(|m| m.action.is_some()));
    let (pivot, x) = if right {
        (egui::Align2::RIGHT_BOTTOM, r.right() - 8.0)
    } else {
        (egui::Align2::LEFT_BOTTOM, r.left() + 8.0)
    };
    let area = egui::Area::new(egui::Id::NULL.with("notice"))
        .order(egui::Order::Foreground)
        .pivot(pivot)
        .fixed_pos(pos2(x, r.top() - 8.0))
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let label = ui.label(&n.text);
                    ui.ctx().accesskit_node_builder(label.id, |b| {
                        b.set_live(egui::accesskit::Live::Polite);
                    });
                    if let Some((label, cmd)) = &n.action {
                        if ui.button(*label).clicked() {
                            out.push(cmd.clone());
                            clicked = true;
                        }
                    }
                    clicked |= close_toast(ui);
                });
            });
        });
    let layer = area.response.layer_id;
    let focused = ctx.memory(egui::Memory::focused);
    if area.response.contains_pointer()
        || focused
            .and_then(|id| ctx.read_response(id))
            .is_some_and(|r| r.layer_id == layer)
    {
        n.held = Some(right);
    } else {
        if n.held.take().is_some() {
            n.until = n.until.max(now + NOTICE_REST);
        }
        ctx.request_repaint_after(n.until.saturating_duration_since(now));
    }
    if clicked && let Some(n) = state.notice.take() {
        state.status.end(|m| m.text == n.text);
    }
}

fn cut(text: &str) -> String {
    match text.char_indices().nth(500) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_string(),
    }
}

pub fn recent_messages(ctx: &egui::Context, state: &mut AppState) {
    if !state.status.listed {
        return;
    }
    let title = tr("Recent messages");
    let room = ctx.content_rect().shrink(20.0).size();
    let height = (room.y - 100.0).clamp(60.0, 420.0);
    let mut focus = ctx.memory(|m| m.focused().is_none());
    let mut close = false;
    let modal = egui::Modal::new(egui::Id::unique("recent_messages")).show(ctx, |ui| {
        ui.set_max_size(room);
        ui.set_width(room.x.min(560.0));
        ui.heading(title);
        ui.separator();
        let list = egui::ScrollArea::vertical().max_height(height);
        list.show(ui, |ui| {
            let pages = ui.input_mut(|i| {
                let mut pressed = |key| f32::from(i.consume_key(egui::Modifiers::NONE, key));
                pressed(egui::Key::PageUp) - pressed(egui::Key::PageDown)
            });
            ui.scroll_with_delta(vec2(0.0, pages * height));
            if state.status.msgs.is_empty() {
                ui.weak(tr("No messages yet."));
            }
            for m in state.status.msgs.iter().rev() {
                let color = if m.error {
                    ui.visuals().error_fg_color
                } else {
                    ui.visuals().text_color()
                };
                ui.colored_label(color, message_text(m));
                if let Some((label, cmd)) = &m.action {
                    let r = ui.button(tr(label));
                    if focus && ui.is_rect_visible(r.rect) {
                        focus = false;
                        r.request_focus();
                    }
                    if r.gained_focus() {
                        r.scroll_to_me(None);
                    }
                    if r.clicked() {
                        state.commands.push(cmd.clone());
                        close = true;
                    }
                }
                ui.separator();
            }
        });
        let r = ui.button(tr("Close"));
        if focus && ui.is_visible() {
            r.request_focus();
        }
        close |= r.clicked();
    });
    let named = || egui::WidgetInfo::labeled(egui::Role::Dialog, true, title);
    modal.response.widget_info(named);
    state.status.listed = !(close || modal.should_close());
}

pub fn close_toast(ui: &mut Ui) -> bool {
    let tip = tr("Close notification");
    crate::icons::flat_button(ui, crate::icons::Icon::Close, tip)
        .on_hover_text(tip)
        .clicked()
}

#[cfg(feature = "git")]
mod git_seg {
    use crate::state::AppState;
    use egui::{Ui, vec2};
    use iron_sheets_app_core::git::{GitAvailability, GitModule};
    use iron_sheets_app_core::i18n::{fill, tr, trn};

    pub enum GitSeg {
        Branch {
            branch: String,
            sync: String,
            repo_root: std::path::PathBuf,
            dirty: usize,
            dirty_text: String,
            tip: String,
        },
        Unavailable,
    }

    impl GitSeg {
        pub fn build(
            ui: &Ui,
            state: &AppState,
            text_w: &dyn Fn(&Ui, &str) -> f32,
        ) -> Option<(GitSeg, f32)> {
            let snap = GitModule::of(state)?.snapshot();
            match snap.availability {
                GitAvailability::NotARepo => None,
                GitAvailability::Unavailable => {
                    Some((GitSeg::Unavailable, text_w(ui, tr("Git unavailable"))))
                }
                GitAvailability::Ready => {
                    let repo =
                        snap.active_repo(state.active_path().as_deref(), &state.workspace.roots)?;
                    let branch = repo.branch_display();
                    let dirty = repo.dirty_count;
                    let dirty_text = if dirty > 0 {
                        format!("*{dirty}")
                    } else {
                        String::new()
                    };
                    let state_desc = if dirty == 0 {
                        tr("working tree clean").to_string()
                    } else {
                        trn("{n} uncommitted change", "{n} uncommitted changes", dirty)
                    };
                    let head_note = if repo.unborn {
                        tr(" (no commits yet)")
                    } else if repo.detached {
                        tr(" (detached HEAD)")
                    } else {
                        ""
                    };
                    let sync = repo.sync_text();
                    let mut tip = fill(
                        tr("Git branch: {branch}{note}\nRepo: {repo}\nStatus: {status}"),
                        &[
                            ("branch", &branch),
                            ("note", head_note),
                            ("repo", &repo.repo_root.display().to_string()),
                            ("status", &state_desc),
                        ],
                    );
                    if let Some(u) = repo.upstream.as_deref() {
                        tip.push('\n');
                        tip += &fill(
                            tr("Upstream: {upstream} ({sync})"),
                            &[("upstream", u), ("sync", &sync)],
                        );
                    }
                    tip.push('\n');
                    tip += tr("Click to switch branch");
                    let w = 14.0
                        + 4.0
                        + text_w(ui, &branch)
                        + if sync.is_empty() {
                            0.0
                        } else {
                            4.0 + text_w(ui, &sync)
                        }
                        + if dirty > 0 {
                            4.0 + text_w(ui, &dirty_text)
                        } else {
                            0.0
                        };
                    Some((
                        GitSeg::Branch {
                            branch,
                            sync,
                            repo_root: repo.repo_root.clone(),
                            dirty,
                            dirty_text,
                            tip,
                        },
                        w,
                    ))
                }
            }
        }

        pub fn show(&self, ui: &mut Ui) -> Option<iron_sheets_app_core::command::Command> {
            match self {
                GitSeg::Unavailable => {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(tr("Git unavailable"))
                                .color(ui.visuals().weak_text_color()),
                        )
                        .selectable(false)
                        .sense(egui::Sense::hover()),
                    )
                    .on_hover_text(tr("git not found: install it for branch and file status"));
                    None
                }
                GitSeg::Branch {
                    branch,
                    sync,
                    repo_root,
                    dirty,
                    dirty_text,
                    tip,
                } => {
                    let r = ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let side = ui.available_height().min(14.0);
                        let (icon_rect, _) =
                            ui.allocate_exact_size(vec2(14.0, side), egui::Sense::hover());
                        crate::icons::paint(
                            ui.painter(),
                            icon_rect,
                            crate::icons::Icon::GitBranch,
                            ui.visuals().weak_text_color(),
                        );
                        ui.add(egui::Label::new(branch.as_str()).selectable(false));
                        if !sync.is_empty() {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(sync.as_str())
                                        .color(ui.visuals().weak_text_color()),
                                )
                                .selectable(false),
                            );
                        }
                        if *dirty > 0 {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(dirty_text.as_str())
                                        .color(ui.visuals().warn_fg_color),
                                )
                                .selectable(false),
                            );
                        }
                    });
                    let click = ui.interact(
                        r.response.rect,
                        ui.scope_id().with("git_status_tip"),
                        egui::Sense::click(),
                    );
                    click.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Button,
                            true,
                            tr("Switch Git branch").to_string(),
                        )
                    });
                    let clicked = click
                        .on_hover_text(tip.as_str())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked();
                    clicked.then(|| iron_sheets_app_core::command::Command::Module {
                        id: "git.branches",
                        path: repo_root.clone(),
                        arg: String::new(),
                    })
                }
            }
        }
    }
}

#[cfg(not(feature = "git"))]
mod git_seg {
    use crate::state::AppState;
    use egui::Ui;

    pub enum GitSeg {}

    impl GitSeg {
        pub fn build(_: &Ui, _: &AppState, _: &dyn Fn(&Ui, &str) -> f32) -> Option<(GitSeg, f32)> {
            None
        }

        pub fn show(&self, _: &mut Ui) -> Option<iron_sheets_app_core::command::Command> {
            match *self {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_segments_drop_from_the_end_of_the_priority_list() {
        assert_eq!(fit_optional(1000.0, 100.0, &[50.0, 50.0, 50.0]), 3);
        assert_eq!(
            fit_optional(100.0 + 62.0 * 2.0, 100.0, &[50.0, 50.0, 50.0]),
            2
        );
        assert_eq!(
            fit_optional(100.0 + 62.0 * 2.0 - 1.0, 100.0, &[50.0, 50.0, 50.0]),
            1
        );
        assert_eq!(fit_optional(50.0, 100.0, &[50.0]), 0);
        assert_eq!(fit_optional(200.0, 100.0, &[150.0, 10.0]), 0);
    }

    #[test]
    fn text_w_cache_matches_uncached() {
        let ctx = egui::Context::default();
        let mut frame = ctx.run_ui(egui::RawInput::default(), |ui| {
            let a = text_w_uncached(ui, "Ln 12, Col 4");
            let b = text_w_cached(ui, 1, "Ln 12, Col 4");
            let c = text_w_cached(ui, 1, "Ln 12, Col 4");
            assert!((a - b).abs() < 0.01);
            assert_eq!(b, c);
        });
        frame.textures_delta.clear();
    }
}
