use super::features::Locate;
use super::features::paste_image::{self, Saved};
use super::gutter;
use super::highlight::Decos;
use super::live::{Live, LookEnv, Painting};
use super::paragraphs::{LineCache, Sections, View};
use super::{
    BOTTOM_SLACK, Cached, EditHint, PREFETCH_BUDGET, PREFETCH_SCREENS, layout_version,
    lazy_sections, relayout,
};
use crate::preview::markdown::codehl::SyntectHighlighter;
use crate::preview::markdown::images::ImageCache;
use crate::scrollsync_egui::scroll_pane_viewport;
use crate::state::AppState;
use crate::theme::EditorStyle;
use egui::text::{CCursor, CCursorRange};
use egui::text_selection::visuals::paint_text_selection;
use egui::{Color32, Galley, Pos2, Rect, Response, Role, Sense, Ui, WidgetInfo};
use iron_sheets_app_core::docs::Doc;
use iron_sheets_app_core::editor::action::{self, EditAction, Format, MAX_PASTE, Motion};
use iron_sheets_app_core::editor::autoclose::Closers;
use iron_sheets_app_core::editor::floor_boundary;
use iron_sheets_app_core::editor::ime::Composition;
use iron_sheets_app_core::editor::motion::{self, Move};
use iron_sheets_app_core::editor::multi;
use iron_sheets_app_core::editor::selection::{Sel, Selections};
use iron_sheets_app_core::editor::transaction::{Origin, Transaction};
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_app_core::scrollsync::PaneScroll;
use iron_sheets_app_core::services::CodeHighlighter;
use iron_sheets_app_core::state::Status;
use iron_sheets_app_core::tabs::Tab;
use iron_sheets_core::FileKind;
use iron_sheets_core::config::{AppConfig, ViewMode};
use iron_sheets_core::index::Indexer;
use iron_sheets_core::scrollsync::ScrollMap;
use iron_sheets_md::table;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

pub struct Frame {
    pub origin: Pos2,
    pub viewport: Rect,
    pub response: Response,
    pub cursor_rect: Option<Rect>,
    pub visible: Range<usize>,
    pub hunk_click: Option<gutter::DiffMark>,
    pub embeds: Vec<super::embed::EmbedBox>,
    pub enter: Option<(usize, bool, Sel)>,
    pub leave: Option<bool>,
    pub span: f32,
}

pub(super) struct Nested {
    pub read_only: bool,
    pub range: Option<Range<usize>>,
}

fn span_of(lines: &LineCache, r: &Range<usize>) -> Option<(f32, f32)> {
    let ys = lines.ys();
    let (a, b) = (lines.unit_of_byte(r.start), lines.unit_of_byte(r.end));
    Some((
        *ys.get(a)?,
        ys.get(b + 1)
            .copied()
            .unwrap_or_else(|| lines.content_height()),
    ))
}

fn clamp_sel(sel: &Selections, r: &Range<usize>) -> Selections {
    let c = |b: usize| b.clamp(r.start, r.end);
    Selections::new(
        sel.ranges()
            .iter()
            .map(|s| Sel {
                anchor: c(s.anchor),
                head: c(s.head),
                ..*s
            })
            .collect(),
        sel.primary_index(),
    )
}

pub struct Canvas<'a> {
    pub lines: &'a LineCache,
    pub text: &'a str,
    pub origin: Pos2,
    pub(super) live: Option<&'a Live>,
}

fn byte_of(text: &str, c: usize) -> usize {
    text.char_indices().nth(c).map_or(text.len(), |(b, _)| b)
}

impl Canvas<'_> {
    fn unit_at(&self, at: usize, prefer_next_row: bool) -> usize {
        let i = self.lines.unit_of_byte(at);
        let seam = !prefer_next_row
            && i > 0
            && self.lines.range(i).is_some_and(|r| r.start == at)
            && self.lines.range(i - 1).is_some_and(|p| p.end == at);
        if seam { i - 1 } else { i }
    }

    pub fn caret_rect(&self, at: usize) -> Option<Rect> {
        self.caret_rect_at(at, false)
    }

    pub fn caret_rect_at(&self, at: usize, prefer_next_row: bool) -> Option<Rect> {
        self.rect_at(at, prefer_next_row, true)
    }

    fn row_rect_at(&self, at: usize) -> Option<Rect> {
        self.rect_at(at, false, false)
    }

    fn rect_at(&self, at: usize, prefer_next_row: bool, text: bool) -> Option<Rect> {
        let at = floor_boundary(self.text, at).min(self.text.len());
        if let Some(r) = self.grid_caret(at) {
            return Some(r);
        }
        let i = self.unit_at(at, prefer_next_row);
        let r = self.lines.range(i)?;
        let (y, g) = self.lines.paragraph(i)?;
        let at = at.min(r.end);
        let cursor = CCursor {
            prefer_next_row,
            ..CCursor::new(self.text[r.start..at].chars().count())
        };
        let c = if text {
            self.text_caret(g, cursor)
        } else {
            g.pos_from_cursor(cursor)
        };
        Some(self.fit(&r, c.translate(self.origin.to_vec2() + egui::Vec2::Y * y)))
    }

    fn text_caret(&self, g: &egui::Galley, cursor: CCursor) -> Rect {
        let lc = g.layout_from_cursor(cursor);
        let c = g.pos_from_layout_cursor(&lc);
        let Some(row) = g.rows.get(lc.row) else {
            return c;
        };
        let glyphs = &row.row.glyphs;
        let col = lc.column.0;
        let seen = [col.checked_sub(1), Some(col)]
            .into_iter()
            .flatten()
            .filter_map(|i| glyphs.get(i))
            .find(|g| g.font_height >= 1.0);
        let (top, h) = match seen {
            Some(gl) => (row.pos.y + gl.pos.y - gl.font_ascent, gl.font_height),
            None if !glyphs.is_empty() => return c,
            None => {
                let (h, band) = self
                    .lines
                    .font_and_row_height()
                    .unwrap_or((c.height(), c.height()));
                let band = band.min(c.height());
                let h = h.min(band);
                (c.max.y - (band + h) / 2.0, h)
            }
        };
        Rect::from_min_max(egui::pos2(c.min.x, top), egui::pos2(c.min.x, top + h))
    }

    fn fit(&self, r: &Range<usize>, mut c: Rect) -> Rect {
        if let Some(h) = self.live.and_then(|l| l.caret_height(r.start, r.end)) {
            c.max.y = c.max.y.min(c.min.y + h);
        }
        c
    }

    fn grid_caret(&self, at: usize) -> Option<Rect> {
        let (row, r) = self.live?.grid_caret(self.text, at)?;
        let (y, _) = self.lines.paragraph(self.lines.unit_of_byte(row))?;
        Some(r.translate(self.origin.to_vec2() + egui::Vec2::Y * y))
    }

    fn caret_rects(&self, heads: impl Iterator<Item = usize>) -> impl Iterator<Item = Rect> {
        let mut last: Option<(usize, usize, usize)> = None;
        heads.filter_map(move |at| {
            let at = floor_boundary(self.text, at).min(self.text.len());
            if let Some(r) = self.grid_caret(at) {
                return Some(r);
            }
            let i = self.unit_at(at, false);
            let r = self.lines.range(i)?;
            let (y, g) = self.lines.paragraph(i)?;
            let at = at.min(r.end);
            let (b, c) = last
                .filter(|l| l.0 == i && l.1 <= at)
                .map_or((r.start, 0), |l| (l.1, l.2));
            let c = c + self.text[b..at].chars().count();
            last = Some((i, at, c));
            Some(
                self.fit(
                    &r,
                    self.text_caret(g, CCursor::new(c))
                        .translate(self.origin.to_vec2() + egui::Vec2::Y * y),
                ),
            )
        })
    }

    pub fn byte_at(&self, pos: Pos2) -> Option<usize> {
        self.cursor_at(pos).map(|c| c.0)
    }

    fn over_text(&self, pos: Pos2) -> bool {
        let local = pos - self.origin;
        let Some(i) = self.lines.paragraph_at_y(local.y) else {
            return false;
        };
        let (Some(r), Some((y, g))) = (self.lines.range(i), self.lines.paragraph(i)) else {
            return false;
        };
        let at = local - egui::Vec2::Y * y;
        let in_row = |row: &egui::epaint::text::PlacedRow| {
            let slack = egui::vec2(row.size.y * 0.5, 1.0);
            row.rect().expand2(slack).contains(at.to_pos2())
        };
        let grid = |l: &Live| l.grid_hit(self.text, r.start, at).is_some();
        self.live.is_some_and(grid) || g.rows.iter().any(in_row)
    }

    pub fn cursor_at(&self, pos: Pos2) -> Option<(usize, bool)> {
        let local = pos - self.origin;
        let i = self.lines.paragraph_at_y(local.y)?;
        let r = self.lines.range(i)?;
        let (y, g) = self.lines.paragraph(i)?;
        if let Some(b) = self
            .live
            .and_then(|l| l.grid_hit(self.text, r.start, local - egui::Vec2::Y * y))
        {
            return Some((b, false));
        }
        let concealed = || {
            g.job.sections.iter().all(|s| {
                s.format.color == Color32::TRANSPARENT
                    || g.job
                        .text
                        .get(s.byte_range.start.0..s.byte_range.end.0)
                        .is_none_or(|t| t.trim().is_empty())
            })
        };
        if let Some(row) = g
            .rows
            .first()
            .filter(|row| self.lines.replaced(i) && local.y - y < row.max_y())
        {
            if concealed() {
                return Some((r.start, false));
            }
            if local.y - y > row.glyphs.iter().map(|g| g.line_height).fold(0.0, f32::max) {
                return None;
            }
        }
        let c = g.cursor_from_pos(local - egui::Vec2::Y * y);
        Some((
            r.start + byte_of(&self.text[r], c.index.0),
            c.prefer_next_row,
        ))
    }

    fn unit_galley(
        &self,
        i: usize,
        sel: &Selections,
        visuals: &egui::Visuals,
        (memo, next): (&[SelGalley], &mut Vec<SelGalley>),
    ) -> Option<Arc<Galley>> {
        let r = self.lines.range(i)?;
        let (_, g) = self.lines.paragraph(i)?;
        let rs = sel.ranges();
        let cut: Vec<(usize, usize)> = rs[rs.partition_point(|s| s.range().end <= r.start)..]
            .iter()
            .take_while(|s| s.range().start < r.end)
            .map(|s| {
                (
                    s.range().start.max(r.start) - r.start,
                    s.range().end.min(r.end) - r.start,
                )
            })
            .filter(|(a, b)| a < b)
            .collect();
        if cut.is_empty() || self.hidden(&r) {
            return Some(Arc::clone(g));
        }
        let colors = (visuals.selection.bg_fill, visuals.selection.stroke.color);
        if let Some(m) = memo
            .iter()
            .find(|m| Arc::ptr_eq(&m.unit, g) && m.cut == cut && m.colors == colors)
        {
            next.push(m.clone());
            return Some(Arc::clone(&m.painted));
        }
        let cap = self.live.and_then(|l| l.caret_height(r.start, r.end));
        let t = &self.text[r];
        let mut painted = Arc::clone(g);
        let tall = cap.and_then(|h| first_row_height(&mut painted, h));
        let mut done = (0, 0);
        let mut chars = |b: usize| {
            done = (b, done.1 + t[done.0..b].chars().count());
            done.1
        };
        for &(a, b) in &cut {
            let range = CCursorRange::two(CCursor::new(chars(a)), CCursor::new(chars(b)));
            paint_text_selection(&mut painted, visuals, &range, None);
        }
        if let Some(h) = tall {
            first_row_height(&mut painted, h);
        }
        next.push(SelGalley {
            unit: Arc::clone(g),
            cut,
            colors,
            painted: Arc::clone(&painted),
        });
        Some(painted)
    }

    fn newline_marker(&self, i: usize, sel: &Selections) -> Option<Rect> {
        let r = self.lines.range(i)?;
        let rs = sel.ranges();
        let over = rs
            .get(rs.partition_point(|s| s.range().end <= r.end))
            .is_some_and(|s| s.range().start <= r.end);
        if r.end >= self.text.len() || !over || self.hidden(&r) {
            return None;
        }
        let row = self.lines.paragraph(i)?.1.rows.last()?;
        Some(self.fit(
            &r,
            Rect::from_min_max(
                egui::pos2(row.pos.x + row.size.x, row.pos.y),
                egui::pos2(
                    row.pos.x + row.size.x + row.size.y * 0.5,
                    row.pos.y + row.size.y,
                ),
            ),
        ))
    }
}

impl Canvas<'_> {
    fn below_end_widget(&self, pos: Pos2) -> bool {
        let n = self.lines.len();
        !self.text.ends_with('\n')
            && n > 0
            && pos.y - self.origin.y > self.lines.content_height()
            && self
                .lines
                .range(n - 1)
                .zip(self.live)
                .is_some_and(|(r, l)| l.widget_line(r.start))
    }

    fn hidden(&self, r: &Range<usize>) -> bool {
        self.live
            .is_some_and(|l| matches!(l.unit(r.start, r.end), super::live::UnitLook::Hidden(_)))
    }
}

pub(super) fn append_line(
    path: &std::path::Path,
    len: usize,
) -> iron_sheets_app_core::command::Command {
    iron_sheets_app_core::command::Command::Apply(
        path.to_path_buf(),
        Transaction {
            edits: vec![iron_sheets_app_core::editor::transaction::Edit {
                range: len..len,
                insert: "\n".into(),
            }],
            select: Some(Selections::caret(len + 1)),
            origin: Origin::Command,
        },
    )
}

fn plain_paste_id() -> egui::Id {
    egui::Id::NULL.with("iron_sheets_plain_paste")
}

pub(crate) fn request_plain_paste(ctx: &egui::Context) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(plain_paste_id(), frame));
    ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
}

struct Converted {
    md: Option<String>,
    saved: Saved,
}

#[derive(Clone)]
struct PendingPaste {
    id: egui::Id,
    text: String,
    since: std::time::Instant,
    told: bool,
    rx: crossbeam_channel::Receiver<Option<Converted>>,
    sel: Selections,
    version: u64,
    held: Vec<egui::Event>,
}

const PASTE_TELL: std::time::Duration = std::time::Duration::from_millis(150);
const PASTE_GIVE_UP: std::time::Duration = std::time::Duration::from_secs(2);

fn pending_paste_id() -> egui::Id {
    egui::Id::NULL.with("iron_sheets_pending_paste")
}

pub fn paste_pending(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<PendingPaste>(pending_paste_id()))
        .is_some()
}

fn paste_replay_id() -> egui::Id {
    egui::Id::NULL.with("iron_sheets_paste_replay")
}

fn typed(e: &egui::Event) -> bool {
    matches!(
        e,
        egui::Event::Text(_)
            | egui::Event::Paste(_)
            | egui::Event::Key { .. }
            | egui::Event::Copy
            | egui::Event::Cut
            | egui::Event::Ime(_)
    )
}

fn take_typed(ui: &Ui) -> Vec<egui::Event> {
    ui.input_mut(|i| {
        let (typed, rest) = std::mem::take(&mut i.events).into_iter().partition(typed);
        i.events = rest;
        typed
    })
}

struct Here<'a> {
    id: egui::Id,
    sel: &'a mut Selections,
    map: &'a dyn Fn(u64, &Selections) -> Option<Selections>,
}

fn discard(rx: crossbeam_channel::Receiver<Option<Converted>>, got: Option<Converted>) {
    let remove = |c: Converted| {
        for f in c.saved.files {
            let _ = std::fs::remove_file(f);
        }
    };
    std::thread::spawn(move || match got {
        Some(c) => remove(c),
        None => {
            if let Ok(Some(c)) = rx.recv() {
                remove(c);
            }
        }
    });
}

fn finish_paste(
    ui: &Ui,
    here: &mut Here<'_>,
    status: &mut Status,
    paste: impl FnOnce(Option<String>, &str, &Selections) -> Option<String>,
    files: &mut Vec<PathBuf>,
) -> bool {
    let Some(mut p) = ui.data(|d| d.get_temp::<PendingPaste>(pending_paste_id())) else {
        return false;
    };
    let focused = ui.memory(|m| m.has_focus(p.id));
    if p.id != here.id && focused {
        return false;
    }
    let html = match p.rx.try_recv() {
        Ok(h) => h,
        Err(crossbeam_channel::TryRecvError::Empty)
            if focused && p.since.elapsed() < PASTE_GIVE_UP =>
        {
            if !p.told && p.since.elapsed() >= PASTE_TELL {
                status.info(tr("Pasting: waiting for the clipboard…"));
                p.told = true;
            }
            p.held.extend(take_typed(ui));
            ui.data_mut(|d| d.insert_temp(pending_paste_id(), p));
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(15));
            return true;
        }
        Err(_) => {
            discard(p.rx.clone(), None);
            None
        }
    };
    ui.data_mut(|d| d.remove::<PendingPaste>(pending_paste_id()));
    if !focused {
        discard(p.rx.clone(), html);
        status.error(tr("The paste was dropped: the editor lost focus"));
        return p.id == here.id;
    }
    if p.told {
        status.info(match &html {
            Some(_) => tr("Pasted"),
            None => tr("The clipboard did not answer: pasted as plain text"),
        });
    }
    if let Some(sel) = (here.map)(p.version, &p.sel) {
        *here.sel = sel;
    }
    let (md, saved) = html.map_or((None, Saved::default()), |c| (c.md, c.saved));
    if saved.from_disk > 0 {
        status.info(fill(
            tr("Copied {count} images from your disk"),
            &[("count", &saved.from_disk.to_string())],
        ));
    }
    if let Some(e) = saved.failed.first() {
        status.error(fill(
            tr("{count} pasted images could not be saved: {error}"),
            &[("count", &saved.failed.len().to_string()), ("error", e)],
        ));
    }
    files.extend(saved.files);
    let md = paste(md, &p.text, here.sel).unwrap_or(p.text);
    p.held.extend(take_typed(ui));
    if !p.held.is_empty() {
        ui.data_mut(|d| d.insert_temp(paste_replay_id(), (p.id, p.held)));
        ui.ctx().request_repaint();
    }
    ui.input_mut(|i| i.events.insert(0, egui::Event::Paste(md)));
    true
}

type ClipHtml = Option<fn() -> Option<String>>;

fn rich_paste(
    ui: &Ui,
    (mut here, version, status): (Here<'_>, u64, &mut Status),
    (html, images): (ClipHtml, Option<(PathBuf, PathBuf)>),
    as_text: impl FnOnce() -> bool,
    link: impl FnOnce(&str) -> Option<String>,
    item: impl Fn(&str, &Selections) -> Option<String>,
    line: impl Fn(&str, &Selections) -> Option<String>,
) -> Vec<PathBuf> {
    let paste = |md: Option<String>, text: &str, s: &Selections| match md
        .or_else(|| iron_sheets_md::plain_bullets(text))
    {
        Some(md) => Some(item(&md, s).or_else(|| line(&md, s)).unwrap_or(md)),
        None => item(&action::normalize_paste(text), s),
    };
    let mut files = Vec::new();
    type Replay = (egui::Id, Vec<egui::Event>);
    if let Some((rid, events)) = ui.data_mut(|d| {
        let r = d.get_temp::<Replay>(paste_replay_id());
        d.remove::<Replay>(paste_replay_id());
        r
    }) && rid == here.id
    {
        ui.input_mut(|i| i.events.splice(0..0, events).for_each(drop));
    }
    if finish_paste(ui, &mut here, status, paste, &mut files)
        || !ui.memory(|m| m.has_focus(here.id))
    {
        return files;
    }
    let plain_key = ui.input_mut(|i| {
        i.consume_key(
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            egui::Key::V,
        )
    });
    if plain_key {
        request_plain_paste(ui.ctx());
    }
    let Some(at) = ui.input(|i| {
        i.events
            .iter()
            .position(|e| matches!(e, egui::Event::Paste(_)))
    }) else {
        return files;
    };
    let Some(egui::Event::Paste(pasted)) = ui.input(|i| i.events.get(at).cloned()) else {
        return files;
    };
    let now = ui.ctx().cumulative_frame_nr();
    let plain = ui
        .data_mut(|d| d.remove_temp::<u64>(plain_paste_id()))
        .is_some_and(|f| now <= f + 10);
    let md = match (!plain).then(|| link(&pasted)).flatten() {
        Some(md) => md,
        None if plain || as_text() => return files,
        None => {
            let Some(f) = html else {
                if let Some(md) = paste(None, &pasted, here.sel) {
                    ui.input_mut(|i| i.events[at] = egui::Event::Paste(md));
                }
                return files;
            };
            let held = ui.input_mut(|i| {
                let tail = i.events.split_off(at);
                let (held, rest): (Vec<_>, Vec<_>) = tail.into_iter().skip(1).partition(typed);
                i.events.extend(rest);
                held
            });
            let text = pasted.clone();
            let rx = crate::os_clip::read_async(move || {
                let h = f()?;
                let mut saved = Saved::default();
                let md = iron_sheets_md::html_matches_text(&h, &text)
                    .then(|| {
                        iron_sheets_md::html_to_markdown_with(&h, &mut |src| {
                            let (dir, note_dir) = images.as_ref()?;
                            paste_image::save_source(src, dir, note_dir, &mut saved)
                        })
                    })
                    .flatten();
                Some(Converted { md, saved })
            });
            let p = PendingPaste {
                id: here.id,
                text: pasted,
                since: std::time::Instant::now(),
                told: false,
                rx,
                sel: here.sel.clone(),
                version,
                held,
            };
            ui.data_mut(|d| d.insert_temp(pending_paste_id(), p));
            ui.ctx().request_repaint();
            return files;
        }
    };
    ui.input_mut(|i| {
        if let Some(egui::Event::Paste(t)) = i.events.get_mut(at) {
            t.clone_from(&md);
        }
    });
    files
}

fn first_row_height(g: &mut Arc<Galley>, h: f32) -> Option<f32> {
    let row = Arc::make_mut(&mut Arc::make_mut(g).rows.first_mut()?.row);
    Some(std::mem::replace(&mut row.size.y, h))
}

impl Canvas<'_> {
    fn gutter_rows(&self, visible: Range<usize>) -> impl Iterator<Item = gutter::Row> + '_ {
        let last_unit = self.lines.len().saturating_sub(1);
        visible
            .filter_map(move |i| {
                let (y, g) = self.lines.paragraph(i)?;
                let continues = self
                    .lines
                    .range(i)
                    .zip(self.lines.range(i + 1))
                    .is_some_and(|(a, b)| a.end == b.start);
                let top = self.origin.y + y;
                let n = g.rows.len();
                let folded = (n == 0).then_some(gutter::Row {
                    min_y: top,
                    max_y: top,
                    ends_with_newline: i != last_unit && !continues,
                    last: i == last_unit,
                });
                Some(
                    g.rows
                        .iter()
                        .enumerate()
                        .map(move |(k, r)| gutter::Row {
                            min_y: top + r.min_y(),
                            max_y: top + r.max_y(),
                            ends_with_newline: r.ends_with_newline
                                || (k + 1 == n && i != last_unit && !continues),
                            last: i == last_unit && k + 1 == n,
                        })
                        .chain(folded),
                )
            })
            .flatten()
    }
}

fn accessible(
    ui: &Ui,
    id: egui::Id,
    canvas: &Canvas<'_>,
    visible: Range<usize>,
    sel: &Selections,
    style: &EditorStyle,
    wrap: f32,
) {
    use egui::text::LayoutJob;
    let (Some(first), Some(last)) = (
        canvas.lines.range(visible.start),
        canvas.lines.range(visible.end.saturating_sub(1)),
    ) else {
        return;
    };
    let (Some(window), Some((y, _))) = (
        canvas.text.get(first.start..last.end),
        canvas.lines.paragraph(visible.start),
    ) else {
        return;
    };
    ui.data_mut(|d| *d.get_temp_mut_or_default::<usize>(access_builds_id()) += 1);
    let galley = ui.fonts_mut(|f| {
        f.layout_job(LayoutJob::simple(
            window.to_owned(),
            style.font_id.clone(),
            style.text,
            wrap,
        ))
    });
    let chars = |b: usize| {
        CCursor::new(
            window[..floor_boundary(window, b.clamp(first.start, last.end) - first.start)]
                .chars()
                .count(),
        )
    };
    let p = sel.primary();
    let range = CCursorRange::two(chars(p.anchor), chars(p.head));
    ui.data_mut(|d| d.insert_temp(access_map_id(id), (first.start, galley.clone())));
    let to_screen =
        egui::emath::TSTransform::from_translation(canvas.origin.to_vec2() + egui::Vec2::Y * y);
    egui::text_selection::accesskit_text::update_accesskit_for_text_widget(
        ui.ctx(),
        id,
        Some(range),
        to_screen,
        &galley,
    );
}

fn access_map_id(id: egui::Id) -> egui::Id {
    id.with("access_map")
}

fn access_byte(
    id: egui::Id,
    start: usize,
    galley: &Galley,
    at: egui::accesskit::TextPosition,
) -> Option<usize> {
    const RUN: usize = 255;
    let mut before = 0;
    for (row_index, row) in galley.rows.iter().enumerate() {
        let total = row.char_count_including_newline().0;
        for chunk in 0..total.div_ceil(RUN).max(1) {
            if id.with(row_index).with(chunk).accesskit_id() == at.node {
                let fits = at.character_index <= total.saturating_sub(chunk * RUN).min(RUN);
                let c = before + chunk * RUN + at.character_index;
                return fits.then(|| start + byte_of(galley.text(), c));
            }
        }
        before += total;
    }
    None
}

fn take_access(p: &Pass<'_>) -> Vec<Input> {
    use egui::accesskit::{Action, ActionData, TreeId};
    let (ui, id) = (p.ui, p.env.id);
    let asked: Vec<_> = ui.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                egui::Event::AccessKitActionRequest(r)
                    if r.target_tree == TreeId::ROOT
                        && matches!(
                            r.action,
                            Action::SetTextSelection | Action::ScrollIntoView
                        ) =>
                {
                    Some(r.clone())
                }
                _ => None,
            })
            .collect()
    });
    if asked.is_empty() {
        return Vec::new();
    }
    let map = ui.data(|d| d.get_temp::<(usize, Arc<Galley>)>(access_map_id(id)));
    let Some((start, galley)) = map else {
        return Vec::new();
    };
    let shown = p.doc.text.get(start..start + galley.text().len());
    if shown != Some(galley.text()) {
        return Vec::new();
    }
    let byte = |at| access_byte(id, start, &galley, at);
    let mut out = Vec::new();
    for r in asked {
        match (r.action, r.data) {
            (Action::SetTextSelection, Some(ActionData::SetTextSelection(s)))
                if r.target_node == id.accesskit_id() =>
            {
                if let (Some(a), Some(b)) = (byte(s.anchor), byte(s.focus)) {
                    ui.memory_mut(|m| m.request_focus(id));
                    out.push(Input::Select(a, b));
                }
            }
            (Action::ScrollIntoView, _) => {
                let at = byte(egui::accesskit::TextPosition {
                    node: r.target_node,
                    character_index: 0,
                });
                out.extend(at.map(Input::Show));
            }
            _ => {}
        }
    }
    out
}

pub fn access_builds_id() -> egui::Id {
    egui::Id::NULL.with("editor_access_builds")
}

impl Locate for Canvas<'_> {
    fn byte_at(&self, pos: Pos2, text: &str) -> Option<usize> {
        Some(floor_boundary(text, Canvas::byte_at(self, pos)?).min(text.len()))
    }

    fn spot(&self, pos: Pos2) -> Option<usize> {
        Canvas::byte_at(self, pos).filter(|_| self.over_text(pos))
    }

    fn caret_rect(&self, byte: usize, _: &str) -> Option<Rect> {
        Canvas::caret_rect(self, byte)
    }
}

#[derive(Clone)]
struct SelGalley {
    unit: Arc<Galley>,
    cut: Vec<(usize, usize)>,
    colors: (Color32, Color32),
    painted: Arc<Galley>,
}

#[derive(Default)]
pub struct TabView {
    origin: Pos2,
    clip: Option<Rect>,
    show_x: Option<f32>,
    pub(super) run: Option<&'static str>,
    #[cfg(feature = "collab")]
    followed_at: Option<(usize, f32)>,
    x_offset: f32,
    wrap_delta: f32,
    gesture: Option<Gesture>,
    dragging: bool,
    drag_moved: bool,
    last_press: Option<(f64, Pos2, u8, usize)>,
    alt_press: Option<f64>,
    alt_anchor: Option<usize>,
    alt_base: Vec<Sel>,
    caret_undo: Vec<Selections>,
    inert: bool,
    comp: Option<CompGalley>,
    sel_galleys: Vec<SelGalley>,
    last_frame: u64,
    pref: Option<(usize, bool)>,
    deferred: Vec<Input>,
    closers: Closers,
    pub(super) self_scrolled: bool,
    typewriter_off: Option<u64>,
    glide: Option<Glide>,
    live_note: bool,
    table: Option<(usize, u64, u64, bool)>,
    source_table: Option<usize>,
    append_line: bool,
    #[cfg(feature = "plugins")]
    gpu_edit: (bool, bool),
    #[cfg(feature = "plugins")]
    last_gpu_scroll: Option<[f32; 2]>,
    #[cfg(feature = "collab")]
    peer_carets: Vec<(u64, crate::caret::Caret)>,
}

#[derive(Clone, Copy)]
struct Glide {
    from: f32,
    start: f64,
    at: f32,
}

struct CompGalley {
    key: u64,
    unit: usize,
    galley: Arc<Galley>,
    caret: usize,
}

fn compose(
    ui: &Ui,
    env: &Env<'_>,
    decos: Option<Decos<'_>>,
    c: Option<&Composition>,
    text: &str,
    entry: &mut Cached,
) {
    use std::hash::BuildHasher;
    let old = entry.view.comp.take();
    let Some(c) = c else {
        if let Some(o) = old {
            entry.lines.forget(o.unit, &o.galley);
        }
        return;
    };
    let unit = entry.lines.unit_of_byte(c.at);
    let Some(r) = entry.lines.range(unit) else {
        return;
    };
    let key = rustc_hash::FxBuildHasher.hash_one((
        text.get(r.clone()),
        entry.ver,
        c.at,
        &c.text,
        &c.cursor,
        env.wrap.to_bits(),
        env.generation,
        ui.pixels_per_point().to_bits(),
    ));
    match old {
        Some(o) if o.key == key && o.unit == unit => {
            entry.lines.put(o.unit, Arc::clone(&o.galley));
            entry.view.comp = Some(o);
            return;
        }
        Some(o) => entry.lines.forget(o.unit, &o.galley),
        None => {}
    }
    let active = c
        .cursor
        .clone()
        .filter(|a| c.text.is_char_boundary(a.start) && c.text.is_char_boundary(a.end))
        .unwrap_or(0..0);
    let parts = [
        (&c.text[..active.start], 1.0),
        (&c.text[active.clone()], 2.0),
        (&c.text[active.end..], 1.0),
    ];
    let src = lazy_sections(
        entry.path,
        entry.big.as_ref(),
        env.kind,
        &env.style,
        env.code_hl(),
        decos,
        entry.live.as_ref(),
        (entry.lang.as_deref(), Some(&entry.chunks)),
    );
    let Some((unit, galley)) = src
        .as_ref()
        .and_then(|src| entry.lines.compose(ui, src, c.at, &parts))
    else {
        return;
    };
    let caret = text
        .get(r.start..c.at.clamp(r.start, r.end))
        .map_or(0, |t| t.chars().count())
        + c.text[..c.caret_in_text().min(c.text.len())]
            .chars()
            .count();
    entry.view.comp = Some(CompGalley {
        key,
        unit,
        galley,
        caret,
    });
}

impl TabView {
    fn prefer_next(&self, head: usize) -> bool {
        self.pref.filter(|p| p.0 == head).is_some_and(|p| p.1)
    }

    pub fn origin(&self) -> Pos2 {
        self.origin
    }

    pub fn caret_rect(&self, lines: &LineCache, live: Option<&Live>, byte: usize) -> Option<Rect> {
        Canvas {
            lines,
            text: lines.text()?,
            origin: self.origin,
            live,
        }
        .caret_rect(byte)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Granularity {
    Char,
    Word,
    Line,
}

#[derive(Debug, Clone)]
struct Gesture {
    granularity: Granularity,
    anchor: Range<usize>,
}

const CLICK_SECS: f64 = 0.3;
const CLICK_DIST: f32 = 6.0;
const DRAG_SCROLL_EDGE: f32 = 24.0;
const DRAG_SCROLL_MAX: f32 = 1200.0;

fn readable_inset(col_w: f32) -> f32 {
    ((col_w - crate::preview::markdown::MAX_W) / 2.0)
        .max(0.0)
        .floor()
}

impl TabView {
    fn press_count(&mut self, now: f64, pos: Pos2, at: usize) -> (u8, usize) {
        let (count, at) = match self.last_press {
            Some((t, p, c, first)) if now - t < CLICK_SECS && p.distance(pos) <= CLICK_DIST => {
                ((c + 1).min(3), first)
            }
            _ => (1, at),
        };
        self.last_press = Some((now, pos, count, at));
        (count, at)
    }

    fn click_byte(&self, pos: Pos2, text: &str) -> Option<usize> {
        self.last_press
            .filter(|l| l.1.distance(pos) <= CLICK_DIST)
            .map(|l| floor_boundary(text, l.3).min(text.len()))
    }
}

fn clicked(canvas: &Canvas<'_>, granularity: Granularity, at: usize) -> Range<usize> {
    let unit = unit_at(canvas, granularity, at);
    match canvas.live.and_then(|l| l.grid_cell(at)) {
        Some(c) if granularity == Granularity::Line => c,
        Some(c) if unit.start <= c.end && c.start <= unit.end => {
            unit.start.max(c.start)..unit.end.min(c.end)
        }
        Some(_) => at..at,
        None => unit,
    }
}

fn unit_at(canvas: &Canvas<'_>, granularity: Granularity, at: usize) -> Range<usize> {
    let i = canvas.lines.unit_of_byte(at);
    let Some(r) = canvas.lines.range(i) else {
        return at..at;
    };
    match granularity {
        Granularity::Char => at..at,
        Granularity::Word => {
            let w = motion::word_at(&canvas.text[r.clone()], at.min(r.end) - r.start);
            r.start + w.start..r.start + w.end
        }
        Granularity::Line => {
            let adjacent = |a: usize, b: usize| matches!((canvas.lines.range(a), canvas.lines.range(b)), (Some(p), Some(n)) if p.end == n.start);
            let (mut a, mut b) = (i, i);
            while a > 0 && adjacent(a - 1, a) {
                a -= 1;
            }
            while adjacent(b, b + 1) {
                b += 1;
            }
            canvas.lines.range(a).map_or(at, |p| p.start)
                ..canvas.lines.range(b).map_or(at, |p| p.end)
        }
    }
}

fn extended(
    canvas: &Canvas<'_>,
    granularity: Granularity,
    anchor: &Range<usize>,
    at: usize,
) -> Sel {
    let unit = clicked(canvas, granularity, at);
    if at < anchor.start {
        Sel::new(anchor.end, unit.start)
    } else if at > anchor.end || anchor.is_empty() {
        Sel::new(anchor.start, unit.end)
    } else {
        Sel::new(anchor.start, anchor.end)
    }
}

fn with_primary(sel: &Selections, s: Sel) -> Selections {
    let mut v = sel.ranges().to_vec();
    v[sel.primary_index()] = s;
    Selections::new(v, sel.primary_index())
}

fn press(
    canvas: &Canvas<'_>,
    vs: &mut TabView,
    current: &Sel,
    at: usize,
    shift: bool,
    now: f64,
    pos: Pos2,
) -> Selections {
    let (count, at) = vs.press_count(now, pos, at);
    let granularity = match count {
        2 => Granularity::Word,
        3 => Granularity::Line,
        _ => Granularity::Char,
    };
    let sel = if shift {
        let r = current.range();
        let anchor = vs
            .gesture
            .as_ref()
            .filter(|g| {
                g.granularity != Granularity::Char
                    && !g.anchor.is_empty()
                    && r.start <= g.anchor.start
                    && g.anchor.end <= r.end
            })
            .map_or_else(|| current.anchor..current.anchor, |g| g.anchor.clone());
        if granularity == Granularity::Char && anchor.is_empty() {
            vs.gesture = None;
            Sel::new(current.anchor, at)
        } else {
            vs.gesture = Some(Gesture {
                granularity,
                anchor: anchor.clone(),
            });
            extended(canvas, granularity, &anchor, at)
        }
    } else {
        let unit = clicked(canvas, granularity, at);
        vs.gesture = (granularity != Granularity::Char).then_some(Gesture {
            granularity,
            anchor: unit.clone(),
        });
        Sel::new(unit.start, unit.end)
    };
    vs.dragging = true;
    vs.drag_moved = false;
    Selections::new(vec![sel], 0)
}

fn drag(canvas: &Canvas<'_>, vs: &TabView, current: &Sel, at: usize) -> Selections {
    let sel = match vs
        .gesture
        .as_ref()
        .filter(|g| g.granularity != Granularity::Char)
    {
        Some(g) => extended(canvas, g.granularity, &g.anchor, at),
        None => Sel::new(current.anchor, at),
    };
    Selections::new(vec![sel], 0)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Nav {
    Text(Move),
    Up,
    Down,
    RowStart,
    RowEnd,
    Page(i8),
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Landed {
    at: usize,
    prefer: bool,
    goal: Option<f32>,
}

impl Canvas<'_> {
    fn row_motion(
        &self,
        nav: Nav,
        head: usize,
        prefer: bool,
        goal: Option<f32>,
        page_h: f32,
    ) -> Option<Landed> {
        let head = floor_boundary(self.text, head);
        let i = self.unit_at(head, prefer);
        let r = self.lines.range(i)?;
        let (y, g) = self.lines.paragraph(i)?;
        if g.rows.is_empty() {
            return None;
        }
        let local = CCursor {
            prefer_next_row: prefer,
            ..CCursor::new(self.text[r.start..head.min(r.end)].chars().count())
        };
        let land = |unit: usize, c: CCursor, goal: Option<f32>| {
            let r = self.lines.range(unit)?;
            Some(Landed {
                at: r.start + byte_of(&self.text[r], c.index.0),
                prefer: c.prefer_next_row,
                goal,
            })
        };
        let lc = g.layout_from_cursor(local);
        let x = goal.unwrap_or_else(|| g.pos_from_layout_cursor(&lc).center().x);
        let across = |unit: usize, last_row: bool| {
            let (_, ng) = self.lines.paragraph(unit)?;
            let row = if last_row {
                ng.rows.last()
            } else {
                ng.rows.first()
            }?;
            land(
                unit,
                ng.cursor_from_pos(egui::vec2(x, (row.min_y() + row.max_y()) / 2.0)),
                Some(x),
            )
        };
        match nav {
            Nav::Text(_) => None,
            Nav::Up if lc.row == 0 && i > 0 => across(i - 1, true),
            Nav::Down if lc.row + 1 >= g.rows.len() && i + 1 < self.lines.len() => {
                across(i + 1, false)
            }
            Nav::Up => {
                let (c, h) = g.cursor_up_one_row(&local, goal);
                land(i, c, h)
            }
            Nav::Down => {
                let (c, h) = g.cursor_down_one_row(&local, goal);
                land(i, c, h)
            }
            Nav::RowStart => land(i, g.cursor_begin_of_row(&local), None),
            Nav::RowEnd => land(i, g.cursor_end_of_row(&local), None),
            Nav::Page(dir) => {
                let ty = y + g.pos_from_layout_cursor(&lc).center().y + f32::from(dir) * page_h;
                let j = self.lines.paragraph_at_y(ty)?;
                let (jy, jg) = self.lines.paragraph(j)?;
                if jg.rows.is_empty() {
                    return None;
                }
                land(j, jg.cursor_from_pos(egui::vec2(x, ty - jy)), Some(x))
            }
        }
    }
}

fn navigate(
    canvas: &Canvas<'_>,
    cur: &Sel,
    pref: bool,
    nav: Nav,
    extend: bool,
    page_h: f32,
) -> Option<(Sel, bool)> {
    let text = canvas.text;
    let head = cur.head.min(text.len());
    let moved = |l: Landed| {
        (
            Sel {
                anchor: if extend { cur.anchor } else { l.at },
                head: l.at,
                goal_x: l.goal,
                goal_col: None,
            },
            l.prefer,
        )
    };
    match nav {
        Nav::Text(m) => {
            let prefer = matches!(
                m,
                Move::Left | Move::Right | Move::WordLeft | Move::LineStart | Move::DocEnd
            );
            Some((motion::step(text, cur, m, extend), prefer))
        }
        _ => match canvas.row_motion(nav, head, pref, cur.goal_x, page_h) {
            Some(l) => Some(moved(l)),
            None => match nav {
                Nav::RowStart => Some((motion::step(text, cur, Move::LineStart, extend), true)),
                Nav::RowEnd => Some((motion::step(text, cur, Move::LineEnd, extend), true)),
                _ => None,
            },
        },
    }
}

fn by_text(text: &str, s: &Sel, nav: Nav, extend: bool) -> Sel {
    let at = matches!(nav, Nav::Up | Nav::Down)
        .then(|| multi::line_move(text, s.head, nav == Nav::Up))
        .flatten();
    at.map_or(*s, |at| Sel::new(if extend { s.anchor } else { at }, at))
}

enum Input {
    Do(EditAction),
    Nav(Nav, bool),
    Copy,
    Clip { cut: bool },
    SelectAll,
    Preedit(String, Option<Range<usize>>),
    ImeOff,
    PasteAt(Pos2, String),
    AddCaret { below: bool },
    SelectNext,
    SelectOccurrences,
    UndoCaret,
    Collapse,
    Break,
    Select(usize, usize),
    Show(usize),
}

fn take_input(
    ui: &Ui,
    id: egui::Id,
    km: &crate::keymap::Keymap,
    markdown: bool,
    multi: bool,
    own: &dyn Fn(Pos2) -> bool,
) -> Vec<Input> {
    use egui::{Event, ImeEvent};
    ui.input_mut(|i| {
        let mut out = Vec::new();
        let mut alt_text = false;
        for e in std::mem::take(&mut i.events) {
            let drop_text = std::mem::take(&mut alt_text);
            if let Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = &e
            {
                let alt_only = modifiers.alt && !modifiers.ctrl && !modifiers.command;
                if let Some((_, a)) =
                    text_keys(markdown).find(|(id, _)| bound(km, id, *key, *modifiers))
                {
                    out.push(a);
                    alt_text = alt_only;
                    continue;
                }
                let caret = if bound(km, "editor.caret_above", *key, *modifiers) {
                    Some(Input::AddCaret { below: false })
                } else if bound(km, "editor.caret_below", *key, *modifiers) {
                    Some(Input::AddCaret { below: true })
                } else if bound(km, "editor.select_next", *key, *modifiers) {
                    Some(Input::SelectNext)
                } else if bound(km, "editor.select_all", *key, *modifiers) {
                    Some(Input::SelectOccurrences)
                } else if bound(km, "editor.undo_caret", *key, *modifiers) {
                    Some(Input::UndoCaret)
                } else if bound(km, "editor.cut", *key, *modifiers) {
                    Some(Input::Clip { cut: true })
                } else if bound(km, "editor.copy", *key, *modifiers) {
                    Some(Input::Clip { cut: false })
                } else {
                    (multi && *key == egui::Key::Escape && modifiers.is_none())
                        .then_some(Input::Collapse)
                };
                if let Some(c) = caret {
                    out.push(c);
                    alt_text = alt_only;
                    continue;
                }
                if let Some(v) = key_input(*key, *modifiers) {
                    out.extend(v);
                    continue;
                }
            }
            match e {
                Event::Text(_) if drop_text => {}
                Event::Text(t) if !t.is_empty() && t != "\n" && t != "\r" => {
                    out.push(Input::Do(EditAction::Insert(t)));
                }
                Event::Paste(t) => out.push(Input::Do(EditAction::Paste(t))),
                Event::MiddleClickPaste { pos, text } if own(pos) => {
                    out.push(Input::PasteAt(pos, text));
                }
                Event::AccessKitActionRequest(egui::accesskit::ActionRequest {
                    action: egui::accesskit::Action::ReplaceSelectedText,
                    target_node,
                    target_tree,
                    data: Some(egui::accesskit::ActionData::Value(t)),
                }) if target_node == id.accesskit_id()
                    && target_tree == egui::accesskit::TreeId::ROOT =>
                {
                    out.push(Input::Do(EditAction::Insert(t.to_string())));
                }
                Event::Copy => out.push(Input::Copy),
                Event::Cut => out.extend([Input::Copy, Input::Do(EditAction::Cut)]),
                Event::Ime(ImeEvent::Preedit {
                    text,
                    active_range_chars,
                }) => out.push(Input::Preedit(text, active_range_chars)),
                Event::Ime(ImeEvent::Commit(t)) => out.push(Input::Do(EditAction::Commit(t))),
                #[allow(deprecated)]
                Event::Ime(ImeEvent::Disabled) => out.push(Input::ImeOff),
                Event::WindowFocused(false) => {
                    out.push(Input::ImeOff);
                    i.events.push(Event::WindowFocused(false));
                }
                other => i.events.push(other),
            }
        }
        out
    })
}

fn text_keys(markdown: bool) -> impl Iterator<Item = (&'static str, Input)> {
    [
        (
            "editor.dup_up",
            Input::Do(EditAction::DuplicateLines { up: true }),
        ),
        (
            "editor.dup_down",
            Input::Do(EditAction::DuplicateLines { up: false }),
        ),
        (
            "editor.line_up",
            Input::Do(EditAction::MoveLines { up: true }),
        ),
        (
            "editor.line_down",
            Input::Do(EditAction::MoveLines { up: false }),
        ),
        ("editor.bold", Input::Do(EditAction::Format(Format::Bold))),
        (
            "editor.italic",
            Input::Do(EditAction::Format(Format::Italic)),
        ),
        ("editor.link", Input::Do(EditAction::Format(Format::Link))),
        ("editor.code", Input::Do(EditAction::Format(Format::Code))),
        ("editor.task", Input::Do(EditAction::Format(Format::Task))),
    ]
    .into_iter()
    .filter(move |(id, _)| markdown || !crate::keymap::markdown_only(id))
}

fn bound(km: &crate::keymap::Keymap, id: &str, key: egui::Key, m: egui::Modifiers) -> bool {
    km.editor_bindings(id).iter().any(|s| {
        let k = crate::keys_egui::shortcut_to_egui(s);
        k.logical_key == key && m.matches_logically(k.modifiers)
    })
}

fn key_input(key: egui::Key, m: egui::Modifiers) -> Option<Vec<Input>> {
    use egui::Key;
    let word = if m.ctrl || m.alt {
        Motion::Word
    } else {
        Motion::Char
    };
    let cmd_only = m.command && !m.alt && !m.shift;
    let nav = |n: Nav| vec![Input::Nav(n, m.shift)];
    Some(match key {
        Key::ArrowLeft | Key::ArrowRight => {
            let left = key == Key::ArrowLeft;
            nav(match (m.alt || m.ctrl, m.mac_cmd) {
                (true, _) => Nav::Text(if left {
                    Move::WordLeft
                } else {
                    Move::WordRight
                }),
                (_, true) => {
                    if left {
                        Nav::RowStart
                    } else {
                        Nav::RowEnd
                    }
                }
                _ => Nav::Text(if left { Move::Left } else { Move::Right }),
            })
        }
        Key::ArrowUp if m.command => nav(Nav::Text(Move::DocStart)),
        Key::ArrowDown if m.command => nav(Nav::Text(Move::DocEnd)),
        Key::ArrowUp => nav(Nav::Up),
        Key::ArrowDown => nav(Nav::Down),
        Key::Home if m.ctrl => nav(Nav::Text(Move::DocStart)),
        Key::End if m.ctrl => nav(Nav::Text(Move::DocEnd)),
        Key::Home => nav(Nav::RowStart),
        Key::End => nav(Nav::RowEnd),
        Key::PageUp => nav(Nav::Page(-1)),
        Key::PageDown => nav(Nav::Page(1)),
        Key::Tab if !m.command && !m.alt && !m.ctrl => vec![Input::Do(EditAction::Tab {
            outdent: m.shift,
            width: 2,
            spaces: true,
        })],
        Key::Delete if m.shift && cfg!(target_os = "windows") => return None,
        Key::Backspace | Key::Delete => vec![Input::Do(EditAction::Delete {
            motion: word,
            forward: key == Key::Delete,
        })],
        Key::Enter if m.shift && !m.command && !m.alt => vec![Input::Break],
        Key::Enter if !m.command && !m.alt => vec![Input::Do(EditAction::Newline)],
        Key::Z if m.command && !m.alt => vec![Input::Do(if m.shift {
            EditAction::Redo
        } else {
            EditAction::Undo
        })],
        Key::Y if cmd_only => vec![Input::Do(EditAction::Redo)],
        Key::X if cmd_only => vec![Input::Copy, Input::Do(EditAction::Cut)],
        Key::C | Key::Insert if cmd_only => vec![Input::Copy],
        Key::A if cmd_only => vec![Input::SelectAll],
        _ => return None,
    })
}

fn is_key_edit(a: &EditAction) -> bool {
    matches!(
        a,
        EditAction::Delete { .. }
            | EditAction::Newline
            | EditAction::Undo
            | EditAction::Redo
            | EditAction::Tab { .. }
            | EditAction::MoveLines { .. }
            | EditAction::DuplicateLines { .. }
            | EditAction::Format(_)
    )
}

fn history_now(ui: &Ui) -> std::time::Instant {
    history_clock(ui.input(|i| i.time))
}

fn history_clock(time: f64) -> std::time::Instant {
    static BASE: std::sync::OnceLock<(std::time::Instant, f64)> = std::sync::OnceLock::new();
    on_clock(
        *BASE.get_or_init(|| (std::time::Instant::now(), time)),
        time,
    )
}

fn on_clock((base, t0): (std::time::Instant, f64), time: f64) -> std::time::Instant {
    let by = std::time::Duration::from_secs_f64((time - t0).abs());
    if time < t0 {
        return base.checked_sub(by).unwrap_or(base);
    }
    base + by
}

fn shared(before: Option<(usize, usize)>, tx: &Transaction, old_len: usize) -> (usize, usize) {
    let (Some(first), Some(last)) = (tx.edits.first(), tx.edits.last()) else {
        return before.unwrap_or((old_len, 0));
    };
    let (p, s) = (first.range.start, old_len - last.range.end);
    before.map_or((p, s), |(bp, bs)| (bp.min(p), bs.min(s)))
}

const GLIDE_SECONDS: f64 = 0.12;

fn typewriter_y(r: Rect, view_h: f32, height: f32, max_y: f32) -> f32 {
    let h = if height.is_finite() {
        height.clamp(0.0, 1.0)
    } else {
        0.5
    };
    (r.center().y - view_h * h).clamp(0.0, max_y.max(0.0))
}

fn reveal_with(
    r: Rect,
    (x, y): (f32, f32),
    (view_w, view_h): (f32, f32),
    max_y: f32,
    typewriter: Option<f32>,
) -> (Option<f32>, Option<f32>) {
    let ty = match typewriter {
        Some(h) => typewriter_y(r, view_h, h, max_y),
        None => {
            let my = r.height().min(view_h / 4.0);
            let ty = if r.top() < y + my {
                r.top() - my
            } else if r.bottom() > y + view_h - my {
                r.bottom() + my - view_h
            } else {
                y
            };
            ty.clamp(0.0, max_y.max(0.0))
        }
    };
    let tx = reveal_x(r, x, view_w);
    (
        ((ty - y).abs() > 0.5).then_some(ty),
        ((tx - x).abs() > 0.5).then_some(tx),
    )
}

fn reveal_x(r: Rect, x: f32, view_w: f32) -> f32 {
    let mx = DRAG_SCROLL_EDGE.min(view_w / 4.0);
    let tx = if r.left() < x + mx {
        r.left() - mx
    } else if r.right() > x + view_w - mx {
        r.right() + mx - view_w
    } else {
        x
    };
    tx.max(0.0)
}

fn jump_x(r: Rect, x: f32, view_w: f32) -> Option<f32> {
    if r.left() >= x && r.right() <= x + view_w {
        return None;
    }
    let far = r.right() < x - view_w || r.left() > x + 2.0 * view_w;
    let tx = if far {
        (r.center().x - view_w / 2.0).max(0.0)
    } else {
        reveal_x(r, x, view_w)
    };
    ((tx - x).abs() > 0.5).then_some(tx)
}

fn refocus(
    entry: &mut Cached,
    ui: &Ui,
    view: &View,
    kind: FileKind,
    style: &EditorStyle,
    code: Option<&dyn CodeHighlighter>,
    decos: Option<Decos<'_>>,
) -> Option<f32> {
    let src = lazy_sections(
        entry.path,
        entry.big.as_ref(),
        kind,
        style,
        code,
        decos,
        entry.live.as_ref(),
        (entry.lang.as_deref(), Some(&entry.chunks)),
    );
    let src = src.as_ref().map(|s| s as &dyn Sections);
    entry.lines.refocus_with(ui, view, src).map(|l| l.shift)
}

fn touched(lines: &LineCache, reveal: &[Range<usize>]) -> Vec<(usize, usize)> {
    let seam = |i: usize, b: usize| i > 0 && lines.range(i - 1).is_some_and(|p| p.end >= b);
    reveal
        .iter()
        .map(|r| {
            let lo = lines.unit_of_byte(r.start);
            (
                if seam(lo, r.start) { lo - 1 } else { lo },
                lines.unit_of_byte(r.end),
            )
        })
        .collect()
}

fn long_lines(lines: &LineCache, reveal: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for u in reveal
        .iter()
        .flat_map(|r| [lines.unit_of_byte(r.start), lines.unit_of_byte(r.end)])
    {
        let l = lines.line_of_unit(u);
        let (mut a, mut z) = (u, u);
        while a > 0 && lines.line_of_unit(a - 1) == l {
            a -= 1;
        }
        while lines.range(z + 1).is_some() && lines.line_of_unit(z + 1) == l {
            z += 1;
        }
        if let (true, Some(x), Some(y)) = (a != z, lines.range(a), lines.range(z))
            && out.last() != Some(&(x.start..y.end))
        {
            out.push(x.start..y.end);
        }
    }
    out
}

fn near_bytes(lines: &LineCache, view: &View) -> Range<usize> {
    let at = |y: f32| lines.paragraph_at_y(y).and_then(|i| lines.range(i));
    match (at(view.y - view.h), at(view.y + 2.0 * view.h)) {
        (Some(a), Some(b)) => a.start..b.end,
        _ => 0..0,
    }
}

#[allow(clippy::too_many_arguments)]
fn restate(
    entry: &mut Cached,
    ui: &Ui,
    view: &View,
    kind: FileKind,
    style: &EditorStyle,
    code: Option<&dyn CodeHighlighter>,
    decos: Option<Decos<'_>>,
    text: &str,
    reveal: Option<(Vec<Range<usize>>, LookEnv<'_>)>,
    relaid: bool,
) -> Option<f32> {
    let mut changed = relaid && reveal.is_some();
    match reveal {
        None => {
            entry.live.take()?;
        }
        Some((reveal, mut env)) => {
            let near = near_bytes(&entry.lines, view);
            if entry
                .live
                .as_ref()
                .is_some_and(|l| l.source != env.source || l.boxes != env.boxes)
            {
                entry.live = None;
            }
            if let Some(l) = entry.live.as_mut() {
                (l.labels, l.code_lines) = (env.labels, env.code_lines);
            }
            let live = match entry.live.as_mut() {
                Some(l) => l,
                None => {
                    changed = true;
                    let mut l = Live::new(Vec::new());
                    l.source = env.source;
                    (l.boxes, l.labels, l.code_lines) = (env.boxes, env.labels, env.code_lines);
                    l.hold = true;
                    super::highlight::incremental_source_lazy(kind, style, code).find_blocks(
                        text,
                        &mut l,
                        ui.fonts_mut(|f| f.row_height(&style.font_id)),
                    );
                    entry.live.insert(l)
                }
            };
            if live.reveal != reveal {
                changed |= touched(&entry.lines, &live.reveal) != touched(&entry.lines, &reveal);
                if !live.reveal.is_empty() && std::mem::take(&mut live.hold) {
                    changed = true;
                }
                live.reveal = reveal;
                changed |= live.release_table_source();
            }
            let long = long_lines(&entry.lines, &live.reveal);
            if long != live.reveal_lines {
                live.reveal_lines = long;
                changed = true;
            }
            if std::mem::take(&mut live.waiting) || env.images.busy() {
                env.images.poll(ui.ctx());
            }
            let wait = env.images.take_wait();
            changed |= live.update_looks(text, near, &mut env) | std::mem::take(&mut live.stale);
            env.images.set_wait(wait);
            if !changed {
                return None;
            }
        }
    }
    let src = lazy_sections(
        entry.path,
        entry.big.as_ref(),
        kind,
        style,
        code,
        decos,
        entry.live.as_ref(),
        (entry.lang.as_deref(), Some(&entry.chunks)),
    )?;
    entry.lines.restate(ui, view, &src).map(|l| l.shift)
}

pub(super) fn show(ui: &mut Ui, state: &mut AppState, ti: usize) -> Option<Frame> {
    let take_focus = std::mem::take(&mut state.focus_editor);
    let mut tab = std::mem::replace(
        state.tabs.tabs.get_mut(ti)?,
        Tab::new(0, Default::default()),
    );
    let on_its_button = |id| ui.memory(|m| m.has_focus(crate::dock::tab_button_id(id)));
    let editor = &mut state.ui.editor;
    if editor.keys_on_tab == Some(tab.id) && on_its_button(tab.id) {
        editor.focused = Some((tab.id, tab.nav_gen));
    }
    let f = show_tab(ui, state, &mut tab, take_focus, None);
    state.tabs.tabs[ti] = tab;
    f
}

pub(super) fn focus_id(tab_id: u64, nav_gen: u64) -> egui::Id {
    egui::Id::NULL.with(("editor", tab_id, nav_gen))
}

struct Env<'a> {
    id: egui::Id,
    tab_id: u64,
    nav_gen: u64,
    kind: FileKind,
    style: EditorStyle,
    generation: u64,
    config: &'a AppConfig,
    keymap: &'a crate::keymap::Keymap,
    math: &'a dyn crate::services::MathRenderer,
    indexer: &'a Indexer,
    code: Option<&'a SyntectHighlighter>,
    nested: Option<&'a Nested>,
    read_only: bool,
    wrap_on: bool,
    live_mode: bool,
    source_boxes: bool,
    code_lines: bool,
    labels: super::live::Labels,
    follows_preview: bool,
    show_numbers: bool,
    numbers_w: f32,
    diff_marks: Arc<[gutter::DiffMark]>,
    gutter_w: f32,
    fold_w: f32,
    inset: f32,
    avail_w: f32,
    wrap: f32,
    view_w: f32,
    view_h: f32,
    end_pad: f32,
    block_w: f32,
    plugin_center_caret_y: Option<f32>,
    switched_on: bool,
    #[cfg(feature = "plugins")]
    plugin_glyph_subs: &'a [[String; 2]],
    #[cfg(feature = "plugins")]
    plugin_ctx: Option<crate::plugin_gpu::PluginRenderCtx<'a>>,
}

impl Env<'_> {
    fn code_hl(&self) -> Option<&dyn CodeHighlighter> {
        self.code.map(|c| c as &dyn CodeHighlighter)
    }
}

struct Pass<'a> {
    ui: &'a Ui,
    env: &'a Env<'a>,
    decos: Option<Decos<'a>>,
    note: &'a std::path::Path,
    doc: &'a mut Doc,
    sel: &'a mut Selections,
    composition: &'a mut Option<Composition>,
    entry: &'a mut Cached,
    range: &'a mut Option<Range<usize>>,
    scroll: &'a mut PaneScroll,
    status: &'a mut Status,
}

#[derive(Default)]
struct Typed {
    known: Option<(usize, usize)>,
    applied: Vec<Transaction>,
    moved: bool,
    show: Option<usize>,
    deferred: Vec<Input>,
    enter: Option<(usize, bool, Sel)>,
    leave: Option<bool>,
    has_focus: bool,
    layout_current: bool,
}

impl Typed {
    fn edited(&self) -> bool {
        !self.applied.is_empty()
    }
}

struct Laid {
    view: View,
    prefetch_skipped: bool,
    pin_bottom: bool,
}

struct Painted {
    origin: Pos2,
    viewport: Rect,
    #[cfg(feature = "plugins")]
    full: Rect,
    response: Option<Response>,
    visible: Range<usize>,
    hunk_click: Option<gutter::DiffMark>,
    embeds: Vec<super::embed::EmbedBox>,
    toggle: Option<usize>,
    fold: Option<usize>,
    new_sel: Option<Selections>,
    autoscroll: Option<f32>,
    live_painted: usize,
    math_labels: Vec<(Rect, String)>,
    live_waiting: bool,
    live_edit: Option<(usize, bool)>,
    table_op: Option<(usize, iron_sheets_md::table::Op)>,
    resize: Option<super::live::ImageResize>,
    remote: Vec<iron_sheets_app_core::command::Command>,
    #[cfg(feature = "pdf-view")]
    open_pdf: Option<super::live::OpenPdf>,
    #[cfg(feature = "collab")]
    comment: Option<(u64, u64)>,
    #[cfg(feature = "plugins")]
    plugin_cmds: Vec<(String, String)>,
}

pub(super) fn show_tab(
    ui: &mut Ui,
    state: &mut AppState,
    tab: &mut Tab,
    take_focus: bool,
    nested: Option<&Nested>,
) -> Option<Frame> {
    #[cfg(feature = "codehl")]
    let code = state
        .modules
        .enabled(iron_sheets_app_core::modules::CODEHL)
        .then(|| SyntectHighlighter::shared(&state.waker));
    #[cfg(not(feature = "codehl"))]
    let code: Option<Arc<SyntectHighlighter>> = None;
    let AppState {
        docs,
        ui: ustate,
        modules,
        status,
        #[cfg(feature = "collab")]
        collab,
        config,
        workspace,
        tree,
        indexer,
        ..
    } = state;
    let (theme, editor) = (&mut ustate.theme, &mut ustate.editor);
    let images = (!docs.is_untitled(&tab.path)).then(|| {
        (
            paste_image::attachment_dir(config, &tab.path, &workspace.roots).0,
            tab.path.parent().map(PathBuf::from).unwrap_or_default(),
        )
    });
    let doc = docs.get_mut(&tab.path)?;
    let read_only = doc.read_only || nested.is_some_and(|n| n.read_only);
    let mut range = nested.and_then(|n| n.range.clone());
    let prev_sel = tab.sel.primary_range();
    let prev_head = tab.sel.primary().head;
    let prev_ver = doc.version;
    sync_sel(tab, doc);
    let id = focus_id(tab.id, tab.nav_gen);
    if nested.is_none() && ui.memory(|m| m.has_focus(id)) {
        editor.last_typed_in = Some(id);
    }
    let kind = match doc.kind {
        FileKind::Svg | FileKind::Html | FileKind::D2 => FileKind::Other,
        k => k,
    };
    if kind == FileKind::Markdown && !read_only {
        let source = tab.view != ViewMode::Live;
        let at = tab.sel.primary().head;
        let text = &doc.text;
        let sel = (tab.sel.ranges().len() == 1).then(|| tab.sel.primary_range());
        let before = tab.sel.clone();
        let map = |v: u64, s: &Selections| doc.map_selections(v, s);
        let here = Here {
            id,
            sel: &mut tab.sel,
            map: &map,
        };
        let saved = rich_paste(
            ui,
            (here, doc.version, status),
            (editor.clip_html, images),
            || iron_sheets_md::paste_as_text(text, at, source),
            |p| iron_sheets_md::link_paste(text, sel.clone()?, p),
            |md, s| {
                let one = (s.ranges().len() == 1).then(|| s.primary_range())?;
                iron_sheets_md::paste_in_item(text, one, md)
            },
            |md, s| {
                let one = (source && s.ranges().len() == 1).then(|| s.primary_range())?;
                iron_sheets_md::paste_on_line(text, one, md)
            },
        );
        for f in saved {
            if let Some(dir) = f.parent() {
                tree.invalidate(dir);
            }
            indexer.file_changed(f.clone());
            ustate.md_preview.images_mut().note_created(f);
        }
        if tab.sel != before {
            tab.cursor = Some(tab.sel.primary_range());
        }
    }
    let show_numbers = state.config.show_line_numbers && nested.is_none();
    let numbers_w = if show_numbers {
        gutter::width(ui, &theme.editor.font_id, doc.line_index().lines())
    } else {
        0.0
    };
    #[cfg(feature = "git")]
    let diff_marks = if nested.is_some() {
        Arc::from([])
    } else {
        super::diff_marks(ui, modules, &tab.path, doc)
    };
    #[cfg(not(feature = "git"))]
    let diff_marks: Arc<[gutter::DiffMark]> = Arc::from([]);
    let fold_w = if kind == FileKind::Markdown && nested.is_none() {
        super::fold::FOLD_W
    } else {
        0.0
    };
    let gutter_w = numbers_w
        + fold_w
        + if diff_marks.is_empty() {
            0.0
        } else {
            gutter::DIFF_W
        };
    let mut scroll = std::mem::take(&mut tab.editor_scroll);
    scroll.map = ScrollMap::default();
    let entry = editor
        .cache
        .entry(tab.id)
        .or_insert_with(super::empty_entry);
    if kind == FileKind::Other {
        let first = doc.text.lines().next().unwrap_or("");
        let lang = iron_sheets_core::kind::code_lang(&tab.path, first);
        if entry.lang != lang {
            entry.lang = lang;
            entry.lines.clear();
            entry.ver = None;
            entry.key.2 = u64::MAX;
        }
    }
    let coloured = kind == FileKind::Markdown || entry.lang.is_some();
    note_context_menu(ui, &tab.cursor, entry, doc);
    entry.view.run = editor.run.take_if(|r| r.0 == id).map(|r| r.1);
    let passive = editor.passive && nested.is_none();
    let frame_nr = ui.ctx().cumulative_frame_nr();
    let typewriter_on = state.config.typewriter;
    let off = std::mem::replace(
        &mut entry.view.typewriter_off,
        (!typewriter_on).then_some(frame_nr),
    );
    let switched_on =
        typewriter_on && nested.is_none() && !passive && off.is_some_and(|f| f + 1 >= frame_nr);
    let pending = jump(
        ui,
        id,
        (nested.is_none(), passive),
        doc,
        tab,
        entry,
        &mut editor.focused,
        take_focus || switched_on,
    );

    let (plugin_col_w, plugin_center_caret_y, plugin_glyph_subs) = {
        #[cfg(feature = "plugins")]
        {
            modules
                .get::<iron_sheets_app_core::plugins::PluginHost>(
                    iron_sheets_app_core::modules::PLUGINS,
                )
                .map_or((None, None, &[][..]), |h| {
                    let s = h.editor_style();
                    (
                        s.column_max_width,
                        s.center_caret_y,
                        s.glyph_substitutions.as_deref().unwrap_or(&[]),
                    )
                })
        }
        #[cfg(not(feature = "plugins"))]
        {
            (None::<f32>, None::<f32>, &[][..] as &[[String; 2]])
        }
    };
    #[cfg(not(feature = "plugins"))]
    let _ = plugin_glyph_subs;
    let config = &state.config;
    let avail_w = ui.available_width();
    let col_w = avail_w - entry.view.wrap_delta - gutter_w;
    let inset = if config.editor_wrap && nested.is_none() {
        if let Some(max_w) = plugin_col_w {
            ((col_w - max_w) * 0.5).max(0.0)
        } else if config.editor_readable_width && !config.preview_full_width {
            readable_inset(col_w)
        } else {
            0.0
        }
    } else {
        0.0
    };
    let wrap = if config.editor_wrap {
        (col_w - 2.0 * inset).max(32.0)
    } else {
        f32::INFINITY
    };
    let view_w = (col_w - 2.0 * inset).max(1.0);
    let view_h = if scroll.viewport_h > 1.0 {
        scroll.viewport_h
    } else {
        ui.available_height()
    };
    let pad = |f: f32| {
        if nested.is_none() && f.is_finite() {
            view_h * f.clamp(0.0, 0.9)
        } else {
            0.0
        }
    };
    let end_f = if plugin_center_caret_y.is_some() {
        config.end_space.max(0.5)
    } else {
        config.end_space
    };
    let top_f = if plugin_center_caret_y.is_some() {
        config.top_space.max(0.5)
    } else {
        config.top_space
    };
    let end_pad = pad(end_f);
    entry.lines.set_top(pad(top_f).round());
    super::highlight::set_math_syntax(config.math_in_markdown.then_some(config.math_syntax));
    let env = Env {
        id,
        tab_id: tab.id,
        nav_gen: tab.nav_gen,
        kind,
        style: theme.editor.clone(),
        generation: theme.generation,
        config,
        keymap: &state.keymap,
        math: if config.math_in_markdown {
            &*state.math
        } else {
            &crate::services::NoMath
        },
        indexer: &state.indexer,
        code: code.as_deref().filter(|_| coloured),
        nested,
        read_only,
        wrap_on: config.editor_wrap,
        live_mode: super::live_mode(&state.config, tab, kind),
        source_boxes: tab.view == ViewMode::Source
            && kind == FileKind::Markdown
            && config.embed_in_source,
        code_lines: tab.view != ViewMode::Live
            && kind == FileKind::Markdown
            && config.source_code_bg == iron_sheets_core::config::SourceCodeBg::Line,
        labels: {
            let auto = config.math_syntax == iron_sheets_core::config::MathSyntax::Auto;
            let on = tab.view != ViewMode::Live
                && kind == FileKind::Markdown
                && config.math_in_markdown
                && config.math_badge_source
                && (auto || !config.math_badge_auto_only);
            super::live::Labels {
                block: on && config.math_badge_block,
                inline: on && config.math_badge_inline,
                syntax: config.math_syntax,
            }
        },
        follows_preview: config.sync_scroll && editor.beside_preview && nested.is_none(),
        show_numbers,
        numbers_w,
        diff_marks,
        gutter_w,
        fold_w,
        inset,
        avail_w,
        wrap,
        view_w,
        view_h,
        end_pad,
        block_w: if wrap.is_finite() { wrap } else { view_w },
        plugin_center_caret_y,
        switched_on,
        #[cfg(feature = "plugins")]
        plugin_glyph_subs: if kind == FileKind::Markdown {
            plugin_glyph_subs
        } else {
            &[]
        },
        #[cfg(feature = "plugins")]
        plugin_ctx: modules
            .get::<iron_sheets_app_core::plugins::PluginHost>(
                iron_sheets_app_core::modules::PLUGINS,
            )
            .map(|host| crate::plugin_gpu::PluginRenderCtx {
                host,
                assets: &ustate.plugin_assets,
                gpu: &ustate.plugin_gpu,
                frame: &ustate.gpu_frame,
            }),
    };
    let decos = (kind == FileKind::Markdown && modules.decorates()).then_some(Decos {
        reg: &*modules,
        path: &tab.path,
        surface: super::surface_bit(env.live_mode),
    });
    let mut pass = Pass {
        ui,
        env: &env,
        decos,
        note: &tab.path,
        doc: &mut *doc,
        sel: &mut tab.sel,
        composition: &mut tab.composition,
        entry: &mut *entry,
        range: &mut range,
        scroll: &mut scroll,
        status: &mut state.status,
    };
    let typed = run_input(&mut pass, pending.is_some());
    #[cfg(feature = "plugins")]
    {
        let ins = typed
            .applied
            .iter()
            .flat_map(|t| &t.edits)
            .any(|e| e.insert.chars().any(|c| c != '\n' && c != '\r'));
        let del = typed
            .applied
            .iter()
            .flat_map(|t| &t.edits)
            .any(|e| !e.range.is_empty());
        pass.entry.view.gpu_edit = (ins, del);
    }
    if !pass.doc.folds.is_empty()
        && nested.is_none()
        && (pending.is_some() || typed.moved || typed.edited())
    {
        let d = &mut *pass.doc;
        d.folds.reveal(&d.text, d.version, pass.sel.primary().head);
    }
    tab.sel_version = pass.doc.version;
    if pass
        .composition
        .as_ref()
        .is_some_and(|c| c.at > pass.doc.text.len() || !pass.doc.text.is_char_boundary(c.at))
    {
        *pass.composition = None;
    }
    let laid = lay_out(
        &mut pass,
        pending,
        &typed,
        ustate.md_preview.images_mut(),
        #[cfg(feature = "pdf-view")]
        &mut ustate.pdf_preview,
    );

    #[cfg(feature = "collab")]
    let (peers, notes) = (
        peers(collab, &tab.path, doc),
        comment_marks(collab, &tab.path, doc),
    );
    #[cfg(not(feature = "collab"))]
    let (peers, notes) = (Vec::new(), Vec::new());
    let (mut p, content_h, inner, area) = pane(
        ui,
        &env,
        doc,
        entry,
        (&mut editor.live_tex, ustate.md_preview.images_mut()),
        tab,
        &mut scroll,
        (&peers, &notes),
        decos,
    );
    #[cfg(feature = "collab")]
    if let Some((s, c)) = p.comment.take() {
        state
            .commands
            .push(iron_sheets_app_core::command::Command::Collab(
                iron_sheets_app_core::collab::session::Op::ShowComment(s, c),
            ));
    }
    state.commands.append(&mut p.remote);
    editor.live_painted = p.live_painted;
    editor.math_labels = std::mem::take(&mut p.math_labels);
    #[cfg(feature = "pdf-view")]
    if let Some(open) = p.open_pdf.take() {
        state
            .commands
            .push(iron_sheets_app_core::command::Command::OpenPdf {
                path: open.path,
                page: Some(open.page),
                selection: open.selection,
                new_tab: open.new_tab,
            });
    }
    if let Some(op) = p
        .toggle
        .and_then(|at| iron_sheets_md::edit::toggle_task(&doc.text, at))
    {
        let tx = Transaction {
            edits: vec![iron_sheets_app_core::editor::transaction::Edit {
                range: op.range,
                insert: op.insert,
            }],
            select: None,
            origin: Origin::Command,
        };
        state
            .commands
            .push(iron_sheets_app_core::command::Command::Apply(
                tab.path.clone(),
                tx,
            ));
    }
    if let Some(r) = p.resize.take() {
        let tx = Transaction {
            edits: vec![super::live::resize_edit(&doc.text, r)],
            select: None,
            origin: Origin::Command,
        };
        state
            .commands
            .push(iron_sheets_app_core::command::Command::Apply(
                tab.path.clone(),
                tx,
            ));
    }
    if std::mem::take(&mut entry.view.append_line) {
        state.commands.push(append_line(&tab.path, doc.text.len()));
    }
    if let Some(t) = entry.view.source_table.take()
        && let Some(l) = entry.live.as_mut()
    {
        l.show_table_source(t);
    }
    if let Some((at, table)) = p.live_edit {
        if table && let Some(l) = entry.live.as_mut() {
            l.show_table_source(at);
        }
        p.new_sel = Some(Selections::caret(at));
    }
    if let Some((at, op)) = p.table_op {
        p.new_sel = Some(Selections::caret(at));
        state
            .commands
            .push(iron_sheets_app_core::command::Command::Table(op));
    }
    if let Some(h) = p.fold {
        state
            .commands
            .push(iron_sheets_app_core::command::Command::Fold(
                iron_sheets_app_core::fold::FoldOp::At(tab.path.clone(), h),
            ));
    }
    tab.editor_scroll = scroll;
    let pointer_sel = p.new_sel.is_some();
    take_pointer_sel(ui, doc, tab, p.new_sel.take());
    tab.editor_scroll.touched |=
        typed.moved || typed.show.is_some() || typed.edited() || pointer_sel;
    let caret_moved = pending.is_some()
        || typed.moved
        || typed.edited()
        || pointer_sel
        || tab.sel.primary().head != prev_head
        || tab.sel.primary_range() != prev_sel
        || doc.version != prev_ver;
    report_scroll(
        ui,
        &env,
        &doc.text,
        &tab.sel,
        caret_moved,
        &mut tab.editor_scroll,
        entry,
        &laid,
        p.autoscroll,
        inner,
    );
    #[cfg(feature = "collab")]
    if nested.is_none() && !peers.is_empty() {
        let marks = state.config.collab_scrollbar_marks;
        peer_edges(
            ui,
            (&doc.text, env.wrap_on, env.view_w),
            entry,
            &peers,
            &mut tab.editor_scroll,
            area,
            marks,
        );
    }
    #[cfg(not(feature = "collab"))]
    let _ = area;
    let cursor_rect = paint_carets(
        ui,
        &env,
        &doc.text,
        &tab.sel,
        entry,
        &mut editor.caret,
        &p,
        typed.edited(),
    );
    #[cfg(feature = "plugins")]
    {
        for (cmd_id, arg) in std::mem::take(&mut p.plugin_cmds) {
            state
                .commands
                .push(iron_sheets_app_core::command::Command::Plugin {
                    id: Arc::from(cmd_id),
                    arg,
                });
        }
        if nested.is_none()
            && modules
                .get::<iron_sheets_app_core::plugins::PluginHost>(
                    iron_sheets_app_core::modules::PLUGINS,
                )
                .is_some_and(|h| h.wants_viewport() || h.wants_input())
        {
            editor.plugin_snap = Some(collect_plugin_snap(
                ui,
                tab,
                doc,
                entry,
                &p,
                cursor_rect,
                content_h,
                &mut editor.link_hover,
                env.live_mode,
            ));
        } else if nested.is_none() {
            editor.plugin_snap = None;
            editor.link_hover = None;
        }
    }
    let span = match nested.and(range.as_ref()) {
        Some(r) => span_of(&entry.lines, r).map_or(0.0, |(t, b)| b - t),
        None => content_h,
    };
    let Painted {
        origin,
        viewport,
        response,
        visible,
        hunk_click,
        embeds,
        ..
    } = p;
    Some(Frame {
        origin,
        viewport,
        response: response?,
        cursor_rect,
        visible,
        hunk_click,
        embeds,
        enter: typed.enter,
        leave: typed.leave,
        span,
    })
}

fn sync_sel(tab: &mut Tab, doc: &Doc) {
    if tab.cursor != Some(tab.sel.primary_range()) {
        let clamp = |b: usize| floor_boundary(&doc.text, b).min(doc.text.len());
        tab.sel = Selections::new(
            tab.cursor
                .iter()
                .map(|r| Sel::new(clamp(r.start), clamp(r.end)))
                .collect(),
            0,
        );
    } else {
        tab.follow(doc);
    }
    tab.sel_version = doc.version;
}

fn take_pointer_sel(ui: &Ui, doc: &mut Doc, tab: &mut Tab, new: Option<Selections>) {
    if let Some(s) = new {
        doc.close_history_group();
        if tab.composition.take().is_some() {
            ui.memory_mut(egui::Memory::interrupt_ime);
        }
        tab.sel = s;
    }
    tab.cursor = Some(tab.sel.primary_range());
}

fn note_context_menu(ui: &Ui, cursor: &Option<Range<usize>>, entry: &Cached, doc: &Doc) {
    if ui.input(|i| i.pointer.secondary_pressed()) {
        let sel = cursor.clone();
        ui.data_mut(|d| d.insert_temp(super::features::ctxmenu::press_sel_id(), sel));
    }
    ui.data_mut(|d| d.remove_temp::<bool>(super::features::ctxmenu::no_scroll_id()));
    if let Some(p) = ui.input(|i| {
        i.pointer
            .secondary_pressed()
            .then(|| i.pointer.interact_pos())
            .flatten()
    }) {
        let canvas = Canvas {
            live: entry.live.as_ref(),
            lines: &entry.lines,
            text: &doc.text,
            origin: entry.view.origin,
        };
        let table = entry.ver.is_some_and(|v| v.1 == doc.version)
            && canvas
                .byte_at(p)
                .zip(entry.live.as_ref())
                .is_some_and(|(b, l)| l.table_at(&doc.text, b).is_some());
        ui.data_mut(|d| d.insert_temp(super::features::ctxmenu::in_table_id(), table));
    }
}

#[allow(clippy::too_many_arguments)]
fn jump(
    ui: &Ui,
    id: egui::Id,
    (top_level, passive): (bool, bool),
    doc: &mut Doc,
    tab: &mut Tab,
    entry: &mut Cached,
    focused: &mut Option<(u64, u64)>,
    take_focus: bool,
) -> Option<usize> {
    let len = doc.text.len();
    let pending = tab.pending_cursor.take().map(|r| {
        let (a, b) = (
            floor_boundary(&doc.text, r.start).min(len),
            floor_boundary(&doc.text, r.end).min(len),
        );
        tab.sel = Selections::new(vec![Sel::new(a, b)], 0);
        entry.view.gesture = None;
        a
    });
    if top_level && !passive && !ui.is_enabled() {
        *focused = None;
    } else if top_level && !passive && (take_focus || *focused != Some((tab.id, tab.nav_gen))) {
        if ui.memory(|m| m.allows_interaction(ui.layer_id())) {
            *focused = Some((tab.id, tab.nav_gen));
            ui.memory_mut(|m| m.request_focus(id));
        } else {
            *focused = None;
        }
    }
    let quiet = pending.is_some_and(|at| super::take_quiet(ui.ctx(), tab.id, at));
    if pending.is_some() && !passive {
        if !quiet {
            ui.memory_mut(|m| m.request_focus(id));
        }
        doc.close_history_group();
        if tab.composition.take().is_some() {
            ui.memory_mut(egui::Memory::interrupt_ime);
        }
    }
    pending
}

fn repad_left_table(env: &Env<'_>, doc: &mut Doc, sel: &mut Selections, entry: &mut Cached) {
    let nav_gen = env.nav_gen;
    if entry.view.table.is_some_and(|t| t.2 != nav_gen) {
        entry.view.table = None;
    }
    if env.live_mode
        && !env.read_only
        && !entry.view.dragging
        && entry
            .ver
            .is_some_and(|v| v.0 == nav_gen && v.1 == doc.version)
        && let Some(l) = entry.live.as_ref()
    {
        let now = l
            .table_at(&doc.text, sel.primary().head)
            .map(|(r, k)| (r.start, k, nav_gen, false));
        if entry.view.table.map(|t| t.0) != now.map(|t| t.0) {
            if let Some(tx) = entry
                .view
                .table
                .filter(|t| t.3)
                .and_then(|(s, k, ..)| repad(l, &doc.text, s, k))
            {
                let mapped = sel.map(&tx);
                if doc.apply(tx).is_ok() {
                    *sel = mapped;
                }
            }
            entry.view.table = now;
        }
    }
}

fn run_input(p: &mut Pass<'_>, jumped: bool) -> Typed {
    let (ui, env, id) = (p.ui, p.env, p.env.id);
    let frame_nr = ui.ctx().cumulative_frame_nr();
    let kept = ui.memory(|m| m.has_focus(id))
        && ui.input(|i| i.focused)
        && p.entry.view.last_frame + 1 >= frame_nr;
    p.entry.view.last_frame = frame_nr;
    if !kept {
        *p.composition = None;
    }
    repad_left_table(env, p.doc, p.sel, p.entry);
    let mut out = Typed {
        layout_current: p
            .entry
            .ver
            .is_some_and(|v| v.0 == env.nav_gen && v.1 == p.doc.version),
        ..Typed::default()
    };
    if let Some(r) = &*p.range {
        *p.sel = clamp_sel(p.sel, r);
    }
    let in_cell0 = env.live_mode && grid_cell(p.entry.live.as_ref(), p.sel).is_some();
    let own_esc = p.sel.ranges().len() > 1 || in_cell0;
    if ui.memory(|m| m.has_focus(id)) {
        let escape = env.nested.is_some() || own_esc;
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    tab: true,
                    escape,
                },
            );
        });
    } else {
        p.entry.view.deferred.clear();
    }
    let markdown = env.kind == FileKind::Markdown;
    let asked = p.entry.view.run.take();
    if asked.is_some() && env.read_only {
        p.status.info(tr("The note is read-only"));
    }
    if let Some(run) = asked.and_then(|id| text_keys(markdown).find(|k| k.0 == id)) {
        ui.memory_mut(|m| m.request_focus(id));
        p.entry.view.deferred.push(run.1);
    }
    out.has_focus = ui.memory(|m| m.has_focus(id));
    let mut middle = take_middle(p, out.has_focus);
    let access = take_access(p);
    if jumped {
        let own = |pos: Pos2| {
            Canvas {
                live: p.entry.live.as_ref(),
                lines: &p.entry.lines,
                text: &p.doc.text,
                origin: p.entry.view.origin,
            }
            .cursor_at(pos)
            .is_some()
        };
        let mut keep = access;
        keep.append(&mut middle);
        if out.has_focus {
            keep.extend(take_input(ui, id, env.keymap, markdown, own_esc, &own));
        }
        if !keep.is_empty() {
            p.entry.view.deferred.extend(keep);
            ui.ctx().request_repaint();
        }
    } else if out.has_focus || !middle.is_empty() || !access.is_empty() {
        let mut inputs = std::mem::take(&mut p.entry.view.deferred);
        let own = |pos: Pos2| {
            Canvas {
                live: p.entry.live.as_ref(),
                lines: &p.entry.lines,
                text: &p.doc.text,
                origin: p.entry.view.origin,
            }
            .cursor_at(pos)
            .is_some()
        };
        inputs.extend(access);
        inputs.append(&mut middle);
        if out.has_focus {
            inputs.extend(take_input(ui, id, env.keymap, markdown, own_esc, &own));
        }
        run_queue(p, &mut out, inputs, in_cell0);
    }
    if out.edited() {
        p.entry.view.gesture = None;
    }
    if let Some(r) = &*p.range {
        *p.sel = clamp_sel(p.sel, r);
    }
    if !out.deferred.is_empty() {
        p.entry.view.deferred = std::mem::take(&mut out.deferred);
        ui.ctx().request_repaint();
    }
    out
}

fn take_middle(p: &Pass<'_>, has_focus: bool) -> Vec<Input> {
    let ui = p.ui;
    let middle = if has_focus || p.env.read_only {
        Vec::new()
    } else {
        let area = p.entry.view.clip;
        let canvas = Canvas {
            live: p.entry.live.as_ref(),
            lines: &p.entry.lines,
            text: &p.doc.text,
            origin: p.entry.view.origin,
        };
        ui.input_mut(|i| {
            let mut v = Vec::new();
            i.events.retain(|e| match e {
                egui::Event::MiddleClickPaste { pos, text }
                    if area.is_some_and(|a| a.contains(*pos))
                        && canvas.cursor_at(*pos).is_some() =>
                {
                    v.push(Input::PasteAt(*pos, text.clone()));
                    false
                }
                _ => true,
            });
            v
        })
    };
    if !middle.is_empty() {
        ui.memory_mut(|m| m.request_focus(p.env.id));
    }
    middle
}

fn run_queue(p: &mut Pass<'_>, out: &mut Typed, inputs: Vec<Input>, in_cell0: bool) {
    let (ui, env) = (p.ui, p.env);
    let now = history_now(ui);
    let mut queue: std::collections::VecDeque<Input> = inputs.into();
    while let Some(input) = queue.pop_front() {
        let in_table = matches!(
            &input,
            Input::Break
                | Input::Collapse
                | Input::Clip { .. }
                | Input::Do(
                    EditAction::Tab { .. }
                        | EditAction::Newline
                        | EditAction::Paste(_)
                        | EditAction::Delete { .. }
                )
        ) || matches!(&input, Input::Do(EditAction::Insert(t)) if t.contains('|'));
        let fresh = out.layout_current && !out.edited();
        if !out.deferred.is_empty() || (in_cell0 && in_table && !fresh) {
            out.deferred.push(input);
            continue;
        }
        match input {
            Input::Nav(nav, extend) => key_nav(p, out, nav, extend, fresh),
            Input::Copy => {
                let block =
                    cell_block_text(p.entry.live.as_ref().filter(|_| fresh), &p.doc.text, p.sel);
                let s = block.unwrap_or_else(|| action::selected_text(&p.doc.text, p.sel));
                if !s.is_empty() {
                    ui.ctx().copy_text(s);
                }
            }
            Input::Clip { cut } => {
                let in_cell = grid_cell(p.entry.live.as_ref().filter(|_| fresh), p.sel).is_some();
                let Some(lines) = action::whole_lines(&p.doc.text, p.sel).filter(|_| !in_cell)
                else {
                    if cut {
                        queue.push_front(Input::Do(EditAction::Cut));
                    }
                    queue.push_front(Input::Copy);
                    continue;
                };
                let lines = match &*p.range {
                    Some(r) => clamp_sel(&lines, r),
                    None => lines,
                };
                let mut s: String = lines
                    .ranges()
                    .iter()
                    .filter_map(|s| p.doc.text.get(s.range()))
                    .collect();
                if !s.is_empty() {
                    if !s.ends_with('\n') {
                        s.push('\n');
                    }
                    copy_line(ui.ctx(), s);
                }
                if cut && !env.read_only {
                    *p.sel = lines;
                    queue.push_front(Input::Do(EditAction::Cut));
                }
            }
            Input::Collapse if p.sel.ranges().len() == 1 => {
                if let Some((r, _)) = p
                    .entry
                    .live
                    .as_ref()
                    .filter(|_| fresh)
                    .and_then(|l| l.table_at(&p.doc.text, p.sel.primary().head))
                {
                    let b = p
                        .doc
                        .text
                        .get(r.end..)
                        .and_then(|t| t.find('\n'))
                        .map_or(p.doc.text.len(), |n| r.end + n + 1);
                    *p.sel = Selections::caret(b);
                    p.entry.view.pref = None;
                    p.entry.view.gesture = None;
                    p.doc.close_history_group();
                    out.moved = true;
                }
            }
            Input::Break => {
                if p.composition.is_none() {
                    let cell = grid_cell(p.entry.live.as_ref().filter(|_| fresh), p.sel).is_some();
                    queue.push_front(Input::Do(if cell {
                        EditAction::Insert("<br>".into())
                    } else {
                        EditAction::Newline
                    }));
                }
            }
            Input::AddCaret { .. }
            | Input::SelectNext
            | Input::SelectOccurrences
            | Input::UndoCaret
            | Input::Collapse => {
                if p.composition.is_some() {
                    continue;
                }
                let bounds = p.range.clone().unwrap_or(0..p.doc.text.len());
                let next = match input {
                    Input::AddCaret { below } => multi::add_caret(&p.doc.text, p.sel, below),
                    Input::SelectNext => multi::select_next(&p.doc.text, p.sel, bounds),
                    Input::SelectOccurrences => multi::select_all(&p.doc.text, p.sel, bounds),
                    Input::UndoCaret => match p.entry.view.caret_undo.pop() {
                        Some(s) => s,
                        None => continue,
                    },
                    _ => multi::collapse(p.sel),
                };
                if matches!(
                    input,
                    Input::AddCaret { .. } | Input::SelectNext | Input::SelectOccurrences
                ) && next != *p.sel
                {
                    p.entry.view.caret_undo.push(p.sel.clone());
                }
                if p.range.as_ref().is_some_and(|r| {
                    next.ranges()
                        .iter()
                        .any(|s| s.range().start < r.start || s.range().end > r.end)
                }) {
                    continue;
                }
                p.entry.view.closers.forget();
                p.entry.view.gesture = None;
                p.entry.view.pref = None;
                *p.sel = next;
                p.doc.close_history_group();
                out.moved = true;
            }
            Input::SelectAll => {
                *p.sel = Selections::single(0..p.doc.text.len());
                p.entry.view.gesture = None;
                p.doc.close_history_group();
            }
            Input::PasteAt(pos, text) => {
                if env.read_only || p.composition.is_some() {
                    continue;
                }
                if !fresh {
                    out.deferred.push(Input::PasteAt(pos, text));
                    continue;
                }
                let at = Canvas {
                    live: p.entry.live.as_ref(),
                    lines: &p.entry.lines,
                    text: &p.doc.text,
                    origin: p.entry.view.origin,
                }
                .byte_at(pos);
                if let Some(at) = at {
                    *p.sel = Selections::caret(at);
                    p.entry.view.gesture = None;
                    p.entry.view.pref = None;
                    p.doc.close_history_group();
                    queue.push_front(Input::Do(EditAction::Paste(text)));
                }
            }
            Input::Preedit(text, active) if !env.read_only => {
                Composition::preedit(p.composition, p.sel.primary_range().start, &text, active);
            }
            Input::Preedit(..) => {}
            Input::Show(at) => out.show = Some(at),
            Input::Select(anchor, head) => {
                let outside = |b| p.range.as_ref().is_some_and(|r| b < r.start || b > r.end);
                let hidden = |b| {
                    p.entry.live.as_ref().is_some_and(|l| {
                        l.table_at(&p.doc.text, b).is_some() && l.grid_cell(b).is_none()
                    })
                };
                if p.composition.is_some()
                    || [anchor, head].into_iter().any(|b| outside(b) || hidden(b))
                {
                    continue;
                }
                *p.sel = Selections::new(vec![Sel::new(anchor, head)], 0);
                p.entry.view.pref = None;
                p.entry.view.gesture = None;
                p.entry.view.caret_undo.clear();
                p.doc.close_history_group();
                out.moved = true;
            }
            Input::ImeOff => *p.composition = None,
            Input::Do(a) => {
                p.entry.view.caret_undo.clear();
                let above = match &a {
                    EditAction::Paste(t)
                        if t.len() <= MAX_PASTE
                            && p.sel.ranges().len() == 1
                            && p.sel.primary().is_empty()
                            && !env.read_only
                            && p.composition.is_none()
                            && ui
                                .data(|d| d.get_temp::<LineClip>(line_clip()))
                                .is_some_and(|c| c.0 == action::normalize_paste(t))
                            && grid_cell(p.entry.live.as_ref().filter(|_| fresh), p.sel)
                                .is_none() =>
                    {
                        let head = p.sel.primary().head;
                        let line = iron_sheets_md::edit::line_start(&p.doc.text, head);
                        let line = line.max(p.range.as_ref().map_or(0, |r| r.start));
                        let t = action::normalize_paste(t);
                        let fit = iron_sheets_md::paste_on_line(&p.doc.text, line..line, &t);
                        let t = fit.filter(|_| env.live_mode).unwrap_or_else(|| t.into());
                        Some((line, head + t.len(), t))
                    }
                    _ => None,
                };
                if let Some((line, caret, t)) = above {
                    let edits = iron_sheets_md::table::Edits {
                        edits: vec![(line..line, t)],
                        caret,
                    };
                    let a = EditAction::Edits(edits, Origin::Paste);
                    key_edit(p, out, a, fresh, now);
                    p.doc.folds.reveal(&p.doc.text, p.doc.version, line);
                    continue;
                }
                key_edit(p, out, a, fresh, now);
            }
        }
    }
}

fn key_nav(p: &mut Pass<'_>, out: &mut Typed, nav: Nav, extend: bool, fresh: bool) {
    let (ui, env, view_h) = (p.ui, p.env, p.env.view_h);
    let (doc, entry) = (&mut *p.doc, &mut *p.entry);
    if p.composition.is_some() || doc.text.is_empty() {
        return;
    }
    if !matches!(nav, Nav::Text(_)) && !fresh {
        out.deferred.push(Input::Nav(nav, extend));
        return;
    }
    entry.view.closers.forget();
    let cur = *p.sel.primary();
    let pref = entry.view.prefer_next(cur.head);
    let go = |entry: &Cached| {
        navigate(
            &Canvas {
                live: entry.live.as_ref(),
                lines: &entry.lines,
                text: &doc.text,
                origin: Pos2::ZERO,
            },
            &cur,
            pref,
            nav,
            extend,
            view_h,
        )
    };
    let at = |entry: &Cached, b: usize, next: bool| {
        (Canvas {
            live: entry.live.as_ref(),
            lines: &entry.lines,
            text: &doc.text,
            origin: Pos2::ZERO,
        })
        .caret_rect_at(b, next)
    };
    let cell = match extend {
        false => grid_cell(entry.live.as_ref(), p.sel),
        true => entry
            .live
            .as_ref()
            .and_then(|l| l.grid_cell(cur.head))
            .filter(|_| p.sel.ranges().len() == 1 && matches!(nav, Nav::Up | Nav::Down)),
    };
    if let (Some(c), Some(l)) = (cell, entry.live.as_ref()) {
        let x = || {
            cur.goal_x
                .or_else(|| at(entry, cur.head, pref).map(|r| r.center().x))
        };
        let to = match nav {
            Nav::Up | Nav::Down => x().and_then(|x| {
                Some((
                    l.grid_vertical(&doc.text, cur.head, x, nav == Nav::Up)?,
                    Some(x),
                ))
            }),
            Nav::RowStart => Some((c.start, None)),
            Nav::RowEnd => Some((c.end, None)),
            _ => None,
        };
        if to.is_some_and(|(b, _)| b == cur.head)
            && nav == Nav::Down
            && !extend
            && env.nested.is_none()
            && !doc.text[cur.head..].contains('\n')
        {
            let n = doc.text.len();
            let grow = EditAction::Edits(
                table::Edits {
                    caret: n + 1,
                    edits: vec![(n..n, "\n".into())],
                },
                Origin::Command,
            );
            key_edit(p, out, grow, fresh, history_now(ui));
            return;
        }
        if let Some((b, goal_x)) = to {
            *p.sel = Selections::new(
                vec![Sel {
                    anchor: if extend { cur.anchor } else { b },
                    head: b,
                    goal_x,
                    goal_col: None,
                }],
                0,
            );
            entry.view.pref = None;
            entry.view.gesture = None;
            doc.close_history_group();
            out.moved = true;
            return;
        }
    }
    let old = matches!(nav, Nav::Page(_))
        .then(|| at(entry, cur.head, pref))
        .flatten();
    let mut res = go(entry);
    if res.is_none() {
        let dir = match nav {
            Nav::Up => -1.0,
            Nav::Page(d) => f32::from(d),
            _ => 1.0,
        };
        let y = old
            .or_else(|| at(entry, cur.head, pref))
            .map_or(0.0, |r| r.center().y)
            + dir * view_h;
        let v = View {
            y: (y - view_h / 2.0).max(0.0),
            h: view_h,
            carets: [Some(cur.head), None],
            target: None,
        };
        let _ = refocus(entry, ui, &v, env.kind, &env.style, env.code_hl(), p.decos);
        res = go(entry);
    }
    let Some((sel, prefer)) = res else { return };
    let sel = if extend {
        sel
    } else {
        table_landing(entry.live.as_ref(), &doc.text, &cur, sel, nav)
    };
    if !extend && cur.is_empty() && p.sel.ranges().len() == 1 {
        let r = p.range.clone().unwrap_or(0..doc.text.len());
        let row = |b: usize| {
            (Canvas {
                live: entry.live.as_ref(),
                lines: &entry.lines,
                text: &doc.text,
                origin: Pos2::ZERO,
            })
            .row_rect_at(b)
        };
        let edge = env.nested.and_then(|_| match nav {
            Nav::Up | Nav::Page(-1) => row(cur.head)
                .zip(row(r.start))
                .is_some_and(|(c, f)| c.top() <= f.top() + 0.5)
                .then_some(false),
            Nav::Down | Nav::Page(1) => row(cur.head)
                .zip(row(r.end))
                .is_some_and(|(c, l)| c.bottom() >= l.bottom() - 0.5)
                .then_some(true),
            Nav::Text(Move::Left | Move::WordLeft) if cur.head <= r.start => Some(false),
            Nav::Text(Move::Right | Move::WordRight) if cur.head >= r.end => Some(true),
            _ => None,
        });
        if let Some(down) = edge {
            out.leave = Some(down);
            return;
        }
        let into = match nav {
            Nav::Up | Nav::Down => entry
                .live
                .as_ref()
                .and_then(|l| l.embed_entered(&doc.text, cur.head, sel.head, nav == Nav::Down)),
            _ => None,
        };
        if let Some((b, at_end)) = into {
            out.enter = Some((b, at_end, sel));
            return;
        }
    }
    if let (Some(a), Some(b)) = (
        old,
        at(entry, sel.head, prefer).filter(|_| matches!(nav, Nav::Page(_))),
    ) {
        p.scroll.force =
            Some((p.scroll.offset + b.top() - a.top()).clamp(0.0, p.scroll.max_offset()));
        entry.view.self_scrolled = true;
    }
    entry.view.pref = Some((sel.head, prefer));
    entry.view.gesture = None;
    *p.sel = if p.sel.ranges().len() == 1 {
        Selections::new(vec![sel], 0)
    } else {
        let canvas = Canvas {
            live: entry.live.as_ref(),
            lines: &entry.lines,
            text: &doc.text,
            origin: Pos2::ZERO,
        };
        let primary = p.sel.primary_index();
        let all = p.sel.ranges().iter().enumerate().map(|(i, s)| {
            if i == primary {
                sel
            } else {
                navigate(&canvas, s, false, nav, extend, view_h)
                    .map_or_else(|| by_text(&doc.text, s, nav, extend), |m| m.0)
            }
        });
        let all = Selections::new(all.collect(), primary);
        match &*p.range {
            Some(r) => clamp_sel(&all, r),
            None => all,
        }
    };
    doc.close_history_group();
    out.moved = true;
}

fn line_clip() -> egui::Id {
    egui::Id::NULL.with("line-clip")
}

type LineClip = (String, bool);

fn copy_line(ctx: &egui::Context, line: String) {
    let watched = egui::Id::NULL.with("line-clip-watched");
    ctx.data_mut(|d| d.insert_temp::<LineClip>(line_clip(), (line.clone(), true)));
    ctx.copy_text(line);
    if ctx.data_mut(|d| std::mem::replace(d.get_temp_mut_or_default::<bool>(watched), true)) {
        return;
    }
    ctx.on_end_pass(
        "line copy",
        Arc::new(|ui: &mut Ui| {
            use egui::OutputCommand::{CopyImage, CopyText};
            let copies = ui.ctx().output(|o| {
                let copy = |c: &&egui::OutputCommand| matches!(c, CopyText(_) | CopyImage(_));
                o.commands.iter().filter(copy).count()
            });
            if copies == 0 {
                return;
            }
            ui.data_mut(|d| {
                let own = d
                    .get_temp::<LineClip>(line_clip())
                    .filter(|c| c.1 && copies == 1);
                match own {
                    Some((line, _)) => {
                        d.insert_temp::<LineClip>(line_clip(), (line, false));
                    }
                    None => d.remove::<LineClip>(line_clip()),
                }
            });
        }),
    );
}

fn key_edit(
    p: &mut Pass<'_>,
    out: &mut Typed,
    a: EditAction,
    fresh: bool,
    now: std::time::Instant,
) {
    let (env, config) = (p.env, p.env.config);
    let markdown = env.kind == FileKind::Markdown;
    let (doc, entry) = (&mut *p.doc, &mut *p.entry);
    if env.read_only || (p.composition.is_some() && is_key_edit(&a)) {
        return;
    }
    entry.view.closers.observe(doc);
    let cell = grid_cell(entry.live.as_ref().filter(|_| fresh), p.sel).is_some();
    let moved = in_cell(entry.live.as_ref().filter(|_| fresh), &doc.text, p.sel, &a)
        .or_else(|| source_cell(&doc.text, p.sel, &a).filter(|_| markdown));
    let a = match moved {
        Some(Ok(c)) => {
            *p.sel = Selections::caret(c);
            entry.view.pref = None;
            entry.view.closers.forget();
            doc.close_history_group();
            out.moved = true;
            return;
        }
        Some(Err(b)) => b,
        None => a,
    };
    if !matches!(a, EditAction::Insert(_) | EditAction::Delete { .. }) {
        entry.view.closers.forget();
    }
    let single = p.sel.ranges().len() == 1;
    let a = match a {
        EditAction::Paste(t) if env.live_mode && single && !cell => {
            let t = action::normalize_paste(&t).into_owned();
            let fit = iron_sheets_md::paste_on_line(&doc.text, p.sel.primary_range(), &t);
            EditAction::Paste(fit.unwrap_or(t))
        }
        a => a,
    };
    let auto_close = config.auto_close_brackets;
    let a = match a {
        EditAction::Insert(t) if auto_close && single => {
            let mut chars = t.chars();
            let op = match (chars.next(), chars.next()) {
                (Some(ch), None) => {
                    entry
                        .view
                        .closers
                        .on_text(doc, p.sel.primary_range(), ch, markdown)
                }
                _ => None,
            };
            op.map_or(EditAction::Insert(t), |op| {
                EditAction::Op(op, Origin::Typing)
            })
        }
        EditAction::Delete {
            motion: Motion::Char,
            forward: false,
        } if auto_close && single => entry
            .view
            .closers
            .on_backspace(doc, p.sel.primary_range(), markdown)
            .map_or(
                EditAction::Delete {
                    motion: Motion::Char,
                    forward: false,
                },
                |op| EditAction::Op(op, Origin::Typing),
            ),
        EditAction::Tab { outdent, .. } => EditAction::Tab {
            outdent,
            width: config.tab_width,
            spaces: config.tab_spaces,
        },
        EditAction::Paste(t) if t.len() > MAX_PASTE => {
            p.status.error(fill(
                tr("Paste refused: {size} MB is above the {limit} MB limit"),
                &[
                    ("size", &(t.len() >> 20).to_string()),
                    ("limit", &(MAX_PASTE >> 20).to_string()),
                ],
            ));
            return;
        }
        EditAction::Commit(t) => {
            *p.composition = None;
            if t.is_empty() || t == "\n" || t == "\r" {
                return;
            }
            EditAction::Commit(t)
        }
        a => a,
    };
    let old_len = doc.text.len();
    if let Some(r) = p
        .range
        .as_ref()
        .filter(|_| !matches!(a, EditAction::Undo | EditAction::Redo))
    {
        if action::plan(&doc.text, p.sel, &a, markdown).is_some_and(|tx| {
            tx.edits
                .iter()
                .any(|e| e.range.start < r.start || e.range.end > r.end)
        }) {
            return;
        }
    }
    match action::perform_at(doc, p.sel, &a, markdown, now) {
        Ok(Some(o)) => {
            use iron_sheets_app_core::editor::transaction::Assoc;
            if !matches!(a, EditAction::Undo | EditAction::Redo)
                && let Some(t) = entry.view.table.as_mut()
            {
                t.3 = true;
            }
            if p.range.as_ref().is_some_and(|r| {
                o.tx.edits
                    .iter()
                    .any(|e| e.range.start < r.start || e.range.end > r.end)
            }) {
                let _ = if matches!(a, EditAction::Undo) {
                    doc.redo()
                } else {
                    doc.undo()
                };
                p.status.info(tr(
                    "That undo step is outside this embedded section: open the note to undo it",
                ));
                return;
            }
            if let Some(r) = p.range.as_mut() {
                *r = o.tx.map(r.start, Assoc::Before)..o.tx.map(r.end, Assoc::After);
            }
            entry.view.pref = None;
            out.known = Some(shared(out.known, &o.tx, old_len));
            *p.sel = o.select;
            out.applied.push(o.tx);
        }
        Ok(None) => {}
        Err(e) => p.status.error(fill(
            tr("Edit refused: {error}"),
            &[("error", &e.to_string())],
        )),
    }
}

fn lay_out(
    p: &mut Pass<'_>,
    pending: Option<usize>,
    typed: &Typed,
    images: &mut ImageCache,
    #[cfg(feature = "pdf-view")] pdf: &mut crate::pdf::PdfPreview,
) -> Laid {
    let (ui, env, decos) = (p.ui, p.env, p.decos);
    let (doc, entry, scroll) = (&*p.doc, &mut *p.entry, &mut *p.scroll);
    let (kind, style, code_hl) = (env.kind, &env.style, env.code_hl());
    let (len, edited, moved) = (doc.text.len(), typed.edited(), typed.moved);
    let hint = typed
        .known
        .filter(|_| edited && typed.layout_current)
        .map(|(prefix, suffix)| EditHint {
            prefix,
            suffix,
            version: doc.version,
        });
    if let Some((top, bottom)) = p.range.as_ref().and_then(|r| span_of(&entry.lines, r)) {
        let y = scroll.force.unwrap_or(scroll.offset);
        let hi = (bottom - env.view_h).max(top);
        if y < top - 0.5 || y > hi + 0.5 {
            scroll.force = Some(y.clamp(top, hi));
        }
    }
    let view_y = scroll.force.unwrap_or(scroll.offset);
    let head = p.sel.primary().head.min(len);
    let mut view = View {
        y: view_y,
        h: env.view_h,
        carets: [Some(p.sel.primary().anchor.min(len)), Some(head)],
        target: pending,
    };
    let busy = edited
        || moved
        || ui.input(|i| {
            !i.events.is_empty()
                || i.smooth_scroll_delta != egui::Vec2::ZERO
                || i.pointer.is_moving()
        });
    let mut pin_bottom = false;
    if len == 0 {
        entry.ver = None;
        entry.key.2 = u64::MAX;
        entry.lines.clear();
        entry.live = None;
        entry.view.comp = None;
        return Laid {
            view,
            prefetch_skipped: busy,
            pin_bottom,
        };
    }
    let epoch = super::style_epoch(env.code, decos);
    let ver = layout_version(doc, env.nav_gen, env.generation, kind, epoch, env.wrap);
    if (entry.path == 2 || entry.path == 3)
        && std::mem::replace(&mut entry.code_epoch, epoch) != epoch
    {
        entry.lines.restyle();
    }
    let before = entry.lines.serial();
    let before_h = entry.lines.content_height();
    let mut shift = 0.0;
    let relaid = entry.ver != Some(ver);
    if kind == FileKind::Markdown && env.nested.is_none() {
        entry
            .lines
            .set_hidden(doc.folds.hidden(&doc.text, doc.version));
    }
    if relaid {
        let same_text = entry
            .ver
            .is_some_and(|v| (v.0, v.1, v.2) == (ver.0, ver.1, ver.2));
        shift = relayout(
            entry,
            ui,
            &doc.text,
            env.wrap,
            kind,
            style,
            env.generation,
            &view,
            env.code,
            decos,
            hint,
            same_text,
        )
        .unwrap_or_default();
        entry.ver = Some(ver);
    }
    shift += entry.lines.refold(&view).map_or(0.0, |l| l.shift);
    let labels = env.labels.block || env.labels.inline;
    let index = (env.live_mode || env.source_boxes || labels || env.code_lines)
        .then(|| env.indexer.index());
    let live = index.as_ref().filter(|_| entry.path == 3).map(|index| {
        let (r, mut e) = look_env(
            ui,
            env,
            index,
            p.sel,
            typed.has_focus,
            images,
            #[cfg(feature = "pdf-view")]
            pdf,
            p.note,
        );
        e.mermaid_hold = env.config.mermaid_render
            == iron_sheets_core::config::MermaidRender::OnSave
            && doc.is_dirty();
        (r, e)
    });
    if env.live_mode && entry.path != 3 && !entry.view.live_note {
        entry.view.live_note = true;
        p.status.info(fill(
            tr("Live preview is off above {size} KB (the highlight limit): the note is shown as source"),
            &[("size", &(super::highlight::limit() >> 10).to_string())],
        ));
    }
    shift += restate(
        entry, ui, &view, kind, style, code_hl, decos, &doc.text, live, relaid,
    )
    .unwrap_or_default();
    compose(ui, env, decos, p.composition.as_ref(), &doc.text, entry);
    if entry.lines.needs_focus(&view) {
        shift += refocus(entry, ui, &view, kind, style, code_hl, decos).unwrap_or_default();
    }
    let mut jumped = false;
    let tw_height = env
        .plugin_center_caret_y
        .unwrap_or(env.config.typewriter_height);
    let typewriter =
        env.nested.is_none() && (env.config.typewriter || env.plugin_center_caret_y.is_some());
    if let Some(target) = pending {
        let margin = DRAG_SCROLL_EDGE.min(view.h / 4.0);
        let aim = |entry: &Cached| {
            (Canvas {
                live: entry.live.as_ref(),
                lines: &entry.lines,
                text: &doc.text,
                origin: Pos2::ZERO,
            })
            .caret_rect(target)
        };
        if let Some(r) = aim(entry)
            .filter(|r| r.top() < view.y + margin || r.bottom() > view.y + view.h - margin)
        {
            let max =
                |entry: &Cached| (entry.lines.content_height() + env.end_pad - view.h).max(0.0);
            jumped = true;
            entry.view.self_scrolled = true;
            view.y = (r.center().y - view.h / 2.0).clamp(0.0, max(entry));
            let _ = refocus(entry, ui, &view, kind, style, code_hl, decos);
            if let Some(r) = aim(entry) {
                view.y = (r.center().y - view.h / 2.0).clamp(0.0, max(entry));
            }
            scroll.force = Some(view.y);
        }
        if !env.wrap_on
            && env.view_w > 1.0
            && let Some(x) = aim(entry).and_then(|r| jump_x(r, entry.view.x_offset, env.view_w))
        {
            entry.view.show_x = Some(x);
        }
    }
    let caret = |entry: &Cached, head: usize| {
        (Canvas {
            live: entry.live.as_ref(),
            lines: &entry.lines,
            text: &doc.text,
            origin: Pos2::ZERO,
        })
        .caret_rect_at(head, entry.view.prefer_next(head))
    };
    let now = ui.input(|i| i.time);
    let shown = typed.show;
    if (edited || moved || shown.is_some() || env.switched_on) && pending.is_none() {
        let head = shown.unwrap_or(head);
        if let Some(r) = caret(entry, head) {
            let max_y = entry.lines.content_height() + env.end_pad - view.h;
            let (y, x) = reveal_with(
                r,
                (entry.view.x_offset, view.y),
                (env.view_w, view.h),
                max_y,
                typewriter.then_some(tw_height),
            );
            if typewriter {
                scroll.follow = None;
            }
            let glide = y.is_some_and(|y| {
                typewriter
                    && !env.switched_on
                    && ui.style().animation_time > 0.0
                    && (y - view.y).abs() <= view.h * 0.75
            });
            entry.view.glide = glide.then_some(Glide {
                from: view.y,
                start: now - 1.0 / 60.0,
                at: view_y,
            });
            if let Some(y) = y.filter(|_| !glide) {
                jumped = true;
                entry.view.self_scrolled = true;
                view.y = y;
                scroll.follow = None;
                let _ = refocus(entry, ui, &view, kind, style, code_hl, decos);
                if typewriter && let Some(r2) = caret(entry, head) {
                    let max_y = entry.lines.content_height() + env.end_pad - view.h;
                    view.y = typewriter_y(r2, view.h, tw_height, max_y);
                }
                scroll.force = Some(view.y);
            }
            if !env.wrap_on
                && let Some(x) = x
            {
                entry.view.show_x = Some(x);
            }
        }
    }
    if let Some(g) = entry.view.glide.take()
        && typewriter
        && pending.is_none()
        && (view_y - g.at).abs() <= 1.5
        && let Some(r) = caret(entry, head)
    {
        let max_y = entry.lines.content_height() + env.end_pad - view.h;
        let t = ((now - g.start) / GLIDE_SECONDS).clamp(0.0, 1.0) as f32;
        let to = typewriter_y(r, view.h, tw_height, max_y);
        view.y = g.from + (to - g.from) * t * (2.0 - t);
        if entry.lines.needs_focus(&view) {
            let _ = refocus(entry, ui, &view, kind, style, code_hl, decos);
        }
        if t < 1.0 {
            entry.view.glide = Some(Glide { at: view.y, ..g });
            ui.ctx().request_repaint();
        }
        jumped = true;
        entry.view.self_scrolled = true;
        scroll.follow = None;
        scroll.force = Some(view.y);
    }
    let idle =
        !busy && (!env.follows_preview || scroll.force.is_none()) && entry.lines.serial() == before;
    if idle {
        let src = lazy_sections(
            entry.path,
            entry.big.as_ref(),
            kind,
            style,
            code_hl,
            decos,
            entry.live.as_ref(),
            (entry.lang.as_deref(), Some(&entry.chunks)),
        );
        let src = src.as_ref().map(|s| s as &dyn Sections);
        let (l, more) = entry
            .lines
            .prefetch(ui, &view, src, PREFETCH_SCREENS, PREFETCH_BUDGET);
        if let Some(l) = l {
            shift = l.shift;
        }
        if more {
            ui.ctx().request_repaint();
        }
    }
    if entry.lines.serial() != before {
        pin_bottom = keep_place(
            env,
            &entry.lines,
            scroll,
            &mut view,
            (view_y, before_h, shift),
            jumped,
            typewriter && (edited || moved || env.switched_on),
        );
    }
    Laid {
        view,
        prefetch_skipped: !idle,
        pin_bottom,
    }
}

#[allow(clippy::too_many_arguments)]
fn look_env<'a>(
    ui: &Ui,
    env: &'a Env<'a>,
    index: &'a Arc<parking_lot::RwLock<iron_sheets_core::index::Index>>,
    sel: &Selections,
    has_focus: bool,
    images: &'a mut ImageCache,
    #[cfg(feature = "pdf-view")] pdf: &'a mut crate::pdf::PdfPreview,
    note: &'a std::path::Path,
) -> (Vec<Range<usize>>, LookEnv<'a>) {
    let mut r: Vec<Range<usize>> = if env.live_mode && (env.nested.is_none() || has_focus) {
        sel.ranges()
            .iter()
            .map(iron_sheets_app_core::editor::selection::Sel::range)
            .collect()
    } else {
        Vec::new()
    };
    r.sort_unstable_by_key(|r| r.start);
    let (config, style) = (env.config, &env.style);
    let ppp = ui.pixels_per_point();
    let mermaid = crate::preview::markdown::mermaid::Kinds::of(config);
    let hash = |w: f32| {
        std::hash::BuildHasher::hash_one(
            &rustc_hash::FxBuildHasher,
            (
                w.to_bits(),
                ppp.to_bits(),
                &style.font_id,
                style.text,
                env.generation,
                config.math_in_markdown,
                config.math_syntax as u8,
                mermaid,
            ),
        )
    };
    let (key, math_key) = (hash(env.block_w), hash(0.0));
    let tab = env.tab_id;
    (
        r,
        LookEnv {
            ctx: ui.ctx().clone(),
            math: env.math,
            images,
            #[cfg(feature = "pdf-view")]
            pdf,
            index,
            note,
            style,
            ppp,
            width: env.block_w,
            key,
            math_key,
            source: !env.live_mode,
            boxes: env.source_boxes,
            code_lines: env.code_lines,
            labels: env.labels,
            mermaid,
            mermaid_hold: false,
            tab,
        },
    )
}

fn pinned_at_bottom(scroll: &PaneScroll) -> bool {
    scroll.content_h > 0.0
        && scroll.max_offset() > 0.0
        && scroll.force.unwrap_or(scroll.offset) >= scroll.max_offset() - BOTTOM_SLACK
}

fn keep_place(
    env: &Env<'_>,
    lines: &LineCache,
    scroll: &mut PaneScroll,
    view: &mut View,
    (view_y, before_h, shift): (f32, f32, f32),
    jumped: bool,
    typewriter_active: bool,
) -> bool {
    if jumped {
        scroll.follow = None;
    }
    let follow = if env.follows_preview && !typewriter_active {
        scroll.follow
    } else {
        None
    };
    let new_max = (scroll.max_offset() + lines.content_height() - before_h).max(0.0);
    let at_bottom = pinned_at_bottom(scroll);
    let target = match follow {
        Some(f) => {
            scroll.map = ScrollMap::from_lines(lines.line_source());
            if scroll.viewport_h <= 0.0 {
                scroll.viewport_h = env.view_h;
            }
            let t = scroll.follow_offset(f, new_max);
            scroll.map = ScrollMap::default();
            Some(t)
        }
        None if jumped => Some(view.y),
        None if typewriter_active => None,
        None if at_bottom => Some(new_max),
        None if shift.abs() > 0.5 => Some((view_y + shift).max(0.0)),
        None => None,
    };
    if let Some(t) = target.filter(|t| (t - view_y).abs() > 0.5) {
        view.y = t;
        scroll.force = Some(t);
    }
    follow.is_none() && at_bottom && !jumped && !typewriter_active
}

#[cfg_attr(not(feature = "collab"), allow(dead_code))]
pub(crate) struct RemoteCaret<'a> {
    pub(crate) id: u64,
    pub(crate) color: Color32,
    pub(crate) name: &'a str,
    pub(crate) sel: Sel,
    pub(crate) followed: bool,
}

#[cfg_attr(not(feature = "collab"), allow(dead_code))]
pub(super) struct CommentMark {
    session: u64,
    id: u64,
    color: Color32,
    range: Range<usize>,
    tip: String,
}

#[cfg(feature = "collab")]
fn comment_marks(
    collab: &iron_sheets_app_core::collab::session::Collab,
    note: &std::path::Path,
    doc: &Doc,
) -> Vec<CommentMark> {
    crate::collab::comment_ranges(collab, note, doc)
        .into_iter()
        .map(|(session, c, range)| CommentMark {
            session,
            id: c.id,
            color: crate::collab::color32(c.thread[0].color),
            range,
            tip: crate::collab::comment_tip(c),
        })
        .collect()
}

#[cfg(feature = "collab")]
pub(crate) fn peers<'a>(
    collab: &'a iron_sheets_app_core::collab::session::Collab,
    note: &std::path::Path,
    doc: &Doc,
) -> Vec<RemoteCaret<'a>> {
    let Some(s) = iron_sheets_app_core::collab::session::session_of(collab, note) else {
        return Vec::new();
    };
    let Some(item) = s.item_of(note).map(|i| i.id) else {
        return Vec::new();
    };
    let followed = collab.follow.as_ref().filter(|f| f.session == s.id);
    s.peers_in(item)
        .filter_map(|r| {
            let (a, h) = r.sel?;
            let sel = *doc
                .map_selections(r.version, &Selections::new(vec![Sel::new(a, h)], 0))?
                .primary();
            Some(RemoteCaret {
                id: r.id,
                color: crate::collab::color32(r.color),
                name: r.name.as_str(),
                sel,
                followed: followed.is_some_and(|f| f.peer == r.id),
            })
        })
        .collect()
}

#[cfg(feature = "collab")]
fn peer_edges(
    ui: &mut Ui,
    (text, wrap_on, view_w): (&str, bool, f32),
    entry: &mut Cached,
    peers: &[RemoteCaret<'_>],
    s: &mut PaneScroll,
    area: Rect,
    marks: bool,
) {
    let canvas = Canvas {
        live: entry.live.as_ref(),
        lines: &entry.lines,
        text,
        origin: Pos2::ZERO,
    };
    let mut followed = None;
    let spots: Vec<(u64, &str, Color32, Rect)> = peers
        .iter()
        .filter_map(|p| {
            let r = canvas.caret_rect_at(p.sel.head, false)?;
            if p.followed {
                followed = Some((p.sel.head, r));
            }
            Some((p.id, p.name, p.color, r))
        })
        .collect();
    let at = followed
        .map(|(h, r)| (h, r.min.x))
        .filter(|_| !wrap_on && view_w > 1.0);
    if at.is_some()
        && at != entry.view.followed_at
        && let Some((_, r)) = followed
        && let Some(x) = jump_x(r, entry.view.x_offset, view_w)
    {
        entry.view.show_x = Some(x);
    }
    entry.view.followed_at = at;
    crate::collab::edge_tags(ui, &spots, s, area, marks);
}

#[allow(clippy::too_many_arguments)]
fn pane(
    ui: &mut Ui,
    env: &Env<'_>,
    doc: &Doc,
    entry: &mut Cached,
    (live_tex, images): (&mut crate::preview::markdown::MathTextures, &mut ImageCache),
    tab: &Tab,
    scroll: &mut PaneScroll,
    peers: (&[RemoteCaret<'_>], &[CommentMark]),
    decos: Option<Decos<'_>>,
) -> (Painted, f32, (f32, f32), Rect) {
    let base_h = if entry.lines.len() == 0 {
        env.style.line_height.max(1.0)
    } else {
        entry.lines.content_height()
    };
    let content_h = base_h + env.end_pad;
    let show_x = if env.wrap_on {
        None
    } else {
        entry.view.show_x.take()
    };
    let mut p = Painted {
        origin: Pos2::ZERO,
        viewport: ui.max_rect(),
        #[cfg(feature = "plugins")]
        full: ui.max_rect(),
        response: None,
        visible: 0..0,
        hunk_click: None,
        embeds: Vec::new(),
        toggle: None,
        fold: None,
        new_sel: None,
        autoscroll: None,
        live_painted: 0,
        math_labels: Vec::new(),
        live_waiting: false,
        live_edit: None,
        table_op: None,
        resize: None,
        remote: Vec::new(),
        #[cfg(feature = "pdf-view")]
        open_pdf: None,
        #[cfg(feature = "collab")]
        comment: None,
        #[cfg(feature = "plugins")]
        plugin_cmds: Vec::new(),
    };
    let ((), inner_rect, x_offset) = scroll_pane_viewport(
        ui,
        ("editor_scroll", env.tab_id),
        scroll,
        !env.wrap_on,
        show_x,
        |ui| {
            paint(
                ui,
                env,
                doc,
                entry,
                (live_tex, images),
                &tab.sel,
                content_h,
                peers,
                decos,
                &mut p,
            );
        },
    );
    if let Some(l) = entry.live.as_mut() {
        l.waiting = p.live_waiting;
    }
    (p, content_h, (inner_rect.width(), x_offset), inner_rect)
}

#[allow(clippy::too_many_arguments)]
fn paint(
    ui: &mut Ui,
    env: &Env<'_>,
    doc: &Doc,
    entry: &mut Cached,
    (live_tex, images): (&mut crate::preview::markdown::MathTextures, &mut ImageCache),
    sel: &Selections,
    content_h: f32,
    (peers, notes): (&[RemoteCaret<'_>], &[CommentMark]),
    decos: Option<Decos<'_>>,
    out: &mut Painted,
) {
    let text = doc.text.as_str();
    let (id, style, gutter_w, inset) = (env.id, &env.style, env.gutter_w, env.inset);
    #[cfg(not(feature = "collab"))]
    let _ = (peers, notes);
    #[cfg(not(feature = "plugins"))]
    let _ = decos;
    let Cached {
        lines,
        view: vs,
        live,
        big,
        ..
    } = entry;
    let full = ui.clip_rect();
    let pane = full.with_min_x(full.left() + inset);
    let origin = ui.max_rect().min + egui::vec2(inset + gutter_w, 0.0);
    out.origin = origin;
    let mut clip = pane;
    clip.min.x += gutter_w;
    if inset > 0.0 {
        clip.max.x = clip.max.x.min(origin.x + env.block_w + 2.0);
    }
    out.viewport = clip;
    #[cfg(feature = "plugins")]
    {
        out.full = full;
    }
    let canvas = Canvas {
        lines,
        text,
        origin,
        live: live.as_ref(),
    };
    let w = gutter_w
        + if env.wrap_on {
            ui.available_width() - gutter_w
        } else {
            lines.widest().max(ui.available_width() - gutter_w)
        };
    ui.allocate_exact_size(egui::vec2(w.max(1.0), content_h), Sense::hover());
    let hit = Rect::from_x_y_ranges(
        if gutter_w > env.fold_w {
            clip.left()
        } else {
            full.left()
        }..=full.right(),
        clip.y_range(),
    );
    let mut r = ui.interact(hit, id, Sense::click());
    if inset > 0.0 && gutter_w > env.fold_w {
        let margin = hit.with_min_x(full.left()).with_max_x(pane.left());
        r |= ui.interact(margin, id.with("margin"), Sense::click());
    }
    if r.hovered() || vs.dragging {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
    }
    r.widget_info(|| WidgetInfo::labeled(Role::MultilineTextInput, true, tr("Note editor")));
    out.response = Some(r.clone());
    let visible = lines.visible(&View {
        y: clip.top() - origin.y,
        h: clip.height(),
        carets: [None; 2],
        target: None,
    });
    out.visible = visible.clone();
    let visuals = ui.visuals().clone();
    let block = live.as_ref().is_some_and(|l| {
        sel.ranges().len() == 1 && l.grid_block(&[sel.primary().range()]).is_some()
    });
    let painted = if vs.comp.is_some() || block {
        Selections::caret(sel.primary().head)
    } else {
        sel.clone()
    };
    let painter = ui.painter_at(clip);
    #[cfg(feature = "plugins")]
    if let Some(pctx) = env.plugin_ctx {
        let target = iron_sheets_app_core::plugins::LayerTarget::EditorUnderlay;
        let layer = ui.painter_at(full);
        crate::plugin_gpu::paint_layer(&layer, full, &target, pctx);
        crate::plugin_draw::paint_layer(&layer, full, &target, pctx.host, pctx.assets);
    }
    let memo = std::mem::take(&mut vs.sel_galleys);
    let mut sel_galleys = Vec::new();
    let mut blocks = live.as_ref().map(|_| Painting {
        note: &doc.path,
        text: &doc.text,
        painter: &painter,
        textures: live_tex,
        images,
        code_bg: style.code_bg,
        placeholder: visuals.faint_bg_color,
        waiting: false,
        painted: 0,
        embeds: Vec::new(),
        edit: None,
        table_op: None,
        resize: None,
        remote: Vec::new(),
        grid_rows: Vec::new(),
        labels: Vec::new(),
        #[cfg(feature = "pdf-view")]
        open_pdf: None,
    });
    let mut guides = Guides::default();
    for i in visible.clone() {
        let (y, _) = match lines.paragraph(i) {
            Some(p) if !lines.hidden(i) => p,
            _ => continue,
        };
        let at = origin + egui::Vec2::Y * y;
        let Some(g) = canvas.unit_galley(i, &painted, &visuals, (&memo, &mut sel_galleys)) else {
            continue;
        };
        if let (Some(l), Some(p), Some(r)) = (live.as_ref(), blocks.as_mut(), lines.range(i)) {
            let h = lines
                .paragraph(i + 1)
                .map_or(g.rect.height(), |(ny, _)| ny - y);
            let rect = Rect::from_min_size(at, egui::vec2(env.block_w, h));
            let e = l.paint(ui, r.start, rect, p);
            if let Some(e) = l
                .paint_inline(ui, canvas.text, r.clone(), at, &g, p)
                .or(e)
                .filter(|_| ui.rect_contains_pointer(rect))
            {
                ui.interact(rect, id.with(("live_err", r.start)), Sense::hover())
                    .on_hover_text(e.to_string());
            }
        }
        if let (Some(l), Some(p), Some(r)) = (live.as_ref(), blocks.as_mut(), lines.range(i)) {
            l.paint_labels(ui, canvas.text, r, at, &g, p);
        }
        painter.galley(at, Arc::clone(&g), Color32::PLACEHOLDER);
        if env.config.indent_guides
            && let Some(r) = lines.range(i)
            && (r.start == 0 || text.as_bytes().get(r.start - 1) == Some(&b'\n'))
        {
            if lines.replaced(i) {
                guides = Guides::default();
            } else {
                let h = lines
                    .paragraph(i + 1)
                    .map_or(g.rect.height(), |(ny, _)| ny - y);
                let stroke = egui::Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
                let xs = (!g.text().trim().is_empty()).then(|| guide_xs(&g, env.config.tab_width));
                guides.unit(at, h, xs, |at, h, xs| {
                    for x in xs {
                        painter.vline(at.x + x, at.y..=at.y + h, stroke);
                    }
                });
            }
        }
        squiggles(&painter, at, &g);
        if let Some(m) = canvas.newline_marker(i, &painted) {
            painter.rect_filled(m.translate(at.to_vec2()), 0.0, visuals.selection.bg_fill);
        }
    }
    vs.sel_galleys = sel_galleys;
    #[cfg(feature = "plugins")]
    if let Some(decos) = decos {
        paint_extra_decos(
            ui,
            &painter,
            &canvas,
            decos,
            text,
            big.as_ref(),
            visible.clone(),
            style,
            id,
            &mut out.plugin_cmds,
        );
    }
    #[cfg(feature = "plugins")]
    if !env.plugin_glyph_subs.is_empty() {
        let active_head = ui.memory(|m| m.has_focus(id)).then(|| sel.primary().head);
        paint_plugin_glyph_subs(
            ui,
            &painter,
            &canvas,
            env.plugin_glyph_subs,
            text,
            big.as_ref(),
            visible.clone(),
            style,
            active_head,
        );
    }
    #[cfg(feature = "plugins")]
    if let Some(mut pctx) = env.plugin_ctx {
        let cur_scroll = [
            full.left() - ui.max_rect().min.x,
            (full.top() - origin.y).max(0.0),
        ];
        let scrolled = vs.last_gpu_scroll.is_some_and(|p| {
            (cur_scroll[0] - p[0]).abs() > 0.5 || (cur_scroll[1] - p[1]).abs() > 0.5
        });
        vs.last_gpu_scroll = Some(cur_scroll);
        let (ins, del) = std::mem::take(&mut vs.gpu_edit);
        let mut frame = pctx.frame.clone();
        frame.scroll[0] = cur_scroll[1];
        if let Some(cr) =
            canvas.caret_rect_at(sel.primary().head, vs.prefer_next(sel.primary().head))
        {
            frame.caret_rect = Some([cr.left(), cr.top(), cr.width().max(2.0), cr.height()]);
        }
        frame.editor_edit = [
            if ins && !scrolled { 1.0 } else { 0.0 },
            if del && !scrolled { 1.0 } else { 0.0 },
            if scrolled { 1.0 } else { 0.0 },
            0.0,
        ];
        pctx.frame = &frame;
        let target = iron_sheets_app_core::plugins::LayerTarget::EditorOverlay;
        let layer = ui.painter_at(full);
        crate::plugin_gpu::paint_layer(&layer, full, &target, pctx);
        crate::plugin_draw::paint_layer(&layer, full, &target, pctx.host, pctx.assets);
    }
    #[cfg(not(feature = "plugins"))]
    let _ = big;
    if let Some(p) = blocks {
        if p.waiting || p.images.busy() {
            p.images.poll(ui.ctx());
        }
        out.live_waiting = p.waiting;
        out.live_painted = p.painted;
        out.math_labels = p.labels;
        out.embeds = p.embeds;
        out.live_edit = p.edit;
        out.table_op = p.table_op;
        out.resize = p.resize;
        out.remote = p.remote;
        #[cfg(feature = "pdf-view")]
        {
            out.open_pdf = p.open_pdf;
        }
        if let Some(op) = live.as_ref().and_then(|l| l.table_drag(ui, &p.grid_rows)) {
            out.table_op = Some(op);
        }
        if live.as_ref().is_some_and(|l| l.grip_dragging(ui))
            && let Some(pos) = ui.input(|i| i.pointer.latest_pos())
        {
            out.autoscroll = edge_scroll(ui, pos, clip, ui.input(|i| i.stable_dt));
        }
    }
    #[cfg(feature = "collab")]
    {
        out.comment = paint_comments(ui, env, &canvas, visible.clone(), notes, clip);
        paint_peers(
            ui,
            env,
            &canvas,
            visible.clone(),
            peers,
            pane.with_max_x(clip.right()),
            &mut vs.peer_carets,
        );
    }
    if gutter_w > 0.0 {
        let (right, diff_x) = (
            pane.left() + env.numbers_w - 6.0,
            pane.left() + env.numbers_w + 1.0,
        );
        let first = visible.start;
        let at_start = first == 0
            || canvas
                .lines
                .range(first - 1)
                .zip(canvas.lines.range(first))
                .is_none_or(|(p, n)| p.end != n.start);
        let rows = canvas.gutter_rows(visible.clone());
        out.hunk_click = gutter::paint_rows(
            ui,
            rows,
            canvas.lines.line_of_unit(first) + usize::from(!at_start),
            at_start,
            env.show_numbers
                .then_some((right, &style.font_id, visuals.weak_text_color())),
            (!env.diff_marks.is_empty()).then_some((diff_x, &env.diff_marks)),
        );
    }
    if env.fold_w > 0.0 {
        out.fold = super::fold::paint(
            ui,
            &canvas,
            visible.clone(),
            doc,
            (
                pane.left() + gutter_w - env.fold_w,
                pane.with_max_x(clip.right()),
            ),
            id,
        );
    }
    if ui
        .ctx()
        .accesskit_node_builder(id, |n| {
            if env.read_only {
                n.set_read_only();
            } else {
                n.add_action(egui::accesskit::Action::ReplaceSelectedText);
            }
            n.add_action(egui::accesskit::Action::SetTextSelection);
        })
        .is_some()
    {
        accessible(ui, id, &canvas, visible, sel, style, env.wrap);
    }
    out.toggle = pointer(
        ui,
        &canvas,
        live.as_ref(),
        env.read_only,
        vs,
        sel,
        &mut out.new_sel,
        &mut out.autoscroll,
        &r,
        clip,
        (env.nested.is_none(), env.config.table_dblclick_source),
    );
}

fn squiggles(painter: &egui::Painter, at: Pos2, g: &Galley) {
    use egui::emath::GuiRounding as _;
    let squiggle = super::highlight::SQUIGGLE;
    let text = &g.job.text;
    let mut marks: Vec<(usize, usize)> = Vec::new();
    let (mut b, mut c) = (0, 0);
    for s in &g.job.sections {
        let (sb, se) = (s.byte_range.start.0, s.byte_range.end.0);
        if s.format.underline.color != squiggle || s.format.underline.width != 0.0 || sb < b {
            continue;
        }
        let count = |r: std::ops::Range<usize>| text.get(r).map_or(0, |t| t.chars().count());
        let cs = c + count(b..sb);
        let ce = cs + count(sb..se);
        marks.push((cs, ce));
        (b, c) = (se, ce);
    }
    if marks.is_empty() {
        return;
    }
    let clip = painter.clip_rect();
    let ppp = painter.pixels_per_point();
    let mut mesh = egui::Mesh::default();
    let mut c0 = 0;
    for row in &g.rows {
        let n = row.glyphs.len();
        let o = at + row.pos.to_vec2();
        let visible = o.y + row.size.y >= clip.min.y && o.y <= clip.max.y;
        for &(a, b) in marks.iter().filter(|_| visible) {
            let (s, e) = (a.max(c0), b.min(c0 + n));
            if s >= e {
                continue;
            }
            let (g0, g1) = (&row.glyphs[s - c0], &row.glyphs[e - 1 - c0]);
            let y = o.y + g0.pos.y - g0.font_ascent + g0.line_height - 3.0;
            let x0 = (o.x + g0.pos.x).max(clip.min.x - 4.0).floor();
            let x1 = (o.x + g1.pos.x + g1.advance_width).min(clip.max.x + 4.0);
            let phase = (x0 - (o.x + g0.pos.x)).round().max(0.0) as usize;
            for k in 0..(x1 - x0).round().max(0.0) as usize {
                let dy = [0.0, 1.0, 2.0, 1.0][(k + phase) % 4];
                let dot =
                    Rect::from_min_size(egui::pos2(x0 + k as f32, y + dy), egui::vec2(1.0, 1.0));
                mesh.add_colored_rect(dot.round_to_pixels(ppp), squiggle);
            }
        }
        c0 += row.char_count_including_newline().0;
    }
    painter.add(mesh);
}

fn caret_content_rect(env: &Env<'_>, text: &str, head: usize, entry: &Cached) -> Option<Rect> {
    let len = text.len();
    let head = head.min(len);
    let canvas = Canvas {
        live: entry.live.as_ref(),
        lines: &entry.lines,
        text,
        origin: Pos2::ZERO,
    };
    entry
        .view
        .comp
        .as_ref()
        .and_then(|c| {
            Some(
                canvas
                    .text_caret(&c.galley, CCursor::new(c.caret))
                    .translate(egui::Vec2::Y * canvas.lines.paragraph(c.unit)?.0),
            )
        })
        .or_else(|| canvas.caret_rect_at(head, entry.view.prefer_next(head)))
        .or_else(|| {
            (len == 0)
                .then(|| Rect::from_min_size(Pos2::ZERO, egui::vec2(0.0, env.style.line_height)))
        })
}

#[allow(clippy::too_many_arguments)]
fn report_scroll(
    ui: &Ui,
    env: &Env<'_>,
    text: &str,
    sel: &Selections,
    caret_moved: bool,
    s: &mut PaneScroll,
    entry: &mut Cached,
    laid: &Laid,
    autoscroll: Option<f32>,
    (inner_w, x_offset): (f32, f32),
) {
    if s.force.is_none() {
        let own = std::mem::take(&mut entry.view.self_scrolled);
        s.user_scrolled |= own;
        s.touched |= own;
    }
    if let Some(d) = autoscroll {
        s.force = Some((s.offset + d).clamp(0.0, s.max_offset()));
        entry.view.self_scrolled = true;
        ui.ctx().request_repaint();
    }
    s.map = ScrollMap::from_lines(entry.lines.line_source());
    if s.hold_restored_line(crate::preview::markdown::user_input(ui.ctx())) {
        ui.ctx().request_repaint();
    }
    let head = sel.primary().head.min(text.len());
    s.anchor = caret_content_rect(env, text, head, entry)
        .map(|r| (r.center().y - s.offset).clamp(0.0, s.viewport_h.max(0.0)));
    if caret_moved {
        s.anchor_moved = true;
    }
    if env.wrap_on {
        entry.view.wrap_delta = env.avail_w - inner_w;
    }
    entry.view.x_offset = x_offset;
    if laid.pin_bottom && s.force.is_none() && s.offset < s.max_offset() {
        s.force = Some(s.max_offset());
        ui.ctx().request_repaint();
    }
    let now = View {
        y: s.offset,
        h: env.view_h,
        carets: laid.view.carets,
        target: None,
    };
    if entry.lines.stale_pending()
        || entry.lines.needs_focus(&now)
        || (laid.prefetch_skipped && entry.lines.prefetch_pending(&now, PREFETCH_SCREENS) > 0)
    {
        ui.ctx().request_repaint();
    }
}

fn guide_xs(g: &Galley, tab_width: u8) -> Vec<f32> {
    let w = usize::from(tab_width.max(1));
    let (mut col, mut starts) = (0, Vec::new());
    for (ci, c) in g.text().chars().enumerate() {
        if col % w == 0 {
            starts.push(ci);
        }
        col = match c {
            ' ' => col + 1,
            '\t' => (col / w + 1) * w,
            _ => break,
        };
    }
    starts.truncate(col / w);
    starts
        .into_iter()
        .map(|ci| g.pos_from_cursor(egui::text::CCursor::new(ci)).min.x + 0.5)
        .collect()
}

#[derive(Default)]
struct Guides {
    prev: Option<Vec<f32>>,
    gap: Vec<(Pos2, f32)>,
}

impl Guides {
    fn unit(
        &mut self,
        at: Pos2,
        h: f32,
        xs: Option<Vec<f32>>,
        mut paint: impl FnMut(Pos2, f32, &[f32]),
    ) {
        let Some(xs) = xs else {
            if self.prev.is_some() {
                self.gap.push((at, h));
            }
            return;
        };
        let n = self.prev.as_ref().map_or(0, |p| p.len().min(xs.len()));
        for (at, h) in self.gap.drain(..) {
            paint(at, h, &xs[..n]);
        }
        paint(at, h, &xs);
        self.prev = Some(xs);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_carets(
    ui: &Ui,
    env: &Env<'_>,
    text: &str,
    sel: &Selections,
    entry: &mut Cached,
    caret: &mut crate::caret::Caret,
    p: &Painted,
    edited: bool,
) -> Option<Rect> {
    let (id, origin, viewport, len) = (env.id, p.origin, p.viewport, text.len());
    let head = sel.primary().head.min(len);
    let focused = ui.memory(|m| m.has_focus(id)) && ui.input(|i| i.focused);
    let canvas = Canvas {
        live: entry.live.as_ref(),
        lines: &entry.lines,
        text,
        origin,
    };
    let cursor_rect =
        caret_content_rect(env, text, head, entry).map(|r| r.translate(origin.to_vec2()));
    let row = cursor_rect
        .filter(|_| focused)
        .map(|r| r.translate(-origin.to_vec2()));
    entry.view.origin = origin;
    entry.view.clip = Some(viewport);
    let smooth = crate::anim::enabled(crate::anim::Group::Caret) && ui.style().animation_time > 0.0;
    let cfg = env.config;
    let look = crate::caret::Look {
        glide_ms: if smooth { cfg.caret_glide_ms } else { 0 },
        trail_ms: if smooth && !(cfg.professional && cfg.pro_effects) && cfg.caret_trail {
            cfg.caret_trail_ms
        } else {
            0
        },
        trail_opacity: cfg.caret_trail_opacity,
        trail_width: cfg.caret_trail_width,
        color: None,
        blink: true,
    };
    caret.paint_row(
        ui,
        row,
        ((env.tab_id, env.nav_gen), head),
        edited,
        env.view_h,
        viewport,
        look,
        origin,
    );
    if focused && sel.ranges().len() > 1 && caret.alpha > 0.0 {
        let last = p
            .visible
            .end
            .checked_sub(1)
            .and_then(|e| canvas.lines.range(e));
        if let (Some(first), Some(last)) = (canvas.lines.range(p.visible.start), last) {
            let (rs, primary) = (sel.ranges(), sel.primary_index());
            let painter = ui.painter_at(viewport);
            let color = ui
                .visuals()
                .text_cursor
                .stroke
                .color
                .gamma_multiply(caret.alpha);
            let ppp = ui.pixels_per_point();
            let from = rs.partition_point(|s| s.head < first.start);
            let heads = rs
                .iter()
                .enumerate()
                .skip(from)
                .take_while(|(_, s)| s.head <= last.end)
                .filter(|&(i, _)| i != primary)
                .map(|(_, s)| s.head);
            for c in canvas.caret_rects(heads) {
                let bar = crate::caret::bar(c.center_top(), c.height(), ppp, viewport.left());
                painter.rect_filled(bar, 0.0, color);
            }
        }
    }
    if let Some(r) = cursor_rect.filter(|_| ui.memory(|m| m.owns_ime_events(id)) && !env.read_only)
    {
        ui.output_mut(|o| {
            o.ime = Some(egui::output::IMEOutput {
                purpose: egui::IMEPurpose::Normal,
                rect: viewport,
                cursor_rect: r.expand2(egui::vec2(1.5, 0.0)),
                should_interrupt_composition: false,
            });
        });
    }
    cursor_rect
}

#[cfg(feature = "collab")]
fn paint_peers(
    ui: &Ui,
    env: &Env<'_>,
    canvas: &Canvas<'_>,
    visible: Range<usize>,
    peers: &[RemoteCaret<'_>],
    pane: Rect,
    carets: &mut Vec<(u64, crate::caret::Caret)>,
) {
    use egui::{pos2, vec2};
    let gutter_w = env.gutter_w;
    carets.retain(|(id, _)| peers.iter().any(|p| p.id == *id));
    let mut clip = pane;
    clip.min.x += gutter_w;
    let painter = ui.painter_at(clip);
    let cfg = env.config;
    let anim = cfg.collab_caret_anim
        && crate::anim::enabled(crate::anim::Group::Caret)
        && ui.style().animation_time > 0.0;
    for p in peers {
        let (color, sel) = (p.color, p.sel);
        let r = sel.range();
        if !r.is_empty() {
            paint_range(
                &painter,
                canvas,
                visible.clone(),
                r,
                color.gamma_multiply(0.25),
                0.0,
            );
        }
        let i = match carets.iter().position(|(id, _)| *id == p.id) {
            Some(i) => i,
            None => {
                carets.push((p.id, crate::caret::Caret::default()));
                carets.len() - 1
            }
        };
        let caret = &mut carets[i].1;
        let Some(c) = canvas
            .caret_rect(sel.head)
            .filter(|c| c.bottom() >= pane.top() && c.top() <= pane.bottom())
        else {
            caret.hide();
            continue;
        };
        let look = crate::caret::Look {
            glide_ms: if anim { cfg.caret_glide_ms } else { 0 },
            trail_ms: if anim && cfg.caret_trail && !(cfg.professional && cfg.pro_effects) {
                cfg.caret_trail_ms
            } else {
                0
            },
            trail_opacity: cfg.caret_trail_opacity,
            trail_width: cfg.caret_trail_width,
            color: Some(color),
            blink: anim && ui.input(|i| i.focused),
        };
        caret.paint_row(
            ui,
            Some(c.translate(-canvas.origin.to_vec2())),
            ((env.tab_id, p.id), sel.head),
            false,
            env.view_h,
            clip,
            look,
            canvas.origin,
        );
        let top = caret.painted + canvas.origin.to_vec2();
        let flag = Rect::from_min_size(top, vec2(5.0, 4.0));
        painter.rect_filled(flag, 0.0, color);
        if gutter_w > 0.0 {
            ui.painter_at(pane).rect_filled(
                Rect::from_min_max(
                    pos2(pane.left() + gutter_w - 3.0, top.y),
                    pos2(pane.left() + gutter_w, top.y + c.height()),
                ),
                0.0,
                color,
            );
        }
        let hover = Rect::from_min_max(top - vec2(3.0, 0.0), top + vec2(6.0, c.height()));
        if ui.rect_contains_pointer(hover) {
            name_flag(
                ui,
                env.id.with(("peer", p.id)),
                top,
                c.height(),
                pane,
                color,
                p.name,
            );
        }
    }
}

pub(super) fn paint_range(
    painter: &egui::Painter,
    canvas: &Canvas<'_>,
    visible: Range<usize>,
    r: Range<usize>,
    fill: Color32,
    grow: f32,
) -> Option<Rect> {
    use egui::pos2;
    let mut first: Option<Rect> = None;
    for i in visible {
        let (Some(u), Some((y, g))) = (canvas.lines.range(i), canvas.lines.paragraph(i)) else {
            continue;
        };
        let Some(t) = canvas
            .text
            .get(u.clone())
            .filter(|_| r.start <= u.end && u.start < r.end)
        else {
            continue;
        };
        let at = |b: usize, prefer_next_row| {
            let head = &t[..floor_boundary(t, b.clamp(u.start, u.end) - u.start)];
            g.layout_from_cursor(CCursor {
                prefer_next_row,
                ..CCursor::new(head.chars().count())
            })
        };
        let (a, b) = (at(r.start, true), at(r.end, false));
        for ri in a.row..=b.row {
            let Some(row) = g.rows.get(ri) else { break };
            let left = if ri == a.row {
                row.row.x_offset(a.column)
            } else {
                0.0
            };
            let right = if ri == b.row {
                row.row.x_offset(b.column)
            } else {
                row.row.size.x
                    + if row.ends_with_newline {
                        row.row.height() * 0.5
                    } else {
                        0.0
                    }
            };
            let top = canvas.origin.y + y + row.pos.y;
            let rect = Rect::from_min_max(
                pos2(canvas.origin.x + row.pos.x + left, top),
                pos2(canvas.origin.x + row.pos.x + right, top + row.row.size.y),
            );
            painter.rect_filled(rect.expand(grow), grow.min(2.0), fill);
            first.get_or_insert(rect);
        }
    }
    first
}

#[cfg(feature = "collab")]
fn paint_comments(
    ui: &Ui,
    env: &Env<'_>,
    canvas: &Canvas<'_>,
    visible: Range<usize>,
    notes: &[CommentMark],
    clip: Rect,
) -> Option<(u64, u64)> {
    let painter = ui.painter_at(clip);
    let mut clicked = None;
    for n in notes {
        let Some(first) = paint_range(
            &painter,
            canvas,
            visible.clone(),
            n.range.clone(),
            n.color.gamma_multiply(0.18),
            0.0,
        ) else {
            continue;
        };
        painter.line_segment(
            [first.left_bottom(), first.right_bottom()],
            egui::Stroke::new(1.5, n.color),
        );
        if let Some(c) = crate::collab::margin_marker(
            ui,
            env.id.with(("comment", n.id)),
            egui::pos2(clip.right() - 12.0, first.top() + 2.0),
            n.color,
            &n.tip,
        ) && c
        {
            clicked = Some((n.session, n.id));
        }
    }
    clicked
}

#[cfg(feature = "collab")]
fn name_flag(ui: &Ui, id: egui::Id, top: Pos2, h: f32, pane: Rect, color: Color32, name: &str) {
    let font = egui::FontId::proportional((h * 0.7).clamp(9.0, 13.0));
    let [r, g, b, _] = color.to_array();
    let light = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b) > 150.0;
    let fg = if light {
        Color32::BLACK
    } else {
        Color32::WHITE
    };
    let galley = ui.painter().layout_no_wrap(name.to_string(), font, fg);
    let size = galley.size() + egui::vec2(8.0, 2.0);
    let above = top.y - size.y >= pane.top();
    let min = if above {
        egui::pos2(top.x, top.y - size.y)
    } else {
        egui::pos2(top.x, top.y + h)
    };
    let rect = Rect::from_min_size(min, size);
    let painter = ui
        .ctx()
        .layer_painter(egui::LayerId::new(egui::Order::Tooltip, id));
    painter.rect_filled(rect, 2.0, color);
    painter.galley(rect.min + egui::vec2(4.0, 1.0), galley, fg);
}

fn grid_cell(live: Option<&Live>, sel: &Selections) -> Option<Range<usize>> {
    let (l, [s]) = (live?, sel.ranges()) else {
        return None;
    };
    let c = l.grid_cell(s.range().start)?;
    (l.grid_cell(s.range().end).as_ref() == Some(&c)).then_some(c)
}

fn ends_open_row(text: &str, at: usize) -> bool {
    let row = &text[iron_sheets_md::edit::line_start(text, at)..at];
    let rest = &text[at..iron_sheets_md::edit::line_end(text, at)];
    rest.trim().is_empty() && row.trim_start_matches(['>', ' ']).starts_with('|')
}

fn in_cell(
    live: Option<&Live>,
    text: &str,
    sel: &Selections,
    a: &EditAction,
) -> Option<Result<usize, EditAction>> {
    if !sel.primary().is_empty()
        && let Some(e) = on_cell_block(live?, text, sel, a)
    {
        return Some(e);
    }
    let pipe = matches!(a, EditAction::Insert(x) if x.contains('|'));
    if !pipe
        && !matches!(
            a,
            EditAction::Tab { .. }
                | EditAction::Newline
                | EditAction::Paste(_)
                | EditAction::Delete { .. }
        )
    {
        return None;
    }
    let c = grid_cell(live, sel)?;
    let s = sel.primary().range();
    if matches!(a, EditAction::Insert(x) if x == "|") && s.is_empty() && ends_open_row(text, s.end)
    {
        return None;
    }
    let gfm = match a {
        EditAction::Paste(p) => table::tsv_of_gfm(&action::normalize_paste(p)),
        _ => None,
    };
    if let Some(tsv) = gfm {
        let t = table::parse(text, live?.grid_table(c.start)?)?;
        return Some(Err(EditAction::Edits(
            table::paste(text, &t, s.start, &tsv),
            Origin::Paste,
        )));
    }
    match a {
        EditAction::Insert(x) => return Some(Err(EditAction::Insert(table::escape(x)))),
        EditAction::Delete { forward, .. } if s.is_empty() => {
            let tx = action::plan(text, sel, a, true)?;
            if tx
                .edits
                .iter()
                .all(|e| c.start <= e.range.start && e.range.end <= c.end)
            {
                return None;
            }
            let r = if *forward {
                s.start..c.end
            } else {
                c.start..s.start
            };
            let edits = table::Edits {
                caret: r.start,
                edits: vec![(r.clone(), String::new())],
            };
            return Some(if r.is_empty() {
                Ok(s.start)
            } else {
                Err(EditAction::Edits(edits, Origin::Typing))
            });
        }
        EditAction::Paste(p) if !p.contains('\t') || !s.is_empty() => {
            let p = action::normalize_paste(p);
            return Some(Err(EditAction::Paste(
                table::escape(p.trim_end_matches('\n')).replace('\n', "<br>"),
            )));
        }
        EditAction::Delete { .. } => return None,
        _ => {}
    }
    let t = table::parse(text, live?.grid_table(c.start)?)?;
    let (mv, origin) = match a {
        EditAction::Tab { outdent, .. } => {
            (table::next_cell(text, &t, s.end, *outdent), Origin::Command)
        }
        EditAction::Newline => (table::enter(text, &t, s.end), Origin::Command),
        EditAction::Paste(p) => (
            table::Move::Edit(table::paste(text, &t, s.start, &action::normalize_paste(p))),
            Origin::Paste,
        ),
        _ => return None,
    };
    Some(cell_move(mv, origin))
}

fn cell_move(mv: table::Move, origin: Origin) -> Result<usize, EditAction> {
    match mv {
        table::Move::Caret(c) => Ok(c),
        table::Move::Edit(e) => Err(EditAction::Edits(e, origin)),
    }
}

fn source_cell(text: &str, sel: &Selections, a: &EditAction) -> Option<Result<usize, EditAction>> {
    let (EditAction::Tab { outdent, .. }, [s]) = (a, sel.ranges()) else {
        return None;
    };
    let r = s.range();
    let from = iron_sheets_md::edit::line_start(text, r.start);
    let row = text.get(from..iron_sheets_md::edit::line_end(text, r.end))?;
    if row.contains('\n') || !row.contains('|') {
        return None;
    }
    let t = action::table_at(text, r.end)?;
    table::cell_at(&t, r.end)?;
    let mv = table::next_cell(text, &t, r.end, *outdent);
    Some(cell_move(mv, Origin::Command))
}

fn on_cell_block(
    live: &Live,
    text: &str,
    sel: &Selections,
    a: &EditAction,
) -> Option<Result<usize, EditAction>> {
    let (range, blk) = live.grid_block(&[sel.primary().range()])?;
    let t = table::parse(text, range)?;
    let head = sel.primary().head;
    let e = match a {
        EditAction::Delete { .. } | EditAction::Cut => {
            table::clear(text, &t, blk.0, blk.1, blk.2, blk.3, head)
        }
        EditAction::Insert(x) => table::clear_typing(text, &t, blk, head, x),
        EditAction::Paste(p) => {
            let at = t.rows.get(blk.0)?.cells.get(blk.2)?.content.start;
            let p = action::normalize_paste(p);
            let tsv = table::tsv_of_gfm(&p);
            table::paste(text, &t, at, tsv.as_deref().unwrap_or(&p))
        }
        EditAction::Tab { .. } | EditAction::Newline => return Some(Ok(head)),
        _ => return None,
    };
    Some(Err(EditAction::Edits(e, Origin::Command)))
}

fn cell_block_text(live: Option<&Live>, text: &str, sel: &Selections) -> Option<String> {
    let (range, (r0, r1, c0, c1)) = live?
        .grid_block(&[sel.primary().range()])
        .filter(|_| sel.ranges().len() == 1)?;
    Some(table::copy_cells(
        text,
        &table::parse(text, range)?,
        r0,
        r1,
        c0,
        c1,
    ))
}

fn table_landing(live: Option<&Live>, text: &str, cur: &Sel, sel: Sel, nav: Nav) -> Sel {
    let Some((l, r)) = live.and_then(|l| Some((l, l.grid_table(sel.head)?))) else {
        return sel;
    };
    let at = match nav {
        Nav::Text(_) => table::parse(text, r).map_or(sel.head, |t| {
            table::snap_motion(text, &t, cur.head, sel.head)
        }),
        _ if l.grid_cell(sel.head).is_some() => sel.head,
        _ => sel
            .goal_x
            .and_then(|x| l.grid_row_hit(text, sel.head, x))
            .unwrap_or(sel.head),
    };
    Sel {
        anchor: at,
        head: at,
        ..sel
    }
}

fn repad(live: &Live, text: &str, start: usize, key: u64) -> Option<Transaction> {
    let (range, _) = live
        .table_at(text, start)
        .filter(|t| t.0.start == start && t.1 != key)?;
    let e = table::format(text, &table::parse(text, range)?);
    let edits = e
        .edits
        .into_iter()
        .map(|(range, insert)| iron_sheets_app_core::editor::transaction::Edit { range, insert })
        .collect::<Vec<_>>();
    (!edits.is_empty()).then_some(Transaction {
        edits,
        select: None,
        origin: Origin::Command,
    })
}

fn task_box(canvas: &Canvas<'_>, live: &Live, pos: Pos2) -> Option<usize> {
    let at = canvas.byte_at(pos)?;
    let r = canvas.lines.range(canvas.lines.unit_of_byte(at))?;
    if live.source
        || !matches!(
            live.unit(r.start, r.end),
            super::live::UnitLook::Text { revealed: false }
        )
    {
        return None;
    }
    let open = super::highlight::task_box_at(canvas.text, at)?;
    let (a, z) = (canvas.caret_rect(open)?, canvas.caret_rect(open + 1)?);
    (a.left() - 1.0..=z.left() + 1.0)
        .contains(&pos.x)
        .then_some(open + 1)
}

#[allow(clippy::too_many_arguments)]
fn pointer(
    ui: &Ui,
    canvas: &Canvas<'_>,
    live: Option<&Live>,
    read_only: bool,
    vs: &mut TabView,
    sel: &Selections,
    new_sel: &mut Option<Selections>,
    autoscroll: &mut Option<f32>,
    r: &Response,
    pane: Rect,
    (top, dbl_source): (bool, bool),
) -> Option<usize> {
    let current = sel.primary();
    let (pressed, down, m, pos, now, dt) = ui.input(|i| {
        (
            i.pointer.primary_pressed(),
            i.pointer.primary_down(),
            i.modifiers,
            i.pointer.latest_pos(),
            i.time,
            i.stable_dt,
        )
    });
    let (shift, alt) = (m.shift, m.alt && !m.shift && !m.command);
    let pos = pos?;
    if pressed && r.hovered() {
        r.request_focus();
        if top && !read_only && !shift && !alt && !m.command && canvas.below_end_widget(pos) {
            vs.last_press = None;
            vs.gesture = None;
            vs.append_line = true;
            return None;
        }
        if let Some(b) = live
            .filter(|_| !read_only && !shift && !alt && !m.command)
            .and_then(|l| task_box(canvas, l, pos))
        {
            vs.last_press = None;
            vs.gesture = None;
            return Some(b);
        }
        let (at, prefer) = canvas.cursor_at(pos).unwrap_or((0, false));
        if live.is_some_and(|l| l.click_inert(at, shift && m.command))
            && (!shift || m.command)
            && !alt
        {
            vs.last_press = None;
            vs.gesture = None;
            vs.inert = true;
            return None;
        }
        vs.inert = false;
        vs.pref = Some((at, prefer));
        if alt {
            let mut v = sel.ranges().to_vec();
            v.push(Sel::new(at, at));
            *new_sel = Some(Selections::new(v, sel.ranges().len()));
            vs.caret_undo.push(sel.clone());
            vs.gesture = None;
            vs.last_press = Some((now, pos, 1, at));
            vs.alt_press = Some(now);
            vs.alt_anchor = Some(at);
            vs.alt_base = sel.ranges().to_vec();
            (vs.dragging, vs.drag_moved) = (true, false);
            return None;
        }
        vs.alt_anchor = None;
        *new_sel = Some(press(canvas, vs, current, at, shift, now, pos));
        return None;
    }
    if !down {
        vs.dragging = false;
        if vs.alt_anchor.is_some() {
            vs.last_press = None;
        }
        let (double, triple) = (r.double_clicked(), r.triple_clicked());
        let after_alt = vs.alt_press.is_some_and(|t| now - t < 2.0 * CLICK_SECS);
        if vs.inert {
            return None;
        }
        if (double || triple) && !shift && after_alt && vs.alt_anchor.is_some() {
            let at = vs.alt_anchor.unwrap_or(0);
            let unit = clicked(
                canvas,
                if triple {
                    Granularity::Line
                } else {
                    Granularity::Word
                },
                at,
            );
            *new_sel = Some(with_primary(sel, Sel::new(unit.start, unit.end)));
        } else if (double || triple) && !shift && !after_alt {
            let at = vs
                .click_byte(pos, canvas.text)
                .or_else(|| canvas.byte_at(pos))
                .unwrap_or(0);
            if dbl_source && let Some(l) = live.filter(|l| l.grid_cell(at).is_some()) {
                vs.source_table = l.grid_table(at).map(|t| t.start);
            }
            *new_sel = Some(Selections::single(clicked(
                canvas,
                if triple {
                    Granularity::Line
                } else {
                    Granularity::Word
                },
                at,
            )));
        }
        return None;
    }
    if !vs.dragging {
        return None;
    }
    if !vs.drag_moved {
        if vs
            .last_press
            .is_some_and(|l| l.1.distance(pos) <= CLICK_DIST)
        {
            return None;
        }
        vs.drag_moved = true;
    }
    let (at, prefer) = canvas.cursor_at(pos)?;
    vs.pref = Some((at, prefer));
    *new_sel = Some(match vs.alt_anchor {
        Some(anchor) => {
            let mut v = vs.alt_base.clone();
            v.push(Sel::new(anchor, at));
            Selections::new(v, vs.alt_base.len())
        }
        None => drag(canvas, vs, current, at),
    });
    *autoscroll = edge_scroll(ui, pos, pane, dt).or(*autoscroll);
    None
}

fn edge_scroll(ui: &Ui, pos: Pos2, pane: Rect, dt: f32) -> Option<f32> {
    let over = if pos.y < pane.top() + DRAG_SCROLL_EDGE {
        -((pane.top() + DRAG_SCROLL_EDGE - pos.y) / DRAG_SCROLL_EDGE)
    } else if pos.y > pane.bottom() - DRAG_SCROLL_EDGE {
        (pos.y - (pane.bottom() - DRAG_SCROLL_EDGE)) / DRAG_SCROLL_EDGE
    } else {
        return None;
    };
    ui.ctx().request_repaint();
    Some(over.clamp(-1.0, 1.0) * DRAG_SCROLL_MAX * dt)
}

#[cfg(feature = "plugins")]
#[allow(clippy::too_many_arguments)]
fn paint_extra_decos(
    ui: &Ui,
    painter: &egui::Painter,
    canvas: &Canvas<'_>,
    decos: Decos<'_>,
    text: &str,
    big: Option<&iron_sheets_md::WindowHighlighter>,
    visible: Range<usize>,
    style: &EditorStyle,
    id: egui::Id,
    plugin_cmds: &mut Vec<(String, String)>,
) {
    let look = crate::plugin_decos::SpanLook {
        font: &style.font_id,
        text: style.text,
        bg: ui.visuals().panel_fill,
    };
    let mut para_decos = Vec::new();
    for i in visible {
        if canvas.lines.hidden(i) || canvas.lines.replaced(i) {
            continue;
        }
        let Some((y, g)) = canvas.lines.paragraph(i) else {
            continue;
        };
        let Some(r) = canvas.lines.range(i) else {
            continue;
        };
        if r.is_empty() {
            continue;
        }
        let skip = super::highlight::skip_ranges_at(text, big, r.start, r.end).unwrap_or_default();
        para_decos.clear();
        let callout = || iron_sheets_md::live::in_quote_callout(text, r.start);
        decos.reg.decorate_all(
            decos.path,
            &text[r.clone()],
            &skip,
            &callout,
            &mut para_decos,
        );
        para_decos.retain(|d| d.extra.is_some() && d.shown_on(decos.surface));
        if para_decos.is_empty() {
            continue;
        }
        let unit = &text[r.clone()];
        let at = canvas.origin + egui::Vec2::Y * y;
        for (k, d) in para_decos.iter().enumerate() {
            let Some(ex) = &d.extra else {
                continue;
            };
            let a = floor_boundary(unit, d.range.start.min(unit.len()));
            let b = floor_boundary(unit, d.range.end.min(unit.len()));
            if a >= b {
                continue;
            }
            let c0 = unit[..a].chars().count();
            let c1 = unit[..b].chars().count();
            let p0 = g.pos_from_cursor(CCursor::new(c0));
            let p1 = g.pos_from_cursor(CCursor::new(c1));
            let span_rect = if (p0.min.y - p1.min.y).abs() < 1.0 {
                Rect::from_min_max(
                    egui::pos2(p0.min.x, p0.min.y),
                    egui::pos2(p1.max.x.max(p0.min.x + 2.0), p1.max.y),
                )
            } else {
                Rect::from_min_max(egui::pos2(0.0, p0.min.y), egui::pos2(g.size().x, p1.max.y))
            }
            .translate(at.to_vec2());
            crate::plugin_decos::paint_span(
                ui,
                painter,
                span_rect,
                ex,
                &look,
                id.with((r.start, k)),
                plugin_cmds,
            );
        }
    }
}

#[cfg(feature = "plugins")]
#[allow(clippy::too_many_arguments)]
fn paint_plugin_glyph_subs(
    ui: &Ui,
    painter: &egui::Painter,
    canvas: &Canvas<'_>,
    subs: &[[String; 2]],
    text: &str,
    big: Option<&iron_sheets_md::WindowHighlighter>,
    visible: Range<usize>,
    style: &EditorStyle,
    active_head: Option<usize>,
) {
    let bg = ui.visuals().panel_fill;
    for i in visible {
        if canvas.lines.hidden(i) || canvas.lines.replaced(i) {
            continue;
        }
        let Some((y, g)) = canvas.lines.paragraph(i) else {
            continue;
        };
        let Some(r) = canvas.lines.range(i) else {
            continue;
        };
        if r.is_empty() {
            continue;
        }
        let skip = super::highlight::skip_ranges_at(text, big, r.start, r.end).unwrap_or_default();
        let unit = &text[r.clone()];
        let at = canvas.origin + egui::Vec2::Y * y;
        let mut idx = 0usize;
        while idx < unit.len() {
            if !unit.is_char_boundary(idx) {
                idx += 1;
                continue;
            }
            if skip.iter().any(|sr| idx >= sr.start && idx < sr.end) {
                idx += 1;
                continue;
            }
            let rest = &unit[idx..];
            let mut matched: Option<(&str, &str)> = None;
            for [pat, repl] in subs {
                if rest.starts_with(pat.as_str()) {
                    let end = idx + pat.len();
                    let overlaps_skip = skip.iter().any(|sr| idx < sr.end && end > sr.start);
                    if !overlaps_skip {
                        matched = Some((pat.as_str(), repl.as_str()));
                        break;
                    }
                }
            }
            if let Some((pat, repl)) = matched {
                let end = idx + pat.len();
                let abs_start = r.start + idx;
                let abs_end = r.start + end;
                let caret_inside = active_head.is_some_and(|h| h >= abs_start && h <= abs_end);
                if !caret_inside {
                    let c0 = unit[..idx].chars().count();
                    let c1 = unit[..end].chars().count();
                    let p0 = g.pos_from_cursor(CCursor::new(c0));
                    let p1 = g.pos_from_cursor(CCursor::new(c1));
                    if (p0.min.y - p1.min.y).abs() < 1.0 {
                        let span_rect = Rect::from_min_max(
                            egui::pos2(p0.min.x, p0.min.y),
                            egui::pos2(p1.max.x.max(p0.min.x + 2.0), p1.max.y),
                        )
                        .translate(at.to_vec2());
                        crate::plugin_decos::paint_glyph_replace(
                            painter,
                            span_rect,
                            repl,
                            &style.font_id,
                            style.text,
                            bg,
                        );
                    }
                }
                idx = end;
            } else if let Some(ch) = rest.chars().next() {
                idx += ch.len_utf8();
            } else {
                break;
            }
        }
    }
}

#[cfg(feature = "plugins")]
fn fence_marker(line: &str) -> Option<(&str, &str)> {
    let c = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let rest = line.trim_start_matches(c);
    let marker = &line[..line.len() - rest.len()];
    (marker.len() >= 3).then(|| (marker, rest.split_whitespace().next().unwrap_or("")))
}

#[cfg(feature = "plugins")]
#[allow(clippy::too_many_arguments)]
fn collect_plugin_snap(
    ui: &Ui,
    tab: &Tab,
    doc: &Doc,
    entry: &Cached,
    p: &Painted,
    cursor_rect: Option<Rect>,
    content_h: f32,
    link_hover: &mut Option<(String, std::time::Instant)>,
    live: bool,
) -> super::PluginEditorSnap {
    use iron_sheets_app_core::plugins::{
        HoveredLink, VisibleCallout, VisibleCodeBlock, VisibleHeading,
    };
    const MAX_ITEMS: usize = 64;
    let first_line = if p.visible.is_empty() {
        0
    } else {
        entry.lines.line_of_unit(p.visible.start)
    };
    let last_line = if p.visible.is_empty() {
        0
    } else {
        entry.lines.line_of_unit(p.visible.end.saturating_sub(1))
    };
    let mut visible_headings = Vec::new();
    let mut visible_code_blocks = Vec::new();
    let mut visible_callouts = Vec::new();
    let ptr = ui
        .ctx()
        .pointer_latest_pos()
        .filter(|pt| p.viewport.contains(*pt));
    let mut open_fence = (doc.kind == FileKind::Markdown && !p.visible.is_empty())
        .then(|| entry.lines.range(p.visible.start))
        .flatten()
        .and_then(|first| {
            let big = entry.big.as_ref();
            let opener = super::highlight::fence_opener_above(&doc.text, big, first.start)?;
            let (marker, lang) = fence_marker(doc.text[opener.clone()].trim())?;
            let above = doc.text[opener.start..first.start].matches('\n').count();
            let line = first_line.saturating_sub(above);
            Some((line, lang.to_string(), marker, p.viewport.top()))
        });
    for u in p.visible.clone() {
        let Some((y, g)) = entry.lines.paragraph(u) else {
            continue;
        };
        let Some(r) = entry.lines.range(u) else {
            continue;
        };
        let line_text = &doc.text[r];
        let line_num = entry.lines.line_of_unit(u);
        let h = entry
            .lines
            .paragraph(u + 1)
            .map_or(g.rect.height(), |(ny, _)| (ny - y).max(g.rect.height()));
        let rect_px = [p.origin.x, p.origin.y + y, p.viewport.width(), h];
        let trimmed = line_text.trim_start();
        if let Some((start_l, ref lang, marker, top_y)) = open_fence {
            if trimmed.starts_with(marker)
                && trimmed
                    .trim_end()
                    .bytes()
                    .all(|b| marker.starts_with(b as char))
            {
                if visible_code_blocks.len() < MAX_ITEMS {
                    let bot_y = p.origin.y + y + h;
                    let rect = [
                        p.viewport.left(),
                        top_y,
                        p.viewport.width(),
                        (bot_y - top_y).max(1.0),
                    ];
                    let hovered = ptr.is_some_and(|pt| {
                        Rect::from_min_size(
                            egui::pos2(rect[0], rect[1]),
                            egui::vec2(rect[2], rect[3]),
                        )
                        .contains(pt)
                    });
                    visible_code_blocks.push(VisibleCodeBlock {
                        start_line: start_l,
                        end_line: line_num,
                        lang: lang.clone(),
                        rect,
                        hovered,
                    });
                }
                open_fence = None;
                continue;
            }
        } else if let Some((marker, lang)) = fence_marker(trimmed) {
            open_fence = Some((line_num, lang.to_string(), marker, p.origin.y + y));
            continue;
        }
        let hashes = line_text.bytes().take_while(|&b| b == b'#').count();
        if (1..=6).contains(&hashes)
            && line_text
                .as_bytes()
                .get(hashes)
                .is_some_and(|b| *b == b' ' || *b == b'\t')
            && visible_headings.len() < MAX_ITEMS
        {
            visible_headings.push(VisibleHeading {
                line: line_num,
                level: hashes as u8,
                text: line_text[hashes..].trim().to_string(),
                rect: rect_px,
            });
        }
        if let Some(after_gt) = trimmed.strip_prefix("> [!")
            && let Some(end_k) = after_gt.find(']')
            && visible_callouts.len() < MAX_ITEMS
        {
            let hovered = ptr.is_some_and(|pt| {
                Rect::from_min_size(
                    egui::pos2(rect_px[0], rect_px[1]),
                    egui::vec2(rect_px[2], rect_px[3]),
                )
                .contains(pt)
            });
            visible_callouts.push(VisibleCallout {
                line: line_num,
                kind: after_gt[..end_k].trim().to_string(),
                rect: rect_px,
                hovered,
            });
        }
    }
    if let Some((start_l, lang, _, top_y)) = open_fence
        && visible_code_blocks.len() < MAX_ITEMS
    {
        let bot_y = p.viewport.bottom();
        let rect = [
            p.viewport.left(),
            top_y,
            p.viewport.width(),
            (bot_y - top_y).max(1.0),
        ];
        let hovered = ptr.is_some_and(|pt| {
            Rect::from_min_size(egui::pos2(rect[0], rect[1]), egui::vec2(rect[2], rect[3]))
                .contains(pt)
        });
        visible_code_blocks.push(VisibleCodeBlock {
            start_line: start_l,
            end_line: last_line,
            lang,
            rect,
            hovered,
        });
    }
    let hovered_link = ptr.and_then(|pos| {
        let canvas = Canvas {
            lines: &entry.lines,
            text: &doc.text,
            origin: p.origin,
            live: entry.live.as_ref(),
        };
        let b = canvas.byte_at(pos)?;
        let link = super::features::link_at(&doc.text, b)
            .or_else(|| super::features::md_link_at(&doc.text, b))?;
        let target = match link {
            super::features::Link::Wiki { note, heading } => match heading {
                Some(h) if !h.is_empty() => format!("{note}#{h}"),
                _ => note,
            },
            super::features::Link::Url(u) => u,
            super::features::Link::Line(_) => return None,
        };
        let cr = canvas
            .caret_rect(b)
            .unwrap_or_else(|| Rect::from_min_size(pos, egui::vec2(8.0, 16.0)));
        let now = std::time::Instant::now();
        let dwell_ms = match link_hover {
            Some((prev, started)) if *prev == target => {
                now.saturating_duration_since(*started)
                    .as_millis()
                    .min(u128::from(u64::MAX)) as u64
            }
            _ => {
                *link_hover = Some((target.clone(), now));
                0
            }
        };
        Some(HoveredLink {
            target,
            rect: [cr.left(), cr.top(), cr.width().max(8.0), cr.height()],
            dwell_ms,
        })
    });
    if hovered_link.is_none() {
        *link_hover = None;
    }
    super::PluginEditorSnap {
        tab_id: tab.id,
        pass: ui.ctx().cumulative_pass_nr(),
        surface: crate::plugin_decos::editor_surface(live),
        caret_rect: cursor_rect.map(|r| [r.left(), r.top(), r.width(), r.height()]),
        editor_rect: [p.full.left(), p.full.top(), p.full.width(), p.full.height()],
        scroll_offset: tab.editor_scroll.offset,
        viewport_h: p.viewport.height(),
        content_h,
        visible_lines: [first_line, last_line],
        visible_headings,
        visible_code_blocks,
        visible_callouts,
        hovered_link,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_paste_that_is_dropped_removes_the_images_it_saved_late() {
        let f = std::env::temp_dir().join(format!("iron-sheets-late-{}.png", std::process::id()));
        let _ = std::fs::write(&f, b"x");
        let (tx, rx) = crossbeam_channel::unbounded();
        super::discard(rx, None);
        let mut saved = super::Saved::default();
        saved.files.push(f.clone());
        let _ = tx.send(Some(super::Converted { md: None, saved }));
        let t = std::time::Instant::now();
        while f.exists() && t.elapsed() < std::time::Duration::from_secs(5) {
            std::thread::yield_now();
        }
        assert!(!f.exists(), "the late image is removed");
    }

    use super::*;
    use egui::text::{LayoutSection, TextFormat};
    use egui::{Color32, FontId, pos2};

    #[test]
    fn readable_inset_centres_a_900_px_column() {
        assert_eq!(readable_inset(600.0), 0.0);
        assert_eq!(readable_inset(900.0), 0.0);
        assert_eq!(readable_inset(1101.0), 100.0);
        assert_eq!(1101.0 - 2.0 * readable_inset(1101.0), 901.0);
    }

    struct Plain;
    impl Sections for Plain {
        fn base_format(&self) -> TextFormat {
            TextFormat::simple(FontId::monospace(13.0), Color32::WHITE)
        }
        fn sections(&self, _text: &str, start: usize, end: usize, out: &mut Vec<LayoutSection>) {
            out.clear();
            out.push(LayoutSection {
                leading_space: 0.0,
                wrap_indent: 0.0,
                byte_range: egui::text::ByteIndex(0)..egui::text::ByteIndex(end - start),
                format: self.base_format(),
            });
        }
    }

    fn laid<R>(text: &str, f: impl FnOnce(&Canvas<'_>) -> R) -> R {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 400.0))),
            ..Default::default()
        };
        let mut res = None;
        let mut f = Some(f);
        let mut out = ctx.run_ui(input, |ui| {
            let mut cache = LineCache::default();
            cache.layout_big(ui, text, 300.0, &Plain, 0..0, &View::all());
            if let Some(f) = f.take() {
                res = Some(f(&Canvas {
                    lines: &cache,
                    text,
                    origin: Pos2::ZERO,
                    live: None,
                }));
            }
        });
        out.textures_delta.clear();
        res.expect("ran")
    }

    #[test]
    fn word_and_line_clicks_take_whole_words_and_lines_over_chunks() {
        let text = format!(
            "Some **bold** text, a.b_c and déjà vu\n{}",
            "longword ".repeat(2600)
        );
        laid(&text, |c| {
            let bold = text.find("bold").expect("bold") as usize;
            let a = text.find("a.b_c").expect("dots") as usize;
            assert_eq!(clicked(c, Granularity::Char, bold + 1), bold + 1..bold + 1);
            assert_eq!(
                clicked(c, Granularity::Word, bold + 1),
                bold..bold + 4,
                "a word without its markup"
            );
            let word = |at: usize| text[clicked(c, Granularity::Word, at)].to_string();
            assert_eq!(word(a), "a", "without the space before it");
            assert_eq!(word(a + 3), "b_c", "`_` is a word char, `.` a boundary");
            let ls = text.find('\n').expect("break") as usize + 1;
            assert_eq!(
                c.lines.len(),
                3,
                "the first line and two chunks of the long one"
            );
            assert_eq!(
                clicked(c, Granularity::Line, ls + 22_000),
                ls..text.len(),
                "triple-click takes the whole line over its chunks"
            );
            assert_eq!(clicked(c, Granularity::Line, bold), 0..ls - 1);

            let mut vs = TabView::default();
            let p = pos2(10.0, 10.0);
            let s = press(c, &mut vs, &Sel::new(0, 0), bold + 1, false, 100.0, p);
            assert_eq!(
                (s.primary().range(), vs.dragging),
                (bold + 1..bold + 1, true)
            );
            let s = press(c, &mut vs, s.primary(), bold + 1, false, 100.1, p);
            assert_eq!(
                s.primary().range(),
                bold..bold + 4,
                "the second press selects the word"
            );
            let s = drag(c, &vs, s.primary(), 0);
            assert_eq!(
                s.primary().range(),
                0..bold + 4,
                "dragging away from a double-click keeps the word and extends by words"
            );
            assert_eq!(s.primary().head, 0, "the head follows the pointer");
            let s = drag(c, &vs, s.primary(), ls + 5);
            assert_eq!(
                s.primary().range(),
                bold..ls + 8,
                "the other way: up to the end of the word under the pointer"
            );
            let s = press(c, &mut vs, s.primary(), bold + 1, false, 100.2, p);
            assert_eq!(
                s.primary().range(),
                0..ls - 1,
                "the third press selects the line"
            );
            let s = press(c, &mut vs, s.primary(), bold + 1, false, 101.0, p);
            assert_eq!(s.primary().range(), bold + 1..bold + 1);
            let s = press(
                c,
                &mut vs,
                s.primary(),
                bold + 30,
                true,
                101.6,
                pos2(20.0, 10.0),
            );
            assert_eq!(
                (s.primary().range(), s.primary().head),
                (bold + 1..bold + 30, bold + 30)
            );
            let s = press(c, &mut vs, s.primary(), 3, true, 102.2, pos2(20.0, 10.0));
            assert_eq!((s.primary().range(), s.primary().head), (3..bold + 1, 3));
            assert!(vs.dragging);
        });
    }

    #[test]
    fn typing_scrolls_by_the_least_that_shows_the_caret() {
        let caret = |x: f32, y: f32| Rect::from_min_size(pos2(x, y), egui::vec2(0.0, 16.0));
        let reveal = |r, xy, wh, max_y| reveal_with(r, xy, wh, max_y, None);
        assert_eq!(
            reveal(caret(50.0, 100.0), (0.0, 0.0), (400.0, 300.0), 1000.0),
            (None, None)
        );
        assert_eq!(
            reveal(caret(50.0, 400.0), (0.0, 0.0), (400.0, 300.0), 1000.0),
            (Some(132.0), None)
        );
        assert_eq!(
            reveal(caret(50.0, 200.0), (0.0, 500.0), (400.0, 300.0), 1000.0),
            (Some(184.0), None)
        );
        assert_eq!(
            reveal(caret(50.0, 2.0), (0.0, 500.0), (400.0, 300.0), 1000.0).0,
            Some(0.0)
        );
        assert_eq!(
            reveal(caret(50.0, 5000.0), (0.0, 0.0), (400.0, 300.0), 100.0).0,
            Some(100.0)
        );
        assert_eq!(
            reveal(caret(700.0, 100.0), (0.0, 0.0), (400.0, 300.0), 0.0),
            (None, Some(324.0))
        );
        assert_eq!(
            reveal(caret(10.0, 100.0), (300.0, 0.0), (400.0, 300.0), 0.0),
            (None, Some(0.0))
        );
    }

    #[test]
    fn typewriter_centers_caret_at_configured_height_and_clamps() {
        let caret = |y: f32| Rect::from_min_size(pos2(20.0, y), egui::vec2(0.0, 16.0));
        assert_eq!(
            reveal_with(caret(600.0), (0.0, 0.0), (400.0, 300.0), 1000.0, Some(0.5)),
            (Some(458.0), None)
        );
        assert_eq!(
            reveal_with(
                caret(600.0),
                (0.0, 458.0),
                (400.0, 300.0),
                1000.0,
                Some(0.5)
            ),
            (None, None)
        );
        assert_eq!(
            reveal_with(caret(600.0), (0.0, 0.0), (400.0, 400.0), 1000.0, Some(0.25)),
            (Some(508.0), None)
        );
        assert_eq!(
            reveal_with(caret(20.0), (0.0, 100.0), (400.0, 300.0), 1000.0, Some(0.5)),
            (Some(0.0), None)
        );
        assert_eq!(
            reveal_with(caret(1100.0), (0.0, 0.0), (400.0, 300.0), 950.0, Some(0.5)),
            (Some(950.0), None)
        );
    }

    #[test]
    fn edits_of_one_frame_share_the_smallest_prefix_and_suffix() {
        use iron_sheets_app_core::editor::transaction::Origin;
        let a = Transaction::one(2..2, "X", Origin::Typing);
        let first = shared(None, &a, 6);
        assert_eq!(first, (2, 4));
        let b = Transaction::one(5..6, "", Origin::Typing);
        assert_eq!(
            shared(Some(first), &b, 7),
            (2, 1),
            "the prefix up to the first change, the suffix after the last"
        );
        let none = Transaction {
            edits: vec![],
            select: None,
            origin: Origin::Command,
        };
        assert_eq!(shared(Some((3, 3)), &none, 9), (3, 3));
    }

    #[test]
    fn a_pane_with_a_pending_scroll_away_from_the_end_is_not_pinned_there() {
        let mut s = PaneScroll {
            content_h: 2000.0,
            viewport_h: 500.0,
            offset: 1500.0,
            ..Default::default()
        };
        assert!(pinned_at_bottom(&s));
        s.force = Some(900.0);
        assert!(
            !pinned_at_bottom(&s),
            "the sync's target wins over the old offset"
        );
        s.force = Some(1500.0);
        assert!(pinned_at_bottom(&s));
    }

    #[test]
    fn the_history_clock_counts_from_its_first_reading() {
        use std::time::{Duration, Instant};
        let now = Instant::now();
        assert_eq!(
            on_clock((now, 1e9), 1e9 + 2.5),
            now + Duration::from_millis(2500)
        );
        let earlier = on_clock((now, 7.0), 3.0);
        assert_eq!(
            on_clock((now, 7.0), 5.0) - earlier,
            Duration::from_secs(2),
            "a pause counts before the first reading too"
        );
    }

    #[test]
    fn a_jump_beside_the_pane_scrolls_by_the_least_and_centres_only_when_far() {
        let caret = |x: f32| Rect::from_min_size(egui::pos2(x, 0.0), egui::vec2(1.0, 16.0));
        let edge = DRAG_SCROLL_EDGE.min(100.0);
        assert_eq!(jump_x(caret(150.0), 0.0, 400.0), None, "visible: no scroll");
        assert_eq!(
            jump_x(caret(395.0), 0.0, 400.0),
            None,
            "visible near the edge (a right-click there): no scroll"
        );
        assert_eq!(
            jump_x(caret(420.0), 0.0, 400.0),
            Some(421.0 + edge - 400.0),
            "just beside the right edge: the least"
        );
        assert_eq!(
            jump_x(caret(950.0), 1000.0, 400.0),
            Some(950.0 - edge),
            "just beside the left edge: the least"
        );
        assert_eq!(
            jump_x(caret(5000.0), 0.0, 400.0),
            Some(5000.5 - 200.0),
            "far away: centred"
        );
    }

    #[test]
    fn the_history_clock_agrees_with_instant_now() {
        use std::time::{Duration, Instant};
        let a = history_clock(500.0);
        let skew = |x: Instant| x.max(Instant::now()) - x.min(Instant::now());
        assert!(skew(a) < Duration::from_secs(1), "{:?}", skew(a));
        assert_eq!(history_clock(502.5) - a, Duration::from_millis(2500));
    }

    #[test]
    fn a_caret_at_a_chunk_seam_stays_in_the_first_chunk_until_it_prefers_the_next_row() {
        let text = "a".repeat(45_000);
        laid(&text, |c| {
            let seam = c.lines.range(1).expect("second chunk").start;
            let (end, start) = (
                c.caret_rect_at(seam, false).expect("end"),
                c.caret_rect_at(seam, true).expect("start"),
            );
            assert!(
                end.top() < start.top(),
                "{end:?} vs {start:?}: the end of the first chunk is above the start of the next"
            );
            let last = c
                .row_motion(Nav::RowEnd, seam - 1, true, None, 0.0)
                .expect("row end");
            assert_eq!((last.at, last.prefer), (seam, false));
            let home = c
                .row_motion(Nav::RowStart, seam, false, None, 0.0)
                .expect("row start");
            assert!(
                home.at > 0 && home.at < seam,
                "the first chunk's last row, not the next chunk: {}",
                home.at
            );
        });
    }

    #[test]
    fn canvas_maps_bytes_and_positions_both_ways() {
        let text = "ab\n\ncdé 字\t x\nlast line that is long enough to wrap in a narrow pane, with many words";
        laid(text, |c| {
            assert_eq!(
                c.byte_at(pos2(-50.0, -50.0)),
                Some(0),
                "above the text: its start"
            );
            assert_eq!(
                c.byte_at(pos2(500.0, 5000.0)),
                Some(text.len()),
                "below: its end"
            );
            let heads = [0usize, 1, 3, 4, 9, 17, 30, 40];
            let one_by_one: Vec<Rect> = heads.iter().filter_map(|&b| c.caret_rect(b)).collect();
            assert_eq!(
                c.caret_rects(heads.into_iter()).collect::<Vec<_>>(),
                one_by_one,
                "counted on, the same rects"
            );
            for b in [0usize, 1, 3, 4, 9, 17, 30] {
                let r = c.caret_rect(b).expect("caret");
                assert_eq!(c.byte_at(r.center()), Some(b), "byte {b}");
            }
            let (e, l) = (
                c.caret_rect(2).expect("row end"),
                c.caret_rect(1).expect("last char"),
            );
            assert!(
                e.left() > l.left() && e.top() == l.top() && e.width() == 0.0,
                "{e:?} vs {l:?}"
            );
            assert!(c.caret_rect(text.len()).expect("end").left() > 0.0);
        });
    }
}
