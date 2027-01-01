use super::{EditorFrame, cursor_range};
use crate::preview::markdown::D2Files as _;
use crate::state::AppState;
use egui::{Color32, Id, Key, Modifiers, Rect, Ui};
use iron_sheets_app_core::d2::{self, Item, Opener, Problem};
use iron_sheets_core::FileKind;
use iron_sheets_core::index::Index;
use iron_sheets_md::edit::EditOp;
use parking_lot::RwLock;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

const TYPING: Duration = Duration::from_millis(30);
const RESTING: Duration = Duration::from_millis(300);
const SHOWN: usize = 200;
const LOOK_BACK: usize = 64 << 10;

struct Ask {
    path: PathBuf,
    kind: FileKind,
    version: u64,
    text: String,
    caret: Option<usize>,
    index: Arc<RwLock<Index>>,
    ctx: egui::Context,
}

enum Answer {
    Problems(Vec<Problem>),
    Items {
        from: usize,
        caret: usize,
        items: Vec<Item>,
    },
    Nothing,
}

struct Reply {
    path: PathBuf,
    version: u64,
    answer: Answer,
}

struct Worker {
    ask: Sender<Ask>,
    replies: Receiver<Reply>,
}

struct List {
    from: usize,
    items: Vec<Item>,
}

#[derive(Default)]
pub struct D2Ide {
    worker: OnceLock<Option<Worker>>,
    path: Option<PathBuf>,
    seen: Option<(u64, usize)>,
    skip: Option<u64>,
    pending: Option<usize>,
    checked: Option<u64>,
    problems: Option<(u64, Vec<Problem>)>,
    list: Option<List>,
    shown: Vec<usize>,
    sel: usize,
    moved: bool,
    chosen: bool,
    asked: bool,
    dismissed: Option<usize>,
    rect: Option<Rect>,
}

fn opener(index: &Arc<RwLock<Index>>, note: &Path) -> Opener {
    let files = crate::preview::markdown::note_files(note, index, Default::default());
    Arc::new(move |name| files.import(name))
}

fn files(index: &Arc<RwLock<Index>>, note: &Path) -> Vec<String> {
    let dir = note.parent().unwrap_or(Path::new(""));
    let index = index.read();
    let mut out: Vec<String> = index
        .files()
        .filter(|f| f.path != note && FileKind::from_path(f.path) == FileKind::D2)
        .filter_map(|f| iron_sheets_core::relink::rel_path(dir, f.path))
        .map(|p| p.strip_suffix(".d2").map(str::to_string).unwrap_or(p))
        .collect();
    out.sort();
    out
}

type Checked = Vec<(String, Vec<Problem>)>;

fn answer(a: &Ask, checked: &mut Checked) -> Answer {
    let Some(caret) = a.caret else {
        let sources = match a.kind {
            FileKind::D2 => vec![d2::Source::whole(&a.text)],
            _ => d2::fences(&a.text),
        };
        let mut out = Vec::new();
        let mut before = std::mem::take(checked);
        for s in sources.iter().filter(|s| s.text.len() <= d2::MAX_BYTES) {
            let same = before.iter().position(|b| b.0 == s.text);
            let found = match same.filter(|_| !s.text.contains('@')) {
                Some(i) => before.swap_remove(i).1,
                None => d2::check(&s.text, opener(&a.index, &a.path)),
            };
            checked.push((s.text.clone(), found.clone()));
            for mut p in found {
                p.span = s.in_note(p.span.start)..s.in_note(p.span.end);
                out.push(p);
            }
        }
        return Answer::Problems(out);
    };
    let Some(s) = d2::source_at(&a.text, a.kind, caret) else {
        return Answer::Nothing;
    };
    match d2::complete(&s.text, s.from_note(caret), &files(&a.index, &a.path)) {
        Some((from, items)) => Answer::Items {
            from: s.in_note(from),
            caret,
            items,
        },
        None => Answer::Nothing,
    }
}

impl Worker {
    fn start() -> Option<Self> {
        let (ask, asks) = channel::<Ask>();
        let (reply, replies) = channel();
        std::thread::Builder::new()
            .name("d2-ide".into())
            .stack_size(d2::STACK)
            .spawn(move || {
                let mut checked = Checked::new();
                while let Ok(mut a) = asks.recv() {
                    let mut check = None;
                    for b in asks.try_iter() {
                        if a.caret.is_none() && b.caret.is_some() {
                            check = Some(a);
                        }
                        a = b;
                    }
                    for a in std::iter::once(a).chain(check) {
                        let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            answer(&a, &mut checked)
                        }));
                        let r = Reply {
                            answer: found.unwrap_or(Answer::Nothing),
                            path: a.path,
                            version: a.version,
                        };
                        if reply.send(r).is_err() {
                            return;
                        }
                        a.ctx.request_repaint();
                    }
                }
            })
            .ok()?;
        Some(Worker { ask, replies })
    }
}

fn in_d2(text: &str, kind: FileKind, caret: usize) -> bool {
    if kind == FileKind::D2 {
        return true;
    }
    let from = super::super::floor_boundary(text, caret.saturating_sub(LOOK_BACK));
    let head = text.get(from..caret).unwrap_or_default();
    let line = head.rfind('\n').map_or(0, |i| i + 1);
    head[..line]
        .lines()
        .rev()
        .find_map(iron_sheets_md::highlight::fence_info)
        .is_some_and(|(_, info)| {
            let lang = info.split_whitespace().next().unwrap_or_default();
            lang.eq_ignore_ascii_case("d2")
        })
}

fn has_d2(text: &str, kind: FileKind) -> bool {
    kind == FileKind::D2
        || text.match_indices(['d', 'D']).any(|(i, _)| {
            let two = text.as_bytes().get(i + 1) == Some(&b'2');
            two && text[..i]
                .trim_end_matches([' ', '\t'])
                .ends_with(['`', '~'])
        })
}

fn word_start(text: &str, caret: usize) -> usize {
    let head = text.get(..caret).unwrap_or_default();
    let part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '/' | '"');
    head.len()
        - head
            .chars()
            .rev()
            .take_while(|c| part(*c))
            .map(char::len_utf8)
            .sum::<usize>()
}

fn implicit(text: &str, caret: usize) -> bool {
    let start = word_start(text, caret);
    let before = text[..start].chars().next_back();
    let value = text[..start].trim_end_matches(' ').ends_with(':');
    text[start..caret].chars().count() >= 2 || matches!(before, Some('.' | '@')) || value
}

impl D2Ide {
    pub fn active(&self) -> bool {
        self.list.is_some() && !self.shown.is_empty()
    }

    fn close(&mut self) {
        self.list = None;
        self.shown.clear();
        self.rect = None;
        self.asked = false;
    }

    pub fn applied(&mut self, version: u64) {
        self.skip = Some(version);
    }

    pub fn problems(&self, version: u64) -> &[Problem] {
        match &self.problems {
            Some((v, p)) if *v == version => p,
            _ => &[],
        }
    }

    fn continues(&self, text: &str, caret: usize) -> bool {
        let entry = self.list.as_ref().and_then(|l| {
            let typed = text.get(l.from..caret)?.to_lowercase();
            let label = &l.items.get(*self.shown.get(self.sel)?)?.label;
            let label = label.to_lowercase();
            Some(label != typed && label.starts_with(&typed))
        });
        entry.unwrap_or_default()
    }

    fn accept(&mut self, i: usize, caret: usize) -> Option<EditOp> {
        let list = self.list.as_ref()?;
        let insert = list.items.get(*self.shown.get(i)?)?.insert.clone();
        let from = list.from;
        self.close();
        let end = from + insert.len();
        Some(EditOp {
            range: from..caret.max(from),
            insert,
            select: end..end,
        })
    }

    pub fn wants(state: &AppState, ti: usize) -> bool {
        let Some(tab) = state.tabs.tabs.get(ti) else {
            return false;
        };
        state.config.render_d2
            && state.docs.get(&tab.path).is_some_and(|d| {
                matches!(d.kind, FileKind::D2 | FileKind::Markdown)
                    && in_d2(&d.text, d.kind, cursor_range(tab, d).start)
            })
    }

    pub fn keys(&mut self, ui: &Ui, state: &AppState, ti: usize, manual: bool) -> Option<EditOp> {
        let tab = state.tabs.tabs.get(ti)?;
        let doc = state.docs.get(&tab.path)?;
        let caret = cursor_range(tab, doc);
        if manual && caret.is_empty() {
            self.dismissed = None;
            self.pending = Some(caret.start);
            self.asked = true;
        }
        if !self.active() {
            return None;
        }
        let arrows = state.config.completion_arrow_keys;
        let enter = self.chosen || self.continues(&doc.text, caret.start);
        let (up, down, accept, esc) = ui.input_mut(|i| {
            let ctrl = |i: &mut egui::InputState, k| {
                i.consume_key(Modifiers::COMMAND, k) || i.consume_key(Modifiers::CTRL, k)
            };
            let up = ctrl(i, Key::P) || (arrows && i.consume_key(Modifiers::NONE, Key::ArrowUp));
            let down =
                ctrl(i, Key::N) || (arrows && i.consume_key(Modifiers::NONE, Key::ArrowDown));
            let accept = i.modifiers.is_none()
                && (i.consume_key(Modifiers::NONE, Key::Tab)
                    || (enter && i.consume_key(Modifiers::NONE, Key::Enter)));
            (
                up,
                down,
                accept,
                i.consume_key(Modifiers::NONE, Key::Escape),
            )
        });
        let n = self.shown.len();
        if up || down {
            self.sel = (self.sel + if up { n - 1 } else { 1 }) % n;
            (self.moved, self.chosen) = (true, true);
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

    fn ask(&self, ui: &Ui, state: &AppState, ti: usize, caret: Option<usize>) {
        let Some(tab) = state.tabs.tabs.get(ti) else {
            return;
        };
        let (Some(doc), Some(w)) = (
            state.docs.get(&tab.path),
            self.worker.get_or_init(Worker::start),
        ) else {
            return;
        };
        let _ = w.ask.send(Ask {
            path: tab.path.clone(),
            kind: doc.kind,
            version: doc.version,
            text: doc.text.clone(),
            caret,
            index: state.indexer.index(),
            ctx: ui.ctx().clone(),
        });
    }

    fn take(&mut self, text: &str, version: u64, caret: usize, focused: bool) {
        let Some(Some(w)) = self.worker.get() else {
            return;
        };
        let replies: Vec<Reply> = w.replies.try_iter().collect();
        for r in replies {
            if self.path.as_ref() != Some(&r.path) || r.version != version {
                continue;
            }
            match r.answer {
                Answer::Problems(p) => self.problems = Some((version, p)),
                Answer::Items {
                    from,
                    caret: at,
                    items,
                } if at == caret && focused => {
                    self.list = Some(List { from, items });
                    self.sel = 0;
                    self.moved = true;
                    self.refilter(text, caret);
                }
                _ => {}
            }
        }
    }

    pub fn after(
        &mut self,
        ui: &Ui,
        state: &mut AppState,
        ti: usize,
        out: &EditorFrame,
        paint: &mut dyn FnMut(Range<usize>, Color32),
        focused: bool,
    ) -> Option<EditOp> {
        if state.ui.editor.passive {
            return None;
        }
        let tab = state.tabs.tabs.get(ti)?;
        let doc = state
            .docs
            .get(&tab.path)
            .filter(|d| matches!(d.kind, FileKind::D2 | FileKind::Markdown) && !d.read_only);
        let Some(doc) = doc.filter(|_| state.config.render_d2) else {
            self.close();
            self.seen = None;
            return None;
        };
        if self.path.as_ref() != Some(&tab.path) {
            *self = D2Ide {
                path: Some(tab.path.clone()),
                worker: std::mem::take(&mut self.worker),
                ..D2Ide::default()
            };
        }
        let version = doc.version;
        let caret = cursor_range(tab, doc);
        let prev = self.seen.replace((version, caret.start));
        let edited = prev.is_some_and(|p| p.0 != version);
        let moved = prev.is_some_and(|p| p.1 != caret.start);
        let typed = edited && prev.is_some_and(|p| caret.start > p.1) && self.skip != Some(version);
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
        self.take(&doc.text, version, caret.start, focused);
        if !focused || !caret.is_empty() {
            self.close();
        } else if let Some(list) = &self.list
            && (edited || moved)
        {
            if caret.start < list.from || word_start(&doc.text, caret.start) > list.from {
                self.close();
            } else {
                self.refilter(&doc.text, caret.start);
            }
        }
        if focused
            && typed
            && state.config.completion_on_type
            && self.list.is_none()
            && caret.is_empty()
            && in_d2(&doc.text, doc.kind, caret.start)
            && implicit(&doc.text, caret.start)
            && self.dismissed != Some(word_start(&doc.text, caret.start))
        {
            self.pending = Some(caret.start);
            self.asked = false;
        }
        let since = doc.last_edit.elapsed();
        if let Some(at) = self.pending {
            if at != caret.start {
                self.pending = None;
            } else if since >= TYPING {
                self.pending = None;
                self.ask(ui, state, ti, Some(at));
            } else {
                ui.ctx().request_repaint_after(TYPING.saturating_sub(since));
            }
        }
        let doc = state.docs.get(&state.tabs.tabs.get(ti)?.path)?;
        if self.checked != Some(version) {
            if version > 0 && since < RESTING {
                ui.ctx()
                    .request_repaint_after(RESTING.saturating_sub(since));
            } else {
                self.checked = Some(version);
                if has_d2(&doc.text, doc.kind) {
                    self.ask(ui, state, ti, None);
                }
            }
        }
        let doc = state.docs.get(&state.tabs.tabs.get(ti)?.path)?;
        self.mark(ui, &doc.text, version, out, paint);
        if self.active() {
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
        if let Some(r) = self.rect
            && ui.input(|i| {
                i.pointer.any_pressed() && i.pointer.latest_pos().is_some_and(|p| !r.contains(p))
            })
        {
            self.dismissed = self.list.as_ref().map(|l| l.from);
            self.close();
        }
        self.popup(ui, out.cursor_rect?, caret.start)
    }

    fn mark(
        &self,
        ui: &Ui,
        text: &str,
        version: u64,
        out: &EditorFrame,
        paint: &mut dyn FnMut(Range<usize>, Color32),
    ) {
        let list = self.problems(version);
        if list.is_empty() {
            return;
        }
        let at = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|p| out.response.rect.contains(*p) && ui.clip_rect().contains(*p))
            .and_then(|p| out.at.byte_at(p, text));
        let mut hover = None;
        for p in list {
            let span = shown_span(text, &p.span);
            let v = ui.visuals();
            let color = if p.warning {
                v.warn_fg_color
            } else {
                v.error_fg_color
            };
            if at.is_some_and(|b| span.contains(&b)) {
                hover.get_or_insert((p, color));
            }
            paint(span, color.gamma_multiply(0.25));
        }
        if let (Some((p, color)), Some(pos)) = (hover, ui.input(|i| i.pointer.hover_pos())) {
            egui::Area::new(Id::NULL.with("d2_problem"))
                .order(egui::Order::Tooltip)
                .fixed_pos(pos + egui::vec2(12.0, 18.0))
                .constrain(true)
                .interactable(false)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_max_width(440.0);
                        ui.colored_label(color, &p.message);
                    });
                });
        }
    }

    fn refilter(&mut self, text: &str, caret: usize) {
        let Some(list) = &self.list else {
            return;
        };
        let typed = text.get(list.from..caret).unwrap_or("").to_lowercase();
        let low: Vec<String> = list.items.iter().map(|i| i.label.to_lowercase()).collect();
        let mut out: Vec<usize> = (0..low.len())
            .filter(|&i| low[i].starts_with(&typed))
            .collect();
        out.extend(
            (0..low.len()).filter(|&i| !low[i].starts_with(&typed) && low[i].contains(&typed)),
        );
        out.truncate(SHOWN);
        let done = !self.asked && low.contains(&typed);
        self.shown = out;
        self.sel = 0;
        (self.moved, self.chosen) = (true, false);
        if self.shown.is_empty() || done {
            self.close();
        }
    }

    fn popup(&mut self, ui: &Ui, caret: Rect, at: usize) -> Option<EditOp> {
        if !self.active() {
            self.rect = None;
            return None;
        }
        let moved = std::mem::take(&mut self.moved);
        let mut clicked = None;
        let (list, sel) = (self.list.as_ref()?, self.sel);
        let area =
            crate::editor::show_beside_caret(ui, Id::NULL.with("d2_complete"), caret, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(220.0);
                    ui.set_max_width(420.0);
                    let body = egui::TextStyle::Body.resolve(ui.style());
                    let row = ui.text_style_height(&egui::TextStyle::Body)
                        + ui.spacing().button_padding.y * 2.0;
                    let stride = row + ui.spacing().item_spacing.y;
                    let mut area = egui::ScrollArea::vertical().max_height(240.0);
                    if moved {
                        area = area.vertical_scroll_offset((sel as f32 * stride - 120.0).max(0.0));
                    }
                    area.show_rows(ui, row, self.shown.len(), |ui, range| {
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                        let v = ui.visuals();
                        let (text, weak) = (v.text_color(), v.weak_text_color());
                        for i in range {
                            let Some(it) = self.shown.get(i).and_then(|&n| list.items.get(n))
                            else {
                                continue;
                            };
                            let mut job = egui::text::LayoutJob::default();
                            let font = |c| egui::TextFormat::simple(body.clone(), c);
                            job.append(&it.label, 0.0, font(text));
                            if !it.detail.is_empty() {
                                job.append(&it.detail, 12.0, font(weak));
                            }
                            let r = ui.selectable_label(i == sel, job);
                            if i == sel {
                                crate::theme::active_row(&r, ui.memory(egui::Memory::focused));
                            }
                            if r.clicked() {
                                clicked = Some(i);
                            }
                        }
                    });
                });
            });
        let op = clicked.and_then(|i| self.accept(i, at));
        self.rect = op.is_none().then_some(area.response.rect);
        op
    }
}

fn shown_span(text: &str, r: &Range<usize>) -> Range<usize> {
    let start = super::super::floor_boundary(text, r.start.min(text.len()));
    let end = super::super::floor_boundary(text, r.end.min(text.len()));
    let line = text[start..].find('\n').map_or(text.len(), |i| start + i);
    let end = start + text[start..end.min(line).max(start)].trim_end().len();
    if end > start {
        return start..end;
    }
    match text[start..].chars().next().filter(|c| *c != '\n') {
        Some(c) => start..start + c.len_utf8(),
        None => {
            let c = text[..start].chars().next_back().filter(|c| *c != '\n');
            start - c.map_or(0, char::len_utf8)..start
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_caret_in_a_d2_fence_is_found_without_a_full_scan() {
        let note = "x\n```d2\na -> b\n```\ny\n```rust\nz\n```\n";
        let at = |w: &str| note.find(w).unwrap();
        assert!(in_d2(note, FileKind::Markdown, at("b")));
        for w in ["x", "y", "z", "d2"] {
            assert!(!in_d2(note, FileKind::Markdown, at(w)), "{w}");
        }
        assert!(in_d2("é", FileKind::D2, 0));
        for (text, want) in [
            ("x\n```d2\na", true),
            ("``` d2\na", true),
            ("~~~D2\na", true),
            ("d2 and ```rust", false),
            ("`d", false),
        ] {
            assert_eq!(has_d2(text, FileKind::Markdown), want, "{text}");
        }
    }

    #[test]
    fn lists_open_after_two_letters_or_where_something_must_follow() {
        for (t, want) in [
            ("a", false),
            ("ab", true),
            ("a.", true),
            ("a: ", true),
            ("@", true),
            ("a -> ", false),
        ] {
            assert_eq!(implicit(t, t.len()), want, "{t}");
        }
    }

    #[test]
    fn a_mark_covers_something_to_see() {
        let t = "ab {\n é";
        assert_eq!(shown_span(t, &(0..7)), 0..4);
        assert_eq!(shown_span(t, &(3..3)), 3..4);
        assert_eq!(shown_span(t, &(4..4)), 3..4);
        assert_eq!(shown_span(t, &(t.len()..t.len())), 6..8);
        assert_eq!(shown_span("", &(0..0)), 0..0);
    }
}
