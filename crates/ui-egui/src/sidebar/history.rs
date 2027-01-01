use super::outline::{Jump, panel_keys, reveal};
use crate::command::Command;
use crate::state::AppState;
use crate::theme::{RowKind, focus_ring, row_text_color, selected_bg};
use crossbeam_channel::Receiver;
use egui::{Align2, Key, Modifiers, Sense, WidgetInfo, pos2, vec2};
use iron_sheets_app_core::change_history::{
    self as ch, FileEvent, JournalEntry, LoadState, Row, StepDiff, ago, author, row_at, row_count,
    step_label, summary,
};
use iron_sheets_app_core::editor::history::wall_ms;
use iron_sheets_app_core::i18n::{fill, tr};
use std::path::{Path, PathBuf};

const ROW_H: f32 = 22.0;

type DiffKey = (PathBuf, u64, usize);
type DiffState = (
    DiffKey,
    Option<Receiver<Option<StepDiff>>>,
    Option<Option<StepDiff>>,
);

#[derive(Default)]
pub struct HistoryPanel {
    files: bool,
    sel: Option<usize>,
    sel_entry: Option<JournalEntry>,
    key: Option<(PathBuf, bool)>,
    scroll_y: f32,
    view_h: f32,
    scroll_to: Option<f32>,
    diff: Option<DiffState>,
    filter: Option<Option<u64>>,
}

fn name(p: &Path) -> String {
    p.file_name().map_or_else(
        || p.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

struct Nav {
    sel: Option<usize>,
    enter: bool,
    delete: bool,
    esc: bool,
}

impl HistoryPanel {
    pub fn show(&mut self, ui: &mut egui::Ui, state: &mut AppState) {
        let take_focus = std::mem::take(&mut state.focus_sidebar);
        ui.horizontal(|ui| {
            if ui
                .selectable_label(!self.files, tr("Timeline"))
                .on_hover_text(tr("Undo steps of the open note"))
                .clicked()
            {
                self.files = false;
            }
            if ui
                .selectable_label(self.files, tr("File changes"))
                .on_hover_text(tr("Created, renamed and deleted files"))
                .clicked()
            {
                self.files = true;
            }
        });
        let pid = egui::Id::NULL.with("history_keys");
        if take_focus {
            ui.memory_mut(|m| m.request_focus(pid));
        }
        if self.files {
            self.show_files(ui, state, pid);
        } else {
            self.show_timeline(ui, state, pid);
        }
    }

    fn keys(&mut self, ui: &mut egui::Ui, pid: egui::Id, n: usize) -> Nav {
        let nav = panel_keys(ui, pid);
        let delete = ui.memory(|m| m.has_focus(pid))
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete));
        if let Some(s) = self.sel.as_mut() {
            *s = (*s).min(n.saturating_sub(1));
        }
        let gap = ui.spacing().item_spacing.y;
        let page = ((self.view_h / (ROW_H + gap)).floor() as usize).max(1);
        let at = self.sel.unwrap_or(0);
        let next = match (nav.jump, nav.step) {
            _ if n == 0 => None,
            (Some(Jump::Home), _) => Some(0),
            (Some(Jump::End), _) => Some(n - 1),
            (Some(Jump::PageUp), _) => Some(at.saturating_sub(page)),
            (Some(Jump::PageDown), _) => Some((at + page).min(n - 1)),
            (None, s) if s > 0 => Some(self.sel.map_or(0, |a| (a + 1).min(n - 1))),
            (None, s) if s < 0 => Some(self.sel.map_or(n - 1, |a| a.saturating_sub(1))),
            _ => None,
        };
        if let Some(i) = next {
            self.sel = Some(i);
            self.scroll_to = reveal(i, ROW_H, gap, self.scroll_y, self.view_h);
        }
        Nav {
            sel: self.sel,
            enter: nav.enter,
            delete,
            esc: nav.esc,
        }
    }

    fn rows(
        &mut self,
        ui: &mut egui::Ui,
        pid: egui::Id,
        n: usize,
        max_h: f32,
        mut paint: impl FnMut(&mut egui::Ui, usize, egui::Rect, bool, bool) -> String,
    ) -> Option<usize> {
        let mut area = egui::ScrollArea::vertical()
            .id_salt("history_rows")
            .auto_shrink([false, true])
            .max_height(max_h);
        if let Some(y) = self.scroll_to.take() {
            area = area.vertical_scroll_offset(y);
        }
        let focused = ui.memory(|m| m.has_focus(pid));
        let sel_stroke = ui.visuals().selection.stroke;
        let ring = egui::Stroke::new((sel_stroke.width + 1.0).max(2.0), sel_stroke.color);
        let mut clicked = None;
        let res = area.show_rows(ui, ROW_H, n, |ui, range| {
            for i in range {
                let (rect, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                let current = self.sel == Some(i);
                if current {
                    ui.painter()
                        .rect_filled(rect, 2.0, selected_bg(ui.visuals()));
                } else if resp.hovered() {
                    ui.painter()
                        .rect_filled(rect, 2.0, ui.visuals().widgets.hovered.weak_bg_fill);
                }
                if focused && current {
                    ui.painter().rect_stroke(
                        rect.shrink(1.0),
                        crate::theme::tokens::RADIUS,
                        ring,
                        egui::StrokeKind::Inside,
                    );
                } else {
                    focus_ring(ui, rect, &resp);
                }
                let label = paint(ui, i, rect, current, resp.hovered());
                resp.widget_info(|| {
                    WidgetInfo::selected(egui::Role::Button, true, current, &label)
                });
                if resp.clicked() {
                    clicked = Some(i);
                }
            }
        });
        self.scroll_y = res.state.clamped_offset().y;
        self.view_h = res.inner_rect.height();
        if let Some(i) = clicked {
            self.sel = Some(i);
            ui.memory_mut(|m| m.request_focus(pid));
        }
        clicked
    }

    fn show_timeline(&mut self, ui: &mut egui::Ui, state: &mut AppState, pid: egui::Id) {
        let Some(path) = state.active_path() else {
            return empty(ui, tr("No note open."));
        };
        if self.key.as_ref() != Some(&(path.clone(), false)) {
            self.key = Some((path.clone(), false));
            self.sel = None;
            self.diff = None;
            self.filter = None;
        }
        ui.label(
            egui::RichText::new(fill(tr("History of {name}"), &[("name", &name(&path))])).strong(),
        );
        let pending = state.docs.undo_loads_pending() > 0;
        let Some(doc) = state.docs.get(&path) else {
            return empty(ui, tr("Loading the note…"));
        };
        let version = doc.version;
        let dropped = doc.history_dropped;
        let Some(h) = doc.history() else {
            return empty(
                ui,
                tr("No undo steps yet: edits of this note show up here."),
            );
        };
        let me = doc.peer_id();
        let (redo, undo) = (h.redo_groups(), h.undo_groups());
        if redo + undo == 0 && dropped.is_none() {
            return empty(
                ui,
                if pending {
                    tr("Loading the stored undo history…")
                } else {
                    tr("No undo steps yet: edits of this note show up here.")
                },
            );
        }
        if state.journal.planning > 0 {
            ui.weak(tr("Working out which steps to undo…"));
        }
        if h.peers().next().is_some() {
            let who = |f: Option<Option<u64>>| match f {
                None => tr("Everyone").to_string(),
                Some(None) => tr("You").to_string(),
                Some(Some(p)) => h.peer_name(p).unwrap_or(tr("Collaborator")).to_string(),
            };
            let before = self.filter;
            egui::ComboBox::new("history_peer", tr("Changes by"))
                .selected_text(who(self.filter))
                .show_ui(ui, |ui| {
                    let all = [None, Some(None)]
                        .into_iter()
                        .chain(h.peers().map(|(id, _)| Some(Some(id))));
                    for f in all {
                        ui.selectable_value(&mut self.filter, f, who(f));
                    }
                });
            if self.filter != before {
                self.sel = None;
                self.diff = None;
            }
        }
        let picked: Option<Vec<usize>> = self.filter.map(|f| {
            (0..undo)
                .rev()
                .filter(|&j| h.undo_step(j).is_some_and(|s| author(s.origin) == f))
                .collect()
        });
        if let (Some(Some(p)), Some(&j)) = (self.filter, picked.as_ref().and_then(|v| v.first()))
            && doc.may_undo_step(j)
            && ui
                .button(fill(
                    tr("Undo {name}'s last change"),
                    &[("name", h.peer_name(p).unwrap_or(tr("Collaborator")))],
                ))
                .on_hover_text(tr("Keeps all later edits"))
                .clicked()
        {
            state.commands.push(Command::SelectiveUndo {
                path: path.clone(),
                step: j,
                version,
                closure: false,
            });
        }
        let n = picked
            .as_ref()
            .map_or(row_count(redo, undo, dropped.is_some()), |v| v.len() + 1);
        let nav = self.keys(ui, pid, n);
        let now = wall_ms();
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs(10));
        let mut out = Vec::new();
        let row_of = |i: usize| match &picked {
            Some(_) if i == 0 => Some(Row::Now),
            Some(v) => v.get(i - 1).map(|&j| Row::Undo(j)),
            None => row_at(i, redo, undo, dropped),
        };
        let diff_h = if self.diff.is_some() {
            ui.available_height() * 0.5
        } else {
            0.0
        };
        let max_h = (ui.available_height() - diff_h).max(ROW_H * 3.0);
        let clicked = self.rows(ui, pid, n, max_h, |ui, i, rect, current, hovered| {
            let (text, kind) = match row_of(i) {
                Some(Row::Now) => (tr("Now: the current text").to_string(), RowKind::Active),
                Some(Row::Dropped(at)) => (
                    fill(
                        tr("Older steps discarded: the file was changed by another program ({when})"),
                        &[("when", &ago(now, at))],
                    ),
                    RowKind::Dim,
                ),
                Some(Row::Redo(j) | Row::Undo(j)) => {
                    let redo_row = matches!(row_of(i), Some(Row::Redo(_)));
                    let step = if redo_row { h.redo_step(j) } else { h.undo_step(j) };
                    let Some(s) = step else {
                        return String::new();
                    };
                    let sm = summary(&s);
                    let (plus, minus) = if redo_row {
                        (sm.removed, sm.added)
                    } else {
                        (sm.added, sm.removed)
                    };
                    let mut t = format!(
                        "{}{} · {} · +{plus} -{minus}",
                        if redo_row { tr("Undone: ") } else { "" },
                        ago(now, s.at_ms),
                        step_label(h, &s, me),
                    );
                    if !sm.snippet.is_empty() {
                        let sign = if redo_row { '+' } else { '-' };
                        t.push_str(&format!(" · {sign}\"{}\"", sm.snippet));
                    }
                    (t, if redo_row { RowKind::Dim } else { RowKind::Normal })
                }
                None => (String::new(), RowKind::Dim),
            };
            let kind = if current { RowKind::Active } else { kind };
            let color = row_text_color(ui.visuals(), kind, hovered);
            ui.painter().with_clip_rect(rect).text(
                pos2(rect.left() + 6.0, rect.center().y),
                Align2::LEFT_CENTER,
                &text,
                egui::TextStyle::Body.resolve(ui.style()),
                color,
            );
            text
        });
        let act = clicked.or(nav.sel.filter(|_| nav.enter || nav.delete));
        if let Some(i) = act {
            match row_of(i) {
                Some(Row::Undo(j)) if nav.delete && clicked.is_none() => {
                    out.push(Command::SelectiveUndo {
                        path: path.clone(),
                        step: j,
                        version,
                        closure: false,
                    });
                }
                Some(Row::Undo(j)) => {
                    let key = (path.clone(), version, j);
                    if self.diff.as_ref().is_none_or(|d| d.0 != key) {
                        let rx =
                            ch::spawn_diff(doc.shared_text(), h.newer_than(j), state.waker.clone());
                        self.diff = Some((key, Some(rx), None));
                    }
                }
                Some(Row::Redo(j)) if clicked.is_none() => out.push(Command::RedoSteps {
                    path: path.clone(),
                    version,
                    count: redo - j,
                }),
                _ => self.diff = None,
            }
        }
        if nav.esc && self.diff.take().is_none() {
            state.focus_editor = true;
        }
        if let Some(Row::Redo(j)) = self.sel.and_then(row_of) {
            ui.horizontal(|ui| {
                if ui.button(tr("Redo up to here")).clicked() {
                    out.push(Command::RedoSteps {
                        path: path.clone(),
                        version,
                        count: redo - j,
                    });
                }
            });
        }
        let action = self.diff.as_ref().and_then(|d| {
            let s = h.undo_step(d.0.2)?;
            Some(if !doc.may_undo_step(d.0.2) {
                None
            } else if me.is_some_and(|m| s.undid.contains(&m)) {
                Some(tr("Take back"))
            } else {
                Some(tr("Undo this step"))
            })
        });
        self.show_diff(ui, &path, version, action.flatten(), &mut out);
        state.commands.extend(out);
    }

    fn show_diff(
        &mut self,
        ui: &mut egui::Ui,
        path: &Path,
        version: u64,
        undo: Option<&str>,
        out: &mut Vec<Command>,
    ) {
        let Some((key, rx, result)) = self.diff.as_mut() else {
            return;
        };
        if key.1 != version {
            self.diff = None;
            return;
        }
        if let Some(r) = rx.as_ref().and_then(|r| r.try_recv().ok()) {
            *result = Some(r);
            *rx = None;
        }
        ui.separator();
        let step = key.2;
        match result {
            None => {
                ui.weak(tr("Rebuilding this step…"));
            }
            Some(None) => {
                ui.colored_label(ui.visuals().error_fg_color, tr("Cannot rebuild this step."));
            }
            Some(Some(d)) => {
                ui.horizontal_wrapped(|ui| {
                    match undo {
                        Some(undo)
                            if ui
                                .button(undo)
                                .on_hover_text(tr(
                                    "Keeps all later edits; Delete in the list does the same",
                                ))
                                .clicked() =>
                        {
                            out.push(Command::SelectiveUndo {
                                path: path.to_path_buf(),
                                step,
                                version,
                                closure: false,
                            });
                        }
                        Some(_) => {}
                        None => {
                            ui.weak(tr(
                                "Someone else's step: only the host or its author can undo it",
                            ));
                        }
                    }
                    if ui
                        .button(tr("Restore this version"))
                        .on_hover_text(tr("Restore the note to this step (one new edit)"))
                        .clicked()
                    {
                        out.push(Command::RestoreText {
                            path: path.to_path_buf(),
                            version,
                            text: d.after.clone(),
                        });
                    }
                    if ui
                        .button(tr("Copy"))
                        .on_hover_text(tr("Copies the added lines"))
                        .clicked()
                    {
                        ui.ctx().copy_text(d.added.join("\n"));
                    }
                });
                ui.weak(fill(
                    tr("From line {line}"),
                    &[("line", &d.line.to_string())],
                ));
                let (red, green) = (
                    ui.visuals().error_fg_color,
                    crate::theme::git_green(ui.visuals()),
                );
                egui::ScrollArea::both()
                    .id_salt("history_diff")
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        let mono = egui::TextStyle::Monospace;
                        for l in &d.removed {
                            ui.label(
                                egui::RichText::new(format!("- {l}"))
                                    .text_style(mono.clone())
                                    .color(red),
                            );
                        }
                        for l in &d.added {
                            ui.label(
                                egui::RichText::new(format!("+ {l}"))
                                    .text_style(mono.clone())
                                    .color(green),
                            );
                        }
                        if d.more {
                            ui.weak("…");
                        }
                    });
            }
        }
    }

    fn show_files(&mut self, ui: &mut egui::Ui, state: &mut AppState, pid: egui::Id) {
        if self.key.as_ref().is_none_or(|k| !k.1) {
            self.key = Some((PathBuf::new(), true));
            self.sel = None;
        }
        state.journal.load(&state.waker);
        match &state.journal.state {
            LoadState::Idle | LoadState::Loading => {
                return empty(ui, tr("Loading the file history…"));
            }
            LoadState::Failed(e) => {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    fill(tr("Cannot read the file history: {error}"), &[("error", e)]),
                );
                if ui.button(tr("Retry")).clicked() {
                    state.journal.retry(&state.waker);
                }
                return;
            }
            LoadState::Ready => {}
        }
        let entries = state.journal.entries();
        let n = entries.len();
        if n == 0 {
            return empty(
                ui,
                tr(
                    "No file changes recorded yet: creating, renaming and deleting notes shows up here.",
                ),
            );
        }
        if state.journal.restoring > 0 {
            ui.weak(tr("Restoring from the trash…"));
        }
        let at = |i: usize| &entries[n - 1 - i];
        if let (Some(i), Some(e)) = (self.sel, &self.sel_entry)
            && (i >= n || at(i) != e)
        {
            self.sel = entries.iter().rev().position(|o| o == e);
        }
        let nav = self.keys(ui, pid, n);
        let now = wall_ms();
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs(10));
        let max_h = ui.available_height();
        let clicked = self.rows(ui, pid, n, max_h, |ui, i, rect, current, hovered| {
            let e = at(i);
            let what = match &e.event {
                FileEvent::Created(p) => fill(tr("Created {name}"), &[("name", &name(p))]),
                FileEvent::Renamed(a, b) => fill(
                    tr("Renamed {from} to {to}"),
                    &[("from", &name(a)), ("to", &name(b))],
                ),
                FileEvent::Trashed(p) => {
                    fill(tr("Moved {name} to the trash"), &[("name", &name(p))])
                }
                FileEvent::Removed(p) => {
                    fill(tr("{name} was deleted outside"), &[("name", &name(p))])
                }
                FileEvent::Restored(p) => fill(tr("Restored {name}"), &[("name", &name(p))]),
            };
            let text = format!("{} · {what}", ago(now, e.at_ms));
            let color = row_text_color(
                ui.visuals(),
                if current {
                    RowKind::Active
                } else {
                    RowKind::Normal
                },
                hovered,
            );
            let font = egui::TextStyle::Body.resolve(ui.style());
            let p = ui.painter().with_clip_rect(rect);
            p.text(
                pos2(rect.left() + 6.0, rect.center().y),
                Align2::LEFT_CENTER,
                &text,
                font.clone(),
                color,
            );
            if current || hovered {
                let hint = action(&e.event).0;
                let w = p
                    .layout_no_wrap(hint.to_string(), font.clone(), color)
                    .size()
                    .x;
                p.rect_filled(
                    egui::Rect::from_min_max(pos2(rect.right() - w - 12.0, rect.top()), rect.max),
                    2.0,
                    ui.visuals().panel_fill,
                );
                p.text(
                    pos2(rect.right() - 6.0, rect.center().y),
                    Align2::RIGHT_CENTER,
                    hint,
                    font,
                    ui.visuals().hyperlink_color,
                );
            }
            format!("{text} {}", e.event.path().display())
        });
        self.sel_entry = self.sel.map(|i| at(i).clone());
        let mut out = Vec::new();
        if let Some(i) = clicked.or(nav.sel.filter(|_| nav.enter)) {
            out.push(action(&at(i).event).1);
        }
        if nav.esc {
            state.focus_editor = true;
        }
        state.commands.extend(out);
    }
}

fn action(e: &FileEvent) -> (&'static str, Command) {
    match e {
        FileEvent::Trashed(p) | FileEvent::Removed(p) => (
            tr("Restore from trash"),
            Command::RestoreFromTrash(vec![p.clone()]),
        ),
        FileEvent::Renamed(from, to) => (
            tr("Rename back"),
            Command::Move {
                from: to.clone(),
                to: from.clone(),
                links: None,
                dnd: false,
                over: iron_sheets_app_core::sidebar::moves::Over::No,
            },
        ),
        FileEvent::Created(p) | FileEvent::Restored(p) => (
            tr("Open"),
            Command::OpenPath {
                path: p.clone(),
                new_tab: false,
                line: None,
            },
        ),
    }
}

fn empty(ui: &mut egui::Ui, text: &str) {
    ui.add_space(8.0);
    ui.weak(text);
}
