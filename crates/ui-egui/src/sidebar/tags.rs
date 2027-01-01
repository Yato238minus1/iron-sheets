use super::outline::{Jump, panel_keys, reveal};
use crate::command::Command;
use crate::state::AppState;
use crate::theme::{RowKind, focus_ring, row_text_color, selected_bg};
use egui::{Align2, Sense, WidgetInfo, pos2, vec2};
use iron_sheets_app_core::i18n::tr;
use std::sync::Arc;

const ROW_H: f32 = 22.0;

#[derive(Default)]
pub struct TagsPanel {
    tags: Arc<[(String, u32)]>,
    sel: Option<usize>,
    scroll_y: f32,
    view_h: f32,
    scroll_to: Option<f32>,
}

impl TagsPanel {
    pub fn show(&mut self, ui: &mut egui::Ui, state: &mut AppState) {
        let take_focus = std::mem::take(&mut state.focus_sidebar);
        let index = state.indexer.index();
        let locked = match index.try_read() {
            Some(ix) => {
                self.tags = ix.all_tags();
                false
            }
            None => true,
        };
        let waiting = locked || (self.tags.is_empty() && state.indexer.status().scanning);
        if waiting {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        let n = self.tags.len();
        if n == 0 {
            self.sel = None;
            ui.add_space(8.0);
            ui.weak(if waiting {
                tr("Indexing workspace...")
            } else {
                tr("No tags in this workspace yet.")
            });
            return;
        }
        let pid = egui::Id::NULL.with("tags_keys");
        if take_focus {
            ui.memory_mut(|m| m.request_focus(pid));
        }
        let nav = panel_keys(ui, pid);
        let pid_focused = ui.memory(|m| m.has_focus(pid));
        if let Some(s) = self.sel.as_mut() {
            *s = (*s).min(n - 1);
        }
        let gap = ui.spacing().item_spacing.y;
        let page = ((self.view_h / (ROW_H + gap)).floor() as usize).max(1);
        let at = self.sel.unwrap_or(0);
        let next = match (nav.jump, nav.step) {
            (Some(Jump::Home), _) => Some(0),
            (Some(Jump::End), _) => Some(n - 1),
            (Some(Jump::PageUp), _) => Some(at.saturating_sub(page)),
            (Some(Jump::PageDown), _) => Some((at + page).min(n - 1)),
            (None, step) if step > 0 => Some((at + 1).min(n - 1)),
            (None, step) if step < 0 => Some(at.saturating_sub(1)),
            _ => None,
        };
        if let Some(next) = next {
            self.sel = Some(next);
            self.scroll_to = reveal(next, ROW_H, gap, self.scroll_y, self.view_h);
        }
        let shown = self.sel.or(pid_focused.then_some(0));
        let mut open = shown.filter(|_| nav.enter);
        if nav.esc {
            state.focus_editor = true;
        }
        let mut area = egui::ScrollArea::vertical()
            .id_salt("tags")
            .auto_shrink(false);
        if let Some(y) = self.scroll_to.take() {
            area = area.vertical_scroll_offset(y);
        }
        let sel_stroke = ui.visuals().selection.stroke;
        let ring_stroke = egui::Stroke::new((sel_stroke.width + 1.0).max(2.0), sel_stroke.color);
        let res = area.show_rows(ui, ROW_H, n, |ui, range| {
            for i in range {
                let (tag, count) = &self.tags[i];
                let label = format!("#{}", tag.trim_start_matches('#'));
                let (rect, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                let current = shown == Some(i);
                resp.widget_info(|| {
                    WidgetInfo::selected(
                        egui::Role::Button,
                        true,
                        current,
                        format!("{label} ({count})"),
                    )
                });
                if current {
                    ui.painter()
                        .rect_filled(rect, 2.0, selected_bg(ui.visuals()));
                } else if resp.hovered() {
                    ui.painter()
                        .rect_filled(rect, 2.0, ui.visuals().widgets.hovered.weak_bg_fill);
                }
                if pid_focused && current {
                    ui.painter().rect_stroke(
                        rect.shrink(1.0),
                        crate::theme::tokens::RADIUS,
                        ring_stroke,
                        egui::StrokeKind::Inside,
                    );
                } else {
                    focus_ring(ui, rect, &resp);
                }
                let color = row_text_color(
                    ui.visuals(),
                    if current {
                        RowKind::Active
                    } else {
                        RowKind::Normal
                    },
                    resp.hovered(),
                );
                let font = egui::TextStyle::Body.resolve(ui.style());
                let painter = ui.painter().with_clip_rect(rect);
                let count_w = painter
                    .text(
                        pos2(rect.right() - 6.0, rect.center().y),
                        Align2::RIGHT_CENTER,
                        count,
                        font.clone(),
                        ui.visuals().weak_text_color(),
                    )
                    .width();
                let mut job = egui::text::LayoutJob::simple_singleline(label, font, color);
                job.wrap =
                    egui::text::TextWrapping::truncate_at_width(rect.width() - count_w - 20.0);
                let g = painter.layout_job(job);
                let elided = g.elided;
                let top = rect.center().y - g.size().y / 2.0;
                painter.galley(pos2(rect.left() + 6.0, top), g, color);
                if resp.clicked() {
                    self.sel = Some(i);
                    open = Some(i);
                }
                if elided {
                    resp.on_hover_text(format!("#{tag}"));
                }
            }
        });
        self.scroll_y = res.state.clamped_offset().y;
        self.view_h = res.inner_rect.height();
        if let Some((tag, _)) = open.and_then(|i| self.tags.get(i)) {
            state.commands.push(Command::GlobalSearch {
                query: Some(format!("#{}", tag.trim_start_matches('#'))),
            });
        }
    }
}
