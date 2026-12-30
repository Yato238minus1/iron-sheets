use super::math_popup::{StopKey, stop_key};
use super::{EditorFrame, cursor_range};
use crate::command::Command;
use crate::state::AppState;
use egui::{Id, Key, Modifiers, Pos2, Rect, Ui};
use iron_sheets_app_core::editor::math_complete::TabStops;
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_core::FileKind;
use iron_sheets_md::edit::EditOp;
use iron_sheets_typst::{IdeAnswer, IdeAsk, IdeItem, IdeRequest, SourceTarget};
use std::ops::Range;
use std::path::PathBuf;
use std::time::Duration;

const DEBOUNCE: Duration = Duration::from_millis(30);
const HOVER_SECS: f64 = 0.4;
const FUZZY_LIMIT: usize = 60;

struct List {
    from: usize,
    at: usize,
    items: Vec<IdeItem>,
}

struct Tip {
    word: Range<usize>,
    version: u64,
    text: String,
    code: bool,
}

#[derive(Default)]
pub struct TypstIde {
    path: Option<PathBuf>,
    seen: Option<(u64, usize)>,
    skip: Option<u64>,
    pending: Option<(IdeAsk, usize)>,
    waiting: bool,
    list: Option<List>,
    shown: Vec<usize>,
    sel: usize,
    moved: bool,
    dismissed: Option<usize>,
    rect: Option<Rect>,
    hover: Option<(Range<usize>, f64, bool)>,
    tip: Option<Tip>,
    stops: Option<TabStops>,
}

fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '-'
}

fn word_at(text: &str, at: usize) -> Option<Range<usize>> {
    let at = crate::editor::floor_boundary(text, at.min(text.len()));
    let c = text[at..].chars().next().filter(|&c| word_char(c))?;
    let start = text[..at]
        .char_indices()
        .rev()
        .take_while(|&(_, c)| word_char(c))
        .last()
        .map_or(at, |(i, _)| i);
    let end = at
        + c.len_utf8()
        + text[at + c.len_utf8()..]
            .find(|c: char| !word_char(c))
            .unwrap_or(text.len() - at - c.len_utf8());
    Some(start..end)
}

fn in_string(head: &str) -> bool {
    let line = head.rsplit('\n').next().unwrap_or(head);
    line.matches('"').count() % 2 == 1
}

fn implicit(text: &str, caret: usize) -> bool {
    let head = &text[..crate::editor::floor_boundary(text, caret.min(text.len()))];
    let word = head.chars().rev().take_while(|&c| word_char(c)).count();
    let before = head.chars().rev().nth(word);
    word >= 2 || matches!(before, Some('#' | '.')) || (before == Some('/') && in_string(head))
}

fn keeps_open(text: &str, from: usize, at: usize, caret: usize) -> bool {
    caret >= from
        && text
            .get(at.min(caret)..caret)
            .is_some_and(|typed| !typed.chars().any(char::is_whitespace))
}

pub(crate) fn filter(items: &[IdeItem], prefix: &str) -> Vec<usize> {
    let p = prefix.to_lowercase();
    let in_folder = p.rfind('/').map_or("", |i| &p[..=i]);
    let fits = |i: &usize, start: &str| {
        let label = items[*i].label.to_lowercase();
        label.starts_with(start) && label != in_folder
    };
    let mut out: Vec<usize> = (0..items.len()).filter(|i| fits(i, &p)).collect();
    if !p.is_empty() && !p.starts_with('"') {
        out.sort_by_key(|&i| (!items[i].label.starts_with(prefix), items[i].label.len()));
    }
    if p.chars().count() >= 2 {
        let mut taken = vec![false; items.len()];
        for &i in &out {
            taken[i] = true;
        }
        let more = iron_sheets_core::fuzzy::fuzzy_rank(
            prefix,
            (0..items.len())
                .filter(|i| !taken[*i] && fits(i, in_folder))
                .map(|i| (i, items[i].label.as_str())),
            FUZZY_LIMIT,
        );
        out.extend(more.into_iter().map(|(i, _)| i));
    }
    out
}

impl TypstIde {
    pub fn active(&self) -> bool {
        self.list.is_some() && !self.shown.is_empty()
    }

    pub fn close(&mut self) {
        self.list = None;
        self.shown.clear();
        self.rect = None;
        self.tip = None;
    }

    pub fn applied(&mut self, version: u64) {
        self.skip = Some(version);
    }

    fn item(&self, i: usize) -> Option<&IdeItem> {
        let list = self.list.as_ref()?;
        list.items.get(*self.shown.get(i)?)
    }

    fn accept(&mut self, i: usize, caret: usize) -> Option<EditOp> {
        let from = self.list.as_ref()?.from;
        let it = self.item(i)?.clone();
        match &mut self.list {
            Some(list) if it.kind == iron_sheets_typst::FOLDER => {
                list.at = from + it.insert.len();
                self.shown.clear();
                self.sel = 0;
                self.moved = true;
            }
            _ => self.close(),
        }
        let stops: Vec<_> = it
            .stops
            .iter()
            .map(|r| from + r.start..from + r.end)
            .collect();
        let select = stops.first()?.clone();
        self.stops = TabStops::new(stops);
        Some(EditOp {
            range: from..caret.max(from),
            insert: it.insert,
            select,
        })
    }

    pub fn stop_key(&mut self, ui: &Ui, carets: usize) -> Option<Range<usize>> {
        if self.active() {
            return None;
        }
        let stops = self.stops.as_mut()?;
        let step = match stop_key(ui, stops.at_first(), carets)? {
            StopKey::Step { back } => Some(stops.step(back)),
            StopKey::Leave => None,
        };
        if step.as_ref().is_none_or(|s| s.1) {
            self.stops = None;
        }
        step.map(|s| s.0)
    }

    pub fn keys(&mut self, ui: &Ui, state: &AppState, ti: usize, manual: bool) -> Option<EditOp> {
        let tab = state.tabs.tabs.get(ti)?;
        let doc = state.docs.get(&tab.path)?;
        let caret = cursor_range(tab, doc);
        if manual && caret.is_empty() {
            self.dismissed = None;
            self.pending = Some((IdeAsk::Complete { explicit: true }, caret.start));
        }
        if !self.active() {
            return None;
        }
        let arrows = state.config.completion_arrow_keys;
        let (up, down, accept, esc) = ui.input_mut(|i| {
            let ctrl = |i: &mut egui::InputState, k| {
                i.consume_key(Modifiers::COMMAND, k) || i.consume_key(Modifiers::CTRL, k)
            };
            let up = ctrl(i, Key::P) || (arrows && i.consume_key(Modifiers::NONE, Key::ArrowUp));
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
        let n = self.shown.len();
        if (up || down) && n > 0 {
            self.sel =
                (self.sel as isize + if up { -1 } else { 1 }).rem_euclid(n as isize) as usize;
            self.moved = true;
        }
        if esc {
            self.dismissed = self.list.as_ref().map(|l| l.from);
            self.close();
            return None;
        }
        if accept {
            return self.accept(self.sel, caret.start);
        }
        None
    }

    pub fn after(
        &mut self,
        ui: &Ui,
        state: &mut AppState,
        ti: usize,
        out: &EditorFrame,
        focused: bool,
    ) -> Option<EditOp> {
        if state.ui.editor.passive {
            return None;
        }
        let tab = state.tabs.tabs.get(ti)?;
        let doc = state
            .docs
            .get(&tab.path)
            .filter(|d| d.kind == FileKind::Typst && !d.read_only);
        let Some(doc) = doc else {
            self.close();
            self.seen = None;
            return None;
        };
        if self.path.as_ref() != Some(&tab.path) {
            *self = TypstIde {
                path: Some(tab.path.clone()),
                ..TypstIde::default()
            };
        }
        let (tab_id, version) = (tab.id, doc.version);
        let caret = cursor_range(tab, doc);
        let prev = self.seen.replace((version, caret.start));
        let edited = prev.is_some_and(|p| p.0 != version);
        let moved = prev.is_some_and(|p| p.1 != caret.start);
        let typed = edited && prev.is_some_and(|p| caret.start > p.1) && self.skip != Some(version);
        if edited {
            self.tip = None;
        }
        let since = prev.filter(|_| edited && self.skip != Some(version));
        self.stops = self
            .stops
            .take_if(|s| since.is_none_or(|(v, _)| s.follow(doc, v)) && s.holds(caret.start));

        if let Some(reply) = state.typst.take_ide(tab_id) {
            self.waiting = false;
            match reply.answer {
                IdeAnswer::Complete { from, items }
                    if reply.version == version && reply.cursor == caret.start && focused =>
                {
                    self.list = Some(List {
                        from,
                        at: caret.start,
                        items,
                    });
                    self.sel = 0;
                    self.moved = true;
                    self.refilter(&doc.text, caret.start);
                }
                IdeAnswer::Tooltip { text, code } if reply.version == version => {
                    if let Some((word, ..)) =
                        self.hover.as_ref().filter(|h| h.0.contains(&reply.cursor))
                    {
                        self.tip = Some(Tip {
                            word: word.clone(),
                            version,
                            text,
                            code,
                        });
                    }
                }
                IdeAnswer::Definition(t)
                    if reply.version == version && state.tabs.active == Some(ti) =>
                {
                    go_to(ui.ctx(), state, ti, t);
                }
                IdeAnswer::Builtin(name) if reply.version == version => state.status.info(fill(
                    tr("{name} is part of Typst's standard library"),
                    &[("name", &name)],
                )),
                IdeAnswer::Nothing if matches!(reply.ask, IdeAsk::Definition) => {
                    state.status.info(tr("No definition found"));
                }
                _ => {}
            }
        }
        let tab = state.tabs.tabs.get(ti)?;
        let doc = state.docs.get(&tab.path)?;

        let pressed = self.rect.is_some_and(|r| {
            ui.input(|i| {
                (i.pointer.any_down() || i.pointer.any_released())
                    && i.pointer.latest_pos().is_some_and(|p| r.contains(p))
            })
        });
        if pressed {
            ui.memory_mut(|m| m.request_focus(out.response.id));
        }
        let focused = focused || pressed;
        if !focused || !caret.is_empty() {
            self.list = None;
            self.shown.clear();
        } else if let Some(list) = &self.list {
            if !keeps_open(&doc.text, list.from, list.at, caret.start) {
                self.list = None;
                self.shown.clear();
            } else if edited || moved {
                self.refilter(&doc.text, caret.start);
            }
        }
        if focused
            && typed
            && state.config.completion_on_type
            && self.list.is_none()
            && caret.is_empty()
        {
            let start =
                word_at(&doc.text, caret.start.saturating_sub(1)).map_or(caret.start, |w| w.start);
            if implicit(&doc.text, caret.start) && self.dismissed != Some(start) {
                self.pending = Some((IdeAsk::Complete { explicit: false }, caret.start));
            }
        }

        let (cmd, clicked, pointer, any_down) = ui.input(|i| {
            (
                i.modifiers.command,
                i.pointer.primary_clicked(),
                i.pointer.hover_pos(),
                i.pointer.any_down(),
            )
        });
        let over = pointer.filter(|p| {
            out.response.rect.contains(*p)
                && ui.clip_rect().contains(*p)
                && !out.embeds.iter().any(|r| r.contains(*p))
                && self.rect.is_none_or(|r| !r.contains(*p))
        });
        let byte = over.and_then(|p| out.at.byte_at(p, &doc.text));
        if cmd
            && clicked
            && let Some(b) = byte
            && super::link_at(&doc.text, b).is_none()
        {
            self.pending = Some((IdeAsk::Definition, b));
        }
        let word = byte
            .and_then(|b| word_at(&doc.text, b))
            .filter(|_| !any_down);
        if self
            .tip
            .as_ref()
            .is_some_and(|t| Some(&t.word) != word.as_ref() || t.version != version)
        {
            self.tip = None;
        }
        let now = ui.input(|i| i.time);
        match (&mut self.hover, word) {
            (Some((w, since, asked)), Some(nw)) if *w == nw => {
                if !*asked && self.pending.is_none() && !self.waiting && self.list.is_none() {
                    let wait = HOVER_SECS - (now - *since);
                    if wait <= 0.0 {
                        *asked = true;
                        self.pending = Some((IdeAsk::Tooltip, byte.unwrap_or(nw.start)));
                    } else {
                        ui.ctx()
                            .request_repaint_after(Duration::from_secs_f64(wait));
                    }
                }
            }
            (_, Some(nw)) => {
                self.hover = Some((nw, now, false));
                ui.ctx()
                    .request_repaint_after(Duration::from_secs_f64(HOVER_SECS));
            }
            (_, None) => self.hover = None,
        }

        if let Some((ask, at)) = self.pending {
            let since = doc.last_edit.elapsed();
            let now_ok = !matches!(ask, IdeAsk::Complete { explicit: false }) || since >= DEBOUNCE;
            if now_ok {
                self.pending = None;
                let stale = matches!(ask, IdeAsk::Complete { .. }) && at != caret.start;
                if !stale {
                    let root = state
                        .workspace
                        .root_of(&tab.path)
                        .and_then(|i| state.workspace.roots.get(i).cloned());
                    let path = (!state.docs.is_untitled(&tab.path)).then(|| tab.path.clone());
                    state.typst.ide(
                        tab_id,
                        IdeRequest {
                            doc: state.ui.typst_preview.doc_id(tab_id),
                            path,
                            root,
                            text: doc.text.clone(),
                            version,
                            cursor: at,
                            ask,
                        },
                    );
                    self.waiting = true;
                }
            } else {
                ui.ctx()
                    .request_repaint_after(DEBOUNCE.saturating_sub(since));
            }
        }

        if let (Some(tip), Some(p)) = (&self.tip, pointer) {
            egui::Area::new(Id::NULL.with("typst_tooltip"))
                .order(egui::Order::Tooltip)
                .fixed_pos(p + egui::vec2(12.0, 18.0))
                .constrain(true)
                .interactable(false)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_max_width(440.0);
                        let text = egui::RichText::new(&tip.text);
                        ui.label(if tip.code { text.monospace() } else { text });
                    });
                });
        }

        if (self.active() || self.stops.is_some()) && focused {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    out.response.id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        tab: true,
                        escape: true,
                    },
                );
            });
        }
        let caret_rect = out.cursor_rect?;
        if self.dismiss_if_clicked_outside(ui) {
            return None;
        }
        self.popup(ui, caret_rect, caret.start)
    }

    fn refilter(&mut self, text: &str, caret: usize) {
        let Some(list) = &self.list else {
            return;
        };
        let keep = self.item(self.sel).map(|it| it.label.clone());
        let prefix = text.get(list.from..caret).unwrap_or("");
        self.shown = filter(&list.items, prefix);
        self.sel = keep
            .and_then(|k| self.shown.iter().position(|&i| list.items[i].label == k))
            .unwrap_or(0);
        if self.shown.is_empty() {
            self.list = None;
        }
    }

    fn dismiss_if_clicked_outside(&mut self, ui: &Ui) -> bool {
        let Some(rect) = self.rect else {
            return false;
        };
        let out = ui.input(|i| {
            i.pointer.any_pressed() && i.pointer.latest_pos().is_some_and(|p| !rect.contains(p))
        });
        if out {
            self.dismissed = self.list.as_ref().map(|l| l.from);
            self.close();
        }
        out
    }

    fn popup(&mut self, ui: &Ui, caret: Rect, at: usize) -> Option<EditOp> {
        if !self.active() {
            self.rect = None;
            return None;
        }
        let mut clicked = None;
        let moved = std::mem::take(&mut self.moved);
        let sel = self.sel;
        let n = self.shown.len();
        let area =
            crate::editor::show_beside_caret(ui, Id::NULL.with("typst_complete"), caret, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(260.0);
                    ui.set_max_width(420.0);
                    let body = egui::TextStyle::Body.resolve(ui.style());
                    let glyph_font = egui::FontId::new(body.size, crate::theme::families().math);
                    let row_h = ui.text_style_height(&egui::TextStyle::Body)
                        + ui.spacing().button_padding.y * 2.0;
                    let room = ui.available_height();
                    let gap = 6.0 + 2.0 * ui.spacing().item_spacing.y;
                    let help = self
                        .item(sel)
                        .and_then(|it| it.detail.as_deref())
                        .map(|d| {
                            egui::WidgetText::from(egui::RichText::new(d).weak()).into_galley(
                                ui,
                                Some(egui::TextWrapMode::Wrap),
                                ui.available_width(),
                                egui::TextStyle::Body,
                            )
                        })
                        .filter(|g| g.size().y + gap + 2.0 * row_h <= room);
                    let below = help.as_ref().map_or(0.0, |g| g.size().y + gap);
                    egui::ScrollArea::vertical()
                        .max_height((room - below).min(240.0))
                        .auto_shrink([true, true])
                        .show_rows(ui, row_h, n, |ui, range| {
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                            let (txt, weak) =
                                (ui.visuals().text_color(), ui.visuals().weak_text_color());
                            for i in range.clone() {
                                let Some(it) = self.item(i) else {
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
                                job.append(
                                    it.kind,
                                    12.0,
                                    egui::TextFormat::simple(body.clone(), weak),
                                );
                                let r = ui.selectable_label(i == sel, job);
                                if i == sel {
                                    crate::theme::active_row(&r, ui.memory(egui::Memory::focused));
                                }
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
                    if let Some(help) = help {
                        ui.separator();
                        ui.label(help);
                    }
                });
            });
        let op = clicked.and_then(|i| self.accept(i, at));
        self.rect = op.is_none().then_some(area.response.rect);
        op
    }
}

fn go_to(ctx: &egui::Context, state: &mut AppState, ti: usize, target: SourceTarget) {
    match target {
        SourceTarget::Main { line, column } => {
            let Some(tab) = state.tabs.tabs.get_mut(ti) else {
                return;
            };
            if let Some(doc) = state.docs.get(&tab.path) {
                let off = crate::preview::typst::line_col_to_byte(&doc.text, line, column);
                tab.pending_cursor = Some(off..off);
                crate::editor::flash_line(ctx, &tab.path, line);
            }
        }
        SourceTarget::File { path, line, column } if state.workspace.root_of(&path).is_some() => {
            crate::editor::flash_line(ctx, &path, line);
            state.commands.push(Command::OpenHit {
                path,
                new_tab: true,
                line,
                col: column,
                text: String::new(),
            });
        }
        SourceTarget::File { path, .. } => state.status.info(fill(
            tr("{path} is outside the workspace"),
            &[("path", &path.display().to_string())],
        )),
        SourceTarget::Outside(name) => state
            .status
            .info(fill(tr("Defined in {name}"), &[("name", &name)])),
        SourceTarget::Nothing => state.status.info(tr("No definition found")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(label: &str) -> IdeItem {
        IdeItem {
            label: label.into(),
            insert: label.into(),
            stops: std::iter::once(label.len()..label.len()).collect(),
            detail: None,
            kind: "fn",
            glyph: None,
        }
    }

    #[test]
    fn words_and_filtering() {
        let t = "#image(\"a\") ü-b_c";
        assert_eq!(word_at(t, 3), Some(1..6));
        assert_eq!(word_at(t, 0), None);
        assert_eq!(word_at(t, t.len() - 1), Some(12..t.len()));
        let items = [item("image"), item("int"), item("Image"), item("strike")];
        assert_eq!(filter(&items, "im"), vec![0, 2]);
        assert_eq!(filter(&items, ""), vec![0, 1, 2, 3]);
        assert_eq!(filter(&items, "sk").first(), Some(&3), "fuzzy after prefix");
        let items = ["Alpha", "terms", "text", "alpha.alt", "alpha"].map(item);
        assert_eq!(filter(&items, "te"), vec![2, 1], "the shorter one first");
        assert_eq!(filter(&items, "al"), vec![4, 3, 0], "as it was typed first");
        let items = ["\"a/", "\"a/x.png\"", "\"b/a/x.png\""].map(item);
        assert_eq!(filter(&items, "\"a/"), vec![1], "only what is inside");
        assert_eq!(filter(&items, "\"a/x"), vec![1]);
    }

    #[test]
    fn implicit_requests_need_two_letters_or_a_hash_or_dot() {
        let ask = |t: &str| implicit(t, t.len());
        assert!(!ask("$ a + b"), "one letter waits");
        assert!(ask("$ a + be"));
        assert!(ask("#"));
        assert!(ask("#i"));
        assert!(ask("x."));
        assert!(ask("emoji.f"));
        assert!(ask("#image(\"img/"));
        assert!(!ask("a/"));
        assert!(!ask("a "));
        assert!(!ask(""));
    }

    #[test]
    fn the_list_stays_open_until_whitespace_is_typed() {
        let t = "#import \"lib.typ\": x";
        let from = t.find('"').unwrap_or(0);
        let at = from + 1;
        assert!(keeps_open(t, from, at, from + 4), "inside a path string");
        let t = "see @fig:a";
        assert!(keeps_open(t, 5, 6, t.len()), "labels with a colon");
        let t = "#ima ge";
        assert!(!keeps_open(t, 1, 4, t.len()), "a space ends it");
        assert!(!keeps_open(t, 3, 4, 2), "caret before the start");
        assert!(keeps_open(t, 1, 4, 3), "backspace inside the word");
    }
}
