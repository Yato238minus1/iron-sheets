use smallvec::SmallVec;
use std::cmp::Ordering;
use std::collections::BinaryHeap;
use unicode_normalization::char::{decompose_canonical, is_combining_mark};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuzzyMatch {
    pub score: i32,
    pub positions: SmallVec<[u32; 16]>,
}

const NEG: i32 = i32::MIN / 2;
const MATCH: i32 = 16;
const CONSEC: i32 = 6;
const GAP_START: i32 = 3;
const GAP_EXT: i32 = 1;
const MAX_CHARS: usize = 512;

const TABLE_END: u32 = 0x590;

fn fold_slow(c: char) -> char {
    let mut l = c.to_lowercase();
    let c = match (l.next(), l.next()) {
        (Some(x), None) => x,
        _ => c,
    };
    if !('\u{c0}'..'\u{590}').contains(&c) {
        return c;
    }
    let (mut base, mut marks_only) = (None, true);
    decompose_canonical(c, |d| match base {
        None => base = Some(d),
        Some(_) => marks_only &= is_combining_mark(d),
    });
    match base {
        Some(b) if marks_only && b.is_alphabetic() => {
            let mut l = b.to_lowercase();
            match (l.next(), l.next()) {
                (Some(x), None) => x,
                _ => b,
            }
        }
        _ => c,
    }
}

fn fold_table() -> &'static [char] {
    static TABLE: std::sync::OnceLock<Vec<char>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        (0..TABLE_END)
            .map(|u| char::from_u32(u).map_or('\0', fold_slow))
            .collect()
    })
}

#[inline]
pub fn fold(c: char) -> char {
    if c.is_ascii() {
        c.to_ascii_lowercase()
    } else if (c as u32) < TABLE_END {
        fold_table()[c as usize]
    } else {
        fold_slow(c)
    }
}

fn splits_words(c: char) -> bool {
    c.is_whitespace() || c == '-' || c == '_'
}

pub fn joined_words(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut gap = false;
    for c in s.chars() {
        if splits_words(c) {
            gap = true;
        } else if !is_combining_mark(c) {
            if gap && !out.is_empty() {
                out.push(' ');
            }
            gap = false;
            out.push(fold(c));
        }
    }
    out
}

pub fn query_words(query: &str) -> Vec<Vec<char>> {
    query
        .split(splits_words)
        .map(|w| {
            w.chars()
                .filter(|&c| !is_combining_mark(c))
                .map(fold)
                .collect::<Vec<_>>()
        })
        .filter(|w| !w.is_empty())
        .collect()
}

fn is_sep(c: char) -> bool {
    matches!(c, '/' | '\\' | '-' | '_' | ' ' | '.' | ':')
}

fn boundary_bonus(prev: Option<char>, c: char) -> i32 {
    match prev {
        None => 10,
        Some('/') | Some('\\') => 9,
        Some(p) if is_sep(p) => 8,
        Some(p) if p.is_lowercase() && c.is_uppercase() => 7,
        Some(p) if !p.is_alphanumeric() && !is_combining_mark(p) => 6,
        Some(p) if p.is_alphabetic() && c.is_numeric() => 3,
        _ => 0,
    }
}

#[inline]
fn boundary_bonus_ascii(bytes: &[u8], j: usize) -> i32 {
    if j == 0 {
        return 10;
    }
    let p = bytes[j - 1];
    let c = bytes[j];
    match p {
        b'/' | b'\\' => 9,
        b'-' | b'_' | b' ' | b'.' | b':' => 8,
        b'a'..=b'z' if c.is_ascii_uppercase() => 7,
        _ if !p.is_ascii_alphanumeric() => 6,
        _ if p.is_ascii_alphabetic() && c.is_ascii_digit() => 3,
        _ => 0,
    }
}

struct PreparedQuery {
    chars: SmallVec<[char; 32]>,
    ascii: Option<SmallVec<[u8; 32]>>,
    masks: SmallVec<[u8; 32]>,
}

impl PreparedQuery {
    fn new(query: &str) -> Self {
        let chars: SmallVec<[char; 32]> = query
            .chars()
            .filter(|&c| !c.is_whitespace() && !is_combining_mark(c))
            .map(fold)
            .collect();
        let ascii: Option<SmallVec<[u8; 32]>> = if chars.iter().all(|c| c.is_ascii()) {
            Some(chars.iter().map(|&c| c as u8).collect())
        } else {
            None
        };
        let masks: SmallVec<[u8; 32]> = match &ascii {
            Some(qb) => qb
                .iter()
                .map(|&b| if b.is_ascii_lowercase() { 0x20 } else { 0 })
                .collect(),
            None => SmallVec::new(),
        };
        Self {
            chars,
            ascii,
            masks,
        }
    }
}

#[derive(Default)]
struct Scratch {
    first: SmallVec<[usize; 32]>,
    last: SmallVec<[usize; 32]>,
    mm: Vec<i32>,
    pp: Vec<i32>,
    orig: Vec<char>,
    lc: Vec<char>,
    bonus: Vec<i32>,
    bonus_tag: Vec<u32>,
    tag: u32,
}

impl Scratch {
    fn new(m: usize) -> Self {
        let mut sc = Self::default();
        sc.first.resize(m, 0);
        sc.last.resize(m, 0);
        sc
    }

    #[inline]
    fn next_tag(&mut self) -> u32 {
        self.tag = self.tag.wrapping_add(1);
        if self.tag == 0 {
            self.bonus_tag.fill(0);
            self.tag = 1;
        }
        self.tag
    }

    #[inline]
    fn unicode_bonus_at(&mut self, j: usize) -> i32 {
        if self.bonus_tag[j] != self.tag {
            self.bonus_tag[j] = self.tag;
            self.bonus[j] = boundary_bonus(
                if j == 0 { None } else { Some(self.orig[j - 1]) },
                self.orig[j],
            );
        }
        self.bonus[j]
    }
}

trait CandidateView {
    type RowQuery: Copy;
    fn row_query(&self, i: usize) -> Self::RowQuery;
    fn matches(&self, rq: Self::RowQuery, j: usize) -> bool;
    fn bonus_at(&mut self, j: usize) -> i32;
}

struct AsciiView<'a> {
    qb: &'a [u8],
    masks: &'a [u8],
    bytes: &'a [u8],
}

impl CandidateView for AsciiView<'_> {
    type RowQuery = (u8, u8);

    #[inline]
    fn row_query(&self, i: usize) -> (u8, u8) {
        (self.qb[i], self.masks[i])
    }

    #[inline]
    fn matches(&self, rq: (u8, u8), j: usize) -> bool {
        (self.bytes[j] | rq.1) == rq.0
    }

    #[inline]
    fn bonus_at(&mut self, j: usize) -> i32 {
        boundary_bonus_ascii(self.bytes, j)
    }
}

struct UnicodeView<'a> {
    q: &'a [char],
    orig: &'a [char],
    lc: &'a [char],
    bonus: &'a mut [i32],
    bonus_tag: &'a mut [u32],
    tag: u32,
}

impl CandidateView for UnicodeView<'_> {
    type RowQuery = char;

    #[inline]
    fn row_query(&self, i: usize) -> char {
        self.q[i]
    }

    #[inline]
    fn matches(&self, rq: char, j: usize) -> bool {
        self.lc[j] == rq
    }

    #[inline]
    fn bonus_at(&mut self, j: usize) -> i32 {
        if self.bonus_tag[j] != self.tag {
            self.bonus_tag[j] = self.tag;
            self.bonus[j] = boundary_bonus(
                if j == 0 { None } else { Some(self.orig[j - 1]) },
                self.orig[j],
            );
        }
        self.bonus[j]
    }
}

#[derive(Clone, Copy)]
enum MatchPath {
    Single(usize),
    Matrix {
        bj: usize,
        base: usize,
        w: usize,
        is_ascii: bool,
    },
}

#[inline]
fn dp_score_single_ascii(target: u8, mask: u8, bytes: &[u8]) -> Option<Raw> {
    let n = bytes.len();
    let (mut bj, mut bs) = (usize::MAX, NEG);
    for (j, &b) in bytes.iter().enumerate() {
        if (b | mask) == target {
            let mut s = MATCH + boundary_bonus_ascii(bytes, j) * 2;
            if j == 0 {
                s += 6;
            }
            if s > bs {
                bs = s;
                bj = j;
            }
        }
    }
    if bj == usize::MAX {
        None
    } else {
        Some((bs, MatchPath::Single(bj), n))
    }
}

#[inline]
fn dp_score_single_unicode(target: char, candidate: &str) -> Option<Raw> {
    let mut prev: Option<char> = None;
    let mut n = 0usize;
    let (mut bj, mut bs) = (usize::MAX, NEG);
    for c in candidate.chars().take(MAX_CHARS) {
        if fold(c) == target {
            let mut s = MATCH + boundary_bonus(prev, c) * 2;
            if n == 0 {
                s += 6;
            }
            if s > bs {
                bs = s;
                bj = n;
            }
        }
        prev = Some(c);
        n += 1;
    }
    if bj == usize::MAX {
        None
    } else {
        Some((bs, MatchPath::Single(bj), n))
    }
}

fn dp_solve<V: CandidateView>(
    view: &mut V,
    m: usize,
    first: &[usize],
    last: &[usize],
    mm: &mut Vec<i32>,
    pp: &mut Vec<i32>,
) -> Option<(i32, usize, usize, usize)> {
    let base = first[0];
    let w = last[m - 1] - base + 1;
    let need = m * w;
    if mm.len() < need {
        mm.resize(need, NEG);
        pp.resize(need, NEG);
    }

    {
        let rq = view.row_query(0);
        let col_start = first[0];
        let col_end = last[1];
        let k_end = col_end - base;
        let mm_row = &mut mm[..k_end];
        let pp_row = &mut pp[..k_end];
        let mut prev_gap = NEG;
        for j in col_start..col_end {
            let k = j - base;
            let mut best = NEG;
            if view.matches(rq, j) {
                best = MATCH + view.bonus_at(j) * 2;
                if j == 0 {
                    best += 6;
                }
            }
            mm_row[k] = best;
            let mut g = if prev_gap > NEG {
                prev_gap - GAP_EXT
            } else {
                NEG
            };
            if best > NEG {
                g = g.max(best - GAP_START);
            }
            pp_row[k] = g;
            prev_gap = g;
        }
    }

    for i in 1..m {
        let rq = view.row_query(i);
        let col_start = first[i];
        let col_end = if i + 1 < m { last[i + 1] } else { last[i] + 1 };
        let k_end = col_end - base;
        let (mm_head, mm_tail) = mm[..(i + 1) * w].split_at_mut(i * w);
        let mm_prev = &mm_head[(i - 1) * w..][..k_end];
        let mm_cur = &mut mm_tail[..k_end];
        let (pp_head, pp_tail) = pp[..(i + 1) * w].split_at_mut(i * w);
        let pp_prev = &pp_head[(i - 1) * w..][..k_end];
        let pp_cur = &mut pp_tail[..k_end];

        let mut prev_gap = NEG;
        for j in col_start..col_end {
            let k = j - base;
            let mut best = NEG;
            if view.matches(rq, j) {
                let b = view.bonus_at(j);
                let diag = mm_prev[k - 1];
                if diag > NEG {
                    best = diag + MATCH + b.max(CONSEC);
                }
                let gap = pp_prev[k - 1];
                if gap > NEG {
                    best = best.max(gap + MATCH + b);
                }
            }
            mm_cur[k] = best;
            let mut g = if prev_gap > NEG {
                prev_gap - GAP_EXT
            } else {
                NEG
            };
            if best > NEG {
                g = g.max(best - GAP_START);
            }
            pp_cur[k] = g;
            prev_gap = g;
        }
    }

    let last_row = &mm[(m - 1) * w..m * w];
    let (mut bj, mut bs) = (usize::MAX, NEG);
    for j in first[m - 1]..=last[m - 1] {
        let s = last_row[j - base];
        if s > bs {
            bs = s;
            bj = j;
        }
    }
    if bj == usize::MAX {
        return None;
    }
    Some((bs, bj, base, w))
}

type Raw = (i32, MatchPath, usize);

fn dp_score(pq: &PreparedQuery, candidate: &str, sc: &mut Scratch) -> Option<Raw> {
    let raw = candidate.as_bytes();
    if raw[..raw.len().min(MAX_CHARS)].is_ascii() {
        dp_score_ascii(pq, raw, sc)
    } else {
        dp_score_unicode(pq, candidate, sc)
    }
}

#[inline]
fn dp_score_ascii(pq: &PreparedQuery, raw: &[u8], sc: &mut Scratch) -> Option<Raw> {
    let m = pq.chars.len();
    let qb = pq.ascii.as_deref()?;
    let n = raw.len().min(MAX_CHARS);
    if m > n {
        return None;
    }
    let bytes = &raw[..n];
    let masks = &pq.masks;
    if m == 1 {
        return dp_score_single_ascii(qb[0], masks[0], bytes);
    }

    let first = &mut sc.first[..m];
    let mut qi = 0usize;
    let mut target = qb[0];
    let mut mask = masks[0];
    for (j, &b) in bytes.iter().enumerate() {
        if (b | mask) == target {
            first[qi] = j;
            qi += 1;
            if qi == m {
                break;
            }
            target = qb[qi];
            mask = masks[qi];
        }
    }
    if qi < m {
        return None;
    }

    let last = &mut sc.last[..m];
    let mut qi = m - 1;
    let mut target = qb[qi];
    let mut mask = masks[qi];
    let start = first[0];
    for j in (start..n).rev() {
        if (bytes[j] | mask) == target {
            last[qi] = j;
            if qi == 0 {
                break;
            }
            qi -= 1;
            target = qb[qi];
            mask = masks[qi];
        }
    }

    let mut view = AsciiView { qb, masks, bytes };
    let (score, bj, base, w) = dp_solve(&mut view, m, first, last, &mut sc.mm, &mut sc.pp)?;
    Some((
        score,
        MatchPath::Matrix {
            bj,
            base,
            w,
            is_ascii: true,
        },
        n,
    ))
}

#[inline]
fn dp_score_unicode(pq: &PreparedQuery, candidate: &str, sc: &mut Scratch) -> Option<Raw> {
    let m = pq.chars.len();
    if m == 1 {
        return dp_score_single_unicode(pq.chars[0], candidate);
    }

    let mut chars = candidate.chars().take(MAX_CHARS);
    let mut qi = 0usize;
    let mut target = pq.chars[0];
    let mut n = 0usize;
    {
        let first = &mut sc.first[..m];
        while let Some(c) = chars.next() {
            n += 1;
            if fold(c) == target {
                first[qi] = n - 1;
                qi += 1;
                if qi == m {
                    n += chars.count();
                    break;
                }
                target = pq.chars[qi];
            }
        }
    }
    if qi < m {
        return None;
    }

    sc.orig.clear();
    sc.lc.clear();
    for c in candidate.chars().take(MAX_CHARS) {
        sc.orig.push(c);
        sc.lc.push(fold(c));
    }
    if sc.bonus.len() < n {
        sc.bonus.resize(n, 0);
        sc.bonus_tag.resize(n, 0);
    }
    let tag = sc.next_tag();

    let first = &sc.first[..m];
    let last = &mut sc.last[..m];
    let mut qi = m - 1;
    let mut target = pq.chars[qi];
    let start = first[0];
    for j in (start..n).rev() {
        if sc.lc[j] == target {
            last[qi] = j;
            if qi == 0 {
                break;
            }
            qi -= 1;
            target = pq.chars[qi];
        }
    }

    let mut view = UnicodeView {
        q: &pq.chars,
        orig: &sc.orig,
        lc: &sc.lc,
        bonus: &mut sc.bonus,
        bonus_tag: &mut sc.bonus_tag,
        tag,
    };
    let (score, bj, base, w) = dp_solve(&mut view, m, first, last, &mut sc.mm, &mut sc.pp)?;
    Some((
        score,
        MatchPath::Matrix {
            bj,
            base,
            w,
            is_ascii: false,
        },
        n,
    ))
}

fn backtrack(path: MatchPath, m: usize, candidate: &str, sc: &mut Scratch) -> SmallVec<[u32; 16]> {
    let (bj, base, w, is_ascii) = match path {
        MatchPath::Single(bj) => {
            let mut pos = SmallVec::new();
            pos.push(bj as u32);
            return pos;
        }
        MatchPath::Matrix {
            bj,
            base,
            w,
            is_ascii,
        } => (bj, base, w, is_ascii),
    };
    let ascii_bytes = if is_ascii {
        let raw = candidate.as_bytes();
        &raw[..raw.len().min(MAX_CHARS)]
    } else {
        &[]
    };
    let mut pos: SmallVec<[u32; 16]> = SmallVec::new();
    let (mut i, mut j) = (m - 1, bj);
    loop {
        pos.push(j as u32);
        if i == 0 {
            break;
        }
        let cur = sc.mm[i * w + (j - base)];
        let prev_row = (i - 1) * w;
        let diag = sc.mm[prev_row + (j - 1 - base)];
        let b = if is_ascii {
            boundary_bonus_ascii(ascii_bytes, j)
        } else {
            sc.unicode_bonus_at(j)
        };
        if diag > NEG && diag + MATCH + b.max(CONSEC) == cur {
            j -= 1;
        } else {
            let floor = sc.first[i - 1];
            let mut t = j - 1;
            loop {
                let idx = prev_row + (t - base);
                let mv = sc.mm[idx];
                if mv > NEG && sc.pp[idx] == mv - GAP_START {
                    break;
                }
                if t == floor {
                    break;
                }
                t -= 1;
            }
            j = t;
        }
        i -= 1;
    }
    pos.reverse();
    pos
}

struct Query {
    whole: PreparedQuery,
    words: SmallVec<[PreparedQuery; 4]>,
}

impl Query {
    fn new(query: &str, any_order: bool) -> Self {
        let whole = PreparedQuery::new(query);
        let mut words: SmallVec<[PreparedQuery; 4]> = query
            .split(splits_words)
            .map(PreparedQuery::new)
            .filter(|w| !w.chars.is_empty())
            .collect();
        if !any_order || (words.len() == 1 && words[0].chars == whole.chars) {
            words.clear();
        }
        Self { whole, words }
    }

    fn m(&self) -> usize {
        self.whole.chars.len()
    }

    fn score(&self, candidate: &str, sc: &mut Scratch) -> Option<i32> {
        if self.words.is_empty() {
            let (s, _, n) = dp_score(&self.whole, candidate, sc)?;
            return Some(s - (n as i32) / 4);
        }
        let (mut total, mut n) = (0, 0);
        for w in &self.words {
            let (s, _, k) = dp_score(w, candidate, sc)?;
            total += s;
            n = k;
        }
        Some(total - (n as i32) / 4)
    }

    fn positions(&self, candidate: &str, sc: &mut Scratch) -> SmallVec<[u32; 16]> {
        if self.words.is_empty() {
            return match dp_score(&self.whole, candidate, sc) {
                Some((_, path, _)) => backtrack(path, self.m(), candidate, sc),
                None => SmallVec::new(),
            };
        }
        let mut pos: SmallVec<[u32; 16]> = SmallVec::new();
        for w in &self.words {
            if let Some((_, path, _)) = dp_score(w, candidate, sc) {
                pos.extend(backtrack(path, w.chars.len(), candidate, sc));
            }
        }
        pos.sort_unstable();
        pos.dedup();
        pos
    }
}

const MAX_HEAD: usize = 64;

#[derive(Clone, Copy, Default)]
struct Window {
    head: u32,
    shift: u32,
}

impl Window {
    fn map(self, mut pos: SmallVec<[u32; 16]>) -> SmallVec<[u32; 16]> {
        if self.shift > 0 {
            pos.iter_mut()
                .filter(|p| **p >= self.head)
                .for_each(|p| *p += self.shift);
        }
        pos
    }
}

fn window(candidate: &str) -> (std::borrow::Cow<'_, str>, Window) {
    if candidate.len() <= MAX_CHARS {
        return (candidate.into(), Window::default());
    }
    let total = candidate.chars().count();
    if total <= MAX_CHARS {
        return (candidate.into(), Window::default());
    }
    let head = candidate
        .char_indices()
        .take(MAX_HEAD)
        .find(|&(_, c)| c == '/')
        .map_or(0, |(i, _)| i + 1);
    let head_chars = candidate[..head].chars().count();
    let shift = total - MAX_CHARS;
    let at = candidate
        .char_indices()
        .nth(shift + head_chars)
        .map_or(candidate.len(), |(i, _)| i);
    let w = Window {
        head: head_chars as u32,
        shift: shift as u32,
    };
    if head == 0 {
        return (candidate[at..].into(), w);
    }
    (
        format!("{}{}", &candidate[..head], &candidate[at..]).into(),
        w,
    )
}

pub fn fuzzy_match(query: &str, candidate: &str) -> Option<FuzzyMatch> {
    let q = Query::new(query, false);
    let m = q.m();
    if m == 0 {
        return Some(FuzzyMatch {
            score: 0,
            positions: SmallVec::new(),
        });
    }
    if m > MAX_CHARS {
        return None;
    }
    let mut sc = Scratch::new(m);
    let (c, w) = window(candidate);
    let score = q.score(&c, &mut sc)?;
    let positions = w.map(q.positions(&c, &mut sc));
    Some(FuzzyMatch { score, positions })
}

struct ScoreHeapItem<'a, T> {
    score: i32,
    idx: usize,
    item: T,
    cand: &'a str,
}

impl<T> PartialEq for ScoreHeapItem<'_, T> {
    fn eq(&self, other: &Self) -> bool {
        self.score == other.score && self.idx == other.idx
    }
}

impl<T> Eq for ScoreHeapItem<'_, T> {}

impl<T> PartialOrd for ScoreHeapItem<'_, T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<T> Ord for ScoreHeapItem<'_, T> {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .score
            .cmp(&self.score)
            .then_with(|| self.idx.cmp(&other.idx))
    }
}

fn rank_heap<'a, T>(
    q: &Query,
    items: impl IntoIterator<Item = (T, &'a str, i32)>,
    limit: usize,
    sc: &mut Scratch,
) -> Vec<ScoreHeapItem<'a, T>> {
    let mut heap: BinaryHeap<ScoreHeapItem<T>> = BinaryHeap::with_capacity(limit.min(1024));
    for (idx, (item, s, bonus)) in items.into_iter().enumerate() {
        let Some(score) = q.score(&window(s).0, sc) else {
            continue;
        };
        let score = score + bonus;
        let new = ScoreHeapItem {
            score,
            idx,
            item,
            cand: s,
        };
        if heap.len() < limit {
            heap.push(new);
        } else if let Some(mut top) = heap.peek_mut()
            && score > top.score
        {
            *top = new;
        }
    }
    heap.into_sorted_vec()
}

fn unranked<T, R>(items: impl IntoIterator<Item = T>, limit: usize, f: impl Fn(T) -> R) -> Vec<R> {
    items.into_iter().take(limit).map(f).collect()
}

pub fn fuzzy_rank_scores<'a, T>(
    query: &str,
    items: impl IntoIterator<Item = (T, &'a str)>,
    limit: usize,
) -> Vec<(T, i32)> {
    let q = Query::new(query, false);
    if limit == 0 || q.m() > MAX_CHARS {
        return Vec::new();
    }
    if q.m() == 0 {
        return unranked(items, limit, |(t, _)| (t, 0));
    }
    let mut sc = Scratch::new(q.m());
    rank_heap(
        &q,
        items.into_iter().map(|(t, s)| (t, s, 0)),
        limit,
        &mut sc,
    )
    .into_iter()
    .map(|h| (h.item, h.score))
    .collect()
}

pub fn fuzzy_rank<'a, T>(
    query: &str,
    items: impl IntoIterator<Item = (T, &'a str)>,
    limit: usize,
) -> Vec<(T, FuzzyMatch)> {
    rank_matches(
        Query::new(query, false),
        items.into_iter().map(|(t, s)| (t, s, 0)),
        limit,
    )
}

pub fn fuzzy_rank_words<'a, T>(
    query: &str,
    items: impl IntoIterator<Item = (T, &'a str, i32)>,
    limit: usize,
) -> Vec<(T, FuzzyMatch)> {
    rank_matches(Query::new(query, true), items, limit)
}

fn rank_matches<'a, T>(
    q: Query,
    items: impl IntoIterator<Item = (T, &'a str, i32)>,
    limit: usize,
) -> Vec<(T, FuzzyMatch)> {
    if limit == 0 || q.m() > MAX_CHARS {
        return Vec::new();
    }
    if q.m() == 0 {
        return unranked(items, limit, |(t, _, _)| {
            (
                t,
                FuzzyMatch {
                    score: 0,
                    positions: SmallVec::new(),
                },
            )
        });
    }
    let mut sc = Scratch::new(q.m());
    rank_heap(&q, items, limit, &mut sc)
        .into_iter()
        .map(|h| {
            let (c, w) = window(h.cand);
            let positions = w.map(q.positions(&c, &mut sc));
            (
                h.item,
                FuzzyMatch {
                    score: h.score,
                    positions,
                },
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn score(q: &str, c: &str) -> i32 {
        fuzzy_match(q, c).unwrap().score
    }

    #[test]
    fn subsequence_only() {
        assert!(fuzzy_match("abc", "a_b_c").is_some());
        assert!(fuzzy_match("abc", "acb").is_none());
        assert!(fuzzy_match("abcd", "abc").is_none());
        assert!(fuzzy_match("", "x").unwrap().positions.is_empty());
        assert!(fuzzy_match("ÄB", "äxb").is_some());
    }

    #[test]
    fn positions_are_correct() {
        let m = fuzzy_match("rdm", "docs/readme.md").unwrap();
        let chars: Vec<char> = "docs/readme.md".chars().collect();
        assert_eq!(m.positions.len(), 3);
        for (p, q) in m.positions.iter().zip("rdm".chars()) {
            assert_eq!(chars[*p as usize].to_ascii_lowercase(), q);
        }
        let m = fuzzy_match("read", "docs/readme.md").unwrap();
        assert_eq!(m.positions.as_slice(), &[5, 6, 7, 8]);
    }

    #[test]
    fn ordering_sanity() {
        assert!(score("note", "notes.md") > score("note", "n_o_t_e.md"));
        assert!(score("fb", "foo-bar") > score("fb", "afoxbar"));
        assert!(score("not", "note") > score("not", "a-note-b-extra-long"));
        assert!(score("fb", "fooBar") > score("fb", "foobar"));
        assert!(score("a", "a") > score("a", "a-very-long-name"));
        assert!(score("r", "docs/readme") > score("r", "docsareadme"));
    }

    #[test]
    fn diacritics_and_normal_forms_fold_together() {
        let nfd = "U\u{308}bersicht/Cafe\u{301}.md";
        let m = fuzzy_match("übersicht café", nfd).expect("NFC query, NFD name");
        assert_eq!(m.positions.first(), Some(&0));
        assert!(fuzzy_match("u\u{308}bersicht", "Übersicht.md").is_some());
        assert!(fuzzy_match("uebersicht", "Übersicht.md").is_none());
        assert!(fuzzy_match("ubersicht", "Übersicht.md").is_some());
        assert!(fuzzy_match("grusse", "Grüße.md").is_none());
        assert!(fuzzy_match("grüße", "Gru\u{308}ße.md").is_some());
        assert!(fuzzy_match("日本", "日本語.md").is_some());
        assert!(score("über", "Über.md") >= score("über", "U\u{308}ber.md"));
    }

    fn words(q: &str, c: &str) -> Option<FuzzyMatch> {
        fuzzy_rank_words(q, [((), c, 0)], 1).pop().map(|(_, m)| m)
    }

    #[test]
    fn words_match_in_any_order_and_dashes_split_words() {
        assert!(
            fuzzy_match("plan archive", "Archive/Plan.md").is_none(),
            "in order"
        );
        let m = words("plan archive", "Archive/Plan.md").expect("any order");
        assert_eq!(m.positions.as_slice(), &[0, 1, 2, 3, 4, 5, 6, 8, 9, 10, 11]);
        assert!(words("sub-note", "Sub Note.md").is_some());
        assert!(words("sub_note", "sub-note.md").is_some());
        assert!(words("plan zzz", "Archive/Plan.md").is_none());
        assert_eq!(
            words("archive plan", "Archive/Plan.md").map(|m| m.score),
            words("plan archive", "Archive/Plan.md").map(|m| m.score),
            "word order does not matter"
        );
        assert_eq!(
            words("note", "a/note.md"),
            fuzzy_match("note", "a/note.md"),
            "one word scores as before"
        );
    }

    #[test]
    fn long_candidates_match_their_end() {
        let c = format!("{}target.md", "deep folder/".repeat(50));
        let m = fuzzy_match("target", &c).expect("name past 512 chars");
        let chars: Vec<char> = c.chars().collect();
        let got: String = m.positions.iter().map(|&p| chars[p as usize]).collect();
        assert_eq!(got, "target");
        let c = format!("{}Ünïcode.md", "tiefer Ördner/".repeat(40));
        let m = fuzzy_match("ünïcode", &c).expect("unicode name past 512 chars");
        let chars: Vec<char> = c.chars().collect();
        let got: String = m.positions.iter().map(|&p| chars[p as usize]).collect();
        assert_eq!(got, "Ünïcode");
        let c = format!("work/{}needle.md", "deep folder/".repeat(50));
        let m = words("work needle", &c).expect("first folder kept with the end");
        let chars: Vec<char> = c.chars().collect();
        let got: String = m.positions.iter().map(|&p| chars[p as usize]).collect();
        assert_eq!(got, "workneedle");
    }

    #[test]
    fn bonus_lifts_an_item_into_the_limit() {
        let items: Vec<(usize, &str, i32)> = (0..5)
            .map(|i| (i, "Plan 2024.md", 0))
            .chain([(9, "a/b/c/d/e/f/plan.md", 300)])
            .collect();
        let r = fuzzy_rank_words("plan", items, 2);
        assert_eq!(r[0].0, 9);
        assert_eq!(r.len(), 2);
    }

    #[test]
    fn joined_words_fold_and_collapse_separators() {
        assert_eq!(joined_words("  Sub--Note_ Ünï\tX "), "sub note uni x");
        assert_eq!(joined_words("Cafe\u{301}"), "cafe");
        assert_eq!(joined_words("-_ "), "");
        let t = fold_table();
        for u in 0..TABLE_END {
            if let Some(c) = char::from_u32(u) {
                assert_eq!(t[u as usize], fold_slow(c));
                assert_eq!(fold(fold(c)), fold(c), "idempotent at {c:?}");
            }
        }
        assert_eq!(fold('İ'), 'i');
    }

    #[test]
    fn rank() {
        let items = vec![
            (0, "src/main.rs"),
            (1, "README.md"),
            (2, "docs/maintenance.md"),
            (3, "zzz"),
        ];
        let r = fuzzy_rank("main", items.clone(), 10);
        assert_eq!(r.iter().map(|x| x.0).collect::<Vec<_>>(), vec![0, 2]);
        let all = fuzzy_rank("", items.clone(), 3);
        assert_eq!(all.iter().map(|x| x.0).collect::<Vec<_>>(), vec![0, 1, 2]);
        assert_eq!(fuzzy_rank("m", items, 1).len(), 1);
    }

    fn naive_fuzzy_match_q(q: &[char], candidate: &str) -> Option<FuzzyMatch> {
        let m = q.len();
        if m == 0 {
            return Some(FuzzyMatch {
                score: 0,
                positions: SmallVec::new(),
            });
        }
        let (candidate, w) = window(candidate);
        let orig: Vec<char> = candidate.chars().collect();
        let n = orig.len();
        if m > n {
            return None;
        }
        let lc: Vec<char> = orig.iter().map(|&c| fold(c)).collect();
        let mut qi = 0;
        for &c in &lc {
            if c == q[qi] {
                qi += 1;
                if qi == m {
                    break;
                }
            }
        }
        if qi < m {
            return None;
        }
        let bonus: Vec<i32> = (0..n)
            .map(|j| boundary_bonus(if j == 0 { None } else { Some(orig[j - 1]) }, orig[j]))
            .collect();
        let mut mm = vec![NEG; m * n];
        let mut pp = vec![NEG; m * n];
        for i in 0..m {
            for j in i..n {
                let mut best = NEG;
                if lc[j] == q[i] {
                    if i == 0 {
                        best = MATCH + bonus[j] * 2;
                        if j == 0 {
                            best += 6;
                        }
                    } else if j > 0 {
                        let diag = mm[(i - 1) * n + j - 1];
                        if diag > NEG {
                            best = diag + MATCH + bonus[j].max(CONSEC);
                        }
                        let gap = pp[(i - 1) * n + j - 1];
                        if gap > NEG {
                            best = best.max(gap + MATCH + bonus[j]);
                        }
                    }
                }
                mm[i * n + j] = best;
                let prev_gap = if j > 0 { pp[i * n + j - 1] } else { NEG };
                let mut g = if prev_gap > NEG {
                    prev_gap - GAP_EXT
                } else {
                    NEG
                };
                if best > NEG {
                    g = g.max(best - GAP_START);
                }
                pp[i * n + j] = g;
            }
        }
        let last = (m - 1) * n;
        let (mut bj, mut bs) = (usize::MAX, NEG);
        for j in (m - 1)..n {
            let s = mm[last + j];
            if s > bs {
                bs = s;
                bj = j;
            }
        }
        if bj == usize::MAX {
            return None;
        }
        let mut pos: SmallVec<[u32; 16]> = SmallVec::new();
        let (mut i, mut j) = (m - 1, bj);
        loop {
            pos.push(j as u32);
            if i == 0 {
                break;
            }
            let cur = mm[i * n + j];
            let diag = mm[(i - 1) * n + j - 1];
            if diag > NEG && diag + MATCH + bonus[j].max(CONSEC) == cur {
                j -= 1;
            } else {
                let mut t = j - 1;
                loop {
                    let mv = mm[(i - 1) * n + t];
                    if mv > NEG && pp[(i - 1) * n + t] == mv - GAP_START {
                        break;
                    }
                    if t == 0 {
                        break;
                    }
                    t -= 1;
                }
                j = t;
            }
            i -= 1;
        }
        pos.reverse();
        Some(FuzzyMatch {
            score: bs - (n as i32) / 4,
            positions: w.map(pos),
        })
    }

    fn naive_fuzzy_match(query: &str, candidate: &str) -> Option<FuzzyMatch> {
        let q: Vec<char> = query
            .chars()
            .filter(|&c| !c.is_whitespace() && !is_combining_mark(c))
            .map(fold)
            .collect();
        naive_fuzzy_match_q(&q, candidate)
    }

    fn naive_fuzzy_rank<'a, T>(
        query: &str,
        items: impl IntoIterator<Item = (T, &'a str)>,
        limit: usize,
    ) -> Vec<(T, FuzzyMatch)> {
        if query.chars().all(char::is_whitespace) {
            return items
                .into_iter()
                .take(limit)
                .map(|(t, _)| {
                    (
                        t,
                        FuzzyMatch {
                            score: 0,
                            positions: SmallVec::new(),
                        },
                    )
                })
                .collect();
        }
        let mut v: Vec<(usize, T, FuzzyMatch)> = items
            .into_iter()
            .enumerate()
            .filter_map(|(i, (t, s))| naive_fuzzy_match(query, s).map(|m| (i, t, m)))
            .collect();
        v.sort_by(|a, b| b.2.score.cmp(&a.2.score).then(a.0.cmp(&b.0)));
        v.truncate(limit);
        v.into_iter().map(|(_, t, m)| (t, m)).collect()
    }

    #[test]
    fn ascii_fast_helpers_exact() {
        for c in 0u8..128 {
            assert_eq!(
                boundary_bonus_ascii(&[c], 0),
                boundary_bonus(None, c as char)
            );
            for p in 0u8..128 {
                assert_eq!(
                    boundary_bonus_ascii(&[p, c], 1),
                    boundary_bonus(Some(p as char), c as char),
                    "mismatch at prev={p:?} cur={c:?}"
                );
            }
            let target = (c as char).to_ascii_lowercase() as u8;
            let mask = if target.is_ascii_lowercase() { 0x20 } else { 0 };
            for b in 0u8..=255 {
                assert_eq!(
                    (b | mask) == target,
                    b.to_ascii_lowercase() == target,
                    "mask mismatch target={target} b={b}"
                );
            }
        }
    }

    #[test]
    fn equivalence_against_naive_dp() {
        let long_ascii_511 = "a".repeat(510) + "z";
        let long_ascii_512 = "a".repeat(511) + "z";
        let long_ascii_513 = "a".repeat(512) + "z";
        let long_ascii_600 = format!("{}/note123_camelCaseEnd", "x/".repeat(290));
        let long_utf8_prefix_ascii = format!("{}ä", "a".repeat(512));
        let long_utf8_mid = format!("{}ä/{}z", "a".repeat(120), "b".repeat(420));
        let long_query_512 = "a".repeat(512);
        let long_query_513 = "a".repeat(513);

        let candidates: Vec<&str> = vec![
            "",
            "a",
            "Z",
            "ab",
            "axxb",
            "axbbc",
            "axbbxc",
            "ababab",
            "a_b_c",
            "a/b\\c-d_e f.g:h",
            "fooBarBaz",
            "fooBar2Baz3",
            "docs/readme.md",
            "docs/README.md",
            "folder00/sub00/note0-design-notes.md",
            "folder12/sub04/note19-design-notes.md",
            "folder12/sub04/note190-design-notes.md",
            "tied_one/item",
            "tied_two/item",
            "tied_three/item",
            "äxb",
            "ÄÖÜ/café-résumé_über.md",
            "kelvin/K_test",
            "kelvin/k_test",
            "turkish/İ_dot",
            "turkish/i\u{307}_dot",
            "sharp/ß_strasse",
            "cjk/日本語ノート/設計メモ.md",
            "emoji/🦀_rust-notes.typ",
            &long_ascii_511,
            &long_ascii_512,
            &long_ascii_513,
            &long_ascii_600,
            &long_utf8_prefix_ascii,
            &long_utf8_mid,
        ];

        let queries: Vec<&str> = vec![
            "",
            "   \t\n ",
            "a",
            "z",
            "Ä",
            "äb",
            "K",
            "İ",
            "ß",
            "🦀",
            "日本語",
            "ab",
            "abc",
            "fb",
            "fbb",
            "rdm",
            "note",
            "n o t e",
            "f12n19",
            "tied",
            "item",
            "cafe",
            "café",
            "camelCase",
            "az",
            &long_query_512,
            &long_query_513,
        ];

        for &q in &queries {
            for &c in &candidates {
                let got = fuzzy_match(q, c);
                let exp = naive_fuzzy_match(q, c);
                assert_eq!(
                    got, exp,
                    "fuzzy_match mismatch for query={q:?}, candidate={c:?}"
                );
            }
            for limit in [0, 1, 2, 5, 20, 100] {
                let got = fuzzy_rank(
                    q,
                    candidates.iter().enumerate().map(|(i, &s)| (i, s)),
                    limit,
                );
                let exp = naive_fuzzy_rank(
                    q,
                    candidates.iter().enumerate().map(|(i, &s)| (i, s)),
                    limit,
                );
                assert_eq!(
                    got, exp,
                    "fuzzy_rank mismatch for query={q:?}, limit={limit}"
                );
                let got_scores = fuzzy_rank_scores(
                    q,
                    candidates.iter().enumerate().map(|(i, &s)| (i, s)),
                    limit,
                );
                let exp_scores: Vec<(usize, i32)> =
                    got.iter().map(|(i, m)| (*i, m.score)).collect();
                assert_eq!(
                    got_scores, exp_scores,
                    "fuzzy_rank_scores mismatch for query={q:?}, limit={limit}"
                );
            }
        }
    }
}
