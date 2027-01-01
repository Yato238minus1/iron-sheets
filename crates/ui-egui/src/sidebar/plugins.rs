use super::outline::{Jump, PanelNav};
use crate::command::Command;
use crate::state::AppState;
use egui::{Align, Align2, Layout, Sense, WidgetInfo, pos2, vec2};
use iron_sheets_app_core::i18n::tr;
use iron_sheets_app_core::modules::PLUGINS;
use iron_sheets_app_core::plugins::{PanelLine, PanelRow, PanelView, PluginHost};

const ROW_H: f32 = 22.0;

#[derive(Default)]
pub struct PluginsPanel {
    sel: Option<usize>,
    seen: u64,
    scroll_y: f32,
    view_h: f32,
    scroll_to: Option<f32>,
    sel_key: Option<(String, usize, PanelRow)>,
}

impl PluginsPanel {
    pub fn show(&mut self, ui: &mut egui::Ui, state: &mut AppState) {
        let take_focus = std::mem::take(&mut state.focus_sidebar);
        let mut out = Vec::new();
        let Some(host) = state.modules.get_mut::<PluginHost>(PLUGINS) else {
            self.sel = None;
            ui.add_space(8.0);
            ui.weak(tr("Plugins are turned off (Settings > Plugins)"));
            return;
        };
        host.open_panels();
        let host = &*host;
        if host.plugins().is_none() {
            ui.add_space(8.0);
            ui.weak(tr("Reading the plugins folder..."));
            return;
        }
        if !host.running() {
            self.sel = None;
            ui.add_space(8.0);
            ui.weak(tr("Plugins stopped"));
            if ui.button(tr("Reload")).clicked() {
                state.commands.push(Command::Plugin {
                    id: "@reload".into(),
                    arg: String::new(),
                });
            }
            return;
        }
        let view = host.panel_view();
        if view.is_empty() {
            self.sel = None;
            ui.add_space(8.0);
            ui.weak(tr("No plugin panels"));
            if ui.link(tr("Settings > Plugins")).clicked() {
                state.commands.push(Command::Plugin {
                    id: "@review".into(),
                    arg: String::new(),
                });
            }
            return;
        }
        if host.panel_gen() != self.seen {
            self.seen = host.panel_gen();
            self.sel = self.sel_key.take().and_then(|key| {
                let same =
                    |i: &usize| view.line(*i).and_then(|l| host.row_key(l)).as_ref() == Some(&key);
                (0..view.len()).find(same)
            });
        }
        let pid = egui::Id::NULL.with("plugins_keys");
        if take_focus {
            ui.memory_mut(|m| m.request_focus(pid));
        }
        let nav = super::outline::panel_keys(ui, pid);
        let focused = ui.memory(|m| m.has_focus(pid));
        if self
            .sel
            .is_some_and(|i| view.line(i).and_then(|l| host.line_command(l)).is_none())
        {
            self.sel = None;
        }
        self.keys(&nav, &view, host, &mut out);
        if nav.esc {
            state.focus_editor = true;
        }
        if let Some(i) = self.list(ui, (pid, focused), &view, host, &mut out) {
            self.sel = Some(i);
            ui.memory_mut(|m| m.request_focus(pid));
        }
        self.sel_key = self
            .sel
            .and_then(|i| view.line(i))
            .and_then(|l| host.row_key(l));
        state.commands.extend(out);
    }

    fn keys(
        &mut self,
        nav: &PanelNav,
        view: &PanelView,
        host: &PluginHost,
        out: &mut Vec<Command>,
    ) {
        let page = ((self.view_h / ROW_H).floor() as usize).max(1);
        let pages = |cur: Option<usize>, dir: isize| {
            let mut c = cur;
            for _ in 0..page {
                let n = view.step(host, c, dir);
                if n == c {
                    break;
                }
                c = n;
            }
            c
        };
        let next = match nav.jump {
            Some(Jump::Home) => view.step(host, None, 1),
            Some(Jump::End) => view.step(host, None, -1),
            Some(Jump::PageUp) => pages(self.sel, -1),
            Some(Jump::PageDown) => pages(self.sel, 1),
            None if nav.step != 0 => view.step(host, self.sel, nav.step),
            None => None,
        };
        if let Some(next) = next {
            self.sel = Some(next);
            self.scroll_to = super::outline::reveal(next, ROW_H, 0.0, self.scroll_y, self.view_h);
        }
        if nav.enter {
            out.extend(
                self.sel
                    .and_then(|i| view.line(i))
                    .and_then(|l| host.line_command(l)),
            );
        }
    }

    fn list(
        &mut self,
        ui: &mut egui::Ui,
        (pid, focused): (egui::Id, bool),
        view: &PanelView,
        host: &PluginHost,
        out: &mut Vec<Command>,
    ) -> Option<usize> {
        let mut area = egui::ScrollArea::vertical()
            .id_salt("plugin_panels")
            .auto_shrink(false);
        if let Some(y) = self.scroll_to.take() {
            area = area.vertical_scroll_offset(y);
        }
        let sel_stroke = ui.visuals().selection.stroke;
        let ring = egui::Stroke::new((sel_stroke.width + 1.0).max(2.0), sel_stroke.color);
        let mut clicked = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        let res = area.show_rows(ui, ROW_H, view.len(), |ui, range| {
            for i in range {
                let Some(line) = view.line(i) else { continue };
                if let PanelLine::Failed(p) = line {
                    let reason = host.panel_reason(p).unwrap_or_default();
                    if failed_row(ui, reason, self.sel == Some(i)) {
                        out.extend(host.line_command(line));
                    }
                    continue;
                }
                let cmd = host.line_command(line);
                let sense = if cmd.is_some() {
                    Sense::click()
                } else {
                    Sense::hover()
                };
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), sense);
                let selected = self.sel == Some(i);
                paint_row(
                    ui,
                    host,
                    line,
                    cmd.is_some(),
                    rect,
                    &resp,
                    selected,
                    (focused && selected).then_some(ring),
                );
                if selected {
                    crate::theme::active_row(&resp, Some(pid));
                }
                if resp.clicked() {
                    clicked = Some(i);
                    out.extend(cmd);
                }
            }
        });
        if focused && self.sel.is_none() {
            ui.painter().rect_stroke(
                res.inner_rect.shrink(1.0),
                crate::theme::tokens::RADIUS,
                ring,
                egui::StrokeKind::Inside,
            );
        }
        self.scroll_y = res.state.clamped_offset().y;
        self.view_h = res.inner_rect.height();
        clicked
    }
}

fn failed_row(ui: &mut egui::Ui, reason: &str, selected: bool) -> bool {
    let w = ui.available_width();
    ui.allocate_ui_with_layout(vec2(w, ROW_H), Layout::right_to_left(Align::Center), |ui| {
        ui.set_min_size(vec2(w, ROW_H));
        if selected {
            ui.painter()
                .rect_filled(ui.max_rect(), 2.0, crate::theme::selected_bg(ui.visuals()));
        }
        let retry = ui.small_button(tr("Retry")).clicked();
        ui.add(
            egui::Label::new(egui::RichText::new(reason).color(ui.visuals().warn_fg_color))
                .truncate(),
        );
        retry
    })
    .inner
}

#[allow(clippy::too_many_arguments)]
fn paint_row(
    ui: &egui::Ui,
    host: &PluginHost,
    line: PanelLine,
    action: bool,
    rect: egui::Rect,
    resp: &egui::Response,
    selected: bool,
    ring: Option<egui::Stroke>,
) {
    let painter = ui.painter().with_clip_rect(rect);
    if selected {
        painter.rect_filled(rect, 2.0, crate::theme::selected_bg(ui.visuals()));
    }
    if let Some(ring) = ring {
        ui.painter().rect_stroke(
            rect.shrink(1.0),
            crate::theme::tokens::RADIUS,
            ring,
            egui::StrokeKind::Inside,
        );
    } else {
        crate::theme::focus_ring(ui, rect, resp);
    }
    if action && resp.hovered() {
        painter.rect_filled(rect, 2.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    let v = ui.visuals();
    let (text, color, indent) = match line {
        PanelLine::Header(p) => (host.panel_title(p), v.strong_text_color(), 0.0),
        PanelLine::Empty(_) => (tr("No rows yet").to_string(), v.weak_text_color(), 8.0),
        PanelLine::Row(p, r) => {
            let c = if action {
                v.hyperlink_color
            } else {
                v.text_color()
            };
            (host.panel_text(p, r).to_string(), c, 8.0)
        }
        PanelLine::Failed(_) => return,
    };
    let role = if action {
        egui::Role::Button
    } else {
        egui::Role::Label
    };
    resp.widget_info(|| WidgetInfo::selected(role, true, selected, &text));
    painter.text(
        pos2(rect.left() + 6.0 + indent, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        egui::TextStyle::Body.resolve(ui.style()),
        color,
    );
}
