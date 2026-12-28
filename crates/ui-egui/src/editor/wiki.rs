use crate::editor::wiki_model::{Trigger, WikiModel};
use crate::state::AppState;
use egui::{Id, Key, Pos2, Rect, Ui};
use iron_sheets_app_core::i18n::tr;
use iron_sheets_core::config::AppConfig;
use iron_sheets_md::edit::EditOp;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Wiki {
    pub model: WikiModel,
    moved: bool,
    doc: Option<(PathBuf, u64)>,
    popup_rect: Option<Rect>,
    focused_id: Option<Id>,
}

impl Wiki {
    pub fn active(&self) -> bool {
        self.model.active()
    }

    pub fn prefetch(&mut self, state: &AppState, force: bool) {
        if force {
            self.model.prefetch_now(state);
        } else {
            self.model.prefetch(state);
        }
    }

    pub fn set_focused(&mut self, id: Id) {
        self.focused_id = Some(id);
    }

    pub fn note_doc(&mut self, path: &Path, version: u64) {
        self.doc = Some((path.to_path_buf(), version));
    }

    pub fn close(&mut self) {
        self.model.close();
        self.popup_rect = None;
        self.focused_id = None;
    }

    pub fn sync_range(
        &mut self,
        state: &AppState,
        text: &str,
        sel: &std::ops::Range<usize>,
        from: &Path,
        version: u64,
        manual: bool,
    ) {
        if sel.is_empty() {
            self.sync(state, text, sel.start, from, version, manual);
        } else {
            self.note_doc(from, version);
            self.close();
        }
    }

    pub fn sync(
        &mut self,
        state: &AppState,
        text: &str,
        cursor: usize,
        from: &Path,
        version: u64,
        manual: bool,
    ) {
        let edited = match &self.doc {
            Some((p, v)) if p == from => *v != version,
            Some(_) => {
                self.model.close();
                false
            }
            None => false,
        };
        self.doc = Some((from.to_path_buf(), version));
        let trigger = if manual {
            Trigger::Manual
        } else if edited {
            Trigger::Edit {
                on_type: state.config.completion_on_type,
            }
        } else {
            Trigger::Move
        };
        self.model.update_for(state, text, cursor, from, trigger);
    }

    pub fn consume_nav_keys(&mut self, ctx: &egui::Context) {
        if !self.active()
            || !self
                .focused_id
                .is_some_and(|id| ctx.memory(|m| m.has_focus(id)))
        {
            return;
        }
        let (up, down) = ctx.input_mut(|i| {
            let p = i.consume_key(egui::Modifiers::COMMAND, Key::P)
                || i.consume_key(egui::Modifiers::CTRL, Key::P);
            let n = i.consume_key(egui::Modifiers::COMMAND, Key::N)
                || i.consume_key(egui::Modifiers::CTRL, Key::N);
            (p, n)
        });
        if up {
            self.model.move_sel(-1);
            self.moved = true;
        }
        if down {
            self.model.move_sel(1);
            self.moved = true;
        }
    }

    pub fn dismiss_if_clicked_outside(&mut self, ui: &Ui) -> bool {
        let Some(rect) = self.popup_rect else {
            return false;
        };
        let outside = ui.input(|i| {
            i.pointer.any_pressed() && i.pointer.latest_pos().is_some_and(|p| !rect.contains(p))
        });
        if outside {
            self.model.dismiss();
            self.popup_rect = None;
        }
        outside
    }

    pub fn keys(&mut self, ui: &Ui, config: &AppConfig, escaped: &mut bool) -> Option<EditOp> {
        let shown = self.active() || self.model.listing();
        if !shown {
            return None;
        }
        let active = self.active();
        let accept_keys = active && self.model.takes_accept_keys();
        let arrow_nav = config.completion_arrow_keys;
        let mut dismiss_for_arrow = false;
        let (up, down, enter, tab, esc) = ui.input_mut(|i| {
            let ctrl_p = active
                && (i.consume_key(egui::Modifiers::COMMAND, Key::P)
                    || i.consume_key(egui::Modifiers::CTRL, Key::P));
            let ctrl_n = active
                && (i.consume_key(egui::Modifiers::COMMAND, Key::N)
                    || i.consume_key(egui::Modifiers::CTRL, Key::N));
            let plain = !i.modifiers.command && !i.modifiers.alt && !i.modifiers.ctrl;
            let raw_arrow = plain && (i.key_pressed(Key::ArrowUp) || i.key_pressed(Key::ArrowDown));
            let (up, down) = if !active {
                if !arrow_nav && raw_arrow {
                    dismiss_for_arrow = true;
                }
                (false, false)
            } else if arrow_nav {
                (
                    ctrl_p || (plain && i.consume_key(egui::Modifiers::NONE, Key::ArrowUp)),
                    ctrl_n || (plain && i.consume_key(egui::Modifiers::NONE, Key::ArrowDown)),
                )
            } else {
                if raw_arrow {
                    dismiss_for_arrow = true;
                }
                (ctrl_p, ctrl_n)
            };
            let accept = plain && accept_keys && !i.modifiers.shift;
            (
                up,
                down,
                accept && i.consume_key(egui::Modifiers::NONE, Key::Enter),
                accept && i.consume_key(egui::Modifiers::NONE, Key::Tab),
                plain && i.consume_key(egui::Modifiers::NONE, Key::Escape),
            )
        });
        if dismiss_for_arrow {
            self.model.dismiss();
            self.popup_rect = None;
            return None;
        }
        if up {
            self.model.move_sel(-1);
            self.moved = true;
        }
        if down {
            self.model.move_sel(1);
            self.moved = true;
        }
        if esc {
            self.model.dismiss();
            self.popup_rect = None;
            *escaped = true;
        }
        if enter || tab {
            self.popup_rect = None;
            self.model.accept(self.model.selected())
        } else {
            None
        }
    }

    pub fn popup(&mut self, ui: &Ui, caret: Rect) -> Option<EditOp> {
        if !self.active() && !self.model.listing() {
            self.popup_rect = None;
            return None;
        }
        let mut clicked = None;
        let pos = Pos2::new(caret.left(), caret.bottom() + 2.0);
        let moved = std::mem::take(&mut self.moved);
        let area = egui::Area::new(Id::NULL.with("wiki_popup"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .constrain(true)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(260.0);
                    if self.model.listing() {
                        ui.weak(tr("Listing files..."));
                    }
                    let items = self.model.items();
                    let sel = self.model.selected();
                    let row_h = ui.text_style_height(&egui::TextStyle::Body)
                        + ui.spacing().button_padding.y * 2.0;
                    egui::ScrollArea::vertical()
                        .max_height(220.0)
                        .auto_shrink([true, true])
                        .show_rows(ui, row_h, items.len(), |ui, range| {
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                            let (f, txt, weak) = (
                                egui::TextStyle::Body.resolve(ui.style()),
                                ui.visuals().text_color(),
                                ui.visuals().weak_text_color(),
                            );
                            for i in range.clone() {
                                let it = &items[i];
                                let mut job = egui::text::LayoutJob::default();
                                job.append(
                                    &it.label,
                                    0.0,
                                    egui::TextFormat::simple(f.clone(), txt),
                                );
                                let dim = self.model.dim(it);
                                if !dim.is_empty() {
                                    job.append(
                                        "   ",
                                        0.0,
                                        egui::TextFormat::simple(f.clone(), weak),
                                    );
                                    job.append(
                                        &dim,
                                        0.0,
                                        egui::TextFormat::simple(f.clone(), weak),
                                    );
                                }
                                let r = ui.selectable_label(i == sel, job);
                                if i == sel && moved {
                                    r.scroll_to_me(None);
                                }
                                if r.clicked() {
                                    clicked = Some(i);
                                }
                            }
                            if moved && sel < items.len() && !range.contains(&sel) {
                                let stride = row_h + ui.spacing().item_spacing.y;
                                let y = ui.min_rect().top() + sel as f32 * stride;
                                ui.scroll_to_rect(
                                    Rect::from_min_size(
                                        Pos2::new(ui.min_rect().left(), y),
                                        egui::vec2(ui.available_width(), row_h),
                                    ),
                                    None,
                                );
                            }
                        });
                });
            });
        let op = clicked.and_then(|i| self.model.accept(i));
        self.popup_rect = if op.is_none() {
            Some(area.response.rect)
        } else {
            None
        };
        op
    }
}
