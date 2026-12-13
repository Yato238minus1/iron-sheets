use super::features::Locate;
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
use egui::text_selection::text_cursor_state::{ccursor_next_word, ccursor_previous_word};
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
        Some(
            self.fit(
                &r,
                g.pos_from_cursor(cursor)
                    .translate(self.origin.to_vec2() + egui::Vec2::Y * y),
            ),
        )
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
                    g.pos_from_cursor(CCursor::new(c))
                        .translate(self.origin.to_vec2() + egui::Vec2::Y * y),
                ),
            )
        })
    }

    pub fn byte_at(&self, pos: Pos2) -> Option<usize> {
        self.cursor_at(pos).map(|c| c.0)
    }

    pub fn drop_byte(&self, pos: Pos2, ghost: Option<(usize, &str)>) -> Option<usize> {
        let local = pos - self.origin;
        let i = self.lines.paragraph_at_y(local.y)?;
        let r = self.lines.range(i)?;
        let (y, g) = self.lines.paragraph(i)?;
        let Some((at, t)) = ghost.filter(|&(at, t)| {
            r.contains(&at) && g.job.text.len() == r.len() + t.len()
        }) else {
            return self.byte_at(pos);
        };
        let c = g.cursor_from_pos(local - egui::Vec2::Y * y).index.0;
        let k = self.text[r.start..at].chars().count();
        let n = t.chars().count();
        Some(if c <= k {
            r.start + byte_of(&self.text[r], c)
        } else if c < k + n {
            at
        } else {
            r.start + byte_of(&self.text[r], c - n)
        })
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
        self.live.is_some_and(|l| {
            matches!(
                l.unit(r.start, r.end),
                super::live::UnitLook::Hidden(_)
            )
        })
    }
}

pub(super) fn append_line(path: &std::path::Path, len: usize) -> iron_sheets_app_core::command::Command {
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

fn rich_paste(
    ui: &Ui,
    id: egui::Id,
    html: Option<fn() -> Option<String>>,
    as_text: impl FnOnce() -> bool,
) {
    if !ui.memory(|m| m.has_focus(id)) {
        return;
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
    let Some(pasted) = ui.input(|i| {
        i.events.iter().find_map(|e| match e {
            egui::Event::Paste(t) => Some(t.clone()),
            _ => None,
        })
    }) else {
        return;
    };
    let now = ui.ctx().cumulative_frame_nr();
    let plain = ui
        .data_mut(|d| d.remove_temp::<u64>(plain_paste_id()))
        .is_some_and(|f| now <= f + 10);
    let Some(md) = html
        .filter(|_| !plain && !as_text())
        .and_then(|f| f())
        .filter(|h| iron_sheets_md::html_matches_text(h, &pasted))
        .and_then(|h| iron_sheets_md::html_to_markdown(&h))
    else {
        return;
    };
    ui.input_mut(|i| {
        for e in &mut i.events {
            if let egui::Event::Paste(t) = e {
                t.clone_from(&md);
            }
        }
    });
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

pub fn access_builds_id() -> egui::Id {
    egui::Id::NULL.with("editor_access_builds")
}

impl Locate for Canvas<'_> {
    fn byte_at(&self, pos: Pos2, text: &str) -> Option<usize> {
        Some(floor_boundary(text, Canvas::byte_at(self, pos)?).min(text.len()))
    }

    fn spot(&self, pos: Pos2) -> Option<usize> {
        Canvas::byte_at(self, pos)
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
    self_scrolled: bool,
    live_note: bool,
    table: Option<(usize, u64, u64, bool)>,
    source_table: Option<usize>,
    append_line: bool,
    #[cfg(feature = "collab")]
    peer_carets: Vec<(u64, crate::caret::Caret)>,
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
    let faint = env.ghost.as_ref().is_some_and(|g| std::ptr::eq(g, c));
    let key = rustc_hash::FxBuildHasher.hash_one((
        text.get(r.clone()),
        entry.ver,
        faint,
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
        .and_then(|src| entry.lines.compose(ui, src, c.at, &parts, faint))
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
const READABLE_W: f32 = 900.0;

fn readable_inset(col_w: f32) -> f32 {
    ((col_w - READABLE_W) / 2.0).max(0.0).floor()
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

fn word_at(text: &str, c: usize) -> Range<usize> {
    if text.is_empty() {
        return c..c;
    }
    let at = CCursor::new(c);
    ccursor_previous_word(text, at).index.0..ccursor_next_word(text, at).index.0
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
            let t = &canvas.text[r.clone()];
            let w = word_at(t, canvas.text[r.start..at.min(r.end)].chars().count());
            r.start + byte_of(t, w.start)..r.start + byte_of(t, w.end)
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
                if let Some(a) = bound_key(km, *key, *modifiers, markdown) {
                    out.push(Input::Do(a));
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
                    out.push(Input::Do(EditAction::Insert(t)))
                }
                Event::Paste(t) => out.push(Input::Do(EditAction::Paste(t))),
                Event::MiddleClickPaste { pos, text } if own(pos) => {
                    out.push(Input::PasteAt(pos, text))
                }
                Event::AccessKitActionRequest(egui::accesskit::ActionRequest {
                    action: egui::accesskit::Action::ReplaceSelectedText,
                    target_node,
                    target_tree,
                    data: Some(egui::accesskit::ActionData::Value(t)),
                }) if target_node == id.accesskit_id()
                    && target_tree == egui::accesskit::TreeId::ROOT =>
                {
                    out.push(Input::Do(EditAction::Insert(t.to_string())))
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

fn bound_key(
    km: &crate::keymap::Keymap,
    key: egui::Key,
    m: egui::Modifiers,
    markdown: bool,
) -> Option<EditAction> {
    [
        (
            "editor.dup_up",
            EditAction::DuplicateLines { up: true },
            false,
        ),
        (
            "editor.dup_down",
            EditAction::DuplicateLines { up: false },
            false,
        ),
        ("editor.line_up", EditAction::MoveLines { up: true }, false),
        (
            "editor.line_down",
            EditAction::MoveLines { up: false },
            false,
        ),
        ("editor.bold", EditAction::Format(Format::Bold), true),
        ("editor.italic", EditAction::Format(Format::Italic), true),
        ("editor.link", EditAction::Format(Format::Link), true),
        ("editor.code", EditAction::Format(Format::Code), true),
    ]
    .into_iter()
    .find(|(id, _, md_only)| (markdown || !md_only) && bound(km, id, key, m))
    .map(|(_, a, _)| a)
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
    base + std::time::Duration::from_secs_f64((time - t0).max(0.0))
}

fn shared(before: Option<(usize, usize)>, tx: &Transaction, old_len: usize) -> (usize, usize) {
    let (Some(first), Some(last)) = (tx.edits.first(), tx.edits.last()) else {
        return before.unwrap_or((old_len, 0));
    };
    let (p, s) = (first.range.start, old_len - last.range.end);
    before.map_or((p, s), |(bp, bs)| (bp.min(p), bs.min(s)))
}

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
            if std::mem::take(&mut live.waiting) {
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
    ghost: Option<Composition>,
    spotlight_active: bool,
    spotlight_entered: bool,
    spotlight_center_height: f32,
    #[cfg(feature = "plugins")]
    code_blocks: Option<iron_sheets_app_core::plugins::ResolvedCodeBlockFx>,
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
    full_rect: Rect,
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
    #[cfg(feature = "pdf-view")]
    open_pdf: Option<super::live::OpenPdf>,
    #[cfg(feature = "collab")]
    comment: Option<(u64, u64)>,
}

pub(super) fn show_tab(
    ui: &mut Ui,
    state: &mut AppState,
    tab: &mut Tab,
    take_focus: bool,
    nested: Option<&Nested>,
) -> Option<Frame> {
    #[cfg(feature = "plugins")]
    let (spotlight_on, spotlight_col_w, spotlight_center_height, code_blocks) = {
        let blocked = state.config.professional && state.config.pro_effects;
        state
            .modules
            .get::<iron_sheets_app_core::plugins::PluginHost>(
                iron_sheets_app_core::modules::PLUGINS,
            )
            .map_or((false, 680.0, 0.5, None), |h| {
                let fx = h.visual_effects(blocked);
                let sp = if nested.is_none() {
                    (
                        fx.focus_spotlight.enabled,
                        fx.focus_spotlight.column_width.max(240.0),
                        fx.focus_spotlight.center_height,
                    )
                } else {
                    (false, 680.0, 0.5)
                };
                let cb = fx.code_blocks.enabled.then_some(fx.code_blocks);
                (sp.0, sp.1, sp.2, cb)
            })
    };
    #[cfg(not(feature = "plugins"))]
    let (spotlight_on, spotlight_col_w, spotlight_center_height) = (false, 680.0, 0.5);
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
        #[cfg(feature = "collab")]
        collab,
        ..
    } = state;
    let (theme, editor) = (&mut ustate.theme, &mut ustate.editor);
    let spotlight_entered = spotlight_on && !editor.spotlight_was_active;
    if nested.is_none() {
        editor.spotlight_was_active = spotlight_on;
    }
    let doc = docs.get_mut(&tab.path)?;
    let read_only = doc.read_only || nested.is_some_and(|n| n.read_only);
    let mut range = nested.and_then(|n| n.range.clone());
    let prev_sel = tab.sel.primary_range();
    let prev_head = tab.sel.primary().head;
    let prev_ver = doc.version;
    sync_sel(tab, doc);
    let id = focus_id(tab.id, tab.nav_gen);
    let kind: FileKind = doc.kind;
    if kind == FileKind::Markdown && !read_only {
        let source = tab.view != ViewMode::Live;
        let at = tab.sel.primary().head;
        let text = &doc.text;
        rich_paste(ui, id, editor.clip_html, || {
            iron_sheets_md::paste_as_text(text, at, source)
        });
    }
    let show_numbers = !spotlight_on && state.config.show_line_numbers && nested.is_none();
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
    let fold_w = if !spotlight_on && kind == FileKind::Markdown && nested.is_none() {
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
    let ghost = editor
        .live_ghost(tab.id, ui.ctx().cumulative_frame_nr())
        .filter(|g| {
            nested.is_none()
                && tab.composition.is_none()
                && doc.text.is_char_boundary(g.at)
        })
        .map(|g| Composition {
            at: g.at,
            text: g.text.clone(),
            cursor: Some(0..0),
        });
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
    let passive = editor.passive && nested.is_none();
    let pending = jump(
        ui,
        id,
        (nested.is_none(), passive),
        doc,
        tab,
        entry,
        &mut editor.focused,
        take_focus || spotlight_entered,
    );

    let config = &state.config;
    let avail_w = ui.available_width();
    let col_w = avail_w - entry.view.wrap_delta - gutter_w;
    let wrap_on = config.editor_wrap || spotlight_on;
    let inset = if spotlight_on {
        ((col_w - spotlight_col_w) / 2.0).max(0.0).floor()
    } else if wrap_on
        && nested.is_none()
        && config.editor_readable_width
        && !config.preview_full_width
    {
        readable_inset(col_w)
    } else {
        0.0
    };
    let wrap = if wrap_on {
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
    let end_pad = pad(if spotlight_on {
        config.end_space.max(0.5)
    } else {
        config.end_space
    });
    let top_space = if spotlight_on {
        config.top_space.max(0.5)
    } else {
        config.top_space
    };
    entry.lines.set_top(pad(top_space).round());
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
        wrap_on,
        live_mode: tab.view == ViewMode::Live && state.config.view_allowed(kind, ViewMode::Live),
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
        follows_preview: config.sync_scroll && tab.view == ViewMode::Split,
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
        ghost,
        spotlight_active: spotlight_on,
        spotlight_entered,
        spotlight_center_height,
        #[cfg(feature = "plugins")]
        code_blocks,
    };
    let decos = (kind == FileKind::Markdown && modules.decorates()).then_some(Decos {
        reg: &*modules,
        path: &tab.path,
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
    let (mut p, content_h, inner) = pane(
        ui,
        &env,
        doc,
        entry,
        (&mut editor.live_tex, ustate.md_preview.images_mut()),
        tab,
        &mut scroll,
        (&peers, &notes),
    );
    #[cfg(feature = "collab")]
    if let Some((s, c)) = p.comment.take() {
        state
            .commands
            .push(iron_sheets_app_core::command::Command::Collab(
                iron_sheets_app_core::collab::session::Op::ShowComment(s, c),
            ));
    }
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
    if spotlight_on {
        ustate.plugin_visual.spotlight.note_editor_frame(
            ui.ctx().cumulative_frame_nr(),
            p.full_rect,
            cursor_rect.map(|r| r.center()),
            env.block_w,
        );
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
            ui.memory_mut(|m| m.interrupt_ime());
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
    if top_level && !passive && (take_focus || *focused != Some((tab.id, tab.nav_gen))) {
        *focused = Some((tab.id, tab.nav_gen));
        ui.memory_mut(|m| m.request_focus(id));
    }
    if pending.is_some() && !passive {
        ui.memory_mut(|m| m.request_focus(id));
        doc.close_history_group();
        if tab.composition.take().is_some() {
            ui.memory_mut(|m| m.interrupt_ime());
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
            )
        });
    } else {
        p.entry.view.deferred.clear();
    }
    out.has_focus = ui.memory(|m| m.has_focus(id));
    let middle = take_middle(p, out.has_focus);
    let markdown = env.kind == FileKind::Markdown;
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
        let keep = if out.has_focus {
            take_input(ui, id, env.keymap, markdown, own_esc, &own)
        } else {
            middle
        };
        if !keep.is_empty() {
            p.entry.view.deferred.extend(keep);
            ui.ctx().request_repaint();
        }
    } else if out.has_focus || !middle.is_empty() {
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
        let taken = if out.has_focus {
            take_input(ui, id, env.keymap, markdown, own_esc, &own)
        } else {
            middle
        };
        inputs.extend(taken);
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
                    ui.ctx().copy_text(s);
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
                Composition::preedit(p.composition, p.sel.primary_range().start, &text, active)
            }
            Input::Preedit(..) => {}
            Input::ImeOff => *p.composition = None,
            Input::Do(a) => {
                p.entry.view.caret_undo.clear();
                key_edit(p, out, a, fresh, now)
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
        let row = |b: usize| at(entry, b, false);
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
    let a = match in_cell(entry.live.as_ref().filter(|_| fresh), &doc.text, p.sel, &a) {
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
        )
        .unwrap_or_default();
        entry.ver = Some(ver);
    }
    shift += entry.lines.refold(&view).map_or(0.0, |l| l.shift);
    let labels = env.labels.block || env.labels.inline;
    #[cfg(feature = "plugins")]
    let code_blocks_on = env.code_blocks.is_some_and(|c| c.enabled);
    #[cfg(not(feature = "plugins"))]
    let code_blocks_on = false;
    let index = (env.live_mode || env.source_boxes || labels || env.code_lines || code_blocks_on)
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
    compose(
        ui,
        env,
        decos,
        p.composition.as_ref().or(env.ghost.as_ref()),
        &doc.text,
        entry,
    );
    if entry.lines.needs_focus(&view) {
        shift += refocus(entry, ui, &view, kind, style, code_hl, decos).unwrap_or_default();
    }
    let mut jumped = false;
    let typewriter = env.nested.is_none() && (env.config.typewriter || env.spotlight_active);
    let tw_height = if env.spotlight_active {
        env.spotlight_center_height
    } else {
        env.config.typewriter_height
    };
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
    if (edited || moved || env.spotlight_entered) && pending.is_none() {
        let caret = |entry: &Cached| {
            (Canvas {
                live: entry.live.as_ref(),
                lines: &entry.lines,
                text: &doc.text,
                origin: Pos2::ZERO,
            })
            .caret_rect_at(head, entry.view.prefer_next(head))
        };
        if let Some(r) = caret(entry) {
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
            if let Some(y) = y {
                jumped = true;
                entry.view.self_scrolled = true;
                view.y = y;
                scroll.follow = None;
                let _ = refocus(entry, ui, &view, kind, style, code_hl, decos);
                if typewriter && let Some(r2) = caret(entry) {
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
            typewriter && (edited || moved || env.spotlight_entered),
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
    index: &'a parking_lot::RwLock<iron_sheets_core::index::Index>,
    sel: &Selections,
    has_focus: bool,
    images: &'a mut ImageCache,
    #[cfg(feature = "pdf-view")] pdf: &'a mut crate::pdf::PdfPreview,
    note: &'a std::path::Path,
) -> (Vec<Range<usize>>, LookEnv<'a>) {
    let mut r: Vec<Range<usize>> = if env.live_mode && (env.nested.is_none() || has_focus) {
        sel.ranges().iter().map(|s| s.range()).collect()
    } else {
        Vec::new()
    };
    r.sort_unstable_by_key(|r| r.start);
    let (config, style) = (env.config, &env.style);
    let ppp = ui.pixels_per_point();
    let mermaid = cfg!(feature = "mermaid") && config.render_mermaid;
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
pub(super) struct RemoteCaret<'a> {
    id: u64,
    color: Color32,
    name: &'a str,
    sel: Sel,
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
fn peers<'a>(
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
            })
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn pane(
    ui: &mut Ui,
    env: &Env<'_>,
    doc: &Doc,
    entry: &mut Cached,
    (live_tex, images): (
        &mut rustc_hash::FxHashMap<u64, egui::TextureHandle>,
        &mut ImageCache,
    ),
    tab: &Tab,
    scroll: &mut PaneScroll,
    peers: (&[RemoteCaret<'_>], &[CommentMark]),
) -> (Painted, f32, (f32, f32)) {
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
        full_rect: ui.max_rect(),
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
        #[cfg(feature = "pdf-view")]
        open_pdf: None,
        #[cfg(feature = "collab")]
        comment: None,
    };
    let (_, inner_rect, x_offset) = scroll_pane_viewport(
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
                &mut p,
            );
        },
    );
    if let Some(l) = entry.live.as_mut() {
        l.waiting = p.live_waiting;
    }
    (p, content_h, (inner_rect.width(), x_offset))
}

#[allow(clippy::too_many_arguments)]
fn paint(
    ui: &mut Ui,
    env: &Env<'_>,
    doc: &Doc,
    entry: &mut Cached,
    (live_tex, images): (
        &mut rustc_hash::FxHashMap<u64, egui::TextureHandle>,
        &mut ImageCache,
    ),
    sel: &Selections,
    content_h: f32,
    (peers, notes): (&[RemoteCaret<'_>], &[CommentMark]),
    out: &mut Painted,
) {
    let text = doc.text.as_str();
    let (id, style, gutter_w, inset) = (env.id, &env.style, env.gutter_w, env.inset);
    #[cfg(not(feature = "collab"))]
    let _ = (peers, notes);
    let Cached {
        lines,
        view: vs,
        live,
        ..
    } = entry;
    let full = ui.clip_rect();
    out.full_rect = full;
    let pane = full.with_min_x(full.left() + inset);
    let origin = ui.max_rect().min + egui::vec2(inset + gutter_w, 0.0);
    out.origin = origin;
    let mut clip = pane;
    clip.min.x += gutter_w;
    if inset > 0.0 {
        clip.max.x = clip.max.x.min(origin.x + env.block_w + 2.0);
    }
    out.viewport = clip;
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
    let r = ui.interact(hit, id, Sense::click());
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
    let memo = std::mem::take(&mut vs.sel_galleys);
    let mut sel_galleys = Vec::new();
    let mut blocks = live.as_ref().map(|_| Painting {
        painter: &painter,
        textures: live_tex,
        images,
        code_bg: style.code_bg,
        code_blocks_fx: {
            #[cfg(feature = "plugins")]
            {
                env.code_blocks.is_some_and(|c| c.enabled)
            }
            #[cfg(not(feature = "plugins"))]
            {
                false
            }
        },
        placeholder: visuals.faint_bg_color,
        waiting: false,
        painted: 0,
        embeds: Vec::new(),
        edit: None,
        table_op: None,
        resize: None,
        grid_rows: Vec::new(),
        labels: Vec::new(),
        #[cfg(feature = "pdf-view")]
        open_pdf: None,
    });
    #[cfg(feature = "plugins")]
    if let (Some(cb), Some(l)) = (env.code_blocks.filter(|c| c.enabled), live.as_ref())
        && !visible.is_empty()
    {
        let first_b = lines.range(visible.start).map_or(0, |r| r.start);
        let last_b = visible
            .end
            .checked_sub(1)
            .and_then(|u| lines.range(u))
            .map_or(text.len(), |r| r.end);
        let pal = crate::plugin_visual::codeblock::CodeBlockPalette::for_style(
            cb.style,
            style.code_bg,
            style.link,
            style.heading,
            visuals.dark_mode,
        );
        for (b, _) in l.blocks_ref() {
            if !matches!(b.kind, iron_sheets_md::live::BlockKind::Code { .. })
                || b.range.end <= first_b
                || b.range.start >= last_b
            {
                continue;
            }
            let u0 = lines.unit_of_byte(b.range.start).max(visible.start);
            let u1 = lines
                .unit_of_byte(b.range.end.saturating_sub(1))
                .min(visible.end.saturating_sub(1));
            if u0 > u1 {
                continue;
            }
            let Some((y0, _)) = lines.paragraph(u0) else {
                continue;
            };
            let Some((y1, g1)) = lines.paragraph(u1) else {
                continue;
            };
            let bot = lines
                .paragraph(u1 + 1)
                .map_or(y1 + g1.rect.height(), |(ny, _)| ny);
            let r = Rect::from_min_max(
                egui::pos2(origin.x - 4.0, origin.y + y0 - 2.0),
                egui::pos2(origin.x + env.block_w + 4.0, origin.y + bot + 2.0),
            );
            let hovered = ui.rect_contains_pointer(r);
            crate::plugin_visual::codeblock::paint_frame_bg(
                ui,
                r,
                cb,
                pal,
                env.config.animations,
                hovered,
            );
            if cb.lang_badge && b.range.start >= first_b {
                let lang = text
                    .get(b.range.start..b.range.end)
                    .and_then(|s| s.lines().next())
                    .unwrap_or("")
                    .trim_start_matches(['`', '~', ' ', '\t'])
                    .trim();
                crate::plugin_visual::codeblock::paint_lang_badge(
                    ui.painter(),
                    r,
                    lang,
                    pal,
                    6.0,
                );
            }
        }
    }
    let mut glow_budget = 160usize;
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
        if env.style.color_glow.is_some() || env.style.glow_color.is_some() {
            paint_accent_glow(&painter, at, &g, &env.style, &mut glow_budget);
        }
        painter.galley(at, Arc::clone(&g), Color32::PLACEHOLDER);
        if env.config.indent_guides
            && !lines.replaced(i)
            && let Some(r) = lines.range(i)
            && (r.start == 0 || text.as_bytes().get(r.start - 1) == Some(&b'\n'))
        {
            let h = lines
                .paragraph(i + 1)
                .map_or(g.rect.height(), |(ny, _)| ny - y);
            let stroke = egui::Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
            indent_guides(&painter, at, &g, h, env.config.tab_width, stroke);
        }
        squiggles(&painter, at, &g);
        if let Some(m) = canvas.newline_marker(i, &painted) {
            painter.rect_filled(m.translate(at.to_vec2()), 0.0, visuals.selection.bg_fill);
        }
    }
    vs.sel_galleys = sel_galleys;
    if let Some(p) = blocks {
        if p.waiting {
            p.images.poll(ui.ctx());
        }
        out.live_waiting = p.waiting;
        out.live_painted = p.painted;
        out.math_labels = p.labels;
        out.embeds = p.embeds;
        out.live_edit = p.edit;
        out.table_op = p.table_op;
        out.resize = p.resize;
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
                n.set_read_only()
            } else {
                n.add_action(egui::accesskit::Action::ReplaceSelectedText)
            }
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
                c.galley
                    .pos_from_cursor(CCursor::new(c.caret))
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
        s.user_scrolled |= std::mem::take(&mut entry.view.self_scrolled);
        s.touched |= s.user_scrolled;
    }
    if let Some(d) = autoscroll {
        s.force = Some((s.offset + d).clamp(0.0, s.max_offset()));
        entry.view.self_scrolled = true;
        ui.ctx().request_repaint();
    }
    s.map = ScrollMap::from_lines(entry.lines.line_source());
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

fn indent_guides(
    painter: &egui::Painter,
    at: egui::Pos2,
    g: &Galley,
    h: f32,
    tab_width: u8,
    stroke: egui::Stroke,
) {
    let w = usize::from(tab_width.max(1));
    let (mut col, mut starts) = (0, [0usize; 16]);
    let mut n = 0;
    for (ci, c) in g.text().chars().enumerate() {
        if col % w == 0 && n < starts.len() {
            starts[n] = ci;
            n += 1;
        }
        col = match c {
            ' ' => col + 1,
            '\t' => (col / w + 1) * w,
            _ => break,
        };
    }
    for &ci in &starts[..n.min(col / w)] {
        let x = at.x + g.pos_from_cursor(egui::text::CCursor::new(ci)).min.x + 0.5;
        painter.vline(x, at.y..=at.y + h, stroke);
    }
}

fn is_accent_glow_color(c: Color32, s: &EditorStyle) -> bool {
    c == s.link
        || c == s.marker
        || c == s.keyword
        || c == s.tag
        || c == s.emphasis
        || c == s.math
        || c == s.number
}

pub(crate) fn add_feathered_pill(mesh: &mut egui::Mesh, rect: Rect, color: Color32) {
    use std::f32::consts::{FRAC_PI_2, PI};
    const STEPS: usize = 4;
    const RING_LEN: usize = 4 * (STEPS + 1);
    const RINGS: [(f32, f32); 4] = [(0.0, 0.16), (1.8, 0.09), (4.2, 0.032), (7.5, 0.0)];

    let pad_y = (rect.height() * 0.10).clamp(0.4, 1.5);
    let cy = rect.center().y;
    let core = Rect::from_min_max(
        egui::pos2(rect.left(), (rect.top() + pad_y).min(cy - 1.0)),
        egui::pos2(rect.right(), (rect.bottom() - pad_y).max(cy + 1.0)),
    );
    let center_idx = mesh.vertices.len() as u32;
    mesh.colored_vertex(core.center(), color.gamma_multiply(RINGS[0].1));

    let mut ring_starts = [0u32; RINGS.len()];
    for (ri, &(exp, alpha)) in RINGS.iter().enumerate() {
        ring_starts[ri] = mesh.vertices.len() as u32;
        let b = core.expand(exp);
        let r = ((core.height() * 0.5).min(core.width() * 0.5) * 0.45 + exp * 0.85)
            .min(b.width() * 0.5)
            .min(b.height() * 0.5)
            .max(0.5);
        let c = color.gamma_multiply(alpha);
        let corners = [
            (egui::pos2(b.right() - r, b.top() + r), -FRAC_PI_2, 0.0),
            (egui::pos2(b.right() - r, b.bottom() - r), 0.0, FRAC_PI_2),
            (egui::pos2(b.left() + r, b.bottom() - r), FRAC_PI_2, PI),
            (egui::pos2(b.left() + r, b.top() + r), PI, PI + FRAC_PI_2),
        ];
        for (center, a0, a1) in corners {
            for s in 0..=STEPS {
                let t = s as f32 / STEPS as f32;
                let ang = a0 + (a1 - a0) * t;
                mesh.colored_vertex(center + egui::vec2(ang.cos(), ang.sin()) * r, c);
            }
        }
    }

    let r0 = ring_starts[0];
    for i in 0..RING_LEN {
        let j = (i + 1) % RING_LEN;
        mesh.add_triangle(center_idx, r0 + i as u32, r0 + j as u32);
    }
    for pair in ring_starts.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        for i in 0..RING_LEN {
            let j = (i + 1) % RING_LEN;
            mesh.add_triangle(a + i as u32, b + i as u32, b + j as u32);
            mesh.add_triangle(a + i as u32, b + j as u32, a + j as u32);
        }
    }
}

pub(crate) fn paint_galley_glow(
    painter: &egui::Painter,
    at: Pos2,
    g: &Galley,
    mut color_for: impl FnMut(Color32) -> Option<Color32>,
    budget: &mut usize,
) {
    if *budget == 0 {
        return;
    }
    let sections = &g.job.sections;
    if !sections
        .iter()
        .any(|s| !s.byte_range.is_empty() && color_for(s.format.color).is_some())
    {
        return;
    }
    let text = g.text();
    let len = text.len();
    let mut cur_byte = 0usize;
    let mut cur_char = 0usize;
    let mut advance_to = |target: usize| -> usize {
        let b = floor_boundary(text, target.min(len));
        if b > cur_byte {
            cur_char += text[cur_byte..b].chars().count();
            cur_byte = b;
        }
        cur_char
    };

    let mut mesh = egui::Mesh::default();
    let mut idx = 0usize;
    while idx < sections.len() && *budget > 0 {
        let s = &sections[idx];
        let Some(glow_col) = (!s.byte_range.is_empty())
            .then(|| color_for(s.format.color))
            .flatten()
        else {
            idx += 1;
            continue;
        };
        let run_start = s.byte_range.start.0;
        let mut run_end = s.byte_range.end.0;
        idx += 1;
        while idx < sections.len()
            && sections[idx].byte_range.start.0 <= run_end
            && color_for(sections[idx].format.color) == Some(glow_col)
        {
            run_end = run_end.max(sections[idx].byte_range.end.0);
            idx += 1;
        }
        if run_end <= run_start {
            continue;
        }
        let c0 = advance_to(run_start);
        let c1 = advance_to(run_end);
        let a = g.layout_from_cursor(CCursor::new(c0));
        let b = g.layout_from_cursor(CCursor::new(c1));
        for ri in a.row..=b.row {
            if *budget == 0 {
                break;
            }
            let Some(row) = g.rows.get(ri) else {
                break;
            };
            let left = if ri == a.row {
                row.row.x_offset(a.column)
            } else {
                0.0
            };
            let right = if ri == b.row {
                row.row.x_offset(b.column)
            } else {
                row.row.size.x
            };
            if right <= left + 0.5 {
                continue;
            }
            let top = at.y + row.pos.y;
            let rect = Rect::from_min_max(
                egui::pos2(at.x + row.pos.x + left, top),
                egui::pos2(at.x + row.pos.x + right, top + row.row.size.y),
            );
            *budget -= 1;
            add_feathered_pill(&mut mesh, rect, glow_col);
        }
    }
    if !mesh.indices.is_empty() {
        painter.add(egui::Shape::mesh(mesh));
    }
}

fn paint_accent_glow(
    painter: &egui::Painter,
    at: Pos2,
    g: &Galley,
    style: &EditorStyle,
    budget: &mut usize,
) {
    if let Some(intensity) = style.color_glow {
        let scale = intensity.clamp(0.15, 2.0);
        paint_galley_glow(
            painter,
            at,
            g,
            |c| {
                (c != style.text
                    && c != style.comment
                    && c != style.marker
                    && c != Color32::TRANSPARENT
                    && c != Color32::PLACEHOLDER)
                    .then(|| c.gamma_multiply(scale))
            },
            budget,
        );
    } else if let Some(gc) = style.glow_color {
        paint_galley_glow(
            painter,
            at,
            g,
            |c| is_accent_glow_color(c, style).then_some(gc),
            budget,
        );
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
        glow: env.style.glow_color,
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
            let mut stroke = ui.visuals().text_cursor.stroke;
            stroke.color = stroke.color.gamma_multiply(caret.alpha);
            let from = rs.partition_point(|s| s.head < first.start);
            let heads = rs
                .iter()
                .enumerate()
                .skip(from)
                .take_while(|(_, s)| s.head <= last.end)
                .filter(|&(i, _)| i != primary)
                .map(|(_, s)| s.head);
            for c in canvas.caret_rects(heads) {
                painter.line_segment([c.center_top(), c.center_bottom()], stroke);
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
            paint_range(&painter, canvas, visible.clone(), r, color.gamma_multiply(0.25));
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
            glow: None,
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

#[cfg(feature = "collab")]
fn paint_range(
    painter: &egui::Painter,
    canvas: &Canvas<'_>,
    visible: Range<usize>,
    r: Range<usize>,
    fill: Color32,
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
        let at = |b: usize| {
            g.layout_from_cursor(CCursor::new(
                t[..floor_boundary(t, b.clamp(u.start, u.end) - u.start)]
                    .chars()
                    .count(),
            ))
        };
        let (a, b) = (at(r.start), at(r.end));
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
            painter.rect_filled(rect, 0.0, fill);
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
    let light = 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32 > 150.0;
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
    Some(match mv {
        table::Move::Caret(c) => Ok(c),
        table::Move::Edit(e) => Err(EditAction::Edits(e, origin)),
    })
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

#[cfg(test)]
mod tests {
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
    fn word_and_line_clicks_follow_eguis_rules_and_span_chunks() {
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
            assert_eq!(
                word(a),
                " a",
                "the first char of a word: with the space before it"
            );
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
        assert!(!pinned_at_bottom(&s), "the sync's target wins over the old offset");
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
        assert_eq!(on_clock((now, 7.0), 3.0), now, "never before its base");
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
