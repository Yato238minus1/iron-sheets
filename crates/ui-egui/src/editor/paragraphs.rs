use egui::emath::GuiRounding;
use egui::epaint::text::{Glyph, PlacedRow, Row, RowVisuals};
use egui::text::{ByteIndex, LayoutJob, LayoutSection};
use egui::{Galley, Rect};
use rustc_hash::FxHashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub trait Sections {
    fn base_format(&self) -> egui::text::TextFormat;
    fn line_factor(&self, _text: &str, _start: usize) -> f32 {
        1.0
    }
    fn wrap_factor(&self) -> f32 {
        self.line_factor("", 0)
    }
    fn sections(&self, text: &str, start: usize, end: usize, out: &mut Vec<LayoutSection>);
    fn pending(&self) -> bool {
        false
    }
    fn substitute(&self, _unit: &str, _secs: &mut Vec<LayoutSection>) -> Option<String> {
        None
    }
    fn state(&self, _start: usize, _end: usize) -> u64 {
        0
    }
    fn context(&self, _text: &str, _start: usize, _end: usize) -> u64 {
        0
    }
    fn replaced(&self, _start: usize, _end: usize) -> Option<f32> {
        None
    }
}

const KEEP_SCREENS: f32 = 5.0;

pub const CHUNK_CHARS: usize = 20_000;
const KEPT_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug)]
pub struct View {
    pub y: f32,
    pub h: f32,
    pub carets: [Option<usize>; 2],
    pub target: Option<usize>,
}

impl View {
    pub fn all() -> View {
        View {
            y: 0.0,
            h: 1e9,
            carets: [None; 2],
            target: None,
        }
    }
}

pub struct Layout {
    pub shift: f32,
}

struct Para {
    start: usize,
    end: usize,
    key: u64,
    real: bool,
    pending: bool,
    state: u64,
    replaced: bool,
    stale: bool,
    hidden: bool,
}

struct Prog {
    job: Arc<LayoutJob>,
    paras: Vec<Para>,
    children: Vec<Arc<Galley>>,
    info: Vec<Info>,
    ys: Arc<Vec<f32>>,
    missing: usize,
    span: Option<(usize, usize)>,
    sweep: usize,
    stale: bool,
    cont: Arc<Vec<u32>>,
    hidden_n: usize,
    rows: std::cell::OnceCell<Option<(Arc<[u32]>, u64)>>,
}

#[derive(Clone, Copy)]
struct Info {
    top: f32,
    bot: f32,
    w: f32,
    rows: u32,
}

fn info_of(g: &Galley) -> Info {
    let w = g
        .rows
        .iter()
        .map(|r| r.pos.x + r.size.x)
        .fold(0.0, f32::max);
    let (top, bot) = g.rows.last().map_or((0.0, 0.0), |r| (r.pos.y, r.size.y));
    Info {
        top,
        bot,
        w,
        rows: g.rows.len() as u32,
    }
}

impl Info {
    fn next(&self, y: f32, ppp: f32) -> f32 {
        if self.rows == 0 {
            y
        } else {
            (y + self.top).round_to_pixels(ppp) + self.bot
        }
    }
}

impl Prog {
    fn mark(&mut self, i: usize) {
        self.span = Some(match self.span {
            Some((a, b)) => (a.min(i), b.max(i)),
            None => (i, i),
        });
    }
}

struct Metrics {
    template: Galley,
    row: Row,
    glyph: Glyph,
    adv: f32,
    row_h: f32,
    lead: f32,
}

#[derive(Default)]
pub struct LineCache {
    map: FxHashMap<u64, (Arc<Galley>, u32)>,
    made: usize,
    ppp: u32,
    generation: u32,
    prog: Option<Prog>,
    metrics: Option<Metrics>,
    holders: FxHashMap<(u32, bool, u32), Arc<Galley>>,
    rows: FxHashMap<u32, Arc<Row>>,
    serial: std::cell::Cell<u64>,
    w_max: std::cell::Cell<f32>,
    hint: Option<(usize, usize)>,
    patches: (usize, usize),
    top: f32,
    hidden: Arc<[Range<usize>]>,
    hidden_dirty: bool,
    empty: Option<Arc<Galley>>,
}

struct UnitLines {
    ys: Arc<Vec<f32>>,
    cont: Arc<Vec<u32>>,
}

impl UnitLines {
    fn line_of(&self, unit: usize) -> usize {
        unit - self.cont.partition_point(|&c| c as usize <= unit)
    }
}

impl iron_sheets_core::scrollsync::LineSource for UnitLines {
    fn lines(&self) -> usize {
        self.ys.len() - self.cont.len().min(self.ys.len())
    }

    fn y_of_line(&self, line: usize) -> f32 {
        let line = line.min(self.lines().saturating_sub(1));
        let (mut lo, mut hi) = (0, self.ys.len());
        while lo < hi {
            let mid = (lo + hi) / 2;
            if self.line_of(mid) < line {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        self.ys.get(lo).or(self.ys.last()).copied().unwrap_or(0.0)
    }

    fn line_at_y(&self, y: f32) -> usize {
        match self.ys.partition_point(|&top| top < y) {
            0 => 0,
            k => self.line_of(k - 1) + 1,
        }
    }
}

fn units(
    text: &str,
    chunks: Option<usize>,
    final_newline: bool,
) -> impl Iterator<Item = (usize, usize)> + '_ {
    let mut at = 0usize;
    let mut rest: Option<usize> = None;
    let mut after_break = !final_newline;
    std::iter::from_fn(move || {
        if at > text.len() || (at == text.len() && !(after_break && !final_newline)) {
            return None;
        }
        let end = match rest {
            Some(end) => end,
            None => {
                let mut end = text[at..].find('\n').map_or(text.len(), |i| at + i);
                if final_newline && end == text.len() - 1 && text.ends_with('\n') {
                    end += 1;
                }
                end
            }
        };
        let cut = text.floor_char_boundary(
            chunks
                .filter(|_| end - at > CHUNK_CHARS)
                .map_or(end, |c| (at + c).min(end)),
        );
        let unit = (at, cut);
        (at, rest, after_break) = (cut, None, false);
        if cut < end {
            rest = Some(end);
        } else if cut < text.len() && text.as_bytes()[cut] == b'\n' {
            at = cut + 1;
            after_break = true;
        }
        Some(unit)
    })
}

fn style_unit(
    src: &dyn Sections,
    text: &str,
    start: usize,
    end: usize,
    wrap: f32,
    secs: &mut Vec<LayoutSection>,
) -> (Option<String>, Option<f32>, u64, f32) {
    secs.clear();
    src.sections(text, start, end, secs);
    if secs.is_empty() {
        secs.push(LayoutSection {
            leading_space: 0.0,
            wrap_indent: 0.0,
            byte_range: ByteIndex(0)..ByteIndex(0),
            format: src.base_format(),
        });
    }
    let shown = src.substitute(&text[start..end], secs);
    let min_h = src.replaced(start, end);
    let factor = src.line_factor(text, start);
    let key = big_key(
        shown.as_deref().unwrap_or(&text[start..end]),
        wrap,
        min_h,
        factor,
        secs,
    );
    (shown, min_h, key, factor)
}

fn big_key(text: &str, wrap: f32, min_h: Option<f32>, factor: f32, secs: &[LayoutSection]) -> u64 {
    let mut h = rustc_hash::FxHasher::default();
    text.hash(&mut h);
    wrap.to_bits().hash(&mut h);
    min_h.map(f32::to_bits).hash(&mut h);
    factor.to_bits().hash(&mut h);
    for s in secs {
        s.leading_space.to_bits().hash(&mut h);
        s.byte_range.start.hash(&mut h);
        s.byte_range.end.hash(&mut h);
        s.format.hash(&mut h);
    }
    h.finish()
}

impl LineCache {
    pub fn set_top(&mut self, top: f32) {
        if (self.top - top).abs() < 0.5 {
            return;
        }
        self.top = top;
        if let Some(mut prog) = self.prog.take() {
            Arc::make_mut(&mut prog.ys).clear();
            prog.span = None;
            self.compute_ys(&mut prog);
            self.finish(&mut prog);
            self.prog = Some(prog);
        }
    }

    pub fn top(&self) -> f32 {
        self.top
    }

    fn finish(&self, prog: &mut Prog) {
        self.bump();
        prog.span = None;
    }

    fn bump(&self) {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        self.serial
            .set(NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    }

    pub fn text(&self) -> Option<&str> {
        self.prog.as_ref().map(|p| p.job.text.as_str())
    }

    pub fn serial(&self) -> u64 {
        self.serial.get()
    }

    pub fn set_edit_hint(&mut self, prefix: usize, suffix: usize) {
        self.hint = Some((prefix, suffix));
    }

    pub fn hint_patches(&self) -> (usize, usize) {
        self.patches
    }

    pub fn clear(&mut self) {
        *self = LineCache::default();
    }

    pub fn unit_of_byte(&self, b: usize) -> usize {
        self.prog.as_ref().map_or(0, |p| {
            p.paras
                .partition_point(|q| q.start <= b)
                .saturating_sub(1)
                .min(p.paras.len().saturating_sub(1))
        })
    }

    pub fn widest(&self) -> f32 {
        let Some(p) = self.prog.as_ref() else {
            return 0.0;
        };
        if self.w_max.get().is_nan() {
            self.w_max
                .set(p.info.iter().map(|i| i.w).fold(0.0, f32::max));
        }
        self.w_max.get()
    }

    pub fn len(&self) -> usize {
        self.prog.as_ref().map_or(0, |p| p.paras.len())
    }

    pub fn paragraph(&self, i: usize) -> Option<(f32, &Arc<Galley>)> {
        let p = self.prog.as_ref()?;
        Some((*p.ys.get(i)?, p.children.get(i)?))
    }

    pub fn replaced(&self, i: usize) -> bool {
        self.prog
            .as_ref()
            .and_then(|p| p.paras.get(i))
            .is_some_and(|q| q.real && q.replaced)
    }

    pub fn range(&self, i: usize) -> Option<Range<usize>> {
        let p = self.prog.as_ref()?;
        let p = p.paras.get(i)?;
        Some(p.start..p.end)
    }

    pub fn paragraph_at_y(&self, y: f32) -> Option<usize> {
        let ys = &self.prog.as_ref()?.ys;
        if ys.is_empty() {
            return None;
        }
        Some(ys.partition_point(|&top| top <= y).saturating_sub(1))
    }

    pub fn visible(&self, view: &View) -> Range<usize> {
        let Some(ys) = self.prog.as_ref().map(|p| &p.ys) else {
            return 0..0;
        };
        if ys.is_empty() {
            return 0..0;
        }
        let lo = ys.partition_point(|&top| top <= view.y).saturating_sub(1);
        let hi = ys
            .partition_point(|&top| top < view.y + view.h)
            .min(ys.len());
        lo..hi.max(lo)
    }

    pub fn ys(&self) -> Arc<Vec<f32>> {
        self.prog
            .as_ref()
            .map_or_else(Arc::default, |p| Arc::clone(&p.ys))
    }

    pub fn unit_stats(&self) -> super::LayoutStats {
        let (mut rows, mut chars, mut overlapping) = (0, 0, 0);
        for i in 0..self.len() {
            let Some((y, g)) = self.paragraph(i) else {
                continue;
            };
            rows += g.rows.len();
            chars += g
                .rows
                .iter()
                .map(|r| r.char_count_including_newline().0)
                .sum::<usize>();
            if let (Some(r), Some((next, _)), Some(a), Some(b)) = (
                g.rows.last(),
                self.paragraph(i + 1),
                self.range(i),
                self.range(i + 1),
            ) {
                chars += usize::from(a.end != b.start);
                overlapping += usize::from(next + 1.0 < y + r.pos.y + r.size.y);
            }
        }
        super::LayoutStats {
            rows,
            chars,
            placeholders: self.placeholders(),
            overlapping,
        }
    }

    pub fn row_units(&self) -> Option<(Arc<[u32]>, u64)> {
        let p = self.prog.as_ref()?;
        p.rows
            .get_or_init(|| {
                if p.hidden_n == 0 && p.cont.is_empty() {
                    return None;
                }
                let mut k = 0;
                let rows: Arc<[u32]> = (0..p.paras.len() as u32)
                    .filter(|&i| {
                        while p.cont.get(k).is_some_and(|&c| c < i) {
                            k += 1;
                        }
                        !p.paras[i as usize].hidden && p.cont.get(k) != Some(&i)
                    })
                    .collect();
                let h = std::hash::BuildHasher::hash_one(&rustc_hash::FxBuildHasher, &rows);
                Some((rows, h))
            })
            .clone()
    }

    pub fn line_of_unit(&self, i: usize) -> usize {
        self.prog
            .as_ref()
            .map_or(i, |p| i - p.cont.partition_point(|&c| c as usize <= i))
    }

    pub fn line_source(&self) -> Arc<dyn iron_sheets_core::scrollsync::LineSource> {
        Arc::new(UnitLines {
            ys: self.ys(),
            cont: self
                .prog
                .as_ref()
                .map_or_else(Arc::default, |p| Arc::clone(&p.cont)),
        })
    }

    pub fn content_height(&self) -> f32 {
        let Some(p) = self.prog.as_ref().filter(|p| !p.paras.is_empty()) else {
            return 0.0;
        };
        p.info[p.paras.len() - 1].next(p.ys[p.paras.len() - 1], self.ppp_f32())
    }

    pub fn refocus_with(
        &mut self,
        ui: &egui::Ui,
        view: &View,
        src: Option<&dyn Sections>,
    ) -> Option<Layout> {
        let mut prog = self.prog.take()?;
        if self.paras_to_fill(&prog, view).is_empty() {
            self.prog = Some(prog);
            return None;
        }
        let anchor = Self::anchor(&prog, view);
        let generation = self.generation;
        self.fill_window(ui, &mut prog, view, generation, src);
        self.finish(&mut prog);
        let shift = Self::shift_of(&prog, view, anchor);
        self.prog = Some(prog);
        Some(Layout { shift })
    }

    pub fn prefetch_pending(&self, view: &View, screens: f32) -> usize {
        self.prog
            .as_ref()
            .map_or(0, |p| self.prefetch_todo(p, view, screens).len())
    }

    fn prefetch_todo(&self, prog: &Prog, view: &View, screens: f32) -> Vec<usize> {
        let n = prog.paras.len();
        if n == 0 || prog.missing == 0 || self.metrics.is_none() {
            return Vec::new();
        }
        let at = |y: f32| {
            prog.ys
                .partition_point(|&v| v <= y)
                .saturating_sub(1)
                .min(n - 1)
        };
        let h = view.h.max(1.0);
        let (lo, hi) = (at(view.y - screens * h), at(view.y + (screens + 1.0) * h));
        let mid = at(view.y + 0.5 * h);
        let mut v: Vec<usize> = (lo..=hi).filter(|&i| !prog.paras[i].real).collect();
        v.sort_by_key(|&i| (i.abs_diff(mid), i < mid));
        v
    }

    pub fn prefetch(
        &mut self,
        ui: &egui::Ui,
        view: &View,
        src: Option<&dyn Sections>,
        screens: f32,
        budget: Duration,
    ) -> (Option<Layout>, bool) {
        let Some(src) = src else {
            if let Some(p) = self.prog.as_mut() {
                p.stale = false;
            }
            return (None, false);
        };
        let Some(mut prog) = self.prog.take() else {
            return (None, false);
        };
        let todo = self.prefetch_todo(&prog, view, screens);
        let t0 = Instant::now();
        let anchor = Self::anchor(&prog, view);
        let generation = self.generation;
        let mut done = 0;
        for &i in &todo {
            self.fill_one(ui, &mut prog, i, generation, src);
            done += 1;
            if t0.elapsed() > budget {
                break;
            }
        }
        let (demoted, more_sweep) = if done == todo.len() {
            self.sweep(&mut prog, view, t0, budget)
        } else {
            (false, false)
        };
        if done == 0 && !demoted {
            self.prog = Some(prog);
            return (None, false);
        }
        self.compute_ys(&mut prog);
        self.finish(&mut prog);
        let shift = Self::shift_of(&prog, view, anchor);
        self.prog = Some(prog);
        (Some(Layout { shift }), done < todo.len() || more_sweep)
    }

    fn anchor(prog: &Prog, view: &View) -> (usize, f32) {
        let i = prog.ys.partition_point(|&y| y <= view.y).saturating_sub(1);
        (i, prog.ys.get(i).copied().unwrap_or(0.0))
    }

    fn shift_of(prog: &Prog, view: &View, (i, y): (usize, f32)) -> f32 {
        prog.ys.get(i).map_or(0.0, |&ny| ny + (view.y - y) - view.y)
    }

    fn kept(prog: &Prog, view: &View) -> (usize, usize, [Option<usize>; 2]) {
        let n = prog.paras.len();
        let at = |y: f32| {
            prog.ys
                .partition_point(|&v| v <= y)
                .saturating_sub(1)
                .min(n.saturating_sub(1))
        };
        let h = view.h.max(1.0);
        let para_at = |b: usize| {
            prog.paras
                .partition_point(|p| p.start <= b)
                .saturating_sub(1)
        };
        let carets = view.carets.map(|c| c.or(view.target).map(para_at));
        (
            at(view.y - KEEP_SCREENS * h),
            at(view.y + (KEEP_SCREENS + 1.0) * h),
            carets,
        )
    }

    fn is_kept(&(a, b, carets): &(usize, usize, [Option<usize>; 2]), i: usize) -> bool {
        (a..=b).contains(&i) || carets.iter().flatten().any(|&c| i.abs_diff(c) <= 2)
    }

    fn sweep(
        &mut self,
        prog: &mut Prog,
        view: &View,
        t0: Instant,
        budget: Duration,
    ) -> (bool, bool) {
        let n = prog.paras.len();
        let keep = Self::kept(prog, view);
        let far =
            (n - prog.missing).saturating_sub(prog.hidden_n) > keep.1.saturating_sub(keep.0) + 512;
        if !far && !prog.stale {
            prog.sweep = 0;
            return (false, false);
        }
        let mut i = prog.sweep.min(n);
        let mut any = false;
        while i < n {
            if far && prog.paras[i].real && !prog.paras[i].hidden && !Self::is_kept(&keep, i) {
                self.demote(prog, i);
                any = true;
            } else if prog.paras[i].stale {
                self.estimate(prog, i);
                any = true;
            }
            i += 1;
            if i.is_multiple_of(256) && t0.elapsed() > budget {
                break;
            }
        }
        prog.sweep = if i >= n { 0 } else { i };
        prog.stale &= i < n;
        (any, i < n)
    }

    fn demote(&mut self, prog: &mut Prog, i: usize) {
        if prog.paras[i].hidden {
            return;
        }
        self.map.remove(&prog.paras[i].key);
        prog.paras[i].real = false;
        prog.missing += 1;
        self.estimate(prog, i);
    }

    fn estimate(&mut self, prog: &mut Prog, i: usize) {
        if prog.paras[i].hidden {
            return self.hide(prog, i);
        }
        let (start, end) = (prog.paras[i].start, prog.paras[i].end);
        let h = self.holder(&prog.job.text[start..end], prog.job.wrap.max_width);
        prog.info[i] = info_of(&h);
        prog.children[i] = h;
        prog.paras[i].stale = false;
        prog.mark(i);
        if !self.w_max.get().is_nan() {
            self.w_max.set(self.w_max.get().max(prog.info[i].w));
        }
    }

    pub fn set_hidden(&mut self, ranges: Arc<[Range<usize>]>) {
        if *self.hidden != *ranges {
            self.hidden_dirty = true;
        }
        self.hidden = ranges;
    }

    pub fn refold(&mut self, view: &View) -> Option<Layout> {
        if !self.hidden_dirty {
            return None;
        }
        let mut prog = self.prog.take()?;
        let anchor = Self::anchor(&prog, view);
        self.apply_hidden(&mut prog);
        self.compute_ys(&mut prog);
        self.finish(&mut prog);
        let shift = Self::shift_of(&prog, view, anchor);
        self.prog = Some(prog);
        Some(Layout { shift })
    }

    pub fn hidden(&self, i: usize) -> bool {
        self.prog
            .as_ref()
            .and_then(|p| p.paras.get(i))
            .is_some_and(|q| q.hidden)
    }

    fn apply_hidden(&mut self, prog: &mut Prog) {
        self.hidden_dirty = false;
        let ranges = Arc::clone(&self.hidden);
        let (mut k, mut n) = (0, 0);
        for i in 0..prog.paras.len() {
            let s = prog.paras[i].start;
            while ranges.get(k).is_some_and(|r| r.end <= s) {
                k += 1;
            }
            let want = ranges.get(k).is_some_and(|r| r.start <= s);
            n += usize::from(want);
            if want != prog.paras[i].hidden {
                prog.rows = Default::default();
                prog.paras[i].hidden = want;
                if want {
                    self.hide(prog, i);
                } else if prog.paras[i].real {
                    self.demote(prog, i);
                } else {
                    self.estimate(prog, i);
                }
            }
        }
        prog.hidden_n = n;
    }

    fn hide(&mut self, prog: &mut Prog, i: usize) {
        let q = &mut prog.paras[i];
        if !q.real {
            q.real = true;
            prog.missing -= 1;
        }
        (q.key, q.stale, q.pending, q.replaced) = (0, false, false, false);
        let g = Arc::clone(self.empty.get_or_insert_with(|| {
            Arc::new(Galley::concat(Arc::new(LayoutJob::default()), &[], 1.0))
        }));
        prog.info[i] = info_of(&g);
        prog.children[i] = g;
        prog.mark(i);
    }

    pub fn restyle(&mut self) {
        let Some(mut prog) = self.prog.take() else {
            return;
        };
        for i in 0..prog.paras.len() {
            if prog.paras[i].real && prog.paras[i].pending {
                self.demote(&mut prog, i);
            }
        }
        self.compute_ys(&mut prog);
        self.prog = Some(prog);
    }

    pub fn restate(&mut self, ui: &egui::Ui, view: &View, src: &dyn Sections) -> Option<Layout> {
        let mut prog = self.prog.take()?;
        let stale: Vec<usize> = (0..prog.paras.len())
            .filter(|&i| {
                prog.paras[i].real
                    && !prog.paras[i].hidden
                    && prog.paras[i].state != src.state(prog.paras[i].start, prog.paras[i].end)
            })
            .collect();
        if stale.is_empty() {
            self.prog = Some(prog);
            return None;
        }
        let anchor = Self::anchor(&prog, view);
        let generation = self.generation;
        for i in stale {
            self.map.remove(&prog.paras[i].key);
            prog.paras[i].real = false;
            prog.missing += 1;
            self.fill_one(ui, &mut prog, i, generation, src);
        }
        self.compute_ys(&mut prog);
        self.finish(&mut prog);
        let shift = Self::shift_of(&prog, view, anchor);
        self.prog = Some(prog);
        Some(Layout { shift })
    }

    pub fn compose(
        &mut self,
        ui: &egui::Ui,
        src: &dyn Sections,
        at: usize,
        parts: &[(&str, f32)],
    ) -> Option<(usize, Arc<Galley>)> {
        let i = self.unit_of_byte(at);
        let prog = self.prog.as_ref()?;
        let q = prog.paras.get(i)?;
        let (start, end) = (q.start, q.end);
        let unit = prog.job.text.get(start..end)?;
        let at = at.clamp(start, end) - start;
        if !unit.is_char_boundary(at) {
            return None;
        }
        let mut secs = Vec::new();
        src.sections(&prog.job.text, start, end, &mut secs);
        let base_k = src.wrap_factor();
        crate::theme::stretch_rows(ui.ctx(), &mut secs, base_k);
        let first = crate::theme::first_row_height(
            ui.ctx(),
            &secs,
            src.line_factor(&prog.job.text, start) / base_k,
        );
        let base = secs
            .iter()
            .rev()
            .find(|s| s.byte_range.start.0 <= at)
            .map_or_else(|| src.base_format(), |s| s.format.clone());
        let n: usize = parts.iter().map(|p| p.0.len()).sum();
        let mut text = String::with_capacity(unit.len() + n);
        text.push_str(&unit[..at]);
        let mut out: Vec<LayoutSection> = secs
            .iter()
            .filter(|s| s.byte_range.start.0 < at)
            .map(|s| LayoutSection {
                byte_range: s.byte_range.start..ByteIndex(s.byte_range.end.0.min(at)),
                ..s.clone()
            })
            .collect();
        for &(t, w) in parts.iter().filter(|p| !p.0.is_empty()) {
            out.push(LayoutSection {
                leading_space: 0.0,
                wrap_indent: 0.0,
                byte_range: ByteIndex(text.len())..ByteIndex(text.len() + t.len()),
                format: egui::text::TextFormat {
                    underline: egui::Stroke::new(w, base.color),
                    ..base.clone()
                },
            });
            text.push_str(t);
        }
        text.push_str(&unit[at..]);
        out.extend(
            secs.into_iter()
                .filter(|s| s.byte_range.end.0 > at)
                .map(|s| LayoutSection {
                    byte_range: ByteIndex(s.byte_range.start.0.max(at) + n)
                        ..ByteIndex(s.byte_range.end.0 + n),
                    ..s
                }),
        );
        if out.is_empty() {
            out.push(LayoutSection {
                leading_space: 0.0,
                wrap_indent: 0.0,
                byte_range: ByteIndex(0)..ByteIndex(text.len()),
                format: base,
            });
        }
        let job = LayoutJob {
            text,
            sections: out,
            wrap: prog.job.wrap,
            break_on_newline: prog.job.break_on_newline,
            halign: prog.job.halign,
            justify: prog.job.justify,
            first_row_min_height: src.replaced(start, end).unwrap_or(0.0).max(first),
            round_output_to_gui: prog.job.round_output_to_gui,
            keep_trailing_whitespace: prog.job.keep_trailing_whitespace,
        };
        let g = ui.fonts_mut(|f| f.layout_job(job));
        self.put(i, Arc::clone(&g));
        Some((i, g))
    }

    pub fn put(&mut self, i: usize, g: Arc<Galley>) {
        let Some(mut prog) = self.prog.take() else {
            return;
        };
        if i < prog.paras.len() && !Arc::ptr_eq(&prog.children[i], &g) {
            prog.info[i] = info_of(&g);
            prog.children[i] = g;
            if !prog.paras[i].real {
                prog.paras[i].real = true;
                prog.missing -= 1;
            }
            prog.paras[i].stale = false;
            if !self.w_max.get().is_nan() {
                self.w_max.set(self.w_max.get().max(prog.info[i].w));
            }
            prog.mark(i);
            self.compute_ys(&mut prog);
            self.finish(&mut prog);
        }
        self.prog = Some(prog);
    }

    pub fn forget(&mut self, i: usize, g: &Arc<Galley>) {
        let Some(mut prog) = self.prog.take() else {
            return;
        };
        let i = if prog.children.get(i).is_some_and(|c| Arc::ptr_eq(c, g)) {
            Some(i)
        } else {
            prog.children.iter().position(|c| Arc::ptr_eq(c, g))
        };
        if let Some(i) = i.filter(|&i| prog.paras[i].real) {
            self.demote(&mut prog, i);
            self.compute_ys(&mut prog);
            self.finish(&mut prog);
        }
        self.prog = Some(prog);
    }

    pub fn needs_focus(&self, view: &View) -> bool {
        self.prog
            .as_ref()
            .is_some_and(|p| !self.paras_to_fill(p, view).is_empty())
    }

    pub fn stale_pending(&self) -> bool {
        self.prog.as_ref().is_some_and(|p| p.stale)
    }

    pub fn placeholders(&self) -> usize {
        self.prog.as_ref().map_or(0, |p| p.missing)
    }

    fn ppp_f32(&self) -> f32 {
        f32::from_bits(self.ppp)
    }

    pub fn font_and_row_height(&self) -> Option<(f32, f32)> {
        self.metrics
            .as_ref()
            .map(|m| (m.glyph.font_height, m.row_h))
    }

    fn reset_metrics(&mut self) {
        self.w_max.set(f32::NAN);
        self.metrics = None;
        self.holders.clear();
        self.rows.clear();
        self.prog = None;
    }

    fn make_metrics(&mut self, ui: &egui::Ui, fmt: egui::text::TextFormat, first_h: f32) {
        let g = ui.fonts_mut(|f| f.layout_job(LayoutJob::single_section("m".repeat(16), fmt)));
        let Some(pr) = g.rows.first() else { return };
        let row = (*pr.row).clone();
        let Some(glyph) = row.glyphs.first().copied() else {
            return;
        };
        let adv = if row.glyphs.len() > 1 {
            (row.glyphs[row.glyphs.len() - 1].pos.x - row.glyphs[0].pos.x)
                / (row.glyphs.len() - 1) as f32
        } else {
            glyph.advance_width
        };
        let row_h = row.size.y.max(1.0);
        self.metrics = Some(Metrics {
            template: (*g).clone(),
            row,
            glyph,
            adv: adv.max(0.5),
            row_h,
            lead: (first_h - row_h).max(0.0),
        });
    }

    fn holder(&mut self, text: &str, wrap: f32) -> Arc<Galley> {
        let trailing = text.ends_with('\n');
        let n = text.chars().count() - usize::from(trailing);
        let key = (n as u32, trailing, wrap.to_bits());
        if let Some(g) = self.holders.get(&key) {
            return g.clone();
        }
        let Some(m) = &self.metrics else {
            return self.dummy();
        };
        let cols = if wrap.is_finite() {
            ((wrap / m.adv).floor() as usize).max(1)
        } else {
            usize::MAX
        };
        let (row_h, lead) = (m.row_h, m.lead);
        let mut lens: Vec<u32> = Vec::new();
        let mut left = n;
        while left > cols {
            lens.push(cols as u32);
            left -= cols;
        }
        lens.push(left as u32);
        let mut rows: Vec<PlacedRow> = Vec::with_capacity(lens.len() + usize::from(trailing));
        let mut width = 0.0f32;
        for (i, &k) in lens.iter().enumerate() {
            let Some(mut row) = self.row_of(k) else {
                return self.dummy();
            };
            if i == 0 && lead > 0.0 {
                Arc::make_mut(&mut row).size.y += lead;
            }
            width = width.max(row.size.x);
            rows.push(PlacedRow {
                pos: egui::pos2(0.0, i as f32 * row_h + if i > 0 { lead } else { 0.0 }),
                row,
                ends_with_newline: trailing && i + 1 == lens.len(),
            });
        }
        if trailing {
            let Some(row) = self.row_of(0) else {
                return self.dummy();
            };
            rows.push(PlacedRow {
                pos: egui::pos2(0.0, rows.len() as f32 * row_h + lead),
                row,
                ends_with_newline: false,
            });
        }
        let Some(m) = &self.metrics else {
            return self.dummy();
        };
        let mut g = m.template.clone();
        g.rect = Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(width, rows.len() as f32 * row_h + lead),
        );
        g.rows = rows;
        g.mesh_bounds = Rect::NOTHING;
        g.num_vertices = 0;
        g.num_indices = 0;
        let g = Arc::new(g);
        self.holders.insert(key, g.clone());
        g
    }

    fn dummy(&self) -> Arc<Galley> {
        Arc::new(Galley::concat(
            Arc::new(LayoutJob::default()),
            &[],
            self.ppp_f32(),
        ))
    }

    fn row_of(&mut self, k: u32) -> Option<Arc<Row>> {
        if let Some(r) = self.rows.get(&k) {
            return Some(r.clone());
        }
        let m = self.metrics.as_ref()?;
        let mut row = m.row.clone();
        row.glyphs = (0..k)
            .map(|i| {
                let mut g = m.glyph;
                g.pos = egui::pos2(i as f32 * m.adv, m.glyph.pos.y);
                g.advance_width = m.adv;
                g
            })
            .collect();
        row.size = egui::vec2(k as f32 * m.adv, m.row_h).round_ui();
        row.visuals = RowVisuals::default();
        let r = Arc::new(row);
        self.rows.insert(k, r.clone());
        Some(r)
    }

    fn compute_ys(&self, prog: &mut Prog) {
        let n = prog.info.len();
        if prog.span.is_none() && prog.ys.len() == n {
            return;
        }
        let ys = Arc::make_mut(&mut prog.ys);
        let (lo, hi) = match prog.span {
            Some(span) if ys.len() == n => span,
            _ => {
                ys.clear();
                ys.resize(n, 0.0);
                (0, n)
            }
        };
        let ppp = self.ppp_f32();
        let mut y = if lo == 0 {
            self.top
        } else {
            prog.info[lo - 1].next(ys[lo - 1], ppp)
        };
        for (j, (yj, info)) in ys[lo..n]
            .iter_mut()
            .zip(&prog.info[lo..n])
            .enumerate()
            .map(|(k, v)| (lo + k, v))
        {
            if j > hi && *yj == y {
                break;
            }
            *yj = y;
            y = info.next(y, ppp);
        }
    }

    fn paras_to_fill(&self, prog: &Prog, view: &View) -> Vec<usize> {
        let n = prog.paras.len();
        if n == 0 {
            return Vec::new();
        }
        let at = |y: f32| {
            prog.ys
                .partition_point(|&v| v <= y)
                .saturating_sub(1)
                .min(n - 1)
        };
        let h = view.h.max(1.0);
        let para_at = |b: usize| {
            prog.paras
                .partition_point(|p| p.start <= b)
                .saturating_sub(1)
                .min(n - 1)
        };
        let mut ranges: Vec<(usize, usize)> = vec![(at(view.y - 0.3 * h), at(view.y + 1.0 * h))];
        for c in view.carets.into_iter().flatten() {
            let i = para_at(c);
            ranges.push((i.saturating_sub(2), (i + 2).min(n - 1)));
        }
        if let Some(t) = view.target {
            let i = para_at(t);
            ranges.push((at(prog.ys[i] - 0.5 * h), at(prog.ys[i] + 0.5 * h).max(i)));
        }
        let mut out = Vec::new();
        for (a, b) in ranges {
            for (i, p) in prog.paras.iter().enumerate().take(b + 1).skip(a) {
                if !p.real {
                    out.push(i);
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    fn fill_window(
        &mut self,
        ui: &egui::Ui,
        prog: &mut Prog,
        view: &View,
        generation: u32,
        src: Option<&dyn Sections>,
    ) {
        let Some(src) = src else { return };
        for _ in 0..4 {
            let todo = self.paras_to_fill(prog, view);
            if todo.is_empty() {
                break;
            }
            for i in todo {
                self.fill_one(ui, prog, i, generation, src);
            }
            self.compute_ys(prog);
        }
    }

    fn fill_one(
        &mut self,
        ui: &egui::Ui,
        prog: &mut Prog,
        i: usize,
        generation: u32,
        src: &dyn Sections,
    ) {
        if prog.paras[i].hidden {
            return self.hide(prog, i);
        }
        let mut secs = Vec::new();
        let (start, end) = (prog.paras[i].start, prog.paras[i].end);
        let (shown, min_h, key, factor) = style_unit(
            src,
            &prog.job.text,
            start,
            end,
            prog.job.wrap.max_width,
            &mut secs,
        );
        prog.paras[i].pending = src.pending();
        prog.paras[i].state = src.state(start, end);
        prog.paras[i].replaced = min_h.is_some();
        let base_k = src.wrap_factor();
        crate::theme::stretch_rows(ui.ctx(), &mut secs, base_k);
        let first = crate::theme::first_row_height(ui.ctx(), &secs, factor / base_k);
        let unit = shown.as_deref().unwrap_or(&prog.job.text[start..end]);
        prog.paras[i].key = key;
        let g = match self.map.get_mut(&key) {
            Some((g, used)) => {
                *used = generation;
                g.clone()
            }
            None => {
                let pj = LayoutJob {
                    text: unit.to_owned(),
                    wrap: prog.job.wrap,
                    sections: secs,
                    break_on_newline: prog.job.break_on_newline,
                    halign: prog.job.halign,
                    justify: prog.job.justify,
                    first_row_min_height: min_h.unwrap_or(0.0).max(first),
                    round_output_to_gui: prog.job.round_output_to_gui,
                    keep_trailing_whitespace: prog.job.keep_trailing_whitespace,
                };
                let g = ui.fonts_mut(|f| f.layout_job(pj));
                self.map.insert(key, (g.clone(), generation));
                self.made += end - start;
                g
            }
        };
        let info = info_of(&g);
        if !self.w_max.get().is_nan() {
            self.w_max.set(self.w_max.get().max(info.w));
        }
        prog.info[i] = info;
        prog.children[i] = g;
        prog.mark(i);
        prog.paras[i].real = true;
        prog.paras[i].stale = false;
        prog.missing -= 1;
    }

    pub fn layout_big(
        &mut self,
        ui: &egui::Ui,
        text: &str,
        wrap: f32,
        src: &dyn Sections,
        dirty: Range<usize>,
        view: &View,
    ) -> Layout {
        let ppp = ui.pixels_per_point();
        if self.ppp != ppp.to_bits() {
            self.ppp = ppp.to_bits();
            self.map.clear();
            self.prog = None;
            self.reset_metrics();
        }
        let wrap = if wrap.is_finite() { wrap.round() } else { wrap };
        let old = self.prog.take();
        let hint = self.hint.take();
        self.w_max.set(f32::NAN);
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        let n = text.len();
        let base = src.base_format();
        let fresh_job = || {
            let mut job = LayoutJob::default();
            job.wrap.max_width = wrap;
            job.text = text.to_owned();
            job.sections.push(LayoutSection {
                leading_space: 0.0,
                wrap_indent: 0.0,
                byte_range: ByteIndex(0)..ByteIndex(n),
                format: base.clone(),
            });
            Arc::new(job)
        };
        if self.metrics.is_none() {
            let mut b = [LayoutSection {
                leading_space: 0.0,
                wrap_indent: 0.0,
                byte_range: ByteIndex(0)..ByteIndex(0),
                format: base.clone(),
            }];
            let k = src.wrap_factor();
            crate::theme::stretch_rows(ui.ctx(), &mut b, k);
            let first = crate::theme::first_row_height(ui.ctx(), &b, src.line_factor("", 0) / k);
            let [b] = b;
            self.make_metrics(ui, b.format, first);
        }
        let anchor = old.as_ref().filter(|o| !o.ys.is_empty()).map(|o| {
            let i = o.ys.partition_point(|&y| y <= view.y).saturating_sub(1);
            (i, o.ys[i], o.paras[i].start)
        });
        let reusable = old.as_ref().is_some_and(|o| {
            o.job.wrap.max_width.to_bits() == wrap.to_bits() && n > 0 && !o.paras.is_empty()
        });
        let same_text = !reusable && old.as_ref().is_some_and(|o| o.job.text == text);
        let rewrap = same_text && n > 0 && old.as_ref().is_some_and(|o| !o.paras.is_empty());
        let mut replaced: Option<(usize, usize, usize)> = None;
        let mut prog = match old {
            Some(mut o) if rewrap => {
                self.rewrap(&mut o, wrap);
                o
            }
            Some(mut o) if reusable => {
                replaced = Some(self.patch(&mut o, text, wrap, hint, fresh_job));
                o
            }
            _ => self.build(text, wrap, fresh_job()),
        };
        if self.hidden_dirty || !self.hidden.is_empty() {
            self.apply_hidden(&mut prog);
        }
        self.compute_ys(&mut prog);
        if let (false, Some((r0, _, fresh_n))) = (dirty.is_empty(), replaced) {
            self.demote_dirty(&mut prog, text, wrap, src, dirty, r0..r0 + fresh_n, view);
        }
        let all = View::all();
        self.fill_window(
            ui,
            &mut prog,
            if self.metrics.is_some() { view } else { &all },
            generation,
            Some(src),
        );
        self.finish(&mut prog);
        let mut shift = 0.0;
        if let Some((i, y, start)) = anchor {
            let new_i = match replaced {
                Some((i0, i1, fresh_n)) => {
                    if i < i0 {
                        Some(i)
                    } else if i > i1 {
                        Some(i + fresh_n - (i1 + 1 - i0))
                    } else {
                        None
                    }
                }
                None if same_text => prog.paras.binary_search_by_key(&start, |q| q.start).ok(),
                None => None,
            };
            if let Some(ni) = new_i.filter(|&ni| ni < prog.ys.len()) {
                shift = prog.ys[ni] + (view.y - y) - view.y;
            }
        }
        let live = prog.paras.len() - prog.missing;
        if self.map.len() > live + 1024 || self.made > n.max(KEPT_BYTES) {
            self.made = 0;
            let keep: rustc_hash::FxHashSet<u64> = prog
                .paras
                .iter()
                .filter(|q| q.real)
                .map(|q| q.key)
                .collect();
            self.map.retain(|k, _| keep.contains(k));
        }
        self.prog = Some(prog);
        Layout { shift }
    }

    fn rewrap(&mut self, o: &mut Prog, wrap: f32) {
        self.holders.clear();
        Arc::make_mut(&mut o.job).wrap.max_width = wrap;
        for q in o.paras.iter_mut().filter(|q| !q.hidden) {
            if q.real {
                self.map.remove(&q.key);
                q.real = false;
            }
            q.stale = true;
        }
        (o.missing, o.stale, o.sweep) = (o.paras.len() - o.hidden_n, true, 0);
    }

    fn build(&mut self, text: &str, wrap: f32, job: Arc<LayoutJob>) -> Prog {
        let mut paras: Vec<Para> = Vec::with_capacity(text.len() / 40 + 8);
        let mut children = Vec::with_capacity(paras.capacity());
        let mut cont = Vec::new();
        for (start, end) in units(text, Some(CHUNK_CHARS), true) {
            children.push(self.holder(&text[start..end], wrap));
            if paras.last().is_some_and(|q| q.end == start) {
                cont.push(paras.len() as u32);
            }
            paras.push(Para {
                start,
                end,
                key: 0,
                real: false,
                pending: false,
                state: 0,
                replaced: false,
                stale: false,
                hidden: false,
            });
        }
        let missing = paras.len();
        let info = children.iter().map(|g| info_of(g)).collect();
        Prog {
            job,
            paras,
            children,
            info,
            ys: Arc::default(),
            missing,
            span: None,
            sweep: 0,
            stale: false,
            cont: Arc::new(cont),
            hidden_n: 0,
            rows: Default::default(),
        }
    }

    fn patch(
        &mut self,
        o: &mut Prog,
        text: &str,
        wrap: f32,
        hint: Option<(usize, usize)>,
        fresh_job: impl FnOnce() -> Arc<LayoutJob>,
    ) -> (usize, usize, usize) {
        let n = text.len();
        let old_len = o.job.text.len();
        let hint = hint.filter(|&(p, s)| p + s <= old_len.min(n));
        let (p, s) = hint.unwrap_or_else(|| iron_sheets_md::diff_texts(&o.job.text, text));
        let patched = hint.is_some()
            && Arc::get_mut(&mut o.job).is_some_and(|j| {
                j.text.replace_range(p..old_len - s, &text[p..n - s]);
                if let Some(sec) = j.sections.first_mut() {
                    sec.byte_range = ByteIndex(0)..ByteIndex(n);
                }
                j.text.len() == n
            });
        if hint.is_some() {
            if patched {
                self.patches.0 += 1;
            } else {
                self.patches.1 += 1;
            }
        }
        let job = if patched { o.job.clone() } else { fresh_job() };
        let delta = n as isize - old_len as isize;
        let old_end = old_len - s;
        let np = o.paras.len();
        let mut i0 = o.paras.partition_point(|q| q.start <= p).saturating_sub(1);
        let i1 = o
            .paras
            .partition_point(|q| q.start <= old_end)
            .saturating_sub(1)
            .max(i0);
        let to_end = i1 + 1 >= np;
        if to_end {
            i0 = i0.saturating_sub(1);
        }
        let s0 = o.paras[i0].start;
        let e1 = if to_end {
            n
        } else {
            (o.paras[i1].end as isize + delta) as usize
        };
        let fresh: Vec<Para> = units(&text[s0..e1], Some(CHUNK_CHARS), to_end)
            .map(|(a, b)| Para {
                start: s0 + a,
                end: s0 + b,
                key: 0,
                real: false,
                pending: false,
                state: 0,
                replaced: false,
                stale: false,
                hidden: false,
            })
            .collect();
        let fresh_n = fresh.len();
        let holders: Vec<Arc<Galley>> = fresh
            .iter()
            .map(|q| self.holder(&text[q.start..q.end], wrap))
            .collect();
        let infos: Vec<Info> = holders.iter().map(|g| info_of(g)).collect();
        let removed_missing = o.paras[i0..=i1].iter().filter(|q| !q.real).count();
        if o.ys.len() == np {
            Arc::make_mut(&mut o.ys).splice(i0..=i1, std::iter::repeat_n(0.0, fresh_n));
        }
        let after = i0 + fresh_n;
        let adjoins = |a: &Para, b: &Para| a.end == b.start;
        let mut conts: Vec<u32> = (1..fresh.len())
            .filter(|&k| adjoins(&fresh[k - 1], &fresh[k]))
            .map(|k| (i0 + k) as u32)
            .collect();
        if i0 > 0 && fresh.first().is_some_and(|f| adjoins(&o.paras[i0 - 1], f)) {
            conts.insert(0, i0 as u32);
        }
        if let (Some(l), Some(nx)) = (fresh.last(), o.paras.get(i1 + 1)) {
            if l.end == (nx.start as isize + delta) as usize {
                conts.push(after as u32);
            }
        }
        if !(o.cont.is_empty() && conts.is_empty()) {
            let c = Arc::make_mut(&mut o.cont);
            let (c0, c1) = (
                c.partition_point(|&x| (x as usize) < i0),
                c.partition_point(|&x| (x as usize) <= i1 + 1),
            );
            let shift = fresh_n as isize - (i1 + 1 - i0) as isize;
            for x in &mut c[c1..] {
                *x = (*x as isize + shift) as u32;
            }
            if c[c0..c1] != conts[..] {
                o.rows = Default::default();
            }
            c.splice(c0..c1, conts);
        }
        if fresh_n != i1 + 1 - i0 || o.paras[i0..=i1].iter().any(|q| q.hidden) {
            o.rows = Default::default();
        }
        o.sweep = if o.sweep > i1 {
            (o.sweep + fresh_n).saturating_sub(i1 + 1 - i0)
        } else {
            o.sweep.min(i0)
        };
        o.paras.splice(i0..=i1, fresh);
        o.children.splice(i0..=i1, holders);
        o.info.splice(i0..=i1, infos);
        o.missing = o.missing - removed_missing + fresh_n;
        if delta != 0 {
            for q in &mut o.paras[i0 + fresh_n..] {
                q.start = (q.start as isize + delta) as usize;
                q.end = (q.end as isize + delta) as usize;
            }
        }
        o.job = job;
        o.span = None;
        o.mark(i0);
        o.mark(i0 + fresh_n - 1);
        (i0, i1, fresh_n)
    }

    #[allow(clippy::too_many_arguments)]
    fn demote_dirty(
        &mut self,
        prog: &mut Prog,
        text: &str,
        wrap: f32,
        src: &dyn Sections,
        dirty: Range<usize>,
        fresh: Range<usize>,
        view: &View,
    ) {
        let keep = Self::kept(prog, view);
        let j0 = prog.paras.partition_point(|q| q.end < dirty.start);
        let mut secs = Vec::new();
        let mut changed = false;
        for j in j0..prog.paras.len() {
            if prog.paras[j].start >= dirty.end {
                break;
            }
            if fresh.contains(&j) || !prog.paras[j].real || prog.paras[j].hidden {
                continue;
            }
            let (start, end) = (prog.paras[j].start, prog.paras[j].end);
            let stale = !Self::is_kept(&keep, j)
                || style_unit(src, text, start, end, wrap, &mut secs).2 != prog.paras[j].key
                || src.pending();
            if stale {
                self.demote(prog, j);
                changed = true;
            }
        }
        if changed {
            self.compute_ys(prog);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::text::TextFormat;
    use egui::{Color32, FontId};

    #[test]
    fn an_edit_hint_gives_the_layout_of_an_unhinted_diff_without_copying_the_text() {
        run(|ui| {
            let base = "alpha\nbeta gamma\n\ndelta é字\n".repeat(8);
            let edit = |t: &str, at: usize, del: usize, ins: &str| {
                format!("{}{}{}", &t[..at], ins, &t[at + del..])
            };
            let mut hinted = LineCache::default();
            hinted.layout_big(ui, &base, 300.0, &Plain, 0..0, &View::all());
            let mut text = base.clone();
            for (at, del, ins) in [
                (8usize, 1usize, "X"),
                (10, 0, "inserted"),
                (3, 5, ""),
                (20, 2, "a\nb\n\nc"),
                (0, 0, "\n"),
                (text.len(), 0, "tail"),
            ] {
                let at = at.min(text.len());
                let new = edit(&text, at, del.min(text.len() - at), ins);
                let (p, s) = (at, text.len() - at - del.min(text.len() - at));
                let ptr = hinted.text().map(str::as_ptr);
                hinted.set_edit_hint(p, s);
                hinted.layout_big(ui, &new, 300.0, &Plain, 0..0, &View::all());
                assert_eq!(
                    hinted.text(),
                    Some(new.as_str()),
                    "the layout text follows the edit {at} {del} {ins:?}"
                );
                if del == ins.len() {
                    assert_eq!(
                        hinted.text().map(str::as_ptr),
                        ptr,
                        "an edit of the same length patches the buffer"
                    );
                }
                let mut fresh = LineCache::default();
                fresh.layout_big(ui, &new, 300.0, &Plain, 0..0, &View::all());
                assert_eq!(
                    hinted.ys(),
                    fresh.ys(),
                    "same unit tops after {at} {del} {ins:?}"
                );
                assert_eq!(hinted.len(), fresh.len());
                text = new;
            }
            assert_eq!(
                hinted.hint_patches(),
                (6, 0),
                "every hinted edit patched the text in place"
            );
            hinted.set_edit_hint(usize::MAX / 2, usize::MAX / 2);
            let new = edit(&text, 4, 1, "Z");
            hinted.layout_big(ui, &new, 300.0, &Plain, 0..0, &View::all());
            assert_eq!(hinted.text(), Some(new.as_str()));
        });
    }

    #[test]
    fn folded_units_take_no_height_or_layout_and_come_back_when_unfolded() {
        run(|ui| {
            let text = "a\nb\nc\nd\n";
            let mut c = LineCache::default();
            c.layout_big(ui, text, 300.0, &Plain, 0..0, &View::all());
            let (full, ys) = (c.content_height(), c.ys());
            let row = ys[1] - ys[0];
            c.set_hidden(std::iter::once(2..6).collect());
            assert!(c.refold(&View::all()).is_some());
            assert!(c.hidden(1) && c.hidden(2) && !c.hidden(3));
            assert!((c.content_height() - (full - 2.0 * row)).abs() < 0.5);
            assert_eq!(c.ys()[1], c.ys()[3]);
            assert_eq!(c.paragraph(2).map(|p| p.1.rows.len()), Some(0));
            assert!(c.refold(&View::all()).is_none(), "nothing changed");
            let edited = format!("x\n{text}");
            c.set_hidden(std::iter::once(4..8).collect());
            c.layout_big(ui, &edited, 300.0, &Plain, 0..0, &View::all());
            assert!(!c.hidden(1) && c.hidden(2) && c.hidden(3) && !c.hidden(4));
            c.layout_big(ui, &edited, 200.0, &Plain, 0..0, &View::all());
            assert!(c.hidden(2) && c.paragraph(2).is_some_and(|p| p.1.rows.is_empty()));
            c.set_hidden(Arc::from([]));
            c.refold(&View::all());
            assert!(c.placeholders() <= c.len(), "a rewrapped fold counts once");
            c.layout_big(ui, &edited, 300.0, &Plain, 0..0, &View::all());
            c.refocus_with(ui, &View::all(), Some(&Plain));
            let mut fresh = LineCache::default();
            fresh.layout_big(ui, &edited, 300.0, &Plain, 0..0, &View::all());
            assert_eq!(c.ys(), fresh.ys());
            assert_eq!(c.placeholders(), fresh.placeholders());
        });
    }

    #[test]
    fn typing_in_a_long_line_keeps_few_of_its_old_layouts() {
        run(|ui| {
            let mut text = "word ".repeat(600);
            let mut cache = LineCache::default();
            for _ in 0..200 {
                text.push('x');
                cache.layout_big(ui, &text, 300.0, &Plain, 0..0, &View::all());
            }
            let kept: usize = cache.map.values().map(|g| g.0.job.text.len()).sum();
            assert!(kept < 2 * KEPT_BYTES, "{kept} bytes of old lines");
            assert_eq!(cache.placeholders(), 0);
        });
    }

    #[test]
    fn resizing_keeps_placeholders_of_the_last_width_only() {
        run(|ui| {
            let text: String = (1..400).map(|n| "x".repeat(n % 40) + "\n").collect();
            let top = View {
                h: 50.0,
                ..View::all()
            };
            let mut c = LineCache::default();
            for wrap in 200..260 {
                c.layout_big(ui, &text, wrap as f32, &Plain, 0..0, &top);
                while c
                    .prefetch(ui, &top, Some(&Plain), 1.0, Duration::from_secs(1))
                    .1
                {}
            }
            assert!(c.holders.len() < 100, "{}", c.holders.len());
        });
    }

    #[test]
    fn serial_changes_with_every_layout() {
        run(|ui| {
            let mut cache = LineCache::default();
            let mut seen = vec![cache.serial()];
            for t in ["a\nb\n", "a\nb\n", "a\nc\n"] {
                cache.layout_big(ui, t, 120.0, &Plain, 0..0, &View::all());
                seen.push(cache.serial());
            }
            seen.dedup();
            assert_eq!(seen.len(), 4, "each layout gets its own serial");
        });
    }

    fn run<R>(f: impl FnOnce(&egui::Ui) -> R) -> R {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(400.0, 400.0),
            )),
            ..Default::default()
        };
        let mut f = Some(f);
        let mut res = None;
        let mut out = ctx.run_ui(input, |ui| {
            if let Some(f) = f.take() {
                res = Some(f(ui));
            }
        });
        out.textures_delta.clear();
        res.expect("ran")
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
                byte_range: ByteIndex(0)..ByteIndex(end - start),
                format: self.base_format(),
            });
        }
    }

    struct Marked;
    impl Sections for Marked {
        fn base_format(&self) -> TextFormat {
            Plain.base_format()
        }
        fn sections(&self, t: &str, start: usize, end: usize, out: &mut Vec<LayoutSection>) {
            Plain.sections(t, start, end, out);
        }
        fn pending(&self) -> bool {
            true
        }
    }

    #[test]
    fn restyle_redoes_only_paragraphs_styled_with_pending_colours() {
        run(|ui| {
            let text = "plain a\n\nplain b\n";
            let view = View::all();
            let mut cache = LineCache::default();
            cache.layout_big(ui, text, 300.0, &Plain, 0..0, &view);
            cache.refocus_with(ui, &view, Some(&Plain));
            assert_eq!(cache.placeholders(), 0);
            cache.restyle();
            assert_eq!(cache.placeholders(), 0, "nothing was pending");
            let mut cache = LineCache::default();
            cache.layout_big(ui, text, 300.0, &Marked, 0..0, &view);
            cache.refocus_with(ui, &view, Some(&Marked));
            assert_eq!(cache.placeholders(), 0);
            cache.restyle();
            assert!(
                cache.placeholders() > 0,
                "pending paragraphs are styled anew"
            );
        });
    }

    #[test]
    #[ignore = "perf measurement"]
    fn open_5mb_breakdown() {
        run(|ui| {
            let mut text = doc(4000);
            while text.len() < 5 << 20 {
                text.push_str(&doc(4000));
            }
            let view = View {
                y: 0.0,
                h: 800.0,
                carets: [None; 2],
                target: None,
            };
            for _ in 0..5 {
                let mut cache = LineCache::default();
                cache.layout_big(ui, "warm\n", 600.0, &Plain, 0..0, &view);
                let t = std::time::Instant::now();
                let n = units(&text, Some(CHUNK_CHARS), true).count();
                let t_units = t.elapsed();
                let t = std::time::Instant::now();
                let mut k = 0usize;
                for (a, b) in units(&text, Some(CHUNK_CHARS), true) {
                    k += cache.holder(&text[a..b], 600.0).rows.len();
                }
                let t_holders = t.elapsed();
                let mut cache = LineCache::default();
                let t = std::time::Instant::now();
                cache.layout_big(ui, &text, 600.0, &Plain, 0..0, &view);
                eprintln!(
                    "units {n}: split {t_units:?}, holders {t_holders:?} ({k}), layout_big total {:?}",
                    t.elapsed()
                );
            }
        });
    }

    #[test]
    fn prefetch_lays_out_a_window_around_the_view_and_then_has_nothing_left() {
        run(|ui| {
            let text = doc(4000);
            let mut cache = LineCache::default();
            let view = View {
                y: 5000.0,
                h: 400.0,
                carets: [None; 2],
                target: None,
            };
            cache.layout_big(ui, &text, 300.0, &Plain, 0..0, &view);
            let p0 = cache.placeholders();
            assert!(p0 > 3000, "{p0}");
            let mut rounds = 0;
            loop {
                let (_, more) =
                    cache.prefetch(ui, &view, Some(&Plain), 3.0, Duration::from_secs(5));
                rounds += 1;
                if !more || rounds > 20 {
                    break;
                }
            }
            let p1 = cache.placeholders();
            assert!(
                p1 < p0 && p1 > 3000,
                "window laid out, the rest still estimated: {p0} -> {p1}"
            );
            assert_eq!(cache.prefetch_pending(&view, 3.0), 0);
            let (n, more) = cache.prefetch(ui, &view, Some(&Plain), 3.0, Duration::from_secs(5));
            assert!(n.is_none() && !more, "nothing left to do");
        });
    }

    fn doc(n: usize) -> String {
        let mut t = String::new();
        for i in 0..n {
            match i % 4 {
                0 => t.push_str(&format!("## Heading {i}\n")),
                1 => t.push_str(&format!("A long paragraph number {i} that has to wrap around the width of the editor a few times, with words.\n")),
                2 => t.push('\n'),
                _ => t.push_str(&format!("- item {i}\n")),
            }
        }
        t
    }

    #[test]
    fn no_wrap_placeholders_have_exact_height() {
        run(|ui| {
            let text = doc(400);
            let mut cache = LineCache::default();
            cache.layout_big(
                ui,
                &text,
                f32::INFINITY,
                &Plain,
                0..0,
                &View {
                    y: 0.0,
                    h: 100.0,
                    carets: [None; 2],
                    target: None,
                },
            );
            let mut exact = LineCache::default();
            exact.layout_big(ui, &text, f32::INFINITY, &Plain, 0..0, &View::all());
            assert!(cache.placeholders() > 100);
            assert_eq!(exact.placeholders(), 0);
            assert!(
                (cache.content_height() - exact.content_height()).abs() < 1.0,
                "{} vs {}",
                cache.content_height(),
                exact.content_height()
            );
        });
    }

    #[test]
    fn refocus_lays_out_the_new_view() {
        run(|ui| {
            let text = doc(2000);
            let mut cache = LineCache::default();
            let top = View {
                y: 0.0,
                h: 300.0,
                carets: [None; 2],
                target: None,
            };
            cache.layout_big(ui, &text, 120.0, &Plain, 0..0, &top);
            let p0 = cache.placeholders();
            assert!(
                cache.refocus_with(ui, &top, Some(&Plain)).is_none(),
                "nothing to do at the same view"
            );
            let far = View {
                y: cache.content_height() * 0.6,
                h: 300.0,
                carets: [None; 2],
                target: None,
            };
            assert!(cache.needs_focus(&far));
            cache
                .refocus_with(ui, &far, Some(&Plain))
                .expect("layout near the new view");
            assert!(cache.placeholders() < p0);
            assert!(!cache.needs_focus(&far));
            let mut exact = LineCache::default();
            exact.layout_big(ui, &text, 120.0, &Plain, 0..0, &View::all());
            for i in cache.visible(&far) {
                let rows = |c: &LineCache| {
                    c.paragraph(i).map(|(_, g)| {
                        g.rows
                            .iter()
                            .map(|r| r.row.glyphs.len())
                            .collect::<Vec<_>>()
                    })
                };
                assert_eq!(rows(&cache), rows(&exact), "unit {i}");
            }
        });
    }

    #[test]
    fn carets_and_targets_are_exact() {
        run(|ui| {
            let text = doc(2000);
            let mut cache = LineCache::default();
            let end = text.len();
            let v = View {
                y: 0.0,
                h: 200.0,
                carets: [Some(end), Some(end)],
                target: None,
            };
            cache.layout_big(ui, &text, 120.0, &Plain, 0..0, &v);
            assert!(
                !cache.needs_focus(&v),
                "the paragraphs at the caret are exact"
            );
            let mid = text.len() / 2;
            let v2 = View {
                y: 0.0,
                h: 200.0,
                carets: [None; 2],
                target: Some(mid),
            };
            assert!(cache.needs_focus(&v2));
            cache
                .refocus_with(ui, &v2, Some(&Plain))
                .expect("target laid out");
            assert!(!cache.needs_focus(&v2));
        });
    }

    #[test]
    fn rewrap_keeps_the_anchor() {
        run(|ui| {
            let text = doc(2000);
            let mut cache = LineCache::default();
            cache.layout_big(ui, &text, 300.0, &Plain, 0..0, &View::all());
            let y = cache.content_height() * 0.5;
            let l = cache.layout_big(
                ui,
                &text,
                200.0,
                &Plain,
                0..0,
                &View {
                    y,
                    h: 300.0,
                    carets: [None; 2],
                    target: None,
                },
            );
            assert!(l.shift > 0.0, "shift {}", l.shift);
        });
    }

    #[test]
    fn rewrap_settles_to_the_new_width_when_idle() {
        run(|ui| {
            let text = doc(4000);
            let view = View {
                y: 20_000.0,
                h: 400.0,
                carets: [None; 2],
                target: None,
            };
            let mut cache = LineCache::default();
            cache.layout_big(ui, &text, 300.0, &Plain, 0..0, &View::all());
            assert_eq!(cache.placeholders(), 0);
            cache.layout_big(ui, &text, 200.0, &Plain, 0..0, &view);
            assert!(
                !cache.needs_focus(&view),
                "the view is exact at the new width"
            );
            assert!(
                cache.placeholders() > 3000,
                "the rest waits for idle work: {}",
                cache.placeholders()
            );
            let rows = |c: &LineCache, i: usize| c.paragraph(i).map(|(_, g)| g.rows.len());
            let mut exact = LineCache::default();
            exact.layout_big(ui, &text, 200.0, &Plain, 0..0, &View::all());
            let mut est = LineCache::default();
            est.layout_big(ui, &text, 200.0, &Plain, 0..0, &View { y: -1e9, ..view });
            let off_width = |c: &LineCache| {
                (0..c.len())
                    .filter(|&i| rows(c, i) != rows(&exact, i) && rows(c, i) != rows(&est, i))
                    .count()
            };
            assert!(
                off_width(&cache) > 100,
                "units of the old width are left before the idle work"
            );
            for _ in 0..200 {
                if !cache
                    .prefetch(ui, &view, Some(&Plain), 3.0, Duration::from_secs(5))
                    .1
                {
                    break;
                }
            }
            assert_eq!(
                off_width(&cache),
                0,
                "every unit is laid out or estimated at the new width"
            );
            assert_eq!(cache.unit_stats().overlapping, 0);
        });
    }

    #[test]
    fn an_edit_during_the_sweep_leaves_no_stale_unit_behind() {
        run(|ui| {
            let text = doc(4000);
            let view = View {
                y: 20_000.0,
                h: 400.0,
                carets: [None; 2],
                target: None,
            };
            let mut cache = LineCache::default();
            cache.layout_big(ui, &text, 300.0, &Plain, 0..0, &View::all());
            cache.layout_big(ui, &text, 200.0, &Plain, 0..0, &view);
            let sweep = |c: &LineCache| c.prog.as_ref().map_or(0, |p| p.sweep);
            for _ in 0..200 {
                if sweep(&cache) > 2000 {
                    break;
                }
                cache.prefetch(ui, &view, Some(&Plain), 3.0, Duration::ZERO);
            }
            assert!(sweep(&cache) > 2000, "the sweep is half way");
            let cut = text.find("## Heading 400\n").expect("heading");
            let to = text.find("## Heading 800\n").expect("heading");
            let edited = format!("{}{}", &text[..cut], &text[to..]);
            cache.set_edit_hint(cut, text.len() - to);
            cache.layout_big(ui, &edited, 200.0, &Plain, 0..0, &view);
            for _ in 0..200 {
                if !cache
                    .prefetch(ui, &view, Some(&Plain), 3.0, Duration::from_secs(5))
                    .1
                {
                    break;
                }
            }
            let stale = cache
                .prog
                .as_ref()
                .map_or(0, |p| p.paras.iter().filter(|q| q.stale).count());
            assert_eq!(stale, 0, "every unit was estimated at the new width");
        });
    }

    #[test]
    fn a_composed_unit_takes_its_height_in_the_unit_tops() {
        run(|ui| {
            let text = "first\nsecond\nthird\n";
            let mut cache = LineCache::default();
            cache.layout_big(ui, text, 60.0, &Plain, 0..0, &View::all());
            let top = |c: &LineCache| c.ys()[2];
            let before = top(&cache);
            let (i, g) = cache
                .compose(ui, &Plain, 9, &[("a long preedit that wraps", 1.0)])
                .expect("composed");
            assert_eq!(i, 1);
            assert!(g.rows.len() > 1, "the preedit wraps");
            assert!(top(&cache) > before, "the next unit moves down");
            assert!(g.job.text.starts_with("sec") && g.job.text.ends_with("ond"));
            cache.forget(1, &g);
            cache.prefetch(ui, &View::all(), Some(&Plain), 3.0, Duration::from_secs(5));
            assert_eq!(top(&cache), before, "the unit is laid out again without it");
        });
    }

    #[test]
    fn unwrap_widens_the_range_to_a_far_long_line() {
        run(|ui| {
            let text = format!("{}{}\n", doc(2000), "w".repeat(3000));
            let mut cache = LineCache::default();
            cache.layout_big(ui, &text, 300.0, &Plain, 0..0, &View::all());
            let top = View {
                y: 0.0,
                h: 400.0,
                carets: [None; 2],
                target: None,
            };
            cache.layout_big(ui, &text, f32::INFINITY, &Plain, 0..0, &top);
            assert!(
                cache.widest() < 3000.0 * 5.0,
                "the far line still has its wrapped galley: {}",
                cache.widest()
            );
            for _ in 0..200 {
                if !cache
                    .prefetch(ui, &top, Some(&Plain), 3.0, Duration::from_secs(5))
                    .1
                {
                    break;
                }
            }
            assert!(!cache.stale_pending());
            assert!(cache.widest() > 3000.0 * 5.0, "widest {}", cache.widest());
        });
    }

    #[test]
    fn far_paragraphs_are_demoted_when_idle() {
        run(|ui| {
            let text = doc(8000);
            let mut cache = LineCache::default();
            let view_at = |y: f32| View {
                y,
                h: 400.0,
                carets: [None; 2],
                target: None,
            };
            cache.layout_big(ui, &text, 300.0, &Plain, 0..0, &view_at(0.0));
            let total_h = cache.content_height();
            let paras = cache.len();
            for k in 0..=20 {
                let view = view_at(total_h * k as f32 / 20.0);
                cache.refocus_with(ui, &view, Some(&Plain));
                for _ in 0..40 {
                    if !cache
                        .prefetch(ui, &view, Some(&Plain), 3.0, Duration::from_secs(5))
                        .1
                    {
                        break;
                    }
                }
            }
            let real = paras - cache.placeholders();
            assert!(
                real < paras / 4,
                "only the part around the last view stays laid out: {real} of {paras}"
            );
            let end = View {
                carets: [Some(0), None],
                ..view_at(total_h)
            };
            cache.refocus_with(ui, &end, Some(&Plain));
            for _ in 0..40 {
                if !cache
                    .prefetch(ui, &end, Some(&Plain), 3.0, Duration::from_secs(5))
                    .1
                {
                    break;
                }
            }
            assert!(!cache.needs_focus(&end), "the caret paragraphs stay exact");
            let view = view_at(0.0);
            assert!(
                cache.needs_focus(&view),
                "the top was demoted while the view was at the end"
            );
            cache
                .refocus_with(ui, &view, Some(&Plain))
                .expect("laid out again");
            assert!(!cache.needs_focus(&view));
            assert_eq!(cache.unit_stats().overlapping, 0);
        });
    }

    #[test]
    fn units_and_chunked_long_lines() {
        run(|ui| {
            let long = "0123456789abcdef".repeat(3000);
            let text = format!("{}LONG:{}\ntail line\n", doc(300), long);
            let lines = text.matches('\n').count();
            let chunks = 48_000 / CHUNK_CHARS + 1;
            let mut cache = LineCache::default();
            let top = View {
                y: 0.0,
                h: 400.0,
                carets: [None; 2],
                target: None,
            };
            cache.layout_big(ui, &text, 300.0, &Plain, 0..0, &top);
            assert_eq!(
                cache.len(),
                lines - 1 + chunks,
                "the long line is {chunks} chunks"
            );
            let mut at = 0;
            for i in 0..cache.len() {
                let r = cache.range(i).expect("range");
                assert_eq!(r.start, at, "unit {i}");
                assert!(
                    text[r.clone()].chars().count() <= CHUNK_CHARS,
                    "unit {i} has {} chars",
                    text[r].chars().count()
                );
                assert!(cache.paragraph(i).is_some());
                at = r.end + usize::from(text.as_bytes().get(r.end) == Some(&b'\n'));
            }
            assert_eq!(at, text.len());
            let real_top = top_range_real(&cache, 0..8);
            assert!(real_top == 8, "the first screen is exact: {real_top}");
            assert!(
                cache.placeholders() > lines - 20,
                "the rest is estimated: {}",
                cache.placeholders()
            );
            let ys = cache.ys();
            assert_eq!(ys.len(), cache.len());
            for i in [
                0usize,
                5,
                lines - 2,
                lines - 1,
                lines,
                lines + chunks / 2,
                cache.len() - 1,
            ] {
                let (y, _) = cache.paragraph(i).unwrap();
                assert_eq!(ys[i], y);
                assert_eq!(cache.paragraph_at_y(y), Some(i), "unit {i}");
                assert_eq!(cache.paragraph_at_y(y + 1.0), Some(i), "unit {i}");
            }
            assert_eq!(cache.paragraph_at_y(-5.0), Some(0));
            assert_eq!(cache.paragraph_at_y(f32::MAX), Some(cache.len() - 1));
            assert_eq!(cache.paragraph(cache.len()), None);
            let (y_last, g_last) = cache.paragraph(cache.len() - 1).unwrap();
            assert!(!g_last.rows.is_empty() && y_last > 0.0);
            let end = View {
                y: 1e9,
                h: 400.0,
                carets: [None; 2],
                target: None,
            };
            let mut c2 = LineCache::default();
            c2.layout_big(ui, &text, 300.0, &Plain, 0..0, &end);
            c2.refocus_with(ui, &end, Some(&Plain));
            let h_exact: f32 = {
                let mut c3 = LineCache::default();
                c3.layout_big(ui, &text, 300.0, &Plain, 0..0, &View::all());
                c3.content_height()
            };
            assert!(
                (c2.content_height() - h_exact).abs() < 2000.0,
                "estimates near the exact height: {} vs {h_exact}",
                c2.content_height()
            );
            let v = cache.visible(&top);
            assert_eq!(v.start, 0);
            let (y_after, _) = cache.paragraph(v.end).expect("a unit after the viewport");
            assert!(
                y_after >= top.h,
                "the units after `visible` start below the viewport: {y_after}"
            );
            assert!(cache.visible(&View::all()).end == cache.len());
        });
    }

    #[test]
    fn lines_of_units_skip_chunk_continuations() {
        fn check(c: &LineCache, text: &str) {
            let n = c.len();
            let mut line = 0usize;
            let mut firsts = Vec::new();
            for i in 0..n {
                let r = c.range(i).unwrap();
                if i > 0 && c.range(i - 1).unwrap().end != r.start {
                    line += 1;
                }
                if i == 0 || c.range(i - 1).unwrap().end != r.start {
                    firsts.push(i);
                }
                assert_eq!(c.line_of_unit(i), line, "unit {i} of {} bytes", text.len());
            }
            let src = c.line_source();
            let ys = c.ys();
            assert_eq!(src.lines(), firsts.len());
            assert_eq!(
                src.lines(),
                text.matches('\n').count() + usize::from(!text.ends_with('\n')),
                "the source's line count"
            );
            for (l, &u) in firsts.iter().enumerate() {
                assert_eq!(src.y_of_line(l), ys[u], "line {l}");
                assert_eq!(src.line_at_y(ys[u] + 0.5), l + 1, "line_at_y at line {l}");
            }
            assert_eq!(src.line_at_y(-1.0), 0);
            assert_eq!(src.y_of_line(firsts.len() + 5), ys[*firsts.last().unwrap()]);
        }
        let long = "w".repeat(CHUNK_CHARS * 2 + 500);
        let base = format!("one\ntwo\n{long}\nfour\nfive\n");
        let edits: [(usize, usize, &str); 6] = [
            (0, 0, "zero\n"),
            (base.len() / 2, 0, "x"),
            (base.find("\nfour").unwrap(), 1, ""),
            (base.find("two").unwrap(), 0, "a\nb\n"),
            (base.find("\nfour").unwrap() - 3, 0, "\n"),
            (base.len() - 1, 0, &long),
        ];
        run(|ui| {
            let top = View {
                y: 0.0,
                h: 300.0,
                carets: [None; 2],
                target: None,
            };
            let mut c = LineCache::default();
            c.layout_big(ui, &base, 300.0, &Plain, 0..0, &top);
            check(&c, &base);
            assert_eq!(
                c.line_source().lines(),
                5,
                "one, two, the long line, four, five (the final break belongs to the last unit)"
            );
            for (at, del, ins) in edits {
                let mut text = base.clone();
                text.replace_range(at..at + del, ins);
                let mut c = LineCache::default();
                c.layout_big(ui, &base, 300.0, &Plain, 0..0, &top);
                c.layout_big(ui, &text, 300.0, &Plain, 0..0, &top);
                check(&c, &text);
            }
        });
    }

    #[test]
    fn row_units_are_cached_until_units_or_folds_change() {
        let long = "w".repeat(CHUNK_CHARS * 2 + 500);
        let base = format!("one\ntwo\n{long}\nfour\nfive\n");
        run(|ui| {
            let top = View {
                y: 0.0,
                h: 300.0,
                carets: [None; 2],
                target: None,
            };
            let fresh = |ui: &egui::Ui, text: &str, hidden: &[Range<usize>]| {
                let mut c = LineCache::default();
                c.set_hidden(hidden.into());
                c.layout_big(ui, text, 300.0, &Plain, 0..0, &top);
                c.row_units().map(|r| r.0.to_vec())
            };
            let mut c = LineCache::default();
            c.layout_big(ui, &base, 300.0, &Plain, 0..0, &top);
            let a = c.row_units().expect("continuations");
            let b = c.row_units().expect("continuations");
            assert!(Arc::ptr_eq(&a.0, &b.0), "a second frame reuses the rows");
            let mut text = base.clone();
            for (at, ins) in [(1, "x"), (0, "zero\n"), (base.len() / 2, "y\n")] {
                text.insert_str(at, ins);
                c.layout_big(ui, &text, 300.0, &Plain, 0..0, &top);
                assert_eq!(c.row_units().map(|r| r.0.to_vec()), fresh(ui, &text, &[]));
            }
            let fold: Vec<Range<usize>> =
                std::iter::once(0..text.find("two").unwrap() + 4).collect();
            c.set_hidden(fold.as_slice().into());
            c.refold(&top);
            assert_eq!(c.row_units().map(|r| r.0.to_vec()), fresh(ui, &text, &fold));
        });
    }

    #[test]
    fn content_height_ends_at_the_last_row() {
        run(|ui| {
            let row = ui
                .fonts_mut(|f| {
                    f.layout_job(LayoutJob::single_section("x".into(), Plain.base_format()))
                })
                .rect
                .height();
            for (text, rows) in [
                ("x", 1),
                ("x\n", 2),
                ("x\ny", 2),
                ("x\ny\n", 3),
                ("x\n\ny", 3),
                ("x\n\n", 3),
            ] {
                let mut c = LineCache::default();
                c.layout_big(ui, text, 300.0, &Plain, 0..0, &View::all());
                assert_eq!(
                    c.len(),
                    text.matches('\n').count()
                        + usize::from(!text.ends_with('\n') || text.is_empty()),
                    "{text:?}"
                );
                assert!(
                    (c.content_height() - row * rows as f32).abs() < 0.01,
                    "{text:?}: {} vs {} x {row}",
                    c.content_height(),
                    rows
                );
            }
        });
    }

    #[test]
    fn units_match_the_paragraph_split() {
        fn old_paragraphs(text: &str) -> Vec<(usize, usize)> {
            let mut out = Vec::new();
            let mut start = 0;
            while start < text.len() {
                let mut end = text[start..].find('\n').map_or(text.len(), |i| start + i);
                if end == text.len() - 1 && text.ends_with('\n') {
                    end += 1;
                }
                out.push((start, end));
                start = end + 1;
            }
            out
        }
        fn old_range(slice: &str) -> Vec<(usize, usize)> {
            let mut out = Vec::new();
            let mut a = 0;
            loop {
                match slice[a..].find('\n') {
                    Some(i) => {
                        out.push((a, a + i));
                        a += i + 1;
                    }
                    None => {
                        out.push((a, slice.len()));
                        return out;
                    }
                }
            }
        }
        for base in [
            "",
            "a",
            "\n",
            "a\n",
            "a\n\n",
            "\n\nx",
            "a\nb\n",
            "x\n\n\n",
            "é字\n😀\n",
            "\n\n",
        ] {
            for _ in 0..6 {
                assert_eq!(
                    units(base, None, true).collect::<Vec<_>>(),
                    old_paragraphs(base),
                    "{base:?}"
                );
                assert_eq!(
                    units(base, None, false).collect::<Vec<_>>(),
                    old_range(base),
                    "{base:?}"
                );
                assert_eq!(
                    units(base, Some(CHUNK_CHARS), false).collect::<Vec<_>>(),
                    old_range(base),
                    "{base:?}"
                );
                assert_eq!(
                    units(base, Some(CHUNK_CHARS), true).collect::<Vec<_>>(),
                    old_paragraphs(base),
                    "{base:?}"
                );
            }
        }
        let text = format!("start {} mid {} end", "é".repeat(9001), "字".repeat(4003));
        let all: Vec<_> = units(&text, Some(CHUNK_CHARS), true).collect();
        let mut at = 0;
        for (a, b) in &all {
            assert_eq!(*a, at);
            assert!(text.is_char_boundary(*b) && b - a <= CHUNK_CHARS && *b > *a);
            at = *b;
        }
        assert_eq!(at, text.len());
        assert_eq!(all.len(), 2, "30 KB in two units");
    }

    fn top_range_real(cache: &LineCache, r: std::ops::Range<usize>) -> usize {
        r.filter(|&i| !cache.paragraph(i).unwrap().1.rows.is_empty())
            .count()
    }

    #[test]
    fn deletions_keep_rows_in_order() {
        run(|ui| {
            let mut seed = 12345u64;
            let mut rnd = |n: usize| {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                ((seed >> 33) as usize) % n.max(1)
            };
            for wrap in [300.0, f32::INFINITY] {
                let mut text = doc(3000);
                let mut cache = LineCache::default();
                let mut view = View {
                    y: 0.0,
                    h: 400.0,
                    carets: [None; 2],
                    target: None,
                };
                cache.layout_big(ui, &text, wrap, &Plain, 0..0, &view);
                for step in 0..300 {
                    let at = (0..=rnd(text.len()))
                        .rev()
                        .find(|&i| text.is_char_boundary(i))
                        .unwrap_or(0);
                    let len = if step % 3 == 0 { 1 } else { rnd(600) };
                    let end = (at + len).min(text.len());
                    let end = (end..=text.len())
                        .find(|&i| text.is_char_boundary(i))
                        .unwrap_or(text.len());
                    text.replace_range(at..end, "");
                    view.y = rnd(20_000) as f32;
                    view.carets = [Some(at.min(text.len())), None];
                    cache.layout_big(ui, &text, wrap, &Plain, 0..0, &view);
                    if step % 2 == 0 {
                        cache.refocus_with(ui, &view, Some(&Plain));
                    }
                    let s = cache.unit_stats();
                    assert_eq!(
                        s.overlapping, 0,
                        "wrap {wrap} step {step}: units overlap after deleting {at}..{end}"
                    );
                    assert!(
                        cache.ys().windows(2).all(|w| w[1] >= w[0]),
                        "wrap {wrap} step {step}: unit tops in order"
                    );
                }
            }
        });
    }
}
