use crate::preview::markdown::images::{ImageCache, ImgInfo};
#[cfg(feature = "pdf-view")]
use crate::preview::markdown::layout::percent_decode;
use crate::preview::markdown::layout::{
    color_rgba, image_by_name, image_size, math_pending_height, resolve_image_with,
};
use crate::preview::markdown::mermaid;
use crate::preview::markdown::remote::{self, RemoteLook};
use crate::services::{MathBitmap, MathRenderer, MathResult};
use crate::theme::EditorStyle;
use egui::{Color32, Rect, Vec2};
use iron_sheets_app_core::i18n::tr;
use iron_sheets_app_core::tr_noop;
use iron_sheets_md::live::{Block, BlockKind};
use rustc_hash::FxHashMap;
use std::hash::{BuildHasher, Hash, Hasher};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(super) type CellBlock = (usize, usize, usize, usize);

const PAD: f32 = 4.0;

fn touched_key(key: u64, start: usize) -> u64 {
    key ^ (start as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

fn block_key(text: &str, b: &Block) -> u64 {
    let mut k = rustc_hash::FxHasher::default();
    match &b.kind {
        BlockKind::Embed {
            name,
            heading,
            wiki,
        } => {
            (&text[name.clone()], heading.clone().map(|h| &text[h]), wiki).hash(&mut k);
        }
        _ => text[b.range.clone()].hash(&mut k),
    }
    k.finish()
}

fn heading_scale(level: u8) -> f32 {
    match level {
        0 => 1.0,
        n => super::highlight::HEADING_SCALE[(n.clamp(1, 6) - 1) as usize],
    }
}

pub(super) fn revealed(reveal: &[Range<usize>], start: usize, end: usize) -> bool {
    let i = reveal.partition_point(|r| r.end < start);
    reveal.get(i).is_some_and(|r| r.start <= end)
}

#[derive(Clone)]
pub(super) enum Look {
    Source,
    Waiting(Vec2),
    Math(Arc<MathBitmap>, Vec2, Option<Arc<str>>, bool),
    Image(PathBuf, Vec2),
    Diagram(PathBuf, Vec2, bool, (u64, f32), Vec<(String, RemoteLook)>),
    #[cfg(feature = "pdf-view")]
    Pdf {
        path: PathBuf,
        page_1based: usize,
        selection: Option<(usize, usize)>,
        size: Vec2,
        invert: bool,
        texture: Option<egui::TextureHandle>,
        pending: bool,
    },
    Remote(RemoteLook, Vec2),
    Failed(Arc<str>),
    Embed(f32),
    Table(Box<super::live_table::TableLook>),
}

impl PartialEq for Look {
    fn eq(&self, o: &Look) -> bool {
        match (self, o) {
            (Look::Source, Look::Source) => true,
            (Look::Waiting(a), Look::Waiting(b)) => a == b,
            (Look::Math(a, s, e, p), Look::Math(b, t, f, q)) => {
                a.key == b.key && s == t && e == f && p == q
            }
            (Look::Image(a, s), Look::Image(b, t)) => a == b && s == t,
            (Look::Diagram(a, s, p, k, m), Look::Diagram(b, t, q, l, n)) => {
                a == b && s == t && p == q && k == l && m == n
            }
            #[cfg(feature = "pdf-view")]
            (
                Look::Pdf {
                    path: a,
                    page_1based: pa,
                    selection: sa_sel,
                    size: sa,
                    invert: ia,
                    texture: ta,
                    pending: pda,
                },
                Look::Pdf {
                    path: b,
                    page_1based: pb,
                    selection: sb_sel,
                    size: sb,
                    invert: ib,
                    texture: tb,
                    pending: pdb,
                },
            ) => {
                a == b
                    && pa == pb
                    && sa_sel == sb_sel
                    && sa == sb
                    && ia == ib
                    && ta.as_ref().map(egui::TextureHandle::id)
                        == tb.as_ref().map(egui::TextureHandle::id)
                    && pda == pdb
            }
            (Look::Remote(a, s), Look::Remote(b, t)) => a == b && s == t,
            (Look::Failed(a), Look::Failed(b)) => a == b,
            (Look::Embed(a), Look::Embed(b)) => a == b,
            _ => false,
        }
    }
}

impl Look {
    fn height(&self) -> Option<f32> {
        match self {
            Look::Waiting(s)
            | Look::Math(_, s, ..)
            | Look::Image(_, s)
            | Look::Remote(_, s)
            | Look::Diagram(_, s, ..) => Some(s.y + 2.0 * PAD),
            #[cfg(feature = "pdf-view")]
            Look::Pdf { size, .. } => Some(size.y + 2.0 * PAD),
            Look::Embed(h) => Some(h + 2.0 * PAD),
            Look::Source | Look::Failed(_) | Look::Table(_) => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum UnitLook {
    Text { revealed: bool },
    Failed,
    Hidden(f32),
    Source,
    Boxed(f32),
    Props,
}

impl UnitLook {
    pub(super) fn state(self) -> u64 {
        match self {
            UnitLook::Text { revealed } => 1 + u64::from(revealed),
            UnitLook::Failed => 3,
            UnitLook::Hidden(h) => 4 | (u64::from(h.to_bits()) << 8),
            UnitLook::Source => 5,
            UnitLook::Boxed(h) => 6 | (u64::from(h.to_bits()) << 8),
            UnitLook::Props => 7,
        }
    }
}

#[derive(Default)]
pub(super) struct Live {
    pub reveal: Vec<Range<usize>>,
    pub reveal_lines: Vec<Range<usize>>,
    blocks: Vec<(Block, u64)>,
    scanner: iron_sheets_md::live::Scanner,
    ext: Option<usize>,
    donors: Vec<(usize, Box<super::live_table::TableLook>)>,
    touched: Vec<u64>,
    gc_at: usize,
    looks: FxHashMap<u64, Look>,
    folded: FxHashMap<(u64, usize), f32>,
    image_gen: FxHashMap<u64, (u64, u64)>,
    index_gen: u64,
    row_h: f32,
    pub waiting: bool,
    env: u64,
    pub source: bool,
    pub boxes: bool,
    pub code_lines: bool,
    pub labels: Labels,
    pub stale: bool,
    grid: Vec<usize>,
    pub table_source: Option<usize>,
    inline: Vec<(Range<usize>, u64, u8)>,
    math: FxHashMap<u64, Look>,
    math_env: u64,
    held_at: rustc_hash::FxHashSet<(usize, u64)>,
    pub metrics: Option<(f32, f32, f32)>,
    pub hold: bool,
}

#[derive(Default, Clone, Copy, PartialEq)]
pub(super) struct Labels {
    pub block: bool,
    pub inline: bool,
    pub syntax: iron_sheets_core::config::MathSyntax,
}

impl Labels {
    fn of(self, src: &str, block: bool) -> &'static str {
        use iron_sheets_core::config::MathSyntax;
        let latex = match self.syntax {
            MathSyntax::Auto => iron_sheets_app_core::services::math_looks_like_latex(src),
            s => s == MathSyntax::Latex,
        };
        match (latex, block) {
            (true, true) => "LaTeX",
            (false, true) => "Typst",
            (true, false) => "L",
            (false, false) => "T",
        }
    }
}

pub(super) struct LookEnv<'a> {
    pub ctx: egui::Context,
    pub math: &'a dyn MathRenderer,
    pub images: &'a mut ImageCache,
    #[cfg(feature = "pdf-view")]
    pub pdf: &'a mut crate::pdf::PdfPreview,
    pub index: &'a Arc<parking_lot::RwLock<iron_sheets_core::index::Index>>,
    pub note: &'a Path,
    pub style: &'a EditorStyle,
    pub ppp: f32,
    pub width: f32,
    pub key: u64,
    pub math_key: u64,
    pub source: bool,
    pub boxes: bool,
    pub code_lines: bool,
    pub labels: Labels,
    pub mermaid: mermaid::Kinds,
    pub mermaid_hold: bool,
    pub tab: u64,
}

impl Live {
    pub(super) fn new(reveal: Vec<Range<usize>>) -> Live {
        Live {
            reveal,
            ..Default::default()
        }
    }

    pub(super) fn set_blocks(&mut self, h: &iron_sheets_md::IncrementalHighlighter, row_h: f32) {
        let text = h.text();
        let r = self.scanner.update(h);
        self.row_h = row_h;
        if let (Some(raw), Some(b)) = (self.ext.take(), self.blocks.last_mut()) {
            b.0.range.end = raw;
        }
        let i0 = self.blocks.partition_point(|b| b.0.range.start < r.from);
        let i1 = self.blocks.partition_point(|b| b.0.range.start < r.old_end);
        self.blocks[i1..]
            .iter_mut()
            .for_each(|b| b.0.shift(r.delta));
        let new: Vec<(Block, u64)> = r
            .blocks
            .into_iter()
            .map(|b| {
                let k = block_key(text, &b);
                (b, k)
            })
            .collect();
        let starts: Vec<usize> = new
            .iter()
            .filter(|b| b.0.kind == BlockKind::Table)
            .map(|b| b.0.range.start)
            .collect();
        let gone: Vec<(Block, u64)> = self.blocks.splice(i0..i1, new).collect();
        let mut donors = Vec::new();
        for ((b, k), at) in gone
            .iter()
            .filter(|b| b.0.kind == BlockKind::Table)
            .zip(starts)
        {
            let look = match self.looks.remove(&touched_key(*k, b.range.start)) {
                Some(l) => Some(l),
                None => self.looks.get(k).cloned(),
            };
            if let Some(Look::Table(t)) = look {
                donors.push((at, t));
            }
        }
        if r.from != r.old_end {
            self.donors = donors;
        }
        if let Some(b) = self.blocks.last_mut()
            && matches!(text.get(b.0.range.end..), Some("\n" | "\r\n"))
        {
            self.ext = Some(b.0.range.end);
            b.0.range.end = text.len();
        }
        if self.looks.len() > self.gc_at {
            let keys: rustc_hash::FxHashSet<u64> = self
                .blocks
                .iter()
                .map(|b| b.1)
                .chain(self.touched.iter().copied())
                .collect();
            self.looks.retain(|k, _| keys.contains(k));
            self.image_gen.retain(|k, _| keys.contains(k));
            self.gc_at = 2 * self.looks.len() + 64;
        }
        self.set_inline(text, r.from..r.old_end, r.delta, r.inline);
    }

    fn set_inline(
        &mut self,
        text: &str,
        old: Range<usize>,
        delta: isize,
        math: Vec<iron_sheets_md::live::Formula>,
    ) {
        let i0 = self.inline.partition_point(|f| f.0.start < old.start);
        let i1 = self.inline.partition_point(|f| f.0.start < old.end);
        for f in &mut self.inline[i1..] {
            f.0 = (f.0.start as isize + delta) as usize..(f.0.end as isize + delta) as usize;
        }
        let new = math.into_iter().map(|(r, level)| {
            let k = match level {
                0 => rustc_hash::FxBuildHasher.hash_one(&text[r.clone()]),
                n => rustc_hash::FxBuildHasher.hash_one((&text[r.clone()], n)),
            };
            (r, k, level)
        });
        self.inline.splice(i0..i1, new);
        if self.held_at.len() > 2 * (self.inline.len() + self.blocks.len()) + 64 {
            self.held_at.clear();
        }
        if self.math.len() > self.inline.len() {
            let keys: rustc_hash::FxHashSet<u64> = self.inline.iter().map(|f| f.1).collect();
            self.math.retain(|k, _| keys.contains(k));
        }
    }

    fn formulas(&self, start: usize, end: usize) -> &[(Range<usize>, u64, u8)] {
        let i = self.inline.partition_point(|f| f.0.start < start);
        let j = self.inline.partition_point(|f| f.0.start < end);
        &self.inline[i..j]
    }

    pub(super) fn inline_looks(
        &self,
        start: usize,
        end: usize,
    ) -> impl Iterator<Item = (Range<usize>, &Look, f32)> {
        let fs = self.formulas(start, end);
        let shown = !fs.is_empty()
            && !self.source
            && self.unit(start, end) == UnitLook::Text { revealed: false };
        fs.iter()
            .filter(move |f| shown && f.0.end <= end)
            .filter_map(move |(r, k, l)| {
                Some((
                    r.start - start..r.end - start,
                    self.math.get(k)?,
                    heading_scale(*l),
                ))
            })
    }

    pub(super) fn state(&self, start: usize, end: usize) -> u64 {
        let u = self.unit(start, end).state();
        if self.formulas(start, end).is_empty() {
            return u;
        }
        let mut h = rustc_hash::FxHasher::default();
        u.hash(&mut h);
        for (_, l, _) in self.inline_looks(start, end) {
            match l {
                Look::Math(bm, _, e, _) => bm.key ^ u64::from(e.is_some()),
                Look::Failed(_) => 1,
                _ => 0,
            }
            .hash(&mut h);
        }
        h.finish()
    }

    fn shown_block(&self, start: usize) -> Option<&(Block, u64)> {
        self.block_at(start).filter(|(b, _)| {
            if self.source {
                self.boxes && matches!(b.kind, BlockKind::Embed { .. })
            } else {
                if self.table_source == Some(b.range.start) && b.kind == BlockKind::Table {
                    return false;
                }
                !revealed(&self.reveal, b.range.start, b.range.end)
                    || self.grid.contains(&b.range.start)
                    || (self.hold && b.kind == BlockKind::FrontMatter)
            }
        })
    }

    pub(super) fn click_inert(&self, at: usize, ctrl_shift: bool) -> bool {
        self.shown_block(at).is_some_and(|(b, key)| {
            b.kind != BlockKind::Table
                && self.has_edit_button(b, *key)
                && (!ctrl_shift || matches!(b.kind, BlockKind::Image { .. }))
        })
    }

    fn has_edit_button(&self, b: &Block, key: u64) -> bool {
        match b.kind {
            BlockKind::Math { .. } => {
                matches!(self.looks.get(&key), Some(l) if l.height().is_some())
            }
            BlockKind::Code { .. } => self
                .looks
                .get(&key)
                .is_some_and(|l| !matches!(l, Look::Failed(_))),
            BlockKind::Table => {
                matches!(self.looks.get(&self.look_key(b, key)), Some(Look::Table(_)))
            }
            #[cfg(feature = "pdf-view")]
            BlockKind::Image { .. } => {
                matches!(self.looks.get(&key), Some(Look::Pdf { .. }))
            }
            _ => false,
        }
    }

    fn edit_button_at(&self, ui: &egui::Ui, b: &Block, key: u64, rect: Rect) -> Option<egui::Pos2> {
        let side = ui.spacing().interact_size.y;
        let right_of = |x: f32| egui::pos2((x + 6.0).min(rect.right() - side), rect.top() + PAD);
        match self.looks.get(&self.look_key(b, key))? {
            Look::Math(_, size, ..) => Some(right_of(
                rect.left() + ((rect.width() - size.x) / 2.0).max(0.0) + size.x,
            )),
            Look::Diagram(_, size, _, (_, bar), _) => {
                Some(right_of(rect.left() + size.x) + egui::vec2(0.0, *bar))
            }
            #[cfg(feature = "pdf-view")]
            Look::Pdf { size, .. } => Some(right_of(rect.left() + size.x)),
            Look::Table(t) => Some(egui::pos2(
                controls_x(t, rect, side) + side + 2.0,
                rect.center().y - side / 2.0,
            )),
            _ => None,
        }
    }

    pub(super) fn table_drag(
        &self,
        ui: &egui::Ui,
        rows: &[(usize, usize, Rect)],
    ) -> Option<(usize, TableOp)> {
        let d = ui.data(|m| m.get_temp::<GripDrag>(grip_id(ui)))?;
        let done = !ui.input(|i| i.pointer.primary_down());
        if done {
            ui.data_mut(|m| m.remove::<GripDrag>(grip_id(ui)));
        }
        let pos = ui.input(|i| i.pointer.latest_pos())?;
        let (b, key) = self
            .shown_block(d.table)
            .filter(|(b, _)| b.range.start == d.table && b.kind == BlockKind::Table)?;
        let Some(Look::Table(t)) = self.looks.get(&self.look_key(b, *key)) else {
            return None;
        };
        let mine: Vec<(usize, Rect)> = rows
            .iter()
            .filter(|r| r.0 == d.table)
            .map(|r| (r.1, r.2))
            .collect();
        let (delim, _) = t.delim_and_last();
        let left = mine.first()?.1.left();
        let (top, bottom) = (mine.first()?.1.top(), mine.last()?.1.bottom());
        let fg = ui.visuals().selection.stroke.color;
        let painter = ui
            .ctx()
            .layer_painter(egui::LayerId::new(egui::Order::Tooltip, grip_id(ui)));
        let (to, line) = if d.row {
            let body: Vec<&(usize, Rect)> = mine
                .iter()
                .filter(|(i, _)| *i > delim && *i != d.from)
                .collect();
            let above = body.iter().filter(|(_, r)| r.center().y < pos.y).count();
            let next = match (body.get(above), body.last()) {
                (Some((i, _)), _) => *i,
                (None, Some((i, _))) => i + 1,
                (None, None) => d.from,
            };
            let to = (delim + 1..next).filter(|&i| i != d.from).count();
            let y = match above.checked_sub(1).and_then(|k| body.get(k)) {
                Some((_, r)) => r.bottom(),
                None => mine
                    .iter()
                    .find(|(i, _)| *i == delim)
                    .map_or(top, |(_, r)| r.bottom()),
            };
            (to, [egui::pos2(left, y), egui::pos2(left + t.width(), y)])
        } else {
            let cols: Vec<(usize, (f32, f32))> = t
                .columns()
                .enumerate()
                .filter(|(k, _)| *k != d.from)
                .collect();
            let to = cols
                .iter()
                .filter(|(_, (x, w))| left + x + w / 2.0 < pos.x)
                .count();
            let x = to
                .checked_sub(1)
                .and_then(|k| cols.get(k))
                .map_or(left, |(_, (x, w))| left + x + w);
            (to, [egui::pos2(x, top), egui::pos2(x, bottom)])
        };
        if done {
            let caret = if d.row {
                t.cell_start(d.from, 0)
            } else {
                t.cell_start(0, d.from)
            }
            .map(|c| d.table + c)?;
            let op = if d.row {
                TableOp::MoveRow { to }
            } else {
                TableOp::MoveCol { to }
            };
            return Some((caret, op));
        }
        let ghost_painter = painter.with_clip_rect(ui.clip_rect());
        let (bg, faint) = (
            ui.visuals().selection.bg_fill.gamma_multiply(0.35),
            ui.visuals().faint_bg_color,
        );
        if d.row {
            if let (Some(r), Some(off)) = (
                mine.iter().find(|(i, _)| *i == d.from).map(|(_, r)| *r),
                t.row_start(d.from),
            ) {
                let g = r.translate(egui::vec2(0.0, pos.y - r.center().y));
                let frame = Rect::from_min_size(g.min, egui::vec2(t.width(), g.height()));
                ghost_painter.rect_filled(frame, 2.0, ui.visuals().panel_fill);
                ghost_painter.rect_filled(frame, 2.0, bg);
                t.paint(off, g, &ghost_painter, ui.visuals(), &[], faint);
                ghost_painter.rect_stroke(
                    frame,
                    2.0,
                    egui::Stroke::new(1.0, fg),
                    egui::StrokeKind::Inside,
                );
            }
        } else if let Some((x, w)) = t.columns().nth(d.from) {
            let dx = pos.x - (left + x + w / 2.0);
            let g = Rect::from_x_y_ranges(left + x + dx..=left + x + w + dx, top..=bottom);
            let clip = ghost_painter.with_clip_rect(g.intersect(ui.clip_rect()));
            clip.rect_filled(g, 2.0, ui.visuals().panel_fill);
            clip.rect_filled(g, 2.0, bg);
            for (i, r) in &mine {
                if let Some(off) = t.row_start(*i) {
                    t.paint(
                        off,
                        r.translate(egui::vec2(dx, 0.0)),
                        &clip,
                        ui.visuals(),
                        &[],
                        faint,
                    );
                }
            }
            ghost_painter.rect_stroke(g, 2.0, egui::Stroke::new(1.0, fg), egui::StrokeKind::Inside);
        }
        painter.line_segment(line, egui::Stroke::new(2.0, fg));
        ui.ctx().request_repaint();
        None
    }

    pub(super) fn show_table_source(&mut self, start: usize) {
        self.table_source = Some(start);
        self.stale = true;
    }

    pub(super) fn release_table_source(&mut self) -> bool {
        let Some(t) = self.table_source else {
            return false;
        };
        let end = self
            .block_at(t)
            .filter(|(b, _)| b.range.start == t)
            .map(|(b, _)| b.range.end);
        if end.is_some_and(|e| revealed(&self.reveal, t, e)) {
            return false;
        }
        self.table_source = None;
        true
    }

    fn block_at(&self, start: usize) -> Option<&(Block, u64)> {
        let i = self.blocks.partition_point(|b| b.0.range.end < start);
        self.blocks.get(i).filter(|(b, _)| b.range.start <= start)
    }

    pub(super) fn caret_height(&self, start: usize, end: usize) -> Option<f32> {
        matches!(self.unit(start, end), UnitLook::Boxed(_)).then_some(self.row_h)
    }

    pub(super) fn unit(&self, start: usize, end: usize) -> UnitLook {
        let Some((b, key)) = self.shown_block(start) else {
            let table = || {
                self.block_at(start)
                    .is_some_and(|b| b.0.kind == BlockKind::Table)
            };
            return if self.source {
                UnitLook::Source
            } else {
                UnitLook::Text {
                    revealed: revealed(&self.reveal, start, end)
                        || self
                            .reveal_lines
                            .iter()
                            .any(|l| l.start <= start && start < l.end)
                        || table(),
                }
            };
        };
        let first = start == b.range.start;
        if self.source {
            let h = self.look_height(b, *key).unwrap_or(0.0);
            return if first {
                UnitLook::Boxed(self.row_h + h)
            } else {
                UnitLook::Source
            };
        }
        match b.kind {
            BlockKind::Table => match self.looks.get(&self.look_key(b, *key)) {
                Some(Look::Table(t)) => UnitLook::Hidden(t.unit_height(start - b.range.start)),
                _ => UnitLook::Text { revealed: false },
            },
            BlockKind::Code { closed } if !self.looks.contains_key(key) => {
                match first || (closed && end >= b.range.end) {
                    true => UnitLook::Hidden(self.row_h),
                    false => UnitLook::Text { revealed: false },
                }
            }
            BlockKind::FrontMatter if first || end >= b.range.end => UnitLook::Hidden(PAD),
            BlockKind::FrontMatter => UnitLook::Props,
            _ => match self.looks.get(key) {
                Some(Look::Failed(_)) => UnitLook::Failed,
                _ => match self.look_height(b, *key) {
                    Some(h) => UnitLook::Hidden(if first { h } else { 0.0 }),
                    None => UnitLook::Text { revealed: false },
                },
            },
        }
    }

    pub(super) fn set_embed_height(&mut self, key: u64, nth: usize, h: f32, open: bool) -> bool {
        let changed = if open {
            let was_folded = self.folded.remove(&(key, nth)).is_some();
            let old = self.looks.insert(key, Look::Embed(h));
            was_folded || !matches!(old, Some(Look::Embed(o)) if (o - h).abs() < 0.5)
        } else {
            let old = self.folded.insert((key, nth), h);
            !matches!(old, Some(o) if (o - h).abs() < 0.5)
        };
        self.stale |= changed;
        changed
    }

    fn nth(&self, b: &Block, key: u64) -> usize {
        self.blocks
            .iter()
            .take_while(|x| x.0.range.start < b.range.start)
            .filter(|x| x.1 == key)
            .count()
    }

    fn embed_folded(&self, b: &Block, key: u64) -> Option<f32> {
        if self.folded.is_empty() || !self.folded.keys().any(|k| k.0 == key) {
            return None;
        }
        self.folded.get(&(key, self.nth(b, key))).copied()
    }

    fn look_height(&self, b: &Block, key: u64) -> Option<f32> {
        let h = self.looks.get(&key).and_then(Look::height)?;
        Some(self.embed_folded(b, key).map_or(h, |f| f + 2.0 * PAD))
    }

    pub(super) fn embed_entered(
        &self,
        text: &str,
        old: usize,
        new: usize,
        down: bool,
    ) -> Option<(usize, bool)> {
        let embed = |at: usize| {
            self.shown_block(at)
                .filter(|(b, _)| {
                    let end = text
                        .get(..b.range.end)
                        .map_or(b.range.end, |t| t.trim_end_matches(['\n', '\r']).len());
                    matches!(b.kind, BlockKind::Embed { .. }) && end >= at
                })
                .map(|(b, _)| b.range.clone())
        };
        if !self.source {
            return embed(new)
                .filter(|b| !b.contains(&old))
                .map(|b| (b.start, !down));
        }
        match down {
            true => embed(old).map(|b| (b.start, false)),
            false => embed(new).filter(|b| old > b.end).map(|b| (b.start, true)),
        }
    }

    pub(super) fn update_looks(
        &mut self,
        text: &str,
        window: Range<usize>,
        env: &mut LookEnv<'_>,
    ) -> bool {
        let mut changed = false;
        if std::mem::replace(&mut self.env, env.key) != env.key {
            self.donors.clear();
            if !self.looks.is_empty() {
                self.looks.clear();
                changed = true;
            }
        }
        if std::mem::replace(&mut self.math_env, env.math_key) != env.math_key {
            self.metrics = None;
            self.held_at.clear();
            if !self.math.is_empty() {
                self.math.clear();
                changed = true;
            }
        }
        if !self.source {
            changed |= self.update_math(text, &window, env);
        }
        if let Some(g) = env.index.try_read().map(|ix| ix.generation()) {
            self.index_gen = g;
        }
        let i = self
            .blocks
            .partition_point(|b| b.0.range.end < window.start);
        let mut grid = Vec::new();
        let mut touched = Vec::new();
        for (j, (b, key)) in self.blocks[i..]
            .iter()
            .enumerate()
            .take_while(|b| b.1.0.range.start <= window.end)
        {
            if b.kind == BlockKind::Table {
                if !self.source {
                    let lk = self.look_key(b, *key);
                    let other = match lk == *key {
                        true => touched_key(*key, b.range.start),
                        false => {
                            touched.push(lk);
                            *key
                        }
                    };
                    let key = lk;
                    changed |= table_look(
                        &mut self.looks,
                        &mut self.donors,
                        (key, other),
                        text,
                        b.range.clone(),
                        &window,
                        &self.reveal,
                        env,
                        self.row_h,
                    );
                    let touched = revealed(&self.reveal, b.range.start, b.range.end);
                    if touched
                        && matches!(self.looks.get(&key), Some(Look::Table(t)) if t.holds(b.range.start, &self.reveal))
                    {
                        grid.push(b.range.start);
                    }
                }
                continue;
            }
            let image = matches!(b.kind, BlockKind::Image { .. } | BlockKind::Code { .. });
            if self.looks.get(key).is_some_and(|l| {
                let busy = matches!(
                    l,
                    Look::Waiting(_) | Look::Diagram(_, _, true, ..) | Look::Math(.., true)
                );
                #[cfg(feature = "pdf-view")]
                let busy = busy || matches!(l, Look::Pdf { pending: true, .. });
                !busy
            }) && !(image
                && self.image_gen.get(key) != Some(&(self.index_gen, env.images.look_rev())))
                && (!matches!(b.kind, BlockKind::Math { .. })
                    || self.held_at.contains(&(b.range.start, *key)))
            {
                continue;
            }
            let look = match &b.kind {
                BlockKind::Code { .. } if env.mermaid.any() && !self.source => {
                    match mermaid_source(text, b, env.mermaid) {
                        Some((syntax, src)) => {
                            let first = self.blocks.iter().position(|x| x.1 == *key);
                            let nth = self.blocks[..first.unwrap_or(i + j)]
                                .iter()
                                .filter(|x| mermaid_source(text, &x.0, env.mermaid).is_some())
                                .count();
                            let look = mermaid_look(syntax, src, (nth, self.row_h), env);
                            self.image_gen
                                .insert(*key, (self.index_gen, env.images.look_rev()));
                            look
                        }
                        None => continue,
                    }
                }
                BlockKind::Code { .. }
                | BlockKind::Table
                | BlockKind::Callout { .. }
                | BlockKind::FrontMatter => continue,
                _ if self.source && !(self.boxes && matches!(b.kind, BlockKind::Embed { .. })) => {
                    continue;
                }
                BlockKind::Embed { .. } => {
                    Look::Embed(super::embed::default_height(env.style.line_height))
                }
                BlockKind::Math { source } => {
                    let nth = self.blocks[..i + j]
                        .iter()
                        .filter(|x| matches!(x.0.kind, BlockKind::Math { .. }))
                        .count();
                    let copies = |s: &str| {
                        self.blocks
                            .iter()
                            .filter_map(|x| match &x.0.kind {
                                BlockKind::Math { source } => Some(&text[source.clone()]),
                                _ => None,
                            })
                            .enumerate()
                            .filter(|&(k, src)| k != nth && src == s)
                            .map(|(k, _)| live_slot(env, true, k))
                            .collect()
                    };
                    let look = math_look(&text[source.clone()], true, 1.0, nth, env, &copies);
                    if matches!(look, Look::Math(.., false)) {
                        self.held_at.insert((b.range.start, *key));
                    }
                    look
                }
                BlockKind::Image { src, alt, wiki } => {
                    match image_look(&text[src.clone()], &text[alt.clone()], *wiki, *key, env) {
                        Some(l) => {
                            self.image_gen
                                .insert(*key, (self.index_gen, env.images.look_rev()));
                            l
                        }
                        None => continue,
                    }
                }
            };
            if self.looks.get(key) != Some(&look) {
                self.looks.insert(*key, look);
                changed = true;
            }
        }
        if grid != self.grid {
            self.grid = grid;
            changed = true;
        }
        self.touched = touched;
        changed
    }

    fn update_math(&mut self, text: &str, window: &Range<usize>, env: &LookEnv<'_>) -> bool {
        let i = self.inline.partition_point(|f| f.0.end < window.start);
        let near = self.inline[i..]
            .iter()
            .take_while(|f| f.0.start <= window.end);
        let todo: Vec<_> = (i..)
            .zip(near.cloned())
            .filter(|(_, (r, k, _))| {
                !revealed(&self.reveal, r.start, r.end)
                    && (!self.held_at.contains(&(r.start, *k))
                        || self
                            .math
                            .get(k)
                            .is_none_or(|l| matches!(l, Look::Waiting(_) | Look::Math(.., true))))
            })
            .collect();
        if todo.is_empty() {
            return false;
        }
        if self.metrics.is_none() {
            let font = &env.style.font_id;
            self.metrics = Some(env.ctx.fonts_mut(|f| {
                let g = f.layout_job(egui::text::LayoutJob::single_section(
                    "x".into(),
                    egui::TextFormat::simple(font.clone(), Color32::WHITE),
                ));
                let (l, a) = g.rows.first().map_or((font.size * 1.2, font.size), |r| {
                    (
                        r.size.y,
                        r.glyphs.first().map_or(r.size.y * 0.8, |g| g.pos.y),
                    )
                });
                (
                    l,
                    a,
                    (f.glyph_width(&egui::FontId::new(100.0, font.family.clone()), '\u{a0}')
                        / 100.0)
                        .max(0.05),
                )
            }));
        }
        let mut changed = false;
        for (nth, (r, k, level)) in todo {
            let copies = |s: &str| {
                self.inline
                    .iter()
                    .enumerate()
                    .filter(|(k, (x, ..))| *k != nth && text[x.start + 1..x.end - 1].trim() == s)
                    .map(|(k, _)| live_slot(env, false, k))
                    .collect()
            };
            let look = math_look(
                text[r.start + 1..r.end - 1].trim(),
                false,
                heading_scale(level),
                nth,
                env,
                &copies,
            );
            if matches!(look, Look::Math(.., false)) {
                self.held_at.insert((r.start, k));
            }
            if self.math.get(&k) != Some(&look) {
                self.math.insert(k, look);
                changed = true;
            }
        }
        changed
    }

    pub(super) fn paint(
        &self,
        ui: &egui::Ui,
        start: usize,
        rect: Rect,
        p: &mut Painting<'_>,
    ) -> Option<Arc<str>> {
        if let Some((
            Block {
                kind: BlockKind::Callout { group },
                ..
            },
            _,
        )) = self.block_at(start).filter(|_| !self.source)
        {
            p.painter.rect_filled(
                rect,
                0.0,
                crate::theme::callout_color(*group).gamma_multiply(0.15),
            );
        }
        if self.source
            && self.code_lines
            && self
                .block_at(start)
                .is_some_and(|(b, _)| matches!(b.kind, BlockKind::Code { .. }))
        {
            p.painter.rect_filled(
                Rect::from_x_y_ranges(p.painter.clip_rect().x_range(), rect.y_range()),
                0.0,
                p.code_bg,
            );
        }
        let (b, key) = self.shown_block(start)?;
        if start == b.range.start
            && self.has_edit_button(b, *key)
            && let Some(at) = self.edit_button_at(ui, b, *key, rect)
        {
            if edit_button(ui, at, start) {
                p.edit = Some((start, b.kind == BlockKind::Table));
            }
        }
        if let Some(Look::Table(t)) = self
            .looks
            .get(&self.look_key(b, *key))
            .filter(|_| b.kind == BlockKind::Table)
        {
            let s = b.range.start;
            if let Some(op) = table_controls(ui, t, start - s, rect, s) {
                p.table_op = Some(op);
            }
            if let Some(i) = t.row_at(start - s) {
                p.grid_rows.push((s, i, rect));
            }
            let sel: Vec<Range<usize>> = self
                .reveal
                .iter()
                .filter(|r| r.start >= s)
                .map(|r| r.start - s..r.end - s)
                .collect();
            if t.overflow() > 0.0 && ui.rect_contains_pointer(rect) {
                let dx = ui.input(|i| i.smooth_scroll_delta.x);
                if dx != 0.0 && t.scroll_by(-dx) {
                    ui.ctx().input_mut(|i| i.smooth_scroll_delta.x = 0.0);
                    ui.ctx().request_repaint();
                }
            }
            p.painted += usize::from(t.paint(
                start - s,
                rect,
                p.painter,
                ui.visuals(),
                &sel,
                p.placeholder,
            ));
            return None;
        }
        if matches!(b.kind, BlockKind::Code { .. }) && !self.looks.contains_key(key) {
            p.painter.rect_filled(
                Rect::from_x_y_ranges(p.painter.clip_rect().x_range(), rect.y_range()),
                0.0,
                p.code_bg,
            );
            return None;
        }
        if b.kind == BlockKind::FrontMatter {
            p.painter.rect_filled(rect, 0.0, p.placeholder);
            return None;
        }
        if let BlockKind::Embed {
            name,
            heading,
            wiki,
        } = &b.kind
        {
            if let (Some(Look::Embed(h)), true) = (self.looks.get(key), start == b.range.start) {
                let top = rect.top() + PAD + if self.source { self.row_h } else { 0.0 };
                let nth = self.nth(b, *key);
                let h = &self.folded.get(&(*key, nth)).copied().unwrap_or(*h);
                p.embeds.push(super::embed::EmbedBox {
                    rect: Rect::from_min_size(
                        egui::pos2(rect.left(), top),
                        egui::vec2(rect.width(), *h),
                    ),
                    block: b.range.clone(),
                    name: name.clone(),
                    heading: heading.clone(),
                    wiki: *wiki,
                    key: *key,
                    nth,
                });
            }
            return None;
        }
        let centred = |w: f32| {
            egui::pos2(
                rect.left() + ((rect.width() - w) / 2.0).max(0.0),
                rect.top() + PAD,
            )
        };
        let left = egui::pos2(rect.left(), rect.top() + PAD);
        match (&b.kind, self.looks.get(key)) {
            (_, Some(Look::Failed(e))) => Some(e.clone()),
            _ if start != b.range.start => None,
            (_, Some(Look::Math(bm, size, err, pending))) => {
                let tex = math_texture(p.textures, ui.ctx(), bm);
                let r = crate::preview::markdown::pixel_snap(
                    Rect::from_min_size(centred(size.x), *size),
                    ui.pixels_per_point(),
                );
                p.painter.image(
                    tex,
                    r,
                    Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
                p.painted += 1;
                if *pending {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(50));
                }
                if err.is_some() {
                    crate::preview::markdown::error_badge(p.painter, r, self.row_h);
                }
                err.clone()
            }
            (kind, Some(Look::Image(path, size))) => {
                let mut r = Rect::from_min_size(left, *size);
                p.images.hint(path, r.width() * ui.pixels_per_point());
                let mut grip = None;
                if let BlockKind::Image { alt, wiki, .. } = kind {
                    let g = crate::image_grip::grip(ui, r, rect.width(), ("live", b.range.start));
                    (r, grip) = (g.shown, g.paint);
                    if let Some(size) = g.done {
                        p.resize = Some(ImageResize {
                            alt: alt.clone(),
                            wiki: *wiki,
                            size,
                        });
                    }
                }
                match p.images.texture(path) {
                    Some(t) => {
                        p.painter.image(
                            t.id(),
                            r,
                            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                        p.painted += 1;
                    }
                    None => {
                        p.waiting = true;
                        p.painter.rect_filled(r, 4.0, p.placeholder);
                    }
                }
                if let Some(g) = grip {
                    crate::image_grip::paint(p.painter, g);
                }
                None
            }
            (BlockKind::Image { src, alt, wiki }, Some(Look::Remote(look, size))) => {
                let id = ui.scope_id().with(("live_remote", start));
                let alt = &p.text[alt.clone()];
                let name = &alt[iron_sheets_md::imgsize::split(alt, *wiki).alt];
                let shown = (look, &p.text[src.clone()], name);
                let r = Rect::from_min_size(left, *size);
                p.remote.extend(remote::paint(ui, r, id, shown, p.note));
                None
            }
            (_, Some(look @ Look::Diagram(..))) => {
                let spot = DiagramSpot {
                    left,
                    width: rect.width(),
                    row_h: self.row_h,
                    id: ui.scope_id().with(("live-diagram", start)),
                    note: p.note,
                };
                let (painted, note) =
                    paint_diagram(ui, p.painter, p.images, look, &spot, &mut p.remote);
                p.painted += usize::from(painted);
                p.waiting = true;
                note.map(Arc::from)
            }
            #[cfg(feature = "pdf-view")]
            (
                _,
                Some(Look::Pdf {
                    path,
                    page_1based,
                    selection,
                    size,
                    invert,
                    texture,
                    pending,
                }),
            ) => {
                let r = Rect::from_min_size(left, *size);
                let paper_bg = if *invert {
                    Color32::from_rgb(20, 20, 20)
                } else {
                    Color32::WHITE
                };
                p.painter.rect_filled(r, 2.0, paper_bg);
                if let Some(t) = texture {
                    p.painter.image(
                        t.id(),
                        r,
                        Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    p.painted += 1;
                } else {
                    let fill_c = crate::skeleton::fill(ui, false);
                    crate::skeleton::text_rows(
                        ui,
                        r,
                        r.left() + size.x * 0.1,
                        size.x * 0.8,
                        14.0,
                        fill_c,
                    );
                }
                p.painter.rect_stroke(
                    r,
                    2.0,
                    ui.visuals().widgets.noninteractive.bg_stroke,
                    egui::StrokeKind::Outside,
                );
                let resp = ui
                    .interact(
                        r,
                        ui.scope_id().with(("live_pdf", *key)),
                        egui::Sense::hover(),
                    )
                    .on_hover_text(tr("Ctrl+click to open"));
                if let Some(new_tab) = crate::preview::markdown::ctrl_open(ui, &resp) {
                    p.open_pdf = Some(OpenPdf {
                        path: path.clone(),
                        page: *page_1based,
                        selection: *selection,
                        new_tab,
                    });
                }
                p.waiting |= *pending || texture.is_none();
                if *pending {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(50));
                }
                None
            }
            (BlockKind::Code { .. }, Some(Look::Waiting(size))) => {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
                p.waiting = true;
                p.painter
                    .rect_filled(Rect::from_min_size(left, *size), 4.0, p.placeholder);
                None
            }
            (BlockKind::Math { .. }, Some(Look::Waiting(size))) => {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(50));
                p.painter.rect_filled(
                    Rect::from_min_size(centred(size.x), *size),
                    4.0,
                    p.placeholder,
                );
                None
            }
            (_, Some(Look::Waiting(size))) => {
                p.waiting = true;
                p.painter
                    .rect_filled(Rect::from_min_size(left, *size), 4.0, p.placeholder);
                None
            }
            _ => None,
        }
    }

    pub(super) fn paint_labels(
        &self,
        ui: &egui::Ui,
        text: &str,
        unit: Range<usize>,
        at: egui::Pos2,
        g: &egui::Galley,
        p: &mut Painting<'_>,
    ) {
        if !self.source {
            return;
        }
        let end_of = |b: usize| {
            let r = g.pos_from_cursor(egui::text::CCursor::new(
                text[unit.start..b].chars().count(),
            ));
            at + r.right_top().to_vec2()
        };
        let mut paint = |pos: egui::Pos2, label: &str, size: f32, anchor: egui::Align2| {
            let r = p.painter.text(
                pos,
                anchor,
                label,
                egui::FontId::proportional(size),
                ui.visuals().weak_text_color(),
            );
            p.labels.push((r, label.to_owned()));
        };
        if self.labels.inline {
            for (r, ..) in self.formulas(unit.start, unit.end) {
                let src = text[r.clone()].trim_matches('$');
                paint(
                    end_of(r.end) + egui::vec2(1.0, 4.0),
                    self.labels.of(src, false),
                    8.0,
                    egui::Align2::LEFT_BOTTOM,
                );
            }
        }
        if self.labels.block
            && let Some((b, _)) = self
                .block_at(unit.start)
                .filter(|(b, _)| b.range.start == unit.start)
            && let BlockKind::Math { source } = &b.kind
        {
            let line_end = text[unit.clone()]
                .find('\n')
                .map_or(unit.end, |n| unit.start + n);
            paint(
                end_of(line_end) + egui::vec2(8.0, 0.0),
                self.labels.of(&text[source.clone()], true),
                10.0,
                egui::Align2::LEFT_TOP,
            );
        }
    }

    pub(super) fn paint_inline(
        &self,
        ui: &egui::Ui,
        text: &str,
        unit: Range<usize>,
        at: egui::Pos2,
        g: &egui::Galley,
        p: &mut Painting<'_>,
    ) -> Option<Arc<str>> {
        if !self.source
            && iron_sheets_md::inline_html()
            && text[unit.clone()]
                .as_bytes()
                .windows(4)
                .any(|w| w.eq_ignore_ascii_case(b"<kbd"))
            && self.unit(unit.start, unit.end) == (UnitLook::Text { revealed: false })
        {
            paint_keycaps(ui, &text[unit.clone()], at, g, p.painter);
        }
        let (l, a, _) = self.metrics?;
        let mut err = None;
        for (r, look, k) in self.inline_looks(unit.start, unit.end) {
            let (l, a) = (l * k, a * k);
            match look {
                Look::Math(bm, size, e, pending) => {
                    let c = g.pos_from_cursor(egui::text::CCursor {
                        prefer_next_row: true,
                        ..egui::text::CCursor::new(
                            text[unit.start..unit.start + r.start].chars().count(),
                        )
                    });
                    let base = c.top() + (c.height() - l) / 2.0 + a;
                    let rect = Rect::from_min_size(
                        at + egui::vec2(c.left(), base - bm.baseline_pt * 4.0 / 3.0),
                        *size,
                    );
                    let tex = math_texture(p.textures, ui.ctx(), bm);
                    p.painter.image(
                        tex,
                        crate::preview::markdown::pixel_snap(rect, ui.pixels_per_point()),
                        Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    p.painted += 1;
                    if *pending {
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_millis(50));
                    }
                    if e.is_some() {
                        crate::preview::markdown::error_badge(p.painter, rect, l);
                        err = e.clone();
                    }
                }
                Look::Failed(e) => err = Some(e.clone()),
                _ => {}
            }
        }
        err
    }

    pub(super) fn grid_hit(&self, text: &str, start: usize, p: Vec2) -> Option<usize> {
        let (b, key) = self.shown_block(start)?;
        match self.looks.get(&self.look_key(b, *key)) {
            _ if b.kind != BlockKind::Table => None,
            Some(Look::Table(t)) => t.hit(text, b.range.start, start - b.range.start, p),
            _ => None,
        }
    }

    fn grid_at(&self, at: usize) -> Option<(&Block, &super::live_table::TableLook)> {
        let (b, key) = self
            .shown_block(at)
            .filter(|(b, _)| b.kind == BlockKind::Table)?;
        match self.looks.get(&self.look_key(b, *key)) {
            Some(Look::Table(t)) => Some((b, t)),
            _ => None,
        }
    }

    pub(super) fn grid_caret(&self, text: &str, at: usize) -> Option<(usize, Rect)> {
        let (b, t) = self.grid_at(at)?;
        t.caret(text, b.range.start, at - b.range.start)
            .map(|(row, r)| (b.range.start + row, r))
    }

    pub(super) fn grid_vertical(&self, text: &str, at: usize, x: f32, up: bool) -> Option<usize> {
        let (b, t) = self.grid_at(at)?;
        let s = b.range.start;
        Some(t.vertical(text, s, at - s, x, up)?.unwrap_or_else(|| {
            match up {
                true => s.checked_sub(1).unwrap_or(at),
                false => text
                    .get(s + t.end()..)
                    .and_then(|r| r.find('\n'))
                    .map_or(at, |n| s + t.end() + n + 1),
            }
        }))
    }

    pub(super) fn grid_block(&self, sel: &[Range<usize>]) -> Option<(Range<usize>, CellBlock)> {
        let [r] = sel else { return None };
        let (b, t) = self.grid_at(r.start)?;
        let s = b.range.start;
        t.block_of(r.start - s, r.end.checked_sub(s)?)
            .map(|blk| (b.range.clone(), blk))
    }

    pub(super) fn grid_cell(&self, at: usize) -> Option<Range<usize>> {
        let (b, t) = self.grid_at(at)?;
        t.cell_text(at - b.range.start)
            .map(|c| b.range.start + c.start..b.range.start + c.end)
    }

    pub(super) fn grid_row_hit(&self, text: &str, at: usize, x: f32) -> Option<usize> {
        let (b, t) = self.grid_at(at)?;
        t.row_hit(text, b.range.start, at - b.range.start, x)
    }

    pub(super) fn table_at(&self, text: &str, at: usize) -> Option<(Range<usize>, u64)> {
        let (b, k) = self
            .block_at(at)
            .filter(|(b, _)| !self.source && b.kind == BlockKind::Table)?;
        let end = text
            .get(..b.range.end)
            .map_or(b.range.end, |t| t.trim_end_matches(['\n', '\r']).len());
        (at <= end).then_some((b.range.start..end, *k))
    }

    pub(super) fn widget_line(&self, at: usize) -> bool {
        self.grid_table(at).is_some()
            || self.shown_block(at).is_some_and(|(b, key)| {
                matches!(b.kind, BlockKind::Embed { .. })
                    && matches!(self.looks.get(key), Some(Look::Embed(_)))
            })
    }

    pub(super) fn grid_table(&self, at: usize) -> Option<Range<usize>> {
        self.grid_at(at).map(|(b, _)| b.range.clone())
    }

    fn look_key(&self, b: &Block, key: u64) -> u64 {
        match b.kind == BlockKind::Table && revealed(&self.reveal, b.range.start, b.range.end) {
            true => touched_key(key, b.range.start),
            false => key,
        }
    }

    pub(super) fn grip_dragging(&self, ui: &egui::Ui) -> bool {
        ui.data(|m| m.get_temp::<GripDrag>(grip_id(ui))).is_some()
    }
}

#[cfg(feature = "pdf-view")]
pub(super) struct OpenPdf {
    pub path: PathBuf,
    pub page: usize,
    pub selection: Option<(usize, usize)>,
    pub new_tab: bool,
}

#[allow(clippy::too_many_arguments)]
fn table_look(
    looks: &mut FxHashMap<u64, Look>,
    donors: &mut Vec<(usize, Box<super::live_table::TableLook>)>,
    (key, other): (u64, u64),
    text: &str,
    block: Range<usize>,
    window: &Range<usize>,
    sel: &[Range<usize>],
    env: &LookEnv<'_>,
    row_h: f32,
) -> bool {
    let src = || {
        super::highlight::incremental_source_lazy(
            iron_sheets_core::FileKind::Markdown,
            env.style,
            None,
        )
    };
    let mut changed = false;
    if !looks.contains_key(&key) {
        changed = true;
        let taken = donors
            .iter()
            .position(|d| d.0 == block.start)
            .map(|i| donors.swap_remove(i).1);
        let donor = match looks.get(&other) {
            Some(Look::Table(t)) => Some(t.as_ref()),
            _ => taken.as_deref(),
        };
        let side = env.ctx.global_style().spacing.interact_size.y;
        let avail = env.width - controls_w(side);
        let t = super::live_table::TableLook::new(text, block.clone(), row_h, avail, donor);
        looks.insert(key, t.map_or(Look::Source, |t| Look::Table(Box::new(t))));
    }
    if let Some(Look::Table(t)) = looks.get_mut(&key) {
        changed |= t.lay_out(text, block.start, window, sel, &src, &env.ctx);
    }
    changed
}

fn paint_keycaps(
    ui: &egui::Ui,
    unit: &str,
    at: egui::Pos2,
    g: &egui::Galley,
    painter: &egui::Painter,
) {
    let chars = |b: usize| unit[..b].chars().count();
    let x = |c: usize| g.pos_from_cursor(egui::text::CCursor::new(c)).left();
    let runs: Vec<(Range<usize>, Color32, Color32)> = iron_sheets_md::live::kbd_spans(unit)
        .into_iter()
        .map(|r| chars(r.start)..chars(r.end))
        .filter(|r| r.start > 0 && x(r.start) - x(r.start - 1) < 0.5)
        .map(|r| (r, Color32::TRANSPARENT, Color32::TRANSPARENT))
        .collect();
    let border = ui.visuals().widgets.noninteractive.fg_stroke.color;
    for k in crate::preview::markdown::layout::kbd_boxes(g, &runs) {
        painter.rect_stroke(
            k.rect.translate(at.to_vec2()),
            3.0,
            egui::Stroke::new(1.0, border.gamma_multiply(0.5)),
            egui::StrokeKind::Inside,
        );
    }
}

pub(super) struct Painting<'a> {
    pub note: &'a Path,
    pub text: &'a str,
    pub painter: &'a egui::Painter,
    pub textures: &'a mut FxHashMap<u64, egui::TextureHandle>,
    pub images: &'a mut ImageCache,
    pub code_bg: Color32,
    pub placeholder: Color32,
    pub waiting: bool,
    pub painted: usize,
    pub embeds: Vec<super::embed::EmbedBox>,
    pub edit: Option<(usize, bool)>,
    pub table_op: Option<(usize, TableOp)>,
    pub resize: Option<ImageResize>,
    pub remote: Vec<iron_sheets_app_core::command::Command>,
    pub grid_rows: Vec<(usize, usize, Rect)>,
    pub labels: Vec<(Rect, String)>,
    #[cfg(feature = "pdf-view")]
    pub open_pdf: Option<OpenPdf>,
}

pub(super) struct ImageResize {
    alt: Range<usize>,
    wiki: bool,
    size: Vec2,
}

pub(super) fn resize_edit(
    text: &str,
    r: ImageResize,
) -> iron_sheets_app_core::editor::transaction::Edit {
    let (range, insert) = crate::image_grip::edit(text, r.alt, r.wiki, r.size);
    iron_sheets_app_core::editor::transaction::Edit { range, insert }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct GripDrag {
    table: usize,
    row: bool,
    from: usize,
}

fn grip_id(ui: &egui::Ui) -> egui::Id {
    ui.scope_id().with("live_table_grip_drag")
}

use iron_sheets_md::table::{Align, Op as TableOp};

const ROW_OPS: &[(&str, TableOp)] = &[
    (
        tr_noop!("Insert row above"),
        TableOp::InsertRow { below: false },
    ),
    (
        tr_noop!("Insert row below"),
        TableOp::InsertRow { below: true },
    ),
    (tr_noop!("Clear row"), TableOp::ClearRow),
    (tr_noop!("Delete row"), TableOp::DeleteRow),
];

const COL_OPS: &[(&str, TableOp)] = &[
    (
        tr_noop!("Insert column left"),
        TableOp::InsertCol { right: false },
    ),
    (
        tr_noop!("Insert column right"),
        TableOp::InsertCol { right: true },
    ),
    (tr_noop!("Clear column"), TableOp::ClearCol),
    (tr_noop!("Delete column"), TableOp::DeleteCol),
    (tr_noop!("Align left"), TableOp::Align(Align::Left)),
    (tr_noop!("Align center"), TableOp::Align(Align::Center)),
    (tr_noop!("Align right"), TableOp::Align(Align::Right)),
    (tr_noop!("No alignment"), TableOp::Align(Align::None)),
];

fn overlay_button(
    ui: &egui::Ui,
    r: Rect,
    id: egui::Id,
    icon: crate::icons::Icon,
    name: &str,
) -> egui::Response {
    let resp = ui.interact(r, id, egui::Sense::click());
    crate::icons::name(&resp, name);
    let v = ui.style().interact(&resp);
    let painter = ui.painter_at(r);
    if resp.hovered() || resp.has_focus() {
        painter.rect_filled(r, v.corner_radius, v.weak_bg_fill);
    }
    let color = if resp.hovered() {
        v.fg_stroke.color
    } else {
        ui.visuals().weak_text_color()
    };
    crate::icons::paint(&painter, r, icon, color);
    resp.on_hover_text(name)
}

fn grip(
    ui: &egui::Ui,
    r: Rect,
    id: egui::Id,
    name: &str,
    ops: &[(&'static str, TableOp)],
    drag: Option<GripDrag>,
) -> Option<TableOp> {
    let icon = if drag.is_some_and(|d| !d.row) {
        crate::icons::Icon::GripH
    } else {
        crate::icons::Icon::Grip
    };
    let sense = if drag.is_some() {
        egui::Sense::click_and_drag()
    } else {
        egui::Sense::click()
    };
    let resp = ui.interact(r, id, sense);
    crate::icons::name(&resp, name);
    let v = ui.style().interact(&resp);
    let painter = ui.painter_at(r);
    if resp.hovered() || resp.has_focus() {
        painter.rect_filled(r, v.corner_radius, v.weak_bg_fill);
    }
    let color = if resp.hovered() {
        v.fg_stroke.color
    } else {
        ui.visuals().weak_text_color()
    };
    crate::icons::paint(&painter, r, icon, color);
    if drag.is_some() {
        resp.clone().on_hover_cursor(egui::CursorIcon::Grab);
    }
    if let (Some(d), true) = (drag, resp.drag_started()) {
        ui.data_mut(|m| m.insert_temp(grip_id(ui), d));
    }
    let resp = resp.on_hover_text(if drag.is_some() {
        tr("Drag to move, click for more")
    } else {
        tr("More")
    });
    egui::Popup::menu(&resp)
        .show(|ui| {
            ops.iter()
                .find(|(label, _)| ui.button(tr(label)).clicked())
                .map(|(_, op)| *op)
        })
        .and_then(|r| r.inner)
}

fn controls_w(side: f32) -> f32 {
    2.0 * side + 8.0
}

fn controls_x(t: &super::live_table::TableLook, rect: Rect, side: f32) -> f32 {
    (rect.left() + t.width() + 4.0).min(rect.right() - controls_w(side) + 4.0)
}

fn table_controls(
    ui: &egui::Ui,
    t: &super::live_table::TableLook,
    off: usize,
    rect: Rect,
    s: usize,
) -> Option<(usize, TableOp)> {
    use crate::icons::Icon;
    let i = t.row_at(off)?;
    let (delim, last) = t.delim_and_last();
    if i == delim {
        return None;
    }
    let side = ui.spacing().interact_size.y;
    let right = controls_x(t, rect, side);
    let id = |what: &str, n: usize| ui.scope_id().with(("live_table", s, what, n));
    let cell = |k: usize| t.cell_start(i, k).map(|c| s + c);
    let open = |id: egui::Id| egui::Popup::is_id_open(ui.ctx(), id.with("popup"));
    let ncols = t.columns().count();
    let mut out = None;
    let centred = |x: f32| {
        Rect::from_min_size(
            egui::pos2(x, rect.center().y - side / 2.0),
            egui::vec2(side, side),
        )
    };
    if i == 0
        && overlay_button(
            ui,
            centred(right),
            id("add_col", 0),
            Icon::Plus,
            tr("Add column"),
        )
        .clicked()
    {
        out = cell(ncols.saturating_sub(1)).map(|a| (a, TableOp::InsertCol { right: true }));
    }
    if i == last && i != 0 {
        let r = Rect::from_min_size(
            egui::pos2(rect.left(), rect.bottom() + 1.0),
            egui::vec2(side, side),
        );
        if overlay_button(ui, r, id("add_row", 0), Icon::Plus, tr("Add row")).clicked() {
            out = cell(0).map(|a| (a, TableOp::InsertRow { below: true }));
        }
    }
    let dragging = ui.data(|m| m.get_temp::<GripDrag>(grip_id(ui)));
    let row_id = id("row", i);
    let this_row = dragging.is_some_and(|d| d.table == s && d.row && d.from == i);
    if i > delim
        && (ui.rect_contains_pointer(Rect::from_x_y_ranges(
            rect.left()..=right + side,
            rect.y_range(),
        )) || open(row_id)
            || this_row
            || ui.ctx().is_being_dragged(row_id))
    {
        if let Some(op) = grip(
            ui,
            centred(right),
            row_id,
            tr("Row"),
            ROW_OPS,
            Some(GripDrag {
                table: s,
                row: true,
                from: i,
            }),
        ) {
            out = cell(0).map(|a| (a, op));
        }
    }
    if i == 0 {
        for (k, (x, w)) in t.columns().enumerate() {
            if x + w / 2.0 < 0.0 || x + w / 2.0 > t.view_width() {
                continue;
            }
            let c = Rect::from_x_y_ranges(rect.left() + x..=rect.left() + x + w, rect.y_range());
            let col_id = id("col", k);
            let this_col = dragging.is_some_and(|d| d.table == s && !d.row && d.from == k);
            if ui.rect_contains_pointer(c.with_min_y(c.top() - side * 0.5))
                || open(col_id)
                || this_col
                || ui.ctx().is_being_dragged(col_id)
            {
                let r = Rect::from_center_size(
                    egui::pos2(c.center().x, rect.top() - side * 0.25),
                    egui::vec2(side, side * 0.5),
                );
                if let Some(op) = grip(
                    ui,
                    r,
                    col_id,
                    tr("Column"),
                    COL_OPS,
                    Some(GripDrag {
                        table: s,
                        row: false,
                        from: k,
                    }),
                ) {
                    out = cell(k).map(|a| (a, op));
                }
            }
        }
    }
    out
}

fn edit_button(ui: &egui::Ui, at: egui::Pos2, start: usize) -> bool {
    let side = ui.spacing().interact_size.y;
    let r = Rect::from_min_size(at, egui::vec2(side, side));
    let resp = ui.interact(
        r,
        ui.scope_id().with(("live_edit_source", start)),
        egui::Sense::click(),
    );
    crate::icons::name(&resp, tr("Edit source"));
    let v = ui.style().interact(&resp);
    let painter = ui.painter_at(r);
    if resp.hovered() || resp.has_focus() {
        painter.rect_filled(r, v.corner_radius, v.weak_bg_fill);
    }
    let color = if resp.hovered() {
        v.fg_stroke.color
    } else {
        ui.visuals().weak_text_color()
    };
    crate::icons::paint(&painter, r, crate::icons::Icon::Source, color);
    resp.on_hover_text(tr("Edit source")).clicked()
}

fn live_slot(env: &LookEnv<'_>, display: bool, nth: usize) -> u64 {
    std::hash::BuildHasher::hash_one(
        &rustc_hash::FxBuildHasher,
        ("live-math", env.note, env.tab, display, nth),
    )
}

fn math_look(
    source: &str,
    display: bool,
    scale: f32,
    nth: usize,
    env: &LookEnv<'_>,
    copies: &dyn Fn(&str) -> Vec<u64>,
) -> Look {
    let size = env.style.font_id.size * scale;
    let pt = size * 0.75 * if display { 1.2 } else { 1.0 };
    let held = env.math.math_in_slot(
        live_slot(env, display, nth),
        source,
        display,
        pt,
        color_rgba(env.style.text),
        env.ppp * 4.0 / 3.0,
        copies,
    );
    match held.result {
        MathResult::Ready(bm) => {
            let s = egui::vec2(bm.size_pt[0], bm.size_pt[1]) * (4.0 / 3.0);
            Look::Math(bm, s, held.error, held.pending)
        }
        MathResult::Pending => Look::Waiting(egui::vec2(
            env.width.min(240.0),
            math_pending_height(source, size),
        )),
        MathResult::Error(e) => Look::Failed(e),
        MathResult::Unavailable => Look::Source,
    }
}

fn image_look(src: &str, alt: &str, wiki: bool, key: u64, env: &mut LookEnv<'_>) -> Option<Look> {
    let (path_src, frag_str) = match src.split_once('#') {
        Some((p, f)) => (p, Some(f)),
        None => (src, None),
    };
    let want = iron_sheets_md::imgsize::split(alt, wiki)
        .size
        .map(|(_, s)| s);
    let remote = match env.images.remote_look(src, env.note) {
        Some(RemoteLook::Image(p)) => Some(p),
        Some(look) => return Some(Look::Remote(look, remote::box_size(want, env.width))),
        None => None,
    };
    let made = env.images.created(path_src.trim()).filter(|_| wiki);
    let ix = env.index.try_read();
    if wiki && ix.is_none() && made.is_none() && remote.is_none() {
        return None;
    }
    let is_remote = remote.is_some();
    let Some(mut path) = remote
        .or_else(|| resolve_image_with(ix.as_deref(), made, env.note, path_src, wiki))
        .or_else(|| resolve_image_with(ix.as_deref(), made, env.note, src, wiki))
    else {
        return Some(Look::Source);
    };
    if !wiki
        && !is_remote
        && let Some(ix) = ix.as_deref()
        && let Some(other) = image_by_name(ix, env.note, &path, path_src)
        && matches!(env.images.info(&path), ImgInfo::Failed(_))
    {
        path = other;
    }
    drop(ix);
    #[cfg(feature = "pdf-view")]
    if crate::pdf::is_embedded_pdf(&path) {
        let frag = frag_str
            .map(|f| iron_sheets_core::links::parse_pdf_fragment(&percent_decode(f)))
            .unwrap_or_default();
        let page_1based = frag.page.unwrap_or(1);
        let invert = env.pdf.embed_invert(&path);
        return Some(
            match env.pdf.request_embed(
                key,
                &path,
                page_1based,
                frag.height,
                env.width.max(48.0),
                invert,
                &env.ctx,
            ) {
                crate::pdf::PdfEmbedStatus::Loading => {
                    let h = frag.height.unwrap_or(180.0).clamp(48.0, 480.0);
                    Look::Waiting(egui::vec2(env.width.min(h * 612.0 / 792.0).max(120.0), h))
                }
                crate::pdf::PdfEmbedStatus::Encrypted => {
                    Look::Failed(Arc::from(tr("Encrypted PDF")))
                }
                crate::pdf::PdfEmbedStatus::Failed(e) => {
                    Look::Failed(Arc::from(iron_sheets_app_core::i18n::fill(
                        tr("Cannot open PDF: {error}"),
                        &[("error", &e)],
                    )))
                }
                crate::pdf::PdfEmbedStatus::Ready {
                    page_idx,
                    size,
                    invert,
                    texture,
                    ..
                } => {
                    let pending = texture.is_none();
                    Look::Pdf {
                        path,
                        page_1based: page_idx + 1,
                        selection: frag.selection,
                        size,
                        invert,
                        texture,
                        pending,
                    }
                }
            },
        );
    }
    #[cfg(not(feature = "pdf-view"))]
    let _ = (frag_str, key);
    Some(match env.images.info(&path) {
        ImgInfo::Known(dims) => {
            let size = image_size(dims, want, env.width);
            Look::Image(path, size)
        }
        ImgInfo::Unknown => Look::Waiting(egui::vec2(env.width.min(200.0), 80.0)),
        ImgInfo::Failed(e) => Look::Failed(Arc::from(format!("{src}: {e}"))),
    })
}

fn mermaid_look(
    syntax: mermaid::Syntax,
    src: &str,
    (nth, row_h): (usize, f32),
    env: &mut LookEnv<'_>,
) -> Look {
    let slot = std::hash::BuildHasher::hash_one(
        &rustc_hash::FxBuildHasher,
        ("live", env.note, env.tab, nth),
    );
    let dark = env.ctx.global_style().visuals.dark_mode;
    diagram_look(
        env.images,
        (slot, env.mermaid_hold),
        (syntax, src),
        (env.note, env.index),
        (dark, env.width, env.ppp),
        (env.style, row_h),
    )
}

pub(super) fn diagram_look(
    images: &mut ImageCache,
    (slot, hold): (u64, bool),
    (syntax, src): (mermaid::Syntax, &str),
    (note, index): (
        &Path,
        &Arc<parking_lot::RwLock<iron_sheets_core::index::Index>>,
    ),
    (dark, width, ppp): (bool, f32, f32),
    (style, row_h): (&EditorStyle, f32),
) -> Look {
    let scale = mermaid::scale(style.font_id.size);
    let size = (dark, width, ppp, scale);
    let m = images.diagram(slot, hold, (syntax, src), (note, index), size);
    let bar = match images.bar(slot, &m.path) {
        Some(_) => style.font_id.size * crate::preview::markdown::layout::BOARD_BAR,
        None => 0.0,
    };
    let missing = images.missing(slot, note);
    let below = row_h * missing.len() as f32;
    match (m.err, m.info) {
        (Some(e), _) | (None, ImgInfo::Failed(e)) => {
            Look::Failed(Arc::from(mermaid::failed_msg(syntax, &e)))
        }
        (None, ImgInfo::Known(dims)) => Look::Diagram(
            m.path,
            mermaid::shown_size(dims, width, scale) + egui::vec2(0.0, bar + below),
            m.pending,
            (slot, bar),
            missing,
        ),
        (None, ImgInfo::Unknown) => Look::Waiting(egui::vec2(width.min(200.0), 80.0)),
    }
}

pub(super) struct DiagramSpot<'a> {
    pub left: egui::Pos2,
    pub width: f32,
    pub row_h: f32,
    pub id: egui::Id,
    pub note: &'a Path,
}

pub(super) fn paint_diagram(
    ui: &egui::Ui,
    painter: &egui::Painter,
    images: &mut ImageCache,
    look: &Look,
    at: &DiagramSpot<'_>,
    commands: &mut Vec<iron_sheets_app_core::command::Command>,
) -> (bool, Option<String>) {
    let Look::Diagram(path, size, pending, (slot, bar), missing) = look else {
        return (false, None);
    };
    let mut all = Rect::from_min_size(at.left, *size);
    all.max.y -= at.row_h * missing.len() as f32;
    let r = all.with_min_y(all.min.y + bar);
    let mut tex = images.tiles(path);
    if ui.clip_rect().intersects(r) {
        let px = r.width() * ui.ctx().pixels_per_point();
        tex = images.play((*slot, 0), path, tex, px, ui.ctx());
    }
    let state = images.bar(*slot, path).filter(|_| *bar > 0.0);
    if let Some(state) = state {
        let v = ui.visuals();
        let look = crate::preview::markdown::play::Look {
            text: v.text_color(),
            fill: v.weak_text_color(),
        };
        let row = all.with_max_y(r.min.y);
        let row = row.with_max_x(row.max.x.max(row.min.x + bar * 6.0));
        let mut hits = Vec::new();
        let act = crate::preview::markdown::play::bar(ui, row, &state, at.id, &look, &mut hits);
        if let Some(a) = act {
            images.act(*slot, &state, a);
            ui.ctx().request_repaint();
        }
    }
    for (k, (url, look)) in missing.iter().enumerate() {
        let row = Rect::from_min_size(
            all.left_bottom() + egui::vec2(0.0, at.row_h * k as f32),
            egui::vec2(at.width, at.row_h),
        );
        let id = at.id.with(("picture", k));
        commands.extend(remote::line(ui, row, id, (look, url), at.note));
    }
    let note = images.texts(path).and_then(|t| mermaid::incomplete_msg(&t));
    if let Some(t) = &tex {
        t.paint(painter, r);
        if note.is_some() {
            crate::preview::markdown::error_badge(painter, r, at.row_h);
        }
    } else {
        painter.rect_filled(r, 4.0, ui.visuals().faint_bg_color);
    }
    if *pending {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
    (tex.is_some(), note)
}

fn math_texture(
    textures: &mut FxHashMap<u64, egui::TextureHandle>,
    ctx: &egui::Context,
    bm: &MathBitmap,
) -> egui::TextureId {
    if textures.len() > 400 {
        textures.clear();
    }
    textures
        .entry(bm.key)
        .or_insert_with(|| {
            let tf = ctx
                .global_style()
                .visuals
                .text_options
                .color_transfer_function;
            let img = egui::ColorImage::from_rgba_premultiplied(
                [bm.width as usize, bm.height as usize],
                &crate::preview::markdown::text_weight(&bm.rgba_premul, tf),
            );
            ctx.load_texture(
                format!("live-math-{}", bm.key),
                img,
                egui::TextureOptions::LINEAR,
            )
        })
        .id()
}

fn mermaid_source<'t>(
    text: &'t str,
    b: &Block,
    kinds: mermaid::Kinds,
) -> Option<(mermaid::Syntax, &'t str)> {
    if b.kind != (BlockKind::Code { closed: true }) {
        return None;
    }
    let (open, rest) = text.get(b.range.clone())?.split_once('\n')?;
    let lang = open
        .trim()
        .trim_start_matches(['`', '~'])
        .split_whitespace()
        .next()?;
    let syntax = kinds.syntax(lang)?;
    let rest = rest.trim_end_matches(['\n', '\r']);
    let body = &rest[..rest.rfind('\n').map_or(0, |p| p + 1)];
    (!body.trim().is_empty()).then_some((syntax, body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_badge_decides_a_long_formula_from_its_first_part() {
        let labels = Labels {
            block: true,
            inline: true,
            syntax: iron_sheets_core::config::MathSyntax::Auto,
        };
        let src = format!("{}\\alpha", "x + 1\n".repeat(1_500));
        assert_eq!(labels.of(&src, true), "Typst");
        assert_eq!(labels.of("\\alpha", true), "LaTeX");
    }

    #[test]
    fn inline_formula_keys_follow_edits() {
        let mut h = iron_sheets_md::IncrementalHighlighter::new();
        let mut l = Live::new(Vec::new());
        let mut text = String::from("a $x$ b $y^2$ c\n\nd $z$ e $x$\n");
        for _ in 0..40 {
            text.push_str("\n## H $x$\n\n| a | b |\n|-|-|\n| 1 | 2 |\n\n$$\ny\n$$\n");
        }
        for (at, del, ins) in [
            (0, 0, "top "),
            (8, 1, "q"),
            (10, 0, "+1"),
            (0, 0, ""),
            (20, 3, "$w$ "),
            (2, 0, "\n\n"),
            (600, 0, "| q"),
            (900, 4, "```\n"),
            (1200, 0, "x"),
            (300, 50, ""),
        ] {
            text.replace_range(at..at + del, ins);
            h.update(&text);
            l.set_blocks(&h, 10.0);
            let (blocks, math) = iron_sheets_md::live::scan(&h);
            let want: Vec<(Range<usize>, u64, u8)> = math
                .into_iter()
                .map(|(r, n)| {
                    let k = match n {
                        0 => rustc_hash::FxBuildHasher.hash_one(&text[r.clone()]),
                        n => rustc_hash::FxBuildHasher.hash_one((&text[r.clone()], n)),
                    };
                    (r, k, n)
                })
                .collect();
            assert_eq!(l.inline, want, "{text:?}");
            let got: Vec<Range<usize>> = l.blocks.iter().map(|b| b.0.range.clone()).collect();
            let want: Vec<Range<usize>> = blocks
                .iter()
                .map(|b| match text.get(b.range.end..) {
                    Some("\n" | "\r\n") => b.range.start..text.len(),
                    _ => b.range.clone(),
                })
                .collect();
            assert_eq!(got, want);
            assert!(
                l.blocks
                    .iter()
                    .all(|(b, k)| *k == block_key(&text, b) || b.range.end == text.len())
            );
        }
        let mut g = iron_sheets_md::IncrementalHighlighter::new();
        g.update("$k$\n");
        l.set_blocks(&g, 10.0);
        assert_eq!(
            l.inline,
            [(0..3, rustc_hash::FxBuildHasher.hash_one("$k$"), 0)]
        );
    }

    fn src_of(text: &str, closed: bool, d2: bool) -> Option<(mermaid::Syntax, &str)> {
        mermaid_source(
            text,
            &Block {
                range: 0..text.len(),
                kind: BlockKind::Code { closed },
            },
            mermaid::Kinds {
                mermaid: true,
                d2,
                #[cfg(feature = "d2")]
                defaults: Default::default(),
            },
        )
    }

    fn src(text: &str, closed: bool) -> Option<&str> {
        src_of(text, closed, false).map(|(_, s)| s)
    }

    #[test]
    fn a_d2_fence_gives_its_syntax_and_a_diagram_fence_stays_code() {
        use mermaid::Syntax::D2;
        let fence = |lang: &str| format!("```{lang}\na -> b\n```");
        assert_eq!(src_of(&fence("d2"), true, true), Some((D2, "a -> b\n")));
        assert_eq!(src_of(&fence("d2"), true, false), None);
        assert_eq!(src_of(&fence("diagram"), true, true), None);
    }

    #[test]
    fn a_mermaid_fence_gives_its_body() {
        assert_eq!(
            src("```mermaid\nflowchart LR\n  A --> B\n```", true),
            Some("flowchart LR\n  A --> B\n")
        );
        assert_eq!(
            src("~~~ Mermaid title\ngraph TD\n~~~\n", true),
            Some("graph TD\n")
        );
        assert_eq!(
            src("```mermaid\r\ngraph TD\r\n```", true),
            Some("graph TD\r\n")
        );
    }

    #[test]
    fn other_fences_give_none() {
        assert_eq!(src("```rust\nfn main() {}\n```", true), None);
        assert_eq!(src("```\ngraph TD\n```", true), None);
        assert_eq!(src("```mermaid\n```", true), None);
        assert_eq!(src("```mermaid\n\n```", true), None);
        assert_eq!(src("```mermaid\ngraph TD\n", false), None);
    }
}
