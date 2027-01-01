use super::{Hl, LINE_START, LineState, ListCtx, State, Tok, diff_texts};
use memchr::memmem::Finder;
use std::cell::Cell;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Region {
    a: usize,
    b: usize,
    st: State,
    tbl: bool,
}

impl Region {
    fn tbl_after(&self) -> bool {
        match self.st {
            State::HtmlComment | State::PercentComment => false,
            _ => self.tbl,
        }
    }
}

#[derive(Default)]
pub struct WindowHighlighter {
    len: usize,
    fm_end: Option<usize>,
    fm_open: bool,
    regions: Vec<Region>,
    built: bool,
    asked: Cell<Option<(usize, bool)>>,
}

fn line_bounds(b: &[u8], ls: usize) -> (usize, usize) {
    let n = b.len();
    let nl = memchr::memchr(b'\n', &b[ls..]).map(|p| ls + p);
    let end = nl.map_or(n, |p| p + 1);
    let mut le = nl.unwrap_or(n);
    if le > ls && b[le - 1] == b'\r' {
        le -= 1;
    }
    (le, end)
}

fn prev_line_start(b: &[u8], ls: usize) -> usize {
    memchr::memrchr(b'\n', &b[..ls - 1]).map_or(0, |p| p + 1)
}

fn line_start_of(b: &[u8], at: usize) -> usize {
    memchr::memrchr(b'\n', &b[..at.min(b.len())]).map_or(0, |p| p + 1)
}

fn resets_table(b: &[u8], ls: usize, le: usize) -> bool {
    let mut j = ls;
    while j < le && matches!(b[j], b' ' | b'\t') {
        j += 1;
    }
    if j >= le {
        return true;
    }
    if memchr::memchr(b'|', &b[j..le]).is_some() {
        return false;
    }
    !(b[j] == b'=' && le - j >= 3 && b[j..le].iter().all(|&c| matches!(c, b'=' | b' ' | b'\t')))
}

fn step(h: &mut Hl, ls: usize, st: LineState) -> (usize, LineState) {
    let (le, end) = line_bounds(h.b, ls);
    h.out.clear();
    h.pos = ls;
    h.state = st.state;
    h.in_table = st.in_table;
    h.list = st.list;
    h.line_end = le;
    h.line(ls, le, end);
    (
        end,
        LineState {
            state: h.state,
            in_table: h.in_table,
            list: h.list,
        },
    )
}

fn table_at(h: &Hl, from: usize, to: usize, init: bool) -> bool {
    let b = h.b;
    let mut e = to;
    while e > from {
        let ls = if e - 1 > from {
            prev_line_start(b, e).max(from)
        } else {
            from
        };
        let (le, _) = line_bounds(b, ls);
        if resets_table(b, ls, le) {
            return false;
        }
        let first = b[h.skip_ws(ls, le)];
        if first == b'|' || (matches!(first, b'-' | b':') && h.is_delim_row(ls, le)) {
            return true;
        }
        e = ls;
    }
    init
}

pub(super) const CANDIDATE_WINDOW: usize = 64 * 1024;

struct Candidates<'a> {
    b: &'a [u8],
    finders: [Finder<'static>; 5],
    next: [usize; 5],
    reach: [usize; 5],
    window: usize,
}

impl<'a> Candidates<'a> {
    fn new(b: &'a [u8], window: usize) -> Self {
        let f = |p: &'static [u8]| Finder::new(p);
        Candidates {
            b,
            finders: [f(b"```"), f(b"~~~"), f(b"$$"), f(b"<"), f(b"%%")],
            next: [0; 5],
            reach: [0; 5],
            window,
        }
    }

    fn line_from(&mut self, pos: usize) -> Option<usize> {
        let n = self.b.len();
        let (mut best, mut reach) = (usize::MAX, usize::MAX);
        for i in 0..5 {
            if self.next[i] < pos
                || (self.next[i] == usize::MAX && self.reach[i] <= pos && self.reach[i] < n)
            {
                let end = pos.saturating_add(self.window).min(n);
                match self.finders[i].find(&self.b[pos..end]) {
                    Some(p) => self.next[i] = pos + p,
                    None => (self.next[i], self.reach[i]) = (usize::MAX, end),
                }
            }
            best = best.min(self.next[i]);
            if self.next[i] == usize::MAX {
                reach = reach.min(self.reach[i]);
            }
        }
        if best < reach {
            return Some(line_start_of(self.b, best).max(pos));
        }
        if reach < n {
            return Some(line_start_of(self.b, reach).max(pos));
        }
        (best != usize::MAX).then(|| line_start_of(self.b, best).max(pos))
    }
}

struct Sync<'r> {
    new_end: usize,
    delta: isize,
    old: &'r [Region],
    old_text: &'r [u8],
}

impl Sync<'_> {
    fn old_region_idx(&self, old_pos: usize) -> Option<usize> {
        let i = self.old.partition_point(|r| r.b < old_pos);
        self.old.get(i).filter(|r| r.a <= old_pos).map(|_| i)
    }

    fn old_region_at(&self, old_pos: usize) -> Option<&Region> {
        self.old_region_idx(old_pos).map(|i| &self.old[i])
    }

    fn first_line(&self, b: &[u8]) -> usize {
        let old_end = (self.new_end as isize - self.delta) as usize;
        let starts_line = |t: &[u8], at: usize| at == 0 || t.get(at - 1) == Some(&b'\n');
        if starts_line(b, self.new_end) && starts_line(self.old_text, old_end) {
            self.new_end
        } else {
            line_bounds(b, self.new_end.min(b.len())).1
        }
    }

    fn rejoin(&self, b: &[u8], pos: usize, open: (usize, State, bool)) -> Option<(usize, Region)> {
        if pos < self.first_line(b) || pos >= b.len() {
            return None;
        }
        let i = self.old_region_idx((pos as isize - self.delta) as usize)?;
        let r = self.old[i];
        (r.st == open.1 && r.tbl == open.2).then(|| {
            (
                i,
                Region {
                    a: open.0,
                    b: (r.b as isize + self.delta) as usize,
                    st: open.1,
                    tbl: open.2,
                },
            )
        })
    }

    fn find(&self, b: &[u8], from: usize, upto: usize) -> Option<usize> {
        let mut l = self.first_line(b).max(from);
        while l <= upto && l < b.len() {
            let old_pos = (l as isize - self.delta) as usize;
            if let Some(r) = self.old_region_at(old_pos) {
                let close = (r.b as isize + self.delta) as usize;
                l = line_bounds(b, close.min(b.len() - 1)).1;
                continue;
            }
            let (le, end) = line_bounds(b, l);
            if resets_table(b, l, le) {
                return Some(l);
            }
            l = end;
        }
        None
    }
}

struct Scanned {
    regions: Vec<Region>,
    stop: usize,
    synced: bool,
    seam: Option<usize>,
}

fn scan(
    h: &mut Hl,
    from: usize,
    init: LineState,
    mut open: Option<(usize, State, bool)>,
    sync: Option<&Sync>,
    window: usize,
) -> Scanned {
    let b = h.b;
    let n = b.len();
    let mut regions = Vec::new();
    let mut cand = Candidates::new(b, window);
    let (mut pos, mut st) = (from, init);
    let mut last_ls = from;
    while pos < n {
        if let Some((i, r)) = open.zip(sync).and_then(|(o, sy)| sy.rejoin(b, pos, o)) {
            regions.push(r);
            return Scanned {
                regions,
                stop: pos,
                synced: true,
                seam: Some(i),
            };
        }
        if st.state == State::Normal {
            let cs = cand.line_from(pos);
            if let Some(l) = sync.and_then(|sy| sy.find(b, pos, cs.unwrap_or(n))) {
                return Scanned {
                    regions,
                    stop: line_bounds(b, l).1,
                    synced: true,
                    seam: None,
                };
            }
            let Some(cs) = cs else { break };
            st.in_table = table_at(h, pos, cs, st.in_table);
            pos = cs;
        }
        last_ls = pos;
        let was = st.state;
        let (end, next) = step(h, pos, st);
        if was != next.state {
            if was != State::Normal
                && let Some((a, _, tbl)) = open.take()
            {
                regions.push(Region {
                    a,
                    b: pos,
                    st: was,
                    tbl,
                });
            }
            if next.state != State::Normal {
                open = Some((end, next.state, next.in_table));
            }
        }
        st = next;
        pos = end;
    }
    if let Some((a, s, tbl)) = open.take()
        && a < n
    {
        regions.push(Region {
            a,
            b: last_ls,
            st: s,
            tbl,
        });
    }
    Scanned {
        regions,
        stop: n,
        synced: false,
        seam: None,
    }
}

impl WindowHighlighter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn math_block(&self, text: &str, ls: usize) -> Option<Range<usize>> {
        let b = text.as_bytes();
        let i = self.regions.partition_point(|r| r.b < ls);
        let r = self.regions.get(i).filter(|r| r.st == State::Math)?;
        if r.a > ls && line_bounds(b, ls).1 != r.a {
            return None;
        }
        Some(prev_line_start(b, r.a)..line_bounds(b, r.b.min(b.len())).1)
    }

    pub fn region_count(&self) -> usize {
        self.regions.len()
    }

    fn rebuild(&mut self, text: &str) {
        let b = text.as_bytes();
        let mut scratch = Vec::new();
        let mut h = Hl {
            s: text,
            b,
            out: &mut scratch,
            pos: 0,
            state: State::Normal,
            in_table: false,
            list: ListCtx::EMPTY,
            line_end: 0,
            col_at: (0, 0, 0),
        };
        let from = self.fm_end.unwrap_or(0);
        self.regions = scan(&mut h, from, LINE_START, None, None, usize::MAX).regions;
        self.built = true;
    }

    pub fn update(&mut self, old: Option<&str>, new: &str) -> Range<usize> {
        self.update_with(old, new, None)
    }

    pub fn update_with(
        &mut self,
        old: Option<&str>,
        new: &str,
        known: Option<(usize, usize)>,
    ) -> Range<usize> {
        self.update_inner(
            old,
            new,
            known,
            if known.is_some() {
                CANDIDATE_WINDOW
            } else {
                usize::MAX
            },
        )
    }

    #[doc(hidden)]
    pub fn update_windowed(
        &mut self,
        old: Option<&str>,
        new: &str,
        known: Option<(usize, usize)>,
        window: usize,
    ) -> Range<usize> {
        self.update_inner(old, new, known, window)
    }

    fn update_inner(
        &mut self,
        old: Option<&str>,
        new: &str,
        known: Option<(usize, usize)>,
        window: usize,
    ) -> Range<usize> {
        self.asked.set(None);
        let n = new.len();
        let old = match old.filter(|o| self.built && o.len() == self.len) {
            Some(o) => o,
            None => {
                self.built = false;
                ""
            }
        };
        let old_len = old.len();
        let (p, s) = known
            .filter(|&(p, s)| p + s <= old_len.min(n))
            .unwrap_or_else(|| diff_texts(old, new));
        if self.built && p == old_len && p == n {
            return 0..0;
        }
        let nb = new.as_bytes();
        let fm_new = {
            let new_end = n - s;
            let recompute = match self.fm_end {
                Some(e) => p <= e,
                None if self.fm_open
                    && self.built
                    && memchr::memchr(b'\n', nb).is_some_and(|nl| p > nl) =>
                {
                    let (lo, hi) = (
                        line_start_of(nb, p),
                        line_bounds(nb, line_start_of(nb, new_end)).1,
                    );
                    let r = &nb[lo..hi];
                    r.windows(3).any(|w| w == b"---" || w == b"...")
                }
                None => nb.starts_with(b"---"),
            };
            if recompute {
                let mut scratch = Vec::new();
                let h = Hl {
                    s: new,
                    b: nb,
                    out: &mut scratch,
                    pos: 0,
                    state: State::Normal,
                    in_table: false,
                    list: ListCtx::EMPTY,
                    line_end: 0,
                    col_at: (0, 0, 0),
                };
                let e = h.front_matter_end();
                self.fm_open = e.is_none() && nb.starts_with(b"---");
                e
            } else {
                self.fm_end
            }
        };
        if !self.built || fm_new != self.fm_end {
            self.len = n;
            self.fm_end = fm_new;
            self.rebuild(new);
            return 0..n;
        }
        let fm_end = fm_new.unwrap_or(0);
        let ls_p = line_start_of(nb, p);
        let mut anchor = if ls_p > 0 {
            prev_line_start(nb, ls_p)
        } else {
            0
        };
        let mut k = self.regions.partition_point(|r| r.b < anchor);
        let seed = self
            .regions
            .get(k)
            .filter(|r| r.a <= anchor && anchor >= fm_end)
            .copied();
        while let Some(r) = self.regions.get(k).filter(|r| r.a <= anchor)
            && seed.is_none()
        {
            anchor = prev_line_start(nb, r.a);
            k = self.regions.partition_point(|r| r.b < anchor);
        }
        anchor = anchor.max(fm_end);
        let delta = n as isize - old_len as isize;
        let new_end = n - s;
        let mut scratch = Vec::new();
        let mut h = Hl {
            s: new,
            b: nb,
            out: &mut scratch,
            pos: 0,
            state: State::Normal,
            in_table: false,
            list: ListCtx::EMPTY,
            line_end: 0,
            col_at: (0, 0, 0),
        };
        let init = match seed {
            Some(r) => LineState {
                state: r.st,
                in_table: r.tbl,
                ..LINE_START
            },
            None => state_in(&self.regions[..k], &mut h, fm_end, anchor, None),
        };
        let sync = Sync {
            new_end,
            delta,
            old: &self.regions,
            old_text: old.as_bytes(),
        };
        let open = seed.map(|r| (r.a, r.st, r.tbl));
        let sc = scan(&mut h, anchor, init, open, Some(&sync), window);
        let added = sc.regions.len();
        if sc.synced {
            let old_stop = (sc.stop as isize - delta) as usize;
            let t = sc
                .seam
                .map_or_else(
                    || self.regions.partition_point(|r| r.a < old_stop),
                    |j| j + 1,
                )
                .max(k);
            self.regions.splice(k..t, sc.regions);
            if delta != 0 {
                for r in &mut self.regions[k + added..] {
                    r.a = (r.a as isize + delta) as usize;
                    r.b = (r.b as isize + delta) as usize;
                }
            }
        } else {
            self.regions.truncate(k);
            self.regions.extend(sc.regions);
        }
        self.len = n;
        let inside_seed = sc.seam.is_some() && seed.is_some() && added == 1;
        let mut stop = sc.stop;
        if sc.seam.is_some() && !inside_seed {
            stop = line_bounds(nb, self.regions[k + added - 1].b).1;
        }
        for _ in 0..LIST_LOOKBACK {
            if stop >= n || inside_seed || list_anchor(&self.regions, &h, stop) {
                break;
            }
            stop = line_bounds(nb, stop).1;
        }
        anchor..stop
    }

    pub fn fence_block(&self, text: &str, ls: usize) -> Option<(Range<usize>, Range<usize>)> {
        let b = text.as_bytes();
        let r = self
            .regions
            .get(self.regions.partition_point(|r| r.b < ls))
            .filter(|r| r.a <= ls)?;
        if !matches!(r.st, State::Fence { .. }) || r.a == 0 || r.a >= b.len() {
            return None;
        }
        let opener = prev_line_start(b, r.a);
        super::fence_info(&text[opener..r.a])?;
        let mut scratch = Vec::new();
        let mut h = Hl {
            s: text,
            b,
            out: &mut scratch,
            pos: 0,
            state: State::Normal,
            in_table: false,
            list: ListCtx::EMPTY,
            line_end: 0,
            col_at: (0, 0, 0),
        };
        let closed = step(
            &mut h,
            r.b,
            LineState {
                state: r.st,
                in_table: r.tbl,
                ..LINE_START
            },
        )
        .1
        .state
            == State::Normal;
        if closed && ls == r.b {
            return None;
        }
        Some((opener..r.a, r.a..if closed { r.b } else { b.len() }))
    }

    pub fn tokens(&self, text: &str, start: usize, end: usize, out: &mut Vec<(u32, Tok)>) {
        out.clear();
        let b = text.as_bytes();
        let n = b.len();
        let mut ls = start.min(n);
        let fm_end = self.fm_end.unwrap_or(0);
        while ls < fm_end && ls <= end {
            let e = line_bounds(b, ls).1;
            out.push(((e - ls) as u32, Tok::FrontMatter));
            ls = e;
        }
        if ls >= n || ls > end {
            return;
        }
        let mut scratch = Vec::new();
        let mut h = Hl {
            s: text,
            b,
            out: &mut scratch,
            pos: 0,
            state: State::Normal,
            in_table: false,
            list: ListCtx::EMPTY,
            line_end: 0,
            col_at: (0, 0, 0),
        };
        let list = list_at(&self.regions, &mut h, fm_end, ls);
        let mut st = LineState {
            list,
            ..state_in(&self.regions, &mut h, fm_end, ls, self.asked.get())
        };
        if st.state == State::Normal {
            self.asked.set(Some((ls, st.in_table)));
        }
        while ls < n && ls <= end {
            let (e, next) = step(&mut h, ls, st);
            h.emit(e, Tok::Text);
            for sp in h.out.iter() {
                out.push(((sp.range.end - sp.range.start) as u32, sp.tok));
            }
            st = next;
            ls = e;
        }
    }
}

fn inside(regions: &[Region], l: usize) -> bool {
    let i = regions.partition_point(|r| r.b < l);
    regions.get(i).is_some_and(|r| r.a <= l)
}

const LIST_LOOKBACK: usize = 256;

fn list_anchor(regions: &[Region], h: &Hl, a: usize) -> bool {
    let b = h.b;
    a < b.len() && !inside(regions, a) && !matches!(b[a], b' ' | b'\t' | b'\r' | b'\n' | b'>')
}

fn list_at(regions: &[Region], h: &mut Hl, fm_end: usize, ls: usize) -> ListCtx {
    let b = h.b;
    if list_anchor(regions, h, ls) {
        return ListCtx::EMPTY;
    }
    let mut a = ls;
    for _ in 0..LIST_LOOKBACK {
        if a <= fm_end {
            break;
        }
        a = prev_line_start(b, a).max(fm_end);
        if list_anchor(regions, h, a) {
            break;
        }
    }
    let mut st = LINE_START;
    while a < ls {
        if inside(regions, a) {
            a = line_bounds(b, a).1;
        } else {
            (a, st) = step(
                h,
                a,
                LineState {
                    state: State::Normal,
                    in_table: false,
                    ..st
                },
            );
        }
    }
    st.list
}

fn state_in(
    regions: &[Region],
    h: &mut Hl,
    fm_end: usize,
    ls: usize,
    asked: Option<(usize, bool)>,
) -> LineState {
    let i = regions.partition_point(|r| r.b < ls);
    if let Some(r) = regions.get(i).filter(|r| r.a <= ls) {
        return LineState {
            state: r.st,
            in_table: r.tbl,
            ..LINE_START
        };
    }
    let (lo, init) = match i.checked_sub(1).map(|j| &regions[j]) {
        Some(r) => (line_bounds(h.b, r.b).1.max(fm_end), r.tbl_after()),
        None => (fm_end, false),
    };
    let (lo, init) = asked
        .filter(|a| (lo..=ls).contains(&a.0))
        .unwrap_or((lo, init));
    if ls <= lo {
        return LineState {
            state: State::Normal,
            in_table: init,
            ..LINE_START
        };
    }
    LineState {
        state: State::Normal,
        in_table: table_at(h, lo, ls, init),
        ..LINE_START
    }
}
