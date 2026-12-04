use super::highlight::IncrementalSource;
use egui::epaint::text::FontsView;
use egui::text::{CCursor, CCursorRange, LayoutJob, TextWrapping};
use egui::text_selection::visuals::paint_text_selection;
use egui::{Color32, Galley, Painter, Rect, Stroke, Vec2, pos2};
use iron_sheets_md::table::{self, Align};
use std::hash::BuildHasher;
use std::ops::Range;
use std::sync::Arc;

const PAD_X: f32 = 6.0;
const PAD_Y: f32 = 3.0;
const MIN_COL: f32 = 24.0;
const DELIM_H: f32 = 2.0;
const MAX_TABLE: usize = 64 * 1024;

#[derive(Clone, Debug)]
pub(super) struct TableLook {
    cols: Vec<(f32, f32)>,
    aligns: Vec<Align>,
    width: f32,
    delim: usize,
    rows: Vec<GridRow>,
    one_line: f32,
    avail: f32,
    fresh: bool,
}

#[derive(Clone, Debug)]
struct GridRow {
    line: Range<usize>,
    cells: Vec<Range<usize>>,
    slots: Vec<Range<usize>>,
    hash: u64,
    nat: Option<Vec<f32>>,
    laid: Option<(f32, Vec<Arc<Galley>>, Option<usize>)>,
}

pub(super) fn fit(natural: &[f32], avail: f32, min: f32) -> Vec<f32> {
    let nat: Vec<f32> = natural.iter().map(|w| w.max(min)).collect();
    let mut rest = avail;
    if nat.iter().sum::<f32>() <= rest {
        return nat;
    }
    let mut sorted = nat.clone();
    sorted.sort_by(f32::total_cmp);
    let mut cap = min;
    for (i, w) in sorted.iter().enumerate() {
        let left = (sorted.len() - i) as f32;
        if w * left >= rest {
            cap = (rest / left).max(min);
            break;
        }
        rest -= w;
    }
    nat.iter().map(|w| w.min(cap)).collect()
}

fn natural(fonts: &mut FontsView<'_>, shown: &str, secs: &[egui::text::LayoutSection]) -> f32 {
    secs.iter()
        .filter(|s| s.format.color != Color32::TRANSPARENT)
        .map(|s| {
            s.leading_space
                + shown
                    .get(s.byte_range.start.0..s.byte_range.end.0)
                    .unwrap_or("")
                    .chars()
                    .map(|c| fonts.glyph_width(&s.format.font_id, c))
                    .sum::<f32>()
        })
        .sum()
}

impl TableLook {
    pub(super) fn width(&self) -> f32 {
        self.width
    }

    pub(super) fn columns(&self) -> impl Iterator<Item = (f32, f32)> + '_ {
        self.cols.iter().map(|&(x, w)| (x, w + 2.0 * PAD_X))
    }

    pub(super) fn delim_and_last(&self) -> (usize, usize) {
        (self.delim, self.rows.len().saturating_sub(1))
    }

    pub(super) fn row_start(&self, i: usize) -> Option<usize> {
        self.rows.get(i).map(|r| r.line.start)
    }

    pub(super) fn cell_start(&self, i: usize, k: usize) -> Option<usize> {
        self.rows.get(i)?.cells.get(k).map(|c| c.start)
    }

    pub(super) fn new(
        text: &str,
        block: Range<usize>,
        one_line: f32,
        avail: f32,
        donor: Option<&TableLook>,
    ) -> Option<TableLook> {
        if block.len() > MAX_TABLE {
            return None;
        }
        let t = table::parse(text, block.clone())?;
        let n = t.aligns.len();
        let rel = |r: &Range<usize>| r.start - block.start..r.end - block.start;
        let mut rows: Vec<GridRow> = t
            .rows
            .iter()
            .map(|r| GridRow {
                line: rel(&r.line),
                cells: r.cells.iter().take(n).map(|c| rel(&c.content)).collect(),
                slots: r.cells.iter().take(n).map(|c| rel(&c.slot)).collect(),
                hash: rustc_hash::FxBuildHasher.hash_one(&text[r.line.clone()]),
                nat: None,
                laid: None,
            })
            .collect();
        let mut cols = Vec::new();
        let mut width = 0.0;
        if let Some(d) = donor.filter(|d| d.aligns.len() == n && d.delim == t.delim) {
            (cols, width) = (d.cols.clone(), d.width);
            let same = |a: &GridRow, b: &GridRow| a.hash == b.hash;
            let pre = rows
                .iter()
                .zip(&d.rows)
                .take_while(|(a, b)| same(a, b))
                .count();
            let suf = rows
                .iter()
                .rev()
                .zip(d.rows.iter().rev())
                .take_while(|(a, b)| same(a, b))
                .count()
                .min(rows.len().min(d.rows.len()) - pre);
            let (len, dlen) = (rows.len(), d.rows.len());
            let pairs = (0..pre)
                .map(|k| (k, k))
                .chain((0..suf).map(|k| (len - 1 - k, dlen - 1 - k)));
            for (i, j) in pairs {
                rows[i].nat = d.rows[j].nat.clone();
                rows[i].laid = d.rows[j].laid.clone();
            }
        }
        Some(TableLook {
            cols,
            aligns: t.aligns,
            width,
            delim: t.delim,
            rows,
            one_line: one_line + 2.0 * PAD_Y,
            avail,
            fresh: true,
        })
    }

    fn widths(&mut self) -> bool {
        let n = self.aligns.len();
        let mut nat = vec![0.0f32; n];
        for r in self.rows.iter().filter_map(|r| r.nat.as_ref()) {
            for (m, w) in nat.iter_mut().zip(r) {
                *m = m.max(*w);
            }
        }
        let pads = n as f32 * 2.0 * PAD_X;
        let w = fit(&nat, (self.avail - pads).max(n as f32 * MIN_COL), MIN_COL);
        let mut x = 0.0;
        let cols: Vec<(f32, f32)> = w
            .iter()
            .map(|&w| {
                let c = (x, w);
                x += w + 2.0 * PAD_X;
                c
            })
            .collect();
        if cols == self.cols {
            return false;
        }
        (self.cols, self.width) = (cols, x);
        true
    }

    fn wrapped(&self, i: usize) -> bool {
        self.rows[i].laid.as_ref().is_none_or(|l| {
            l.1.iter()
                .zip(&self.cols)
                .all(|(g, &(_, w))| g.job.wrap.max_width == (w + 1.0).round())
        })
    }

    fn rewrap(&mut self, rows: &[usize], fonts: &mut FontsView<'_>) {
        for &i in rows {
            if let Some((h, galleys, _)) = &mut self.rows[i].laid {
                for (g, &(_, w)) in galleys.iter_mut().zip(&self.cols) {
                    if g.job.wrap.max_width != (w + 1.0).round() {
                        let mut job = (*g.job).clone();
                        job.wrap.max_width = w + 1.0;
                        *g = fonts.layout_job(job);
                    }
                }
                *h = galleys
                    .iter()
                    .map(|g| g.size().y + 2.0 * PAD_Y)
                    .fold(self.one_line, f32::max);
            }
        }
    }

    fn row_of(&self, off: usize) -> Option<usize> {
        let i = self.rows.partition_point(|r| r.line.end < off);
        self.rows.get(i).filter(|r| r.line.start <= off).map(|_| i)
    }

    fn cell_of(&self, off: usize) -> Option<(usize, usize)> {
        let i = self.row_of(off).filter(|&i| i != self.delim)?;
        let k = self.rows[i]
            .slots
            .iter()
            .position(|s| s.start <= off && off <= s.end)?;
        Some((i, k))
    }

    pub(super) fn cell_text(&self, off: usize) -> Option<Range<usize>> {
        let (i, k) = self.cell_of(off)?;
        self.rows[i].cells.get(k).cloned()
    }

    pub(super) fn row_hit(&self, text: &str, start: usize, off: usize, x: f32) -> Option<usize> {
        let i = self.row_of(off).filter(|&i| i != self.delim)?;
        self.hit(
            text,
            start,
            self.rows[i].line.start,
            Vec2::new(x, PAD_Y + 1.0),
        )
    }

    pub(super) fn end(&self) -> usize {
        self.rows.last().map_or(0, |r| r.line.end)
    }

    pub(super) fn holds(&self, start: usize, sel: &[Range<usize>]) -> bool {
        let end = start + self.end();
        let mut touching = sel.iter().filter(|r| r.end >= start && r.start <= end);
        match (touching.next(), touching.next()) {
            (Some(r), None) => {
                r.start >= start
                    && self.cell_of(r.start - start).is_some()
                    && self.cell_of(r.end - start).is_some()
            }
            (None, _) => true,
            _ => false,
        }
    }

    pub(super) fn block_of(&self, a: usize, b: usize) -> Option<(usize, usize, usize, usize)> {
        let (x, y) = (self.cell_of(a)?, self.cell_of(b)?);
        (x != y).then(|| (x.0.min(y.0), x.0.max(y.0), x.1.min(y.1), x.1.max(y.1)))
    }

    fn sel_block(&self, sel: &[Range<usize>]) -> Option<(usize, usize, usize, usize)> {
        match sel {
            [r] => self.block_of(r.start, r.end),
            _ => None,
        }
    }

    pub(super) fn lay_out(
        &mut self,
        text: &str,
        start: usize,
        window: &Range<usize>,
        sel: &[Range<usize>],
        src: &dyn Fn() -> IncrementalSource<'static>,
        ctx: &egui::Context,
    ) -> bool {
        let (a, b) = (
            window.start.saturating_sub(start),
            window.end.saturating_sub(start),
        );
        let first = self.rows.partition_point(|r| r.line.end < a);
        let near: Vec<usize> = (first..self.rows.len())
            .take_while(|&i| self.rows[i].line.start <= b)
            .filter(|&i| i != self.delim)
            .collect();
        let unmeasured: Vec<usize> = near
            .iter()
            .copied()
            .filter(|&i| self.rows[i].nat.is_none())
            .collect();
        let made = std::cell::OnceCell::new();
        let src = || made.get_or_init(src);
        let mut changed = false;
        if !unmeasured.is_empty() || std::mem::take(&mut self.fresh) {
            ctx.fonts_mut(|fonts| {
                for &i in &unmeasured {
                    let row = &self.rows[i];
                    let cells = src().cells(
                        text,
                        start + row.line.start..start + row.line.end,
                        row.cells.iter().map(|c| start + c.start..start + c.end),
                        None,
                    );
                    self.rows[i].nat = Some(
                        cells
                            .iter()
                            .map(|(shown, secs)| natural(fonts, shown, secs))
                            .collect(),
                    );
                }
            });
            changed = self.widths();
        }
        let source = |i: usize| {
            sel.iter()
                .filter(|r| r.start >= start)
                .find_map(|r| {
                    self.cell_of(r.start - start).filter(|c| {
                        c.0 == i && Some(*c) == self.cell_of(r.end.saturating_sub(start))
                    })
                })
                .map(|c| c.1)
        };
        let todo: Vec<(usize, Option<usize>)> = near
            .iter()
            .map(|&i| (i, source(i)))
            .filter(|&(i, s)| self.rows[i].laid.as_ref().is_none_or(|l| l.2 != s))
            .collect();
        let rewrap: Vec<usize> = near
            .into_iter()
            .filter(|&i| !self.wrapped(i) && todo.iter().all(|t| t.0 != i))
            .collect();
        if todo.is_empty() && rewrap.is_empty() {
            return changed;
        }
        ctx.fonts_mut(|fonts| {
            self.rewrap(&rewrap, fonts);
            if !todo.is_empty() {
                self.lay_rows(&todo, text, start, src(), fonts);
            }
        });
        true
    }

    fn lay_rows(
        &mut self,
        todo: &[(usize, Option<usize>)],
        text: &str,
        start: usize,
        src: &IncrementalSource<'_>,
        fonts: &mut FontsView<'_>,
    ) {
        for &(i, source) in todo {
            let row = &mut self.rows[i];
            let cells = src.cells(
                text,
                start + row.line.start..start + row.line.end,
                row.cells.iter().map(|c| start + c.start..start + c.end),
                source,
            );
            let galleys: Vec<Arc<Galley>> = cells
                .into_iter()
                .zip(&self.cols)
                .map(|((text, sections), &(_, w))| {
                    fonts.layout_job(LayoutJob {
                        text,
                        sections,
                        wrap: TextWrapping {
                            max_width: w + 1.0,
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                })
                .collect();
            let h = galleys
                .iter()
                .map(|g| g.size().y + 2.0 * PAD_Y)
                .fold(self.one_line, f32::max);
            row.laid = Some((h, galleys, source));
        }
    }

    pub(super) fn row_at(&self, off: usize) -> Option<usize> {
        let i = self
            .rows
            .partition_point(|r| r.line.start <= off)
            .checked_sub(1)?;
        (self.rows[i].line.start == off).then_some(i)
    }

    pub(super) fn unit_height(&self, off: usize) -> f32 {
        match self.row_at(off) {
            Some(i) if i == self.delim => DELIM_H,
            Some(i) => self.rows[i].laid.as_ref().map_or(self.one_line, |l| l.0),
            None => 0.0,
        }
    }

    fn text_x(&self, k: usize, g: &Galley) -> f32 {
        let (x, w) = self.cols[k];
        let free = (w - g.size().x).max(0.0);
        x + PAD_X
            + match self.aligns.get(k) {
                Some(Align::Right) => free,
                Some(Align::Center) => free / 2.0,
                _ => 0.0,
            }
    }

    pub(super) fn paint(
        &self,
        off: usize,
        rect: Rect,
        painter: &Painter,
        visuals: &egui::Visuals,
        sel: &[Range<usize>],
        header_bg: Color32,
    ) -> bool {
        let stroke = visuals.widgets.noninteractive.bg_stroke;
        let Some(i) = self.row_at(off) else {
            return false;
        };
        let (l, r) = (rect.left(), rect.left() + self.width);
        if i == self.delim {
            painter.hline(
                l..=r,
                rect.center().y,
                Stroke::new(stroke.width * 2.0, stroke.color),
            );
            return true;
        }
        if i == 0 {
            painter.rect_filled(Rect::from_x_y_ranges(l..=r, rect.y_range()), 0.0, header_bg);
            painter.hline(l..=r, rect.top(), stroke);
        }
        painter.hline(l..=r, rect.bottom(), stroke);
        for x in self
            .cols
            .iter()
            .map(|c| c.0)
            .chain(std::iter::once(self.width))
        {
            painter.vline(l + x, rect.y_range(), stroke);
        }
        let row = &self.rows[i];
        let block = self.sel_block(sel);
        if let Some((_, _, c0, c1)) = block.filter(|b| (b.0..=b.1).contains(&i)) {
            for &(x, w) in self.cols.iter().take(c1 + 1).skip(c0) {
                painter.rect_filled(
                    Rect::from_x_y_ranges(l + x..=l + x + w + 2.0 * PAD_X, rect.y_range()),
                    0.0,
                    visuals.selection.bg_fill.gamma_multiply(0.6),
                );
            }
        }
        if let Some((_, galleys, _)) = &row.laid {
            for (k, g) in galleys.iter().enumerate() {
                let mut g = Arc::clone(g);
                for (c, s) in row
                    .cells
                    .get(k)
                    .filter(|_| block.is_none())
                    .into_iter()
                    .flat_map(|c| {
                        sel.iter()
                            .filter(move |s| !s.is_empty() && s.start <= c.end && s.end >= c.start)
                            .map(move |s| (c, s))
                    })
                {
                    let chars = |b: usize| {
                        g.job
                            .text
                            .get(..b.clamp(c.start, c.end) - c.start)
                            .map_or(0, |t| t.chars().count())
                    };
                    let range =
                        CCursorRange::two(CCursor::new(chars(s.start)), CCursor::new(chars(s.end)));
                    paint_text_selection(&mut g, visuals, &range, None);
                }
                painter.galley(
                    pos2(l + self.text_x(k, &g), rect.top() + PAD_Y),
                    g,
                    Color32::PLACEHOLDER,
                );
            }
        }
        true
    }

    pub(super) fn caret(&self, text: &str, start: usize, off: usize) -> Option<(usize, Rect)> {
        let (i, k) = self.cell_of(off)?;
        let row = &self.rows[i];
        let (g, c) = (row.laid.as_ref()?.1.get(k)?, row.cells.get(k)?);
        let n = text
            .get(start + c.start..start + off.clamp(c.start, c.end))?
            .chars()
            .count();
        Some((
            row.line.start,
            g.pos_from_cursor(CCursor::new(n))
                .translate(Vec2::new(self.text_x(k, g), PAD_Y)),
        ))
    }

    pub(super) fn vertical(
        &self,
        text: &str,
        start: usize,
        off: usize,
        x: f32,
        up: bool,
    ) -> Option<Option<usize>> {
        let (i, _) = self.cell_of(off)?;
        let skip = |j: usize| {
            if j != self.delim {
                j
            } else if up {
                j.wrapping_sub(1)
            } else {
                j + 1
            }
        };
        let j = if up {
            skip(i.wrapping_sub(1))
        } else {
            skip(i + 1)
        };
        Some(
            self.rows
                .get(j)
                .and_then(|r| self.row_hit(text, start, r.line.start, x)),
        )
    }

    pub(super) fn hit(&self, text: &str, start: usize, off: usize, p: Vec2) -> Option<usize> {
        let row = &self.rows[self.row_at(off)?];
        let k = self
            .cols
            .iter()
            .position(|&(x, w)| p.x < x + w + 2.0 * PAD_X)
            .unwrap_or(self.cols.len().saturating_sub(1));
        let Some(c) = row.cells.get(k) else {
            return Some(start + row.cells.last().map_or(row.line.end, |c| c.end));
        };
        let Some(g) = row.laid.as_ref().and_then(|l| l.1.get(k)) else {
            return Some(start + c.start);
        };
        let ch = g
            .cursor_from_pos(p - Vec2::new(self.text_x(k, g), PAD_Y))
            .index
            .0;
        let cell = text.get(start + c.start..start + c.end)?;
        Some(start + c.start + cell.char_indices().nth(ch).map_or(cell.len(), |(b, _)| b))
    }
}

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn columns_keep_their_width_until_they_do_not_fit_then_the_widest_shrink() {
        assert_eq!(fit(&[10.0, 20.0, 30.0], 100.0, 5.0), [10.0, 20.0, 30.0]);
        assert_eq!(
            fit(&[1.0, 20.0], 100.0, 5.0),
            [5.0, 20.0],
            "at least the minimum"
        );
        assert_eq!(fit(&[10.0, 100.0, 200.0], 150.0, 5.0), [10.0, 70.0, 70.0]);
        assert_eq!(
            fit(&[100.0, 100.0], 20.0, 30.0),
            [30.0, 30.0],
            "never below the minimum"
        );
    }
}
