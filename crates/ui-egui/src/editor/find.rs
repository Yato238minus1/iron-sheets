use crate::editor::find_model::FindModel;
use crate::state::AppState;
use egui::text::CCursor;
use egui::{Color32, Id, Key, Rect, Ui};
use iron_sheets_app_core::i18n::tr;

#[derive(Default)]
pub struct Find {
    pub model: FindModel,
    focus_field: bool,
    focus_replace: bool,
    stale: bool,
    pub refocus: Option<Id>,
}

fn field_id() -> Id {
    Id::NULL.with("find_query")
}

fn replace_id() -> Id {
    Id::NULL.with("find_replace")
}

#[derive(Default)]
struct Actions {
    shift: bool,
    nav: isize,
    do_replace: bool,
    do_all: bool,
    close: bool,
    lost_enter: bool,
    from_replace: bool,
    bar_had_focus: bool,
}

impl Actions {
    fn touch(&mut self, r: &egui::Response) {
        self.bar_had_focus |= r.has_focus() || r.lost_focus();
    }
}

impl Find {
    pub fn open_for(&mut self, tab_id: u64, selection: Option<&str>) {
        self.model.open_for(tab_id, selection);
        self.focus_field = true;
    }

    pub fn open_replace(&mut self, tab_id: u64, selection: Option<&str>) {
        self.model.open_replace_for(tab_id, selection);
        self.focus_field = false;
        self.focus_replace = true;
    }

    pub fn shown_for(&self, tab_id: u64) -> bool {
        self.model.shown_for(tab_id)
    }

    fn select_current(&mut self, ui: &Ui, state: &mut AppState, ti: usize) {
        if self.model.select_current(state, ti) {
            let id = if ui.memory(|m| m.has_focus(replace_id())) {
                replace_id()
            } else {
                field_id()
            };
            self.refocus.get_or_insert(id);
        }
    }

    pub fn bar(&mut self, ui: &mut Ui, state: &mut AppState, ti: usize, editor_id: Id) {
        let Some(tab) = state.tabs.tabs.get(ti) else {
            return;
        };
        let from = tab.cursor.as_ref().map_or(0, |r| r.start);
        let Some(doc) = state.docs.get(&tab.path) else {
            return;
        };
        let select = self
            .model
            .refresh(&doc.text, doc.version, from, &state.waker);
        self.stale = self.model.stale(doc.version);
        let can_edit = !doc.read_only;
        if select && ui.memory(|m| m.has_focus(field_id()) || m.has_focus(replace_id())) {
            self.select_current(ui, state, ti);
        }
        let mut a = Actions {
            shift: ui.input(|i| i.modifiers.shift),
            ..Actions::default()
        };
        ui.horizontal_wrapped(|ui| self.controls(ui, state, ti, can_edit, &mut a));
        let esc_pressed = (a.bar_had_focus || ui.memory(|m| m.has_focus(editor_id)))
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        ui.separator();
        let km = &state.keymap;
        ui.input_mut(|i| {
            a.do_all |= crate::keys_egui::editor_pressed(km, i, "editor.replace_all") && can_edit;
            if crate::keys_egui::editor_pressed(km, i, "editor.find_prev") {
                a.nav = -1;
            } else if crate::keys_egui::editor_pressed(km, i, "editor.find_next") {
                a.nav = 1;
            }
        });
        if a.nav != 0 {
            if self.model.go(a.nav).is_some() {
                self.select_current(ui, state, ti);
            }
            if a.lost_enter {
                self.refocus.get_or_insert(field_id());
            }
        }
        if a.do_replace {
            if self.model.replace_and_select_next(state, ti) {
                self.refocus.get_or_insert(field_id());
            }
        }
        if a.do_all {
            if self.model.replace_all(state, ti) {
                self.refocus.get_or_insert(field_id());
            }
        }
        if a.from_replace {
            self.refocus = Some(replace_id());
        }
        if a.close || esc_pressed {
            self.model.close();
            self.refocus = None;
            ui.memory_mut(|m| m.request_focus(editor_id));
        }
    }

    fn controls(
        &mut self,
        ui: &mut Ui,
        state: &mut AppState,
        ti: usize,
        can_edit: bool,
        a: &mut Actions,
    ) {
        let field = self.query_field(ui, state, ti, a);
        let aa = ui
            .selectable_label(self.model.case, "Aa")
            .on_hover_text(tr("Match case"));
        a.touch(&aa);
        if aa.clicked() {
            self.model.toggle_case();
            aa.request_focus();
            ui.ctx().request_repaint();
        }
        let rx = ui
            .selectable_label(self.model.regex, ".*")
            .on_hover_text(tr("Regular expression"));
        crate::theme::name_field(&rx, tr("Regular expression"));
        a.touch(&rx);
        if rx.clicked() {
            self.model.toggle_regex();
            rx.request_focus();
            ui.ctx().request_repaint();
        }
        if let Some(short) = self.model.error() {
            let col = ui.visuals().error_fg_color;
            ui.painter().rect_stroke(
                field,
                2.0,
                egui::Stroke::new(1.5, col),
                egui::StrokeKind::Inside,
            );
            ui.label(egui::RichText::new(self.model.label()).color(col))
                .on_hover_text(self.model.error_detail().unwrap_or(short));
        } else if self.stale {
            ui.label(egui::RichText::new(self.model.label()).weak());
        } else {
            ui.label(self.model.label());
        }
        let prev = crate::icons::button(ui, crate::icons::Icon::Up, tr("Previous"));
        a.touch(&prev);
        if prev.clicked() {
            a.nav = -1;
            prev.request_focus();
        }
        let next = crate::icons::button(ui, crate::icons::Icon::Down, tr("Next"));
        a.touch(&next);
        if next.clicked() {
            a.nav = 1;
            next.request_focus();
        }
        let rep_toggle = ui
            .selectable_label(self.model.show_replace, tr("Replace…"))
            .on_hover_text(tr("Show/hide replace"));
        a.touch(&rep_toggle);
        if rep_toggle.clicked() {
            self.model.show_replace = !self.model.show_replace;
            if self.model.show_replace && can_edit {
                self.focus_replace = true;
            } else {
                rep_toggle.request_focus();
            }
        }
        if self.model.show_replace {
            self.replace_row(ui, can_edit, a);
        } else {
            self.focus_replace = false;
        }
        let close_btn = crate::icons::button(ui, crate::icons::Icon::Close, tr("Close"));
        a.touch(&close_btn);
        if close_btn.clicked() {
            a.close = true;
        }
    }

    fn query_field(
        &mut self,
        ui: &mut Ui,
        state: &mut AppState,
        ti: usize,
        a: &mut Actions,
    ) -> Rect {
        let r = egui::TextEdit::singleline(&mut self.model.query)
            .id(field_id())
            .hint_text(tr("Find"))
            .desired_width(160.0)
            .show(ui);
        crate::theme::name_field(&r.response, tr("Find in note"));
        a.touch(&r.response);
        if self.focus_field {
            self.focus_field = false;
            r.response.request_focus();
            if let Some(mut st) = egui::text_edit::TextEditState::load(ui.ctx(), field_id()) {
                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                    CCursor::new(0),
                    CCursor::new(self.model.query.chars().count()),
                )));
                st.store(ui.ctx(), field_id());
            }
        }
        if r.response.changed() {
            let from = state
                .tabs
                .tabs
                .get(ti)
                .and_then(|t| t.cursor.as_ref().map(|c| c.start))
                .unwrap_or(0);
            let select = state.docs.get(&state.tabs.tabs[ti].path).is_some_and(|d| {
                self.model.search_from(from, d.version);
                self.model.refresh(&d.text, d.version, from, &state.waker)
            });
            if select && ui.memory(|m| m.has_focus(field_id()) || m.has_focus(replace_id())) {
                self.select_current(ui, state, ti);
            }
        }
        if r.response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            a.lost_enter = true;
            a.nav = if a.shift { -1 } else { 1 };
        }
        r.response.rect
    }

    fn replace_row(&mut self, ui: &mut Ui, can_edit: bool, a: &mut Actions) {
        let rr = egui::TextEdit::singleline(&mut self.model.replace)
            .id(replace_id())
            .hint_text(tr("Replace"))
            .desired_width(140.0)
            .interactive(can_edit)
            .show(ui);
        crate::theme::name_field(&rr.response, tr("Replace with"));
        a.touch(&rr.response);
        if self.focus_replace {
            self.focus_replace = false;
            rr.response.request_focus();
        }
        if rr.response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            if a.shift {
                a.nav = -1;
            } else {
                a.do_replace = true;
            }
            a.from_replace = a.nav != 0 || a.do_replace;
        }
        let rep_btn = ui.add_enabled(can_edit && !self.stale, egui::Button::new(tr("Replace")));
        a.touch(&rep_btn);
        if rep_btn.clicked() {
            a.do_replace = true;
        }
        let rep_all_btn = ui.add_enabled(
            can_edit && !self.stale,
            egui::Button::new(tr("Replace all")),
        );
        a.touch(&rep_all_btn);
        if rep_all_btn.clicked() {
            a.do_all = true;
        }
    }

    pub fn paint_units(
        &mut self,
        ui: &Ui,
        canvas: &super::super::view::Canvas<'_>,
        visible: std::ops::Range<usize>,
        clip: Rect,
    ) {
        if let Some(id) = self.refocus.take().filter(|_| self.model.open) {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let matches = self.model.matches();
        if !self.model.open || matches.is_empty() {
            return;
        }
        let cur = self.model.current_index();
        let painter = ui.painter_at(clip);
        for i in visible {
            let Some(r) = canvas.lines.range(i) else {
                continue;
            };
            let Some((y, g)) = canvas.lines.paragraph(i) else {
                continue;
            };
            let move_ = canvas.origin.to_vec2() + egui::Vec2::Y * y;
            let at = |b: usize| {
                Some(
                    g.pos_from_cursor(CCursor::new(canvas.text.get(r.start..b)?.chars().count()))
                        .translate(move_),
                )
            };
            for (n, m) in matches
                .iter()
                .enumerate()
                .skip(matches.partition_point(|m| m.b.end <= r.start))
            {
                if m.b.start >= r.end {
                    break;
                }
                let (Some(a), Some(b)) = (at(m.b.start.max(r.start)), at(m.b.end.min(r.end)))
                else {
                    continue;
                };
                let right = if (a.top() - b.top()).abs() < 1.0 {
                    b.left()
                } else {
                    clip.right()
                };
                let col = if n == cur {
                    Color32::from_rgba_unmultiplied(255, 140, 0, 110)
                } else {
                    Color32::from_rgba_unmultiplied(255, 210, 0, 80)
                };
                painter.rect_filled(
                    Rect::from_min_max(
                        egui::pos2(a.left(), a.top()),
                        egui::pos2(right.max(a.left() + 2.0), a.bottom()),
                    ),
                    2.0,
                    col,
                );
            }
        }
    }
}
