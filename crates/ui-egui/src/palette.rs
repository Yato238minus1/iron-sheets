use crate::palette_model::{Nav, RowKind, unavailable};
use crate::sidebar::outline::reveal;
use crate::state::AppState;
use egui::{
    Align2, Color32, Key, Modifiers, Sense, TextFormat, WidgetInfo, pos2, text::LayoutJob, vec2,
};
use iron_sheets_app_core::i18n::tr;

pub use crate::palette_model::PaletteMode;

const ROW_H: f32 = 24.0;
const LIST_H: f32 = 336.0;

#[derive(Default)]
pub struct Palette {
    seen: u32,
    focus: bool,
    scroll_y: f32,
    scroll_to: Option<f32>,
    dwell: Option<(std::path::PathBuf, std::time::Instant)>,
}

const DWELL: std::time::Duration = std::time::Duration::from_millis(150);

pub(crate) fn fit_dir_text(dir: &str, max_w: f32, measure: impl Fn(&str) -> f32) -> String {
    if max_w < 12.0 {
        return String::new();
    }
    let s = crate::elide::elide_end(dir, max_w, measure);
    if s == "…" && s != dir {
        String::new()
    } else {
        s
    }
}

fn job(text: &str, pos: &[u32], base: Color32, hi: Color32, font: egui::FontId) -> LayoutJob {
    let mut j = LayoutJob::default();
    j.wrap.max_rows = 1;
    j.wrap.max_width = f32::INFINITY;
    let normal = TextFormat {
        font_id: font.clone(),
        color: base,
        ..Default::default()
    };
    let strong = TextFormat {
        font_id: font,
        color: hi,
        underline: egui::Stroke::new(1.0, hi),
        ..Default::default()
    };
    let mut buf = String::new();
    let mut cur_hi = false;
    let mut p = pos.iter().peekable();
    for (i, c) in text.chars().enumerate() {
        while p.peek().is_some_and(|&&x| (x as usize) < i) {
            p.next();
        }
        let is_hi = p.peek().is_some_and(|&&x| x as usize == i);
        if is_hi != cur_hi && !buf.is_empty() {
            j.append(
                &buf,
                0.0,
                if cur_hi {
                    strong.clone()
                } else {
                    normal.clone()
                },
            );
            buf.clear();
        }
        cur_hi = is_hi;
        buf.push(c);
    }
    if !buf.is_empty() {
        j.append(&buf, 0.0, if cur_hi { strong } else { normal });
    }
    j
}

impl Palette {
    pub fn show(&mut self, ctx: &egui::Context, state: &mut AppState) {
        if !state.palette.open {
            if state.palette.rebind.take().is_some() {
                state.settings.recording = None;
                state.settings.record_replaces = false;
            }
            return;
        }
        let mut model = std::mem::take(&mut state.palette);
        self.show_model(ctx, state, &mut model);
        state.palette = model;
    }

    fn show_model(
        &mut self,
        ctx: &egui::Context,
        state: &mut AppState,
        model: &mut crate::palette_model::PaletteModel,
    ) {
        if self.seen != model.open_seq {
            self.seen = model.open_seq;
            self.focus = true;
            self.scroll_to = Some(0.0);
            let typed = std::mem::take(&mut state.ui.typed_early);
            if !typed.is_empty() {
                model.query.push_str(&typed);
                model.query_changed();
            }
        }
        model.poll_rebind(state);
        if model.rebind.is_some() {
            ctx.input_mut(|i| {
                i.events
                    .retain(|e| !matches!(e, egui::Event::Text(_) | egui::Event::Paste(_)));
            });
        }
        model.refresh(state);
        let screen_h = ctx.content_rect().height();
        let top_gap = 70.0_f32.min(screen_h * 0.1);
        let list_h = LIST_H.min((screen_h - top_gap - 80.0).max(ROW_H * 2.0));
        let mut moved = false;
        let rebind = ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::Enter));
        if let Some(c) = model.selected_cmd().filter(|_| rebind) {
            crate::keys_egui::reset_capture(ctx);
            model.start_rebind(c, state);
        }
        let mut enter = None;
        ctx.input_mut(|i| {
            let at = i.events.iter().position(|e| {
                matches!(
                    e,
                    egui::Event::Key {
                        key: Key::Enter,
                        pressed: true,
                        ..
                    }
                )
            });
            if i.consume_key(Modifiers::COMMAND, Key::Enter) {
                enter = Some(true);
            } else if i.consume_key(Modifiers::NONE, Key::Enter) {
                enter = Some(false);
            }
            if let Some(at) = at.filter(|_| enter.is_some()) {
                i.events.truncate(at);
            }
            for (key, nav) in [
                (Key::ArrowDown, Nav::Down),
                (Key::ArrowUp, Nav::Up),
                (Key::PageDown, Nav::PageDown),
                (Key::PageUp, Nav::PageUp),
                (Key::Home, Nav::Home),
                (Key::End, Nav::End),
            ] {
                if i.consume_key(Modifiers::NONE, key) {
                    moved |= model.nav(nav);
                }
            }
            let edits = i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key { pressed: true, .. }
                        | egui::Event::Text(_)
                        | egui::Event::Paste(_)
                        | egui::Event::Cut
                        | egui::Event::Ime(_)
                )
            });
            if let Some(new_tab) = enter.take_if(|_| !edits) {
                model.press_enter(new_tab);
            }
        });
        if moved {
            let gap = ctx.global_style().spacing.item_spacing.y;
            self.scroll_to =
                reveal(model.selected(), ROW_H, gap, self.scroll_y, list_h).or(self.scroll_to);
        }
        match model.selected_file() {
            Some(p) if state.docs.get(p).is_none() => match &self.dwell {
                Some((d, since)) if d == p => {
                    if since.elapsed() >= DWELL {
                        state.docs.prefetch.request(p);
                    } else {
                        ctx.request_repaint_after(DWELL.saturating_sub(since.elapsed()));
                    }
                }
                _ => {
                    self.dwell = Some((p.to_path_buf(), std::time::Instant::now()));
                    ctx.request_repaint_after(DWELL);
                }
            },
            _ => self.dwell = None,
        }
        if let Some(new_tab) = model.take_enter() {
            let s = model.selected();
            model.activate(s, new_tab, state);
            return;
        }

        let area = egui::Modal::default_area(egui::Id::NULL.with("iron_sheets_palette"))
            .anchor(Align2::CENTER_TOP, vec2(0.0, top_gap));
        let mut clicked: Option<(usize, bool)> = None;
        let mut menu: Option<(usize, KeyAct)> = None;
        let resp = egui::Modal::new(egui::Id::NULL.with("iron_sheets_palette"))
            .area(area)
            .show(ctx, |ui| {
                ui.set_width(580.0_f32.min((ctx.content_rect().width() - 40.0).max(120.0)));
                let hint = model.placeholder();
                let te = egui::TextEdit::singleline(&mut model.query)
                    .hint_text(hint)
                    .desired_width(f32::INFINITY)
                    .margin(egui::Margin::symmetric(6, 6));
                let r = ui.add(te);
                crate::theme::name_field(&r, tr("Quick switcher"));
                if self.focus {
                    r.request_focus();
                    self.focus = false;
                    let mut st =
                        egui::text_edit::TextEditState::load(ctx, r.id).unwrap_or_default();
                    let end = egui::text::CCursor::new(model.query.chars().count());
                    st.cursor
                        .set_char_range(Some(egui::text::CCursorRange::one(end)));
                    st.store(ctx, r.id);
                }
                if r.changed() {
                    model.query_changed();
                    model.refresh(state);
                    self.scroll_to = Some(0.0);
                }
                ui.add_space(4.0);
                let n = model.rows().len();
                if let Some(status) = model.status() {
                    match crate::keys_egui::capture_pending(ctx).filter(|_| model.rebind.is_some())
                    {
                        Some(sc) => {
                            ui.label(format!("{status}  {}…", crate::keys::shortcut_label(&sc)))
                        }
                        None => ui.weak(status),
                    };
                }
                if n == 0 {
                    if model.status().is_none() {
                        ui.weak(tr("No matches"));
                    }
                    ui.add_space(4.0);
                    ui.weak(egui::RichText::new(model.footer()).small());
                    return;
                }
                let mut area = egui::ScrollArea::vertical()
                    .id_salt("palette_list")
                    .max_height(list_h)
                    .auto_shrink([false, true]);
                if let Some(y) = self.scroll_to.take() {
                    area = area.vertical_scroll_offset(y);
                }
                let out = area.show_rows(ui, ROW_H, n, |ui, range| {
                    for i in range {
                        let row = &model.rows()[i];
                        let sel = model.selected();
                        let (rect, resp) = ui
                            .allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                        resp.widget_info(|| {
                            WidgetInfo::selected(
                                egui::Role::ListBoxOption,
                                true,
                                i == sel,
                                &row.name,
                            )
                        });
                        if i == sel {
                            crate::theme::active_row(&resp, Some(r.id));
                        }
                        crate::theme::focus_ring(ui, rect, &resp);
                        if i == sel {
                            ui.painter().rect_filled(
                                rect,
                                3.0,
                                crate::theme::selected_bg(ui.visuals()),
                            );
                        } else if resp.hovered() {
                            ui.painter().rect_filled(
                                rect,
                                3.0,
                                ui.visuals().widgets.hovered.weak_bg_fill,
                            );
                        }
                        let font = egui::TextStyle::Body.resolve(ui.style());
                        let is_sel = i == sel;
                        let off = unavailable(&row.kind, &state.tabs);
                        let base = crate::theme::row_text_color(
                            ui.visuals(),
                            if off {
                                crate::theme::RowKind::Dim
                            } else if is_sel {
                                crate::theme::RowKind::Active
                            } else {
                                crate::theme::RowKind::Normal
                            },
                            resp.hovered(),
                        );
                        let hi = ui.visuals().warn_fg_color;
                        let weak = if is_sel {
                            ui.visuals().text_color()
                        } else {
                            ui.visuals().weak_text_color()
                        };
                        let painter = ui.painter().with_clip_rect(rect);
                        let small = egui::TextStyle::Small.resolve(ui.style());
                        let hint = match row.kind {
                            RowKind::Create(_) => state.palette.create_hint.clone(),
                            _ if off => tr("not available").to_string(),
                            _ => row.hint.clone(),
                        };
                        let hint_galley = if hint.is_empty() {
                            None
                        } else {
                            Some(painter.layout_no_wrap(hint, small.clone(), weak))
                        };
                        let hint_w = hint_galley.as_ref().map_or(0.0, |g| g.size().x);
                        let right_limit = if hint_galley.is_some() {
                            rect.right() - 8.0 - hint_w - 10.0
                        } else {
                            rect.right() - 8.0
                        };
                        let text_clip = egui::Rect::from_min_max(
                            rect.min,
                            pos2(right_limit.max(rect.left()), rect.bottom()),
                        );
                        let text_painter = ui.painter().with_clip_rect(text_clip.intersect(rect));
                        let g =
                            text_painter.layout_job(job(&row.name, &row.name_pos, base, hi, font));
                        let mut x = rect.left() + 8.0;
                        let w = g.size().x;
                        text_painter.galley(pos2(x, rect.center().y - g.size().y / 2.0), g, base);
                        x += w + 10.0;
                        if !row.dir.is_empty() && x < right_limit {
                            let max_dir_w = (right_limit - x).max(0.0);
                            let fitted = fit_dir_text(&row.dir, max_dir_w, |s| {
                                text_painter
                                    .layout_no_wrap(s.to_string(), small.clone(), weak)
                                    .size()
                                    .x
                            });
                            if !fitted.is_empty() {
                                let kept_chars = fitted
                                    .chars()
                                    .count()
                                    .saturating_sub(usize::from(fitted.ends_with('…')));
                                let pos: Vec<u32> = if fitted == row.dir {
                                    row.dir_pos.clone()
                                } else {
                                    row.dir_pos
                                        .iter()
                                        .copied()
                                        .filter(|&p| (p as usize) < kept_chars)
                                        .collect()
                                };
                                let g =
                                    text_painter.layout_job(job(&fitted, &pos, weak, hi, small));
                                text_painter.galley(
                                    pos2(x, rect.center().y - g.size().y / 2.0),
                                    g,
                                    weak,
                                );
                            }
                        }
                        if let Some(hg) = hint_galley {
                            painter.galley(
                                pos2(
                                    rect.right() - 8.0 - hg.size().x,
                                    rect.center().y - hg.size().y / 2.0,
                                ),
                                hg,
                                weak,
                            );
                        }
                        let mid = resp.middle_clicked()
                            && matches!(
                                row.kind,
                                RowKind::File(_)
                                    | RowKind::Create(_)
                                    | RowKind::Workspace(_)
                                    | RowKind::Hit { .. }
                            );
                        if (resp.clicked() || mid) && model.rebind.is_none() {
                            clicked = Some((i, mid || ui.input(|i| i.modifiers.command)));
                        }
                        if let RowKind::Cmd(c) = row.kind {
                            shortcut_menu(&resp, c, &state.keymap, &mut menu);
                        }
                    }
                });
                self.scroll_y = out.state.clamped_offset().y;
                ui.add_space(4.0);
                ui.weak(egui::RichText::new(model.footer()).small());
            });
        if let Some(new_tab) = enter {
            model.press_enter(new_tab);
            ctx.request_repaint();
        }
        if model.throttled() {
            ctx.request_repaint_after(std::time::Duration::from_millis(160));
        }
        if let Some(d) = model.repaint_after() {
            ctx.request_repaint_after(d);
        }
        match menu {
            Some((c, KeyAct::Set)) => {
                crate::keys_egui::reset_capture(ctx);
                model.start_rebind(c, state);
            }
            Some((c, KeyAct::Clear)) => model.clear_shortcuts(c, state),
            Some((c, KeyAct::Reset)) => model.reset_shortcuts(c, state),
            None => {}
        }
        if let Some((i, nt)) = clicked {
            model.activate(i, nt, state);
        } else if resp.should_close() {
            model.close();
        }
    }
}

#[derive(Clone, Copy)]
enum KeyAct {
    Set,
    Clear,
    Reset,
}

fn shortcut_menu(
    resp: &egui::Response,
    c: usize,
    keymap: &crate::keymap::Keymap,
    out: &mut Option<(usize, KeyAct)>,
) {
    resp.context_menu(|ui| {
        let mut item = |ui: &mut egui::Ui, text: &str, act: KeyAct| {
            if ui.button(text).clicked() {
                *out = Some((c, act));
                ui.close();
            }
        };
        item(ui, tr("Set shortcut… (Alt+Enter)"), KeyAct::Set);
        if !keymap.bindings[c].is_empty() {
            item(ui, tr("Remove shortcuts"), KeyAct::Clear);
        }
        if !keymap.is_default(c) {
            item(ui, tr("Reset shortcut to default"), KeyAct::Reset);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::fit_dir_text;

    #[test]
    fn fit_dir_text_ellipsizes_to_avoid_hint_overlap() {
        let m = |s: &str| s.chars().count() as f32 * 8.0;
        assert_eq!(fit_dir_text("notes/sub", 200.0, m), "notes/sub");
        let f = fit_dir_text("very/long/nested/folder/path", 96.0, m);
        assert!(f.ends_with('…') && m(&f) <= 96.0, "fitted={f}");
        assert_eq!(fit_dir_text("notes/sub", 8.0, m), "");
    }
}
