use crate::editor::find_model::FindModel;
use crate::state::AppState;
use egui::text::CCursor;
use egui::{Color32, Id, Key, Rect, Ui};
use iron_sheets_app_core::i18n::tr;
use std::ops::Range;

#[derive(Default)]
pub struct Find {
    pub model: FindModel,
    focus_field: bool,
    focus_replace: bool,
    stale: bool,
    pub refocus: Option<Id>,
    preview: Option<Rendered>,
    reveal: bool,
    pulse_since: Option<f64>,
}

struct Rendered {
    path: std::path::PathBuf,
    version: u64,
    text: String,
    starts: Vec<usize>,
}

const PREVIEW_VERSION: u64 = 1 << 63;

pub struct PreviewFind {
    pub hl: iron_sheets_app_core::editor::find_model::Highlighter,
    pub current: Option<(usize, usize)>,
    pub source: Option<std::ops::Range<usize>>,
    pub reveal: Option<usize>,
    pub pulse_since: Option<f64>,
}

fn source<'a>(
    rendered: &'a Option<Rendered>,
    state: &'a AppState,
    ti: usize,
    preview: bool,
) -> Option<(&'a str, u64, bool)> {
    if preview {
        let r = rendered.as_ref()?;
        return Some((r.text.as_str(), r.version | PREVIEW_VERSION, false));
    }
    let d = state.docs.get(&state.tabs.tabs.get(ti)?.path)?;
    Some((d.text.as_str(), d.version, !d.read_only))
}

fn field_id() -> Id {
    Id::NULL.with("find_query")
}

const COUNT_MAX: f32 = 90.0;

fn count(ui: &mut Ui, text: egui::RichText) -> egui::Response {
    ui.scope(|ui| {
        ui.set_max_width(COUNT_MAX);
        ui.add(egui::Label::new(text).truncate())
    })
    .inner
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
    changed: bool,
    regex: bool,
    scope: bool,
}

impl Actions {
    fn touch(&mut self, r: &egui::Response) {
        self.bar_had_focus |= r.has_focus() || r.lost_focus();
    }
}

impl Find {
    pub fn open_for(
        &mut self,
        tab_id: u64,
        selection: Option<(Range<usize>, &str)>,
        version: u64,
        regex: bool,
    ) {
        self.model.regex = regex;
        self.model.open_for(tab_id, selection, version);
        self.focus_field = true;
    }

    pub fn open_replace(
        &mut self,
        tab_id: u64,
        selection: Option<(Range<usize>, &str)>,
        version: u64,
        regex: bool,
    ) {
        self.model.regex = regex;
        self.model.open_replace_for(tab_id, selection, version);
        self.focus_field = false;
        self.focus_replace = true;
    }

    pub fn shown_for(&self, tab_id: u64) -> bool {
        self.model.shown_for(tab_id)
    }

    fn select_current(&mut self, ui: &Ui, state: &mut AppState, ti: usize, preview: bool) -> bool {
        self.reveal |= preview;
        let moved = preview || self.model.select_current(state, ti);
        if moved {
            let id = if ui.memory(|m| m.has_focus(replace_id())) {
                replace_id()
            } else {
                field_id()
            };
            self.refocus.get_or_insert(id);
        }
        moved
    }

    fn mark_jump(&mut self, ui: &Ui, state: &mut AppState, ti: usize, preview: bool) {
        if preview {
            self.pulse_since = Some(ui.input(|i| i.time));
            return;
        }
        let Some(t) = state.tabs.tabs.get(ti) else {
            return;
        };
        if let (Some(r), Some(d)) = (t.pending_cursor.clone(), state.docs.get(&t.path)) {
            state.tabs.mark_hit(ti, r.clone(), r, d.version);
        }
    }

    pub fn bar(&mut self, ui: &mut Ui, state: &mut AppState, ti: usize, editor_id: Id) {
        self.bar_in(ui, state, ti, Some(editor_id), 0);
    }

    pub fn preview_bar(
        &mut self,
        ui: &mut Ui,
        state: &mut AppState,
        ti: usize,
        doc: (u64, &iron_sheets_md::model::Document),
        from_blk: usize,
    ) {
        let path = state.tabs.tabs.get(ti).map(|t| t.path.clone());
        let Some(path) = path else {
            return;
        };
        let (version, d) = doc;
        if !self
            .preview
            .as_ref()
            .is_some_and(|r| r.path == path && r.version == version)
        {
            let (text, starts) = crate::preview::markdown::find_text(d);
            self.preview = Some(Rendered {
                path,
                version,
                text,
                starts,
            });
        }
        let from = self
            .preview
            .as_ref()
            .and_then(|r| r.starts.get(from_blk).copied())
            .unwrap_or(0);
        self.bar_in(ui, state, ti, None, from);
        if let Some(id) = self.refocus.take().filter(|_| self.model.open) {
            ui.memory_mut(|m| m.request_focus(id));
        }
    }

    pub fn preview_paint(
        &mut self,
        preview_only: bool,
        version: Option<u64>,
        pulse: bool,
    ) -> Option<PreviewFind> {
        let fresh = match preview_only {
            true => !self.stale,
            false => version.is_some_and(|v| !self.model.stale(v)),
        };
        let hl = self.model.highlighter()?;
        let current = self
            .preview
            .as_ref()
            .filter(|_| preview_only && fresh)
            .and_then(|r| {
                crate::preview::markdown::match_block(
                    &r.starts,
                    self.model.matches(),
                    self.model.current_index(),
                )
            });
        let reveal = current
            .map(|c| c.0)
            .filter(|_| std::mem::take(&mut self.reveal));
        let source = self.model.current().filter(|_| !preview_only && fresh);
        Some(PreviewFind {
            hl,
            current,
            source: source.map(|m| m.b.clone()),
            reveal,
            pulse_since: self.pulse_since.filter(|_| pulse),
        })
    }

    fn bar_in(
        &mut self,
        ui: &mut Ui,
        state: &mut AppState,
        ti: usize,
        editor_id: Option<Id>,
        preview_from: usize,
    ) {
        let preview = editor_id.is_none();
        let Some(tab) = state.tabs.tabs.get(ti) else {
            return;
        };
        let from = if preview {
            preview_from
        } else {
            tab.cursor.as_ref().map_or(0, |r| r.start)
        };
        let selection = tab.cursor.clone();
        if preview {
            self.model.clear_scope();
        } else if let Some(d) = state.docs.get(&tab.path) {
            self.model.track_scope(d);
        }
        let Some((text, version, can_edit)) = source(&self.preview, state, ti, preview) else {
            return;
        };
        let select = self.model.refresh(text, version, from, &state.waker);
        self.stale = self.model.stale(version);
        if select && ui.memory(|m| m.has_focus(field_id()) || m.has_focus(replace_id())) {
            self.select_current(ui, state, ti, preview);
        }
        let mut a = Actions {
            shift: ui.input(|i| i.modifiers.shift),
            ..Actions::default()
        };
        let tip = state
            .keymap
            .editor_bindings("editor.replace")
            .first()
            .map_or_else(
                || tr("Show/hide replace").to_string(),
                |sc| {
                    format!(
                        "{} ({})",
                        tr("Show/hide replace"),
                        crate::keys::shortcut_label(sc)
                    )
                },
            );
        let (field, w) = ui
            .horizontal(|ui| self.controls(ui, can_edit, !preview, &tip, &mut a))
            .inner;
        if self.model.show_replace {
            ui.horizontal(|ui| {
                ui.add_space((field.left() - ui.cursor().left()).max(0.0));
                self.replace_row(ui, can_edit, w, &mut a);
            });
        } else {
            self.focus_replace = false;
        }
        if a.scope {
            self.model.toggle_scope(selection, version);
        }
        if a.changed || a.scope {
            let select =
                source(&self.preview, state, ti, preview).is_some_and(|(text, version, _)| {
                    self.model.search_from(from, version);
                    self.model.refresh(text, version, from, &state.waker)
                });
            if select && ui.memory(|m| m.has_focus(field_id()) || m.has_focus(replace_id())) {
                self.select_current(ui, state, ti, preview);
            }
        }
        let esc_pressed = (a.bar_had_focus
            || editor_id.is_some_and(|id| ui.memory(|m| m.has_focus(id))))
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
                if self.select_current(ui, state, ti, preview) {
                    self.mark_jump(ui, state, ti, preview);
                }
            }
            if a.lost_enter {
                self.refocus.get_or_insert(field_id());
            }
        }
        if a.do_replace && can_edit {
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
        if a.regex {
            state.config.find_regex = self.model.regex;
            state.touch_config();
        }
        if a.close || esc_pressed {
            self.model.close();
            self.refocus = None;
            if let Some(id) = editor_id {
                ui.memory_mut(|m| m.request_focus(id));
            }
        }
    }

    fn controls(
        &mut self,
        ui: &mut Ui,
        can_edit: bool,
        editor: bool,
        tip: &str,
        a: &mut Actions,
    ) -> (Rect, f32) {
        let label = self.model.label();
        let w = {
            let font = egui::TextStyle::Body.resolve(ui.style());
            let tw = |t: &str| {
                ui.painter()
                    .layout_no_wrap(t.to_string(), font.clone(), Color32::WHITE)
                    .size()
                    .x
            };
            let pad = 2.0 * ui.spacing().button_padding.x;
            let toggles: f32 = ["Aa", ".*"]
                .into_iter()
                .chain(editor.then_some("[…]"))
                .map(|t| tw(t) + pad)
                .sum();
            let items = if editor { 9.0 } else { 8.0 };
            let rest = 4.0 * ui.spacing().interact_size.y
                + toggles
                + tw(&label).min(COUNT_MAX)
                + items * ui.spacing().item_spacing.x
                + 16.0;
            (ui.available_width() - rest).clamp(40.0, 200.0)
        };
        let icon = if self.model.show_replace {
            crate::icons::Icon::Down
        } else {
            crate::icons::Icon::Right
        };
        let rep_toggle =
            crate::icons::flat_button(ui, icon, tr("Show/hide replace")).on_hover_text(tip);
        a.touch(&rep_toggle);
        if rep_toggle.clicked() {
            self.model.show_replace = !self.model.show_replace;
            if self.model.show_replace && can_edit {
                self.focus_replace = true;
            } else {
                rep_toggle.request_focus();
            }
        }
        let field = self.query_field(ui, w, a);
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
            a.regex = true;
            rx.request_focus();
            ui.ctx().request_repaint();
        }
        if editor {
            let sc = ui
                .selectable_label(self.model.scope().is_some(), "[…]")
                .on_hover_text(tr("Find in selection"));
            crate::theme::name_field(&sc, tr("Find in selection"));
            a.touch(&sc);
            if sc.clicked() {
                a.scope = true;
                sc.request_focus();
                ui.ctx().request_repaint();
            }
        }
        if let Some(short) = self.model.error() {
            let col = ui.visuals().error_fg_color;
            ui.painter().rect_stroke(
                field,
                2.0,
                egui::Stroke::new(1.5, col),
                egui::StrokeKind::Inside,
            );
            count(ui, egui::RichText::new(label).color(col))
                .on_hover_text(self.model.error_detail().unwrap_or(short));
        } else if self.stale {
            count(ui, egui::RichText::new(label).weak());
        } else if self.model.no_match() {
            let col = ui.visuals().error_fg_color;
            ui.painter().rect_stroke(
                field,
                2.0,
                egui::Stroke::new(1.5, col),
                egui::StrokeKind::Inside,
            );
            count(ui, egui::RichText::new(label).color(col));
        } else {
            count(ui, egui::RichText::new(label));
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
        let close_btn = crate::icons::button(ui, crate::icons::Icon::Close, tr("Close"));
        a.touch(&close_btn);
        if close_btn.clicked() {
            a.close = true;
        }
        if let Some(reason) = self.model.error()
            && ui.available_width() > COUNT_MAX
        {
            let reason = egui::RichText::new(reason).color(ui.visuals().error_fg_color);
            ui.add(egui::Label::new(reason).truncate());
        }
        (field, w)
    }

    fn query_field(&mut self, ui: &mut Ui, width: f32, a: &mut Actions) -> Rect {
        let r = egui::TextEdit::singleline(&mut self.model.query)
            .id(field_id())
            .hint_text(tr("Find"))
            .desired_width(width)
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
        a.changed |= r.response.changed();
        if r.response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            a.lost_enter = true;
            a.nav = if a.shift { -1 } else { 1 };
        }
        r.response.rect
    }

    fn replace_row(&mut self, ui: &mut Ui, can_edit: bool, width: f32, a: &mut Actions) {
        let rr = egui::TextEdit::singleline(&mut self.model.replace)
            .id(replace_id())
            .hint_text(tr("Replace"))
            .desired_width(width)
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
        if !self.model.open {
            return;
        }
        let cur = self.model.current_index();
        let painter = ui.painter_at(clip);
        let scope = self.model.scope();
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
            if let Some(sc) = scope
                .as_ref()
                .filter(|sc| sc.start < r.end && sc.end > r.start)
                && let (Some(a), Some(b)) = (at(sc.start.max(r.start)), at(sc.end.min(r.end)))
            {
                painter.rect_filled(
                    Rect::from_x_y_ranges(clip.x_range(), a.top()..=b.bottom()),
                    0.0,
                    ui.visuals().selection.bg_fill.gamma_multiply(0.2),
                );
            }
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
