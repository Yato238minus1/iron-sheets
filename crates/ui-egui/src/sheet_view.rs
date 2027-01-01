use crate::state::AppState;
use crossbeam_channel::TryRecvError;
use egui::{Align2, Color32, Event, Key, Pos2, Rect, Sense, Ui, pos2, vec2};
use iron_sheets_app_core::command::Command;
use iron_sheets_app_core::docs::{DocStore, office_error};
use iron_sheets_app_core::i18n::{tr, trn};
use iron_sheets_app_core::state::Status;
use iron_sheets_app_core::tabs::Tabs;
use iron_sheets_core::office::Stop;
use iron_sheets_core::office::sheet::{self, Book, Sheet};
use rustc_hash::FxHashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const PAD: f32 = 6.0;
const MAX_CHARS: usize = 200;

type Loaded = Result<Book, String>;

struct Load {
    rx: crossbeam_channel::Receiver<Loaded>,
    stop: Stop,
}

impl Drop for Load {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

struct File {
    mtime: Option<SystemTime>,
    load: Option<Load>,
    book: Option<Book>,
}

#[derive(Default)]
struct View {
    sheet: usize,
    anchor: (usize, usize),
    cursor: (usize, usize),
    reveal: bool,
    edges: (usize, f32, Option<SystemTime>, Vec<f32>),
}

#[derive(Default)]
pub struct Sheets {
    files: FxHashMap<PathBuf, File>,
    views: FxHashMap<u64, View>,
}

pub fn column_name(mut col: usize) -> String {
    let mut out = Vec::new();
    loop {
        out.push(b'A' + (col % 26) as u8);
        if col < 26 {
            break;
        }
        col = col / 26 - 1;
    }
    out.iter().rev().map(|b| char::from(*b)).collect()
}

fn load(ctx: &egui::Context, path: &Path) -> Load {
    let (tx, rx) = crossbeam_channel::bounded(1);
    let stop = Stop::default();
    let end = stop.clone();
    let failed = tx.clone();
    let (path, ctx) = (path.to_path_buf(), ctx.clone());
    let spawned = std::thread::Builder::new()
        .name("iron-sheets-table".into())
        .spawn(move || {
            let _ = tx.send(sheet::load(&path, &end).map_err(|e| office_error(&e)));
            crate::platform_egui::wake_root(&ctx);
        });
    if let Err(e) = spawned {
        let _ = failed.send(Err(e.to_string()));
    }
    Load { rx, stop }
}

impl View {
    fn selection(&self) -> (Range<usize>, Range<usize>) {
        let span = |a: usize, b: usize| a.min(b)..a.max(b) + 1;
        (
            span(self.anchor.0, self.cursor.0),
            span(self.anchor.1, self.cursor.1),
        )
    }

    fn go(&mut self, to: (usize, usize), extend: bool) {
        self.cursor = to;
        if !extend {
            self.anchor = to;
        }
        self.reveal = true;
    }

    fn keys(&mut self, ui: &Ui, s: &Sheet, page: usize) {
        let (last_r, last_c) = (s.rows.saturating_sub(1), s.cols().saturating_sub(1));
        let events = ui.input(|i| i.filtered_events(&filter()));
        for e in events {
            let Event::Key {
                key,
                pressed: true,
                modifiers: m,
                ..
            } = e
            else {
                continue;
            };
            let (r, c) = self.cursor;
            let to = match key {
                Key::A if m.command => {
                    self.anchor = (0, 0);
                    self.cursor = (last_r, last_c);
                    continue;
                }
                Key::ArrowUp if m.command => (0, c),
                Key::ArrowDown if m.command => (last_r, c),
                Key::ArrowUp => (r.saturating_sub(1), c),
                Key::ArrowDown => (r + 1, c),
                Key::ArrowLeft => (r, c.saturating_sub(1)),
                Key::ArrowRight => (r, c + 1),
                Key::PageUp => (r.saturating_sub(page), c),
                Key::PageDown => (r + page, c),
                Key::Home if m.command => (0, 0),
                Key::End if m.command => (last_r, last_c),
                Key::Home => (r, 0),
                Key::End => (r, last_c),
                _ => continue,
            };
            self.go((to.0.min(last_r), to.1.min(last_c)), m.shift);
        }
    }
}

fn filter() -> egui::EventFilter {
    egui::EventFilter {
        horizontal_arrows: true,
        vertical_arrows: true,
        ..Default::default()
    }
}

impl Sheets {
    pub fn summary(&self, path: &Path) -> Option<String> {
        let book = self.files.get(path)?.book.as_ref()?;
        let ext = path.extension()?.to_string_lossy().to_uppercase();
        let n = book.sheets.len();
        Some(format!("{ext} · {}", trn("{n} sheet", "{n} sheets", n)))
    }

    pub fn in_flight(&self) -> usize {
        self.files.values().filter(|f| f.load.is_some()).count()
    }

    pub fn poll(&mut self, docs: &DocStore, tabs: &mut Tabs, status: &mut Status) {
        self.files.retain(|p, _| docs.get(p).is_some());
        self.views
            .retain(|id, _| tabs.tabs.iter().any(|t| t.id == *id));
        let views = &mut self.views;
        self.files.retain(|path, file| {
            let done = match file.load.as_ref().map(|l| l.rx.try_recv()) {
                Some(Ok(done)) => done,
                Some(Err(TryRecvError::Disconnected)) => Err(tr("the worker stopped").into()),
                Some(Err(TryRecvError::Empty)) | None => return true,
            };
            file.load = None;
            match done {
                Ok(book) => {
                    file.book = Some(book);
                    for v in views.values_mut() {
                        v.edges = Default::default();
                    }
                }
                Err(e) if file.book.is_some() => status.error(e),
                Err(e) => {
                    for t in tabs.tabs.iter_mut().filter(|t| t.path == *path) {
                        t.load_error = Some(e.clone());
                    }
                    return false;
                }
            }
            true
        });
    }

    pub fn show(&mut self, ui: &mut Ui, state: &mut AppState, tab_index: usize) {
        let Some(tab) = state.tabs.tabs.get(tab_index) else {
            return;
        };
        let (path, id) = (tab.path.clone(), tab.id);
        let mtime = state.docs.get(&path).and_then(|d| d.disk_mtime);
        let file = self.files.entry(path.clone()).or_insert_with(|| File {
            mtime,
            load: Some(load(ui.ctx(), &path)),
            book: None,
        });
        if file.mtime != mtime {
            file.mtime = mtime;
            file.load = Some(load(ui.ctx(), &path));
        }
        let Some(book) = &file.book else {
            let area = ui.available_rect_before_wrap();
            let pulse = ui.style().animation_time > 0.0
                && state.config.animations_on(state.system_animations);
            let color = crate::skeleton::fill(ui, pulse);
            crate::skeleton::text_rows(
                ui,
                area,
                area.left() + 16.0,
                area.width() * 0.8,
                16.0,
                color,
            );
            return;
        };
        let view = self.views.entry(id).or_default();
        let mut external = false;
        view.sheet = view.sheet.min(book.sheets.len().saturating_sub(1));
        ui.push_id(id, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal(|ui| {
                external = ui.button(tr("Open in default app")).clicked();
                if book.cut {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        tr("Too many cells: the rest is not shown"),
                    );
                }
                if let Some(s) = book.sheets.get(view.sheet) {
                    let (r, c) = view.cursor;
                    let text = s.row(r).find(|x| x.col == c).map_or("", |x| x.text);
                    let text: String = text.chars().take(1000).collect();
                    ui.weak(format!("{}{}", column_name(c), r + 1));
                    ui.add(egui::Label::new(text.replace(['\n', '\r'], " ")).truncate());
                }
            });
            let bar = ui.spacing().interact_size.y + 14.0;
            let tabs = book.sheets.len() > 1;
            let h = ui.available_height() - if tabs { bar } else { 0.0 };
            match book.sheets.get(view.sheet).filter(|s| s.rows > 0) {
                Some(s) => {
                    let size = vec2(ui.available_width(), h);
                    ui.push_id(view.sheet, |ui| {
                        ui.allocate_ui(size, |ui| grid(ui, s, view, mtime, &mut state.status));
                    });
                }
                None => {
                    ui.allocate_ui(vec2(ui.available_width(), h), |ui| {
                        ui.centered_and_justified(|ui| ui.weak(tr("This sheet is empty")));
                    });
                }
            }
            if tabs {
                egui::ScrollArea::horizontal()
                    .id_salt("tabs")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for (i, s) in book.sheets.iter().enumerate() {
                                let r = ui.selectable_label(i == view.sheet, &s.name);
                                if r.clicked() && i != view.sheet {
                                    *view = View {
                                        sheet: i,
                                        ..Default::default()
                                    };
                                }
                            }
                        });
                    });
            }
        });
        if external {
            state.commands.push(Command::OpenExternal(path));
        }
    }
}

fn grid(ui: &mut Ui, s: &Sheet, view: &mut View, mtime: Option<SystemTime>, status: &mut Status) {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let row_h = (ui.fonts_mut(|f| f.row_height(&font)) + 6.0).round();
    let char_w = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
    if (view.edges.0, view.edges.1, view.edges.2) != (view.sheet, char_w, mtime)
        || view.edges.3.len() != s.cols() + 1
    {
        let mut x = 0.0;
        let mut edges = vec![0.0];
        edges.extend(s.widths.iter().map(|w| {
            x += (f32::from(*w) * char_w + 2.0 * PAD)
                .clamp(48.0, 400.0)
                .round();
            x
        }));
        view.edges = (view.sheet, char_w, mtime, edges);
    }
    let last = (s.rows - 1, s.cols() - 1);
    view.cursor = (view.cursor.0.min(last.0), view.cursor.1.min(last.1));
    view.anchor = (view.anchor.0.min(last.0), view.anchor.1.min(last.1));
    let area = ui.available_rect_before_wrap();
    let gutter = (s.rows.to_string().len() as f32 * char_w + 2.0 * PAD).round();
    let body = Rect::from_min_max(area.min + vec2(gutter, row_h), area.max);
    let id = ui.scope_id().with("grid");
    let focused = ui.memory(|m| m.has_focus(id));
    if focused {
        ui.memory_mut(|m| m.set_focus_lock_filter(id, filter()));
        view.keys(ui, s, ((body.height() / row_h) as usize).max(2) - 1);
        if ui.input(|i| i.events.contains(&Event::Copy)) {
            let (rows, cols) = view.selection();
            match s.tsv(rows, cols) {
                Some(text) => ui.ctx().copy_text(text),
                None => status.error(tr("The selection is too large to copy")),
            }
        }
    }
    let edges = &view.edges.3;
    let total = vec2(edges[s.cols()], s.rows as f32 * row_h);
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(body));
    let out = egui::ScrollArea::both()
        .auto_shrink(false)
        .show_viewport(&mut inner, |ui, port| {
            ui.set_min_size(total);
            let (r, c) = view.cursor;
            if std::mem::take(&mut view.reveal) {
                let min = ui.min_rect().min;
                let cell = Rect::from_min_max(
                    min + vec2(edges[c], r as f32 * row_h),
                    min + vec2(edges[c + 1], (r + 1) as f32 * row_h),
                );
                ui.scroll_to_rect_animation(cell, None, egui::style::ScrollAnimation::none());
            }
            let clip = ui.clip_rect();
            let resp = ui.interact(clip, id, Sense::click_and_drag());
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Grid, true, tr("Spreadsheet"))
            });
            (port, resp)
        });
    let (port, resp) = out.inner;
    let origin = body.min - port.min.to_vec2();
    let row_at = |y: f32| (((y - origin.y) / row_h).max(0.0) as usize).min(last.0);
    let col_at = |x: f32| {
        let at = edges.partition_point(|e| *e <= x - origin.x);
        at.saturating_sub(1).min(last.1)
    };
    let shift = ui.input(|i| i.modifiers.shift);
    if let Some(p) = resp.interact_pointer_pos() {
        if resp.is_pointer_button_down_on() || resp.clicked() {
            resp.request_focus();
            let start = ui.input(|i| i.pointer.primary_pressed());
            view.cursor = (row_at(p.y), col_at(p.x));
            view.reveal = !body.contains(p);
            if start && !shift {
                view.anchor = view.cursor;
            }
        }
    }
    let head = Rect::from_min_max(pos2(body.left(), area.top()), body.right_top());
    let side = Rect::from_min_max(pos2(area.left(), body.top()), body.left_bottom());
    for (rect, name) in [(head, "head"), (side, "side")] {
        let r = ui.interact(rect, id.with(name), Sense::click());
        if let Some(p) = r.interact_pointer_pos().filter(|_| r.clicked()) {
            resp.request_focus();
            let by_col = name == "head";
            let (row, col) = (row_at(p.y), col_at(p.x));
            view.cursor = if by_col { (last.0, col) } else { (row, last.1) };
            if !shift {
                view.anchor = if by_col { (0, col) } else { (row, 0) };
            }
        }
    }
    let rows = row_at(body.top())..row_at(body.bottom()) + 1;
    let cols = col_at(body.left())..col_at(body.right()) + 1;
    let y = |r: usize| origin.y + r as f32 * row_h;
    let x = |c: usize| origin.x + edges[c];
    let (sel_r, sel_c) = view.selection();
    let vis = ui.visuals();
    let (text, weak) = (vis.text_color(), vis.weak_text_color());
    let line = egui::Stroke::new(1.0, vis.widgets.noninteractive.bg_stroke.color);
    let faint = vis.faint_bg_color;
    let mut picked = vis.selection.bg_fill;
    if !focused {
        picked = picked.gamma_multiply(0.5);
    }
    let frame = egui::Stroke::new(2.0, vis.selection.stroke.color);
    let (left, right) = (origin.x, x(cols.end));
    let p = ui.painter().with_clip_rect(body);
    let marked = Rect::from_min_max(
        pos2(x(sel_c.start), y(sel_r.start)),
        pos2(x(sel_c.end), y(sel_r.end)),
    );
    p.rect_filled(marked.intersect(body), 0.0, picked);
    for r in rows.clone() {
        p.hline(left..=right, y(r + 1), line);
        for cell in s.row(r).filter(|c| cols.contains(&c.col)) {
            let slot = Rect::from_min_max(pos2(x(cell.col), y(r)), pos2(x(cell.col + 1), y(r + 1)));
            let first = cell.text.lines().next().unwrap_or_default();
            let shown: String = first.chars().take(MAX_CHARS).collect();
            put(&p, slot, &shown, cell.number, &font, text);
        }
    }
    for c in cols.clone() {
        p.vline(x(c + 1), body.top()..=y(rows.end).min(body.bottom()), line);
    }
    let (r, c) = view.cursor;
    let cur = Rect::from_min_max(pos2(x(c), y(r)), pos2(x(c + 1), y(r + 1)));
    p.rect_stroke(cur, 0.0, frame, egui::StrokeKind::Inside);
    let p = ui.painter();
    p.rect_filled(Rect::from_min_max(area.min, head.max), 0.0, faint);
    p.rect_filled(side, 0.0, faint);
    let color = |on: bool| if on { text } else { weak };
    let hp = p.with_clip_rect(head);
    for c in cols {
        let at = pos2((x(c) + x(c + 1)) / 2.0, head.center().y);
        let on = sel_c.contains(&c);
        hp.text(
            at,
            Align2::CENTER_CENTER,
            column_name(c),
            font.clone(),
            color(on),
        );
        hp.vline(x(c + 1), head.y_range(), line);
    }
    let sp = p.with_clip_rect(side);
    for r in rows {
        let at = pos2(side.right() - PAD, y(r) + row_h / 2.0);
        let on = sel_r.contains(&r);
        sp.text(
            at,
            Align2::RIGHT_CENTER,
            (r + 1).to_string(),
            font.clone(),
            color(on),
        );
    }
    p.hline(area.x_range(), body.top(), line);
    p.vline(body.left(), area.y_range(), line);
    ui.advance_cursor_after_rect(area);
}

fn put(
    p: &egui::Painter,
    slot: Rect,
    text: &str,
    number: bool,
    font: &egui::FontId,
    color: Color32,
) {
    let galley = p.layout_no_wrap(text.to_string(), font.clone(), color);
    let fits = galley.size().x <= slot.width() - 2.0 * PAD;
    let y = slot.center().y - galley.size().y / 2.0;
    let left = if number && fits {
        slot.right() - PAD - galley.size().x
    } else {
        slot.left() + PAD
    };
    let clip = slot.intersect(p.clip_rect());
    p.with_clip_rect(clip)
        .galley(Pos2::new(left, y), galley, color);
}

#[cfg(test)]
mod tests {
    use super::*;
    use iron_sheets_core::config::ViewMode;
    use std::sync::atomic::Ordering;

    #[test]
    fn loads_end_with_their_book_and_a_failed_reload_keeps_the_old_one() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let p = dir.join("Cargo.toml");
        let mut docs = DocStore::default();
        docs.open(&p).expect("doc");
        let mut tabs = Tabs::new(dir.join("untitled"));
        let i = tabs.push_tab(p.clone(), ViewMode::Preview, true);
        let mut status = Status::default();
        let mut all = Sheets::default();
        all.views.entry(tabs.tabs[i].id).or_default().edges.3 = vec![0.0, 48.0];
        let start = |all: &mut Sheets, book| {
            let (tx, rx) = crossbeam_channel::bounded(1);
            let stop = Stop::default();
            let load = Some(Load {
                rx,
                stop: stop.clone(),
            });
            let mtime = None;
            all.files.insert(p.clone(), File { mtime, load, book });
            (tx, stop)
        };
        let (tx, _) = start(&mut all, None);
        all.poll(&docs, &mut tabs, &mut status);
        assert_eq!(all.in_flight(), 1);
        tx.send(Ok(Book::default())).expect("send");
        all.poll(&docs, &mut tabs, &mut status);
        assert_eq!(all.in_flight(), 0);
        assert!(all.files[&p].book.is_some());
        assert!(all.views[&tabs.tabs[i].id].edges.3.is_empty(), "old widths");

        let (tx, _) = start(&mut all, Some(Book::default()));
        tx.send(Err("damaged".into())).expect("send");
        all.poll(&docs, &mut tabs, &mut status);
        assert!(all.files[&p].book.is_some(), "the old sheet stays");
        assert_eq!(status.current().map(|m| m.text.as_str()), Some("damaged"));
        assert!(tabs.tabs[i].load_error.is_none());

        drop(start(&mut all, None));
        all.poll(&docs, &mut tabs, &mut status);
        assert!(tabs.tabs[i].load_error.is_some(), "a reader that died");
        assert!(all.files.is_empty());

        let (_tx, stop) = start(&mut all, Some(Book::default()));
        docs.close_if_unused(&p, |_| false);
        all.poll(&docs, &mut tabs, &mut status);
        assert!(all.files.is_empty() && stop.load(Ordering::Relaxed));
    }

    #[test]
    fn columns_are_named_like_in_a_spreadsheet() {
        let names = [0, 25, 26, 51, 52, 701, 702, 16_383].map(column_name);
        assert_eq!(names, ["A", "Z", "AA", "AZ", "BA", "ZZ", "AAA", "XFD"]);
    }
}
