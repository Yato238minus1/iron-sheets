use egui::{Id, Key, Modifiers, Pos2, Rect, Ui};
use iron_sheets_app_core::editor::math_complete::MathComplete;
use iron_sheets_core::config::{AppConfig, MathSyntax};
use iron_sheets_md::edit::EditOp;
use std::ops::Range;
use std::path::{Path, PathBuf};

pub enum MathKey {
    Accept(EditOp),
    Jump(Range<usize>),
    Escaped,
}

#[derive(Default)]
pub struct MathPopup {
    pub model: MathComplete,
    doc: Option<PathBuf>,
    rect: Option<Rect>,
    moved: bool,
}

pub(crate) enum StopKey {
    Step { back: bool },
    Leave,
}

pub(crate) fn stop_key(ui: &Ui, at_first: bool, carets: usize) -> Option<StopKey> {
    ui.input_mut(|i| {
        let tab = i.key_pressed(Key::Tab) && (i.modifiers.is_none() || i.modifiers.shift_only());
        let back = i.modifiers.shift;
        if i.key_pressed(Key::Escape) || tab && (carets > 1 || back && at_first) {
            return Some(StopKey::Leave);
        }
        let m = if back {
            Modifiers::SHIFT
        } else {
            Modifiers::NONE
        };
        (tab && i.consume_key(m, Key::Tab)).then_some(StopKey::Step { back })
    })
}

impl MathPopup {
    pub fn close(&mut self) {
        self.model.close();
        self.rect = None;
    }

    pub fn sync(
        &mut self,
        doc: &iron_sheets_app_core::docs::Doc,
        sel: &Range<usize>,
        path: &Path,
        syntax: MathSyntax,
        manual: bool,
    ) {
        if self.doc.as_deref() != Some(path) {
            self.model.reset();
            self.doc = Some(path.to_path_buf());
        }
        if sel.is_empty() {
            self.model.update(doc, sel.start, syntax, manual);
        } else {
            self.close();
        }
    }

    pub fn applied(&mut self, version: u64, len: usize, cursor: usize) {
        self.model.applied(version, len, cursor);
    }

    pub fn keys(&mut self, ui: &Ui, config: &AppConfig, carets: usize) -> Option<MathKey> {
        if self.model.active() {
            let arrows = config.completion_arrow_keys;
            let (up, down, accept, esc) = ui.input_mut(|i| {
                let ctrl = |i: &mut egui::InputState, k| {
                    i.consume_key(Modifiers::COMMAND, k) || i.consume_key(Modifiers::CTRL, k)
                };
                let up =
                    ctrl(i, Key::P) || (arrows && i.consume_key(Modifiers::NONE, Key::ArrowUp));
                let down =
                    ctrl(i, Key::N) || (arrows && i.consume_key(Modifiers::NONE, Key::ArrowDown));
                let plain = i.modifiers.is_none();
                let accept = plain
                    && (i.consume_key(Modifiers::NONE, Key::Tab)
                        || i.consume_key(Modifiers::NONE, Key::Enter));
                (
                    up,
                    down,
                    accept,
                    i.consume_key(Modifiers::NONE, Key::Escape),
                )
            });
            if up || down {
                self.model.move_sel(if up { -1 } else { 1 });
                self.moved = true;
            }
            if accept {
                self.rect = None;
                return self
                    .model
                    .accept(self.model.selected())
                    .map(MathKey::Accept);
            }
            if esc {
                self.model.dismiss();
                self.rect = None;
                return Some(MathKey::Escaped);
            }
            return None;
        }
        if !self.model.in_session() {
            return None;
        }
        match stop_key(ui, self.model.at_first_stop(), carets) {
            Some(StopKey::Step { back }) => self.model.tab(back).map(MathKey::Jump),
            Some(StopKey::Leave) => {
                self.model.end_session();
                None
            }
            None => None,
        }
    }

    pub fn dismiss_if_clicked_outside(&mut self, ui: &Ui) {
        let Some(rect) = self.rect else {
            return;
        };
        if ui.input(|i| {
            i.pointer.any_pressed() && i.pointer.latest_pos().is_some_and(|p| !rect.contains(p))
        }) {
            self.model.dismiss();
            self.rect = None;
        }
    }

    pub fn popup(&mut self, ui: &Ui, caret: Rect) -> Option<EditOp> {
        if !self.model.active() {
            self.rect = None;
            return None;
        }
        let mut clicked = None;
        let moved = std::mem::take(&mut self.moved);
        let area = egui::Area::new(Id::NULL.with("math_popup"))
            .order(egui::Order::Foreground)
            .fixed_pos(Pos2::new(caret.left(), caret.bottom() + 2.0))
            .constrain(true)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(220.0);
                    let sel = self.model.selected();
                    let n = self.model.items().len();
                    let body = egui::TextStyle::Body.resolve(ui.style());
                    let glyph_font = egui::FontId::new(body.size, crate::theme::families().math);
                    let row_h = ui.text_style_height(&egui::TextStyle::Body)
                        + ui.spacing().button_padding.y * 2.0;
                    egui::ScrollArea::vertical()
                        .max_height(240.0)
                        .auto_shrink([true, true])
                        .show_rows(ui, row_h, n, |ui, range| {
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                            let (txt, weak) =
                                (ui.visuals().text_color(), ui.visuals().weak_text_color());
                            for i in range.clone() {
                                let Some(it) = self.model.item(i) else {
                                    continue;
                                };
                                let mut job = egui::text::LayoutJob::default();
                                let mut g = [0u8; 4];
                                let glyph = it.glyph.map_or("  ", |c| &*c.encode_utf8(&mut g));
                                job.append(
                                    glyph,
                                    0.0,
                                    egui::TextFormat::simple(glyph_font.clone(), txt),
                                );
                                job.append(
                                    &it.label,
                                    8.0,
                                    egui::TextFormat::simple(body.clone(), txt),
                                );
                                if it.snippet.is_some() {
                                    job.append(
                                        "( )",
                                        8.0,
                                        egui::TextFormat::simple(body.clone(), weak),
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
                            if moved && sel < n && !range.contains(&sel) {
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
        self.rect = op.is_none().then_some(area.response.rect);
        op
    }
}
