use crate::editor::transaction::{Assoc, Edit, map_pos};
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::hash::Hasher;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

pub type Ranges = Arc<[Range<usize>]>;

pub type Mark = (u32, u32);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FoldOp {
    All,
    None,
    Caret,
    At(PathBuf, usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fold {
    head: usize,
    last: usize,
    mark: usize,
    heading: bool,
}

#[derive(Default)]
pub struct Folds {
    kept: Vec<Fold>,
    heads: Vec<usize>,
    generation: u64,
    hidden: RefCell<Option<(u64, u64, Ranges)>>,
    headings: RefCell<Option<(u64, Arc<[usize]>)>>,
}

pub fn heading_level(line: &str) -> Option<u8> {
    let t = line.trim_end_matches(['\n', '\r']);
    let s = t.trim_start_matches(' ');
    if t.len() - s.len() > 3 {
        return None;
    }
    let n = s.bytes().take_while(|&b| b == b'#').count();
    ((1..=6).contains(&n) && (n == s.len() || s[n..].starts_with([' ', '\t']))).then_some(n as u8)
}

const SETEXT_MAX: usize = 1000;

#[derive(PartialEq, Eq)]
enum Line {
    Blank,
    Text,
    Deep,
    Atx(u8),
    Under(u8, usize),
    Rule,
    Fence(u8, usize),
    Math,
    Comment,
    Item { content: usize, starts_list: bool },
    Other,
}

fn classify(line: &str) -> (usize, Line) {
    let b = line.as_bytes();
    let indent = b.iter().take_while(|&&c| c == b' ').count();
    let s = &b[indent..];
    let Some(&c) = s.first() else {
        return (indent, Line::Blank);
    };
    if c >= 0x80 || (c.is_ascii_alphabetic() && indent < 4) {
        return (indent, if indent < 4 { Line::Text } else { Line::Deep });
    }
    let kind = match c {
        b'$' if s.starts_with(b"$$") && memchr::memmem::find(&s[2..], b"$$").is_none() => {
            Line::Math
        }
        b'\t' if s.trim_ascii().is_empty() => Line::Blank,
        _ if indent > 3 || c == b'\t' => Line::Deep,
        _ => match s.trim_ascii_end() {
            [] => Line::Blank,
            s => marker(s, indent),
        },
    };
    let indent = if c == b'\t' { indent.max(4) } else { indent };
    (indent, kind)
}

fn marker(s: &[u8], indent: usize) -> Line {
    let c = s[0];
    let run = s.iter().take_while(|&&b| b == c).count();
    let rule = || {
        s.iter().filter(|&&b| b == c).count() > 2
            && s.iter().all(|&b| b == c || b == b' ' || b == b'\t')
    };
    match c {
        b'#' if run <= 6 && matches!(s.get(run), None | Some(b' ' | b'\t')) => Line::Atx(run as u8),
        b'=' if run == s.len() => Line::Under(1, run),
        b'-' if run == s.len() => Line::Under(2, run),
        b'-' | b'*' | b'_' if rule() => Line::Rule,
        b'`' if run >= 3 && !s[run..].contains(&b'`') => Line::Fence(c, run),
        b'~' if run >= 3 => Line::Fence(c, run),
        b'-' | b'*' | b'+' if matches!(s.get(1), None | Some(b' ' | b'\t')) => {
            item(&s[1..], indent + 1, true)
        }
        b'0'..=b'9' => {
            let n = s.iter().take_while(|b| b.is_ascii_digit()).count();
            match (s.get(n), s.get(n + 1)) {
                (Some(b'.' | b')'), None | Some(b' ' | b'\t')) if n < 10 => {
                    item(&s[n + 1..], indent + n + 1, &s[..n] == b"1")
                }
                _ => Line::Text,
            }
        }
        b'<' if s.starts_with(b"<!--") && memchr::memmem::find(s, b"-->").is_none() => {
            Line::Comment
        }
        b'>' | b'|' | b'<' => Line::Other,
        b'[' if memchr::memmem::find(s, b"]:").is_some() => Line::Other,
        b'-' | b':' if s.contains(&b'-') && s.iter().all(|b| b"-:| \t".contains(b)) => Line::Other,
        _ => Line::Text,
    }
}

fn item(rest: &[u8], marker_end: usize, starts_list: bool) -> Line {
    let gap = rest.iter().take_while(|&&b| b == b' ').count();
    Line::Item {
        content: marker_end + if (1..5).contains(&gap) { gap } else { 1 },
        starts_list: starts_list && !rest.is_empty(),
    }
}

fn heading_at(text: &str, head: usize) -> Option<(u8, usize)> {
    let mut out = None;
    scan(text, head, head + SETEXT_MAX, |at, level, body| {
        out = (at == head).then_some((level, body));
        false
    });
    out
}

pub fn may_head(line: &str) -> bool {
    matches!(classify(line).1, Line::Atx(_) | Line::Text)
}

fn line_end(text: &str, at: usize) -> usize {
    memchr::memchr(b'\n', &text.as_bytes()[at..]).map_or(text.len(), |i| at + i)
}

fn front_matter_end(text: &str) -> usize {
    if !text.starts_with("---\n") && !text.starts_with("---\r\n") {
        return 0;
    }
    let mut at = line_end(text, 0) + 1;
    while at < text.len() {
        let end = line_end(text, at);
        if matches!(text[at..end].trim_end(), "---" | "...") {
            return end + 1;
        }
        at = end + 1;
    }
    0
}

fn scan(text: &str, from: usize, last: usize, mut f: impl FnMut(usize, u8, usize) -> bool) {
    let mut at = if from == 0 {
        front_matter_end(text)
    } else {
        from
    };
    let mut open: Option<(u8, usize)> = None;
    let (mut para, mut lazy, mut item) = (None::<usize>, false, 0);
    let mut unclosed = false;
    while at < text.len() && at <= last {
        let end = line_end(text, at);
        let line = &text[at..end];
        let start = std::mem::replace(&mut at, end + 1);
        let (indent, kind) = classify(line);
        if let Some((c, n)) = open {
            if matches!(kind, Line::Fence(c2, n2) if c == c2 && n2 >= n)
                && line.trim().bytes().all(|b| b == c)
            {
                open = None;
            }
            continue;
        }
        if matches!(kind, Line::Blank) {
            (para, lazy) = (None, false);
            continue;
        }
        if matches!(kind, Line::Math) && !unclosed {
            let close = memchr::memmem::find(&text.as_bytes()[end..], b"$$").map(|i| end + i + 2);
            unclosed = close.is_none();
            if let Some(close) = close {
                let eol = line_end(text, close);
                if text[close..eol].trim().is_empty() {
                    (at, para, lazy) = (eol + 1, None, false);
                    continue;
                }
            }
        }
        if item > 0 && indent >= item {
            lazy = true;
            continue;
        }
        if item > 0 && !lazy {
            item = 0;
        }
        match kind {
            Line::Atx(level) => {
                if !f(start, level, at) {
                    return;
                }
                (para, lazy, item) = (None, false, 0);
            }
            Line::Under(level, n) => match para.take() {
                Some(head) => {
                    if start <= head + SETEXT_MAX && !f(head, level, at) {
                        return;
                    }
                }
                None if level == 2 && n > 2 => (lazy, item) = (false, 0),
                None if level == 2 && n == 1 => (lazy, item) = (true, indent + 2),
                None if !lazy => para = Some(start),
                None => {}
            },
            Line::Rule => (para, lazy, item) = (None, false, 0),
            Line::Fence(c, n) => {
                open = Some((c, n));
                (para, lazy, item) = (None, false, 0);
            }
            Line::Comment => {
                let close = memchr::memmem::find(&text.as_bytes()[end..], b"-->");
                at = close.map_or(text.len(), |i| line_end(text, end + i) + 1);
                (para, lazy, item) = (None, false, 0);
            }
            Line::Item {
                content,
                starts_list,
            } if para.is_none() || starts_list => (para, lazy, item) = (None, true, content),
            Line::Other => (para, lazy) = (None, true),
            Line::Deep => {}
            _ if !lazy => para = para.or(Some(start)),
            _ => {}
        }
    }
}

pub fn headings(text: &str) -> Vec<usize> {
    let mut out = Vec::new();
    scan(text, 0, text.len(), |at, _, _| {
        out.push(at);
        true
    });
    out
}

pub fn titles(text: &str) -> Vec<iron_sheets_core::links::Heading> {
    let mut out = Vec::new();
    scan(text, 0, text.len(), |at, _, body| {
        let own = &text[at..body.min(text.len())];
        out.extend(
            iron_sheets_core::links::scan_markdown(own)
                .headings
                .into_iter()
                .take(1),
        );
        true
    });
    out
}

pub fn section(text: &str, head: usize) -> Option<Range<usize>> {
    if head > text.len() || (head > 0 && text.as_bytes()[head - 1] != b'\n') {
        return None;
    }
    let (level, start) = heading_at(text, head)?;
    let mut end = text.len() + 1;
    scan(text, start, text.len(), |at, l, _| {
        if l <= level {
            end = at;
        }
        l > level
    });
    (end.min(text.len()) > start).then_some(start..end)
}

pub fn has_body(text: &str, head: usize) -> bool {
    let Some((level, start)) = text.get(head..).and_then(|_| heading_at(text, head)) else {
        return false;
    };
    start < text.len() && heading_at(text, start).is_none_or(|(l, _)| l > level)
}

pub fn covering(ranges: &[Range<usize>], at: usize) -> Option<&Range<usize>> {
    let i = ranges.partition_point(|r| r.end <= at);
    ranges.get(i).filter(|r| r.start <= at)
}

pub fn hidden_ranges(text: &str, heads: &[usize]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for &h in heads {
        if out.last().is_some_and(|r| h < r.end) {
            continue;
        }
        if let Some(r) = section(text, h) {
            out.push(r);
        }
    }
    out
}

fn line_start(text: &str, p: usize) -> usize {
    let p = p.min(text.len());
    text.as_bytes()[..p]
        .iter()
        .rposition(|&b| b == b'\n')
        .map_or(0, |i| i + 1)
}

impl Folds {
    pub fn is_empty(&self) -> bool {
        self.kept.is_empty()
    }

    pub fn heads(&self) -> &[usize] {
        &self.heads
    }

    pub fn is_folded(&self, head: usize) -> bool {
        self.heads.binary_search(&head).is_ok()
    }

    pub fn shows_folded(&self, text: &str, version: u64, head: usize) -> bool {
        self.is_folded(head)
            && heading_at(text, head).is_some_and(|(_, body)| {
                covering(&self.hidden(text, version), body).is_some_and(|r| r.start == body)
            })
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn marks(&self, text: &str) -> Vec<Mark> {
        let mut line = line_counter(text);
        self.kept
            .iter()
            .filter_map(|f| {
                let n = line(f.last);
                let head = line_start(text, f.head);
                let own = heading_at(text, head)
                    .filter(|&(_, body)| last_line(text, head, body) == f.last);
                let (head, body) = own
                    .filter(|_| f.first_on_line(text))
                    .map_or((f.mark, line_end(text, f.last)), |h| (head, h.1));
                let up = memchr::memchr_iter(b'\n', &text.as_bytes()[head.min(f.last)..f.last]);
                let blank = text[head..body.min(text.len())].trim().is_empty();
                (!blank).then(|| (n - up.count() as u32, title_key(text, head, body)))
            })
            .collect()
    }

    pub fn restore(&mut self, text: &str, marks: &[Mark]) {
        if marks.is_empty() {
            return;
        }
        let mut left = marks.to_vec();
        let mut kept = Vec::new();
        let mut line = line_counter(text);
        let mut found = Candidates::new(&left);
        scan(text, 0, text.len(), |h, _, body| {
            found.add(
                title_key(text, h, body),
                line(h),
                h,
                last_line(text, h, body),
            );
            true
        });
        found.take(text, &mut left, true, &mut kept);
        kept.retain(|f| section(text, f.head).is_some());
        if !left.is_empty() {
            let mut found = Candidates::new(&left);
            let (mut at, mut n, mut para) = (0, 0, None);
            while at < text.len() {
                let end = line_end(text, at);
                found.add(title_key(text, at, end), n, at, at);
                match classify(&text[at..end]).1 {
                    Line::Text => para = para.or(Some((n, at))),
                    Line::Under(..) => {
                        if let Some((n, head)) = para.take() {
                            found.add(title_key(text, head, end), n, head, at);
                        }
                    }
                    _ => para = None,
                }
                (at, n) = (end + 1, n + 1);
            }
            found.take(text, &mut left, false, &mut kept);
        }
        self.set(kept);
    }

    fn set(&mut self, mut kept: Vec<Fold>) {
        kept.sort_unstable_by_key(|f| (f.last, !f.heading, f.mark));
        kept.dedup_by(|b, a| a.last == b.last && (b.heading || a.mark == b.mark));
        self.kept = kept;
        self.wake();
        self.generation += 1;
    }

    fn wake(&mut self) {
        self.heads.clear();
        let heads = self.kept.iter().filter(|f| f.heading).map(|f| f.head);
        self.heads.extend(heads);
    }

    pub fn is_heading(&self, text: &str, version: u64, at: usize) -> bool {
        let mut c = self.headings.borrow_mut();
        if c.as_ref().is_none_or(|(v, _)| *v != version) {
            *c = Some((version, headings(text).into()));
        }
        c.as_ref()
            .is_some_and(|(_, h)| h.binary_search(&at).is_ok())
    }

    pub fn toggle(&mut self, text: &str, version: u64, head: usize) -> bool {
        let mut kept = self.kept.clone();
        if self.is_folded(head) {
            kept.retain(|f| !f.heading || f.head != head);
        } else if self.is_heading(text, version, head) && section(text, head).is_some() {
            kept.extend(folded(text, head));
        } else {
            return false;
        }
        self.set(kept);
        true
    }

    pub fn fold_all(&mut self, text: &str) {
        let asleep = self.kept.iter().filter(|f| !f.heading).copied();
        let heads = headings(text).into_iter();
        let all = heads.filter(|&h| section(text, h).is_some());
        self.set(all.filter_map(|h| folded(text, h)).chain(asleep).collect());
    }

    pub fn unfold_all(&mut self) {
        if !self.kept.is_empty() {
            self.set(Vec::new());
        }
    }

    pub fn hidden(&self, text: &str, version: u64) -> Ranges {
        let mut c = self.hidden.borrow_mut();
        match c.as_ref() {
            Some((v, g, r)) if *v == version && *g == self.generation => r.clone(),
            _ => {
                let r: Ranges = hidden_ranges(text, &self.heads).into();
                *c = Some((version, self.generation, r.clone()));
                r
            }
        }
    }

    pub fn reveal(&mut self, text: &str, version: u64, at: usize) -> bool {
        if self.heads.is_empty() || covering(&self.hidden(text, version), at).is_none() {
            return false;
        }
        let mut kept = self.kept.clone();
        kept.retain(|f| !f.heading || !section(text, f.head).is_some_and(|r| r.contains(&at)));
        self.set(kept);
        true
    }

    pub(crate) fn map(&mut self, undo: &[Edit], text: &str) {
        if self.kept.is_empty() {
            return;
        }
        let mut shift = 0isize;
        let edits: Vec<(Range<usize>, usize)> = undo
            .iter()
            .map(|e| {
                let start = (e.range.start as isize - shift) as usize;
                shift += e.range.len() as isize - e.insert.len() as isize;
                (start..start + e.insert.len(), e.range.len())
            })
            .collect();
        let to = |p, assoc| map_pos(edits.iter().cloned(), p, assoc);
        let before = self.kept.len();
        self.kept.retain_mut(|f| {
            let i = edits.partition_point(|(r, _)| r.end <= f.last);
            let over = edits
                .get(i)
                .filter(|(r, _)| r.start <= f.last && !r.is_empty());
            let gone = over.is_some_and(|(r, _)| r.start < f.last || undo[i].insert.contains('\n'));
            f.mark = to(f.mark, Assoc::After);
            f.last = line_start(text, f.mark);
            f.head = to(f.head, Assoc::After).min(f.mark);
            !gone
        });
        if self.kept.len() != before {
            self.generation += 1;
        }
        let touched = |f: &Fold| {
            let i = undo.partition_point(|e| e.range.end < f.head);
            f.head < f.last && (!f.heading || undo.get(i).is_some_and(|e| e.range.start <= f.last))
        };
        if !same_structure(undo, text) || self.kept.iter().any(touched) {
            self.rescan(text);
        }
        for f in self.kept.iter_mut().filter(|f| f.heading) {
            *f = Fold::new(text, line_start(text, f.head), f.last, true);
        }
        self.wake();
    }

    fn rescan(&mut self, text: &str) {
        for f in &mut self.kept {
            f.heading = false;
        }
        let Some(end) = self.kept.last().map(|f| f.last) else {
            return;
        };
        let mut i = 0;
        let kept = &mut self.kept;
        scan(text, 0, end, |head, _, body| {
            let last = last_line(text, head, body);
            i += kept[i..].partition_point(|f| f.last < last);
            let mut here = kept[i..].iter_mut().take_while(|f| f.last == last);
            if let Some(f) = here.find(|f| f.first_on_line(text)) {
                *f = Fold::new(text, head, last, true);
            }
            i < kept.len()
        });
    }
}

impl Fold {
    fn new(text: &str, head: usize, last: usize, heading: bool) -> Fold {
        let indent = text.as_bytes()[last..].iter().take_while(|&&b| b == b' ');
        Fold {
            head,
            last,
            mark: last + indent.count(),
            heading,
        }
    }

    fn first_on_line(&self, text: &str) -> bool {
        let before = &text.as_bytes()[self.last..self.mark];
        before.iter().all(|b| b" #=-".contains(b))
    }
}

fn same_structure(undo: &[Edit], text: &str) -> bool {
    let mut seen = 0;
    undo.iter().all(|e| {
        let (start, end) = (line_start(text, e.range.start), line_end(text, e.range.end));
        if start < seen || e.insert.contains('\n') || text[e.range.clone()].contains('\n') {
            return false;
        }
        seen = end + 1;
        let new = &text[start..end];
        let (head, tail) = (&text[start..e.range.start], &text[e.range.end..end]);
        let old = [head, &e.insert, tail].concat();
        let marks = |l: &str| {
            let find = |m: &str| memchr::memmem::find(l.as_bytes(), m.as_bytes()).is_some();
            find("$$") || find("-->") || l.trim_end() == "..."
        };
        let plain = |k: &Line| {
            use Line::{Atx, Blank, Deep, Item, Other, Text};
            matches!(k, Atx(_) | Blank | Deep | Item { .. } | Other | Text)
        };
        let (was, is) = (classify(&old), classify(new));
        plain(&is.1) && was == is && !marks(&old) && !marks(new)
    })
}

fn last_line(text: &str, head: usize, body: usize) -> usize {
    line_start(text, body.min(text.len()).saturating_sub(1)).max(head)
}

fn folded(text: &str, head: usize) -> Option<Fold> {
    let (_, body) = heading_at(text, head)?;
    Some(Fold::new(text, head, last_line(text, head, body), true))
}

struct Candidates(FxHashMap<u32, Vec<(u32, usize, usize)>>);

impl Candidates {
    fn new(marks: &[Mark]) -> Candidates {
        Candidates(marks.iter().map(|m| (m.1, Vec::new())).collect())
    }

    fn add(&mut self, key: u32, line: u32, head: usize, last: usize) {
        if let Some(v) = self.0.get_mut(&key) {
            v.push((line, head, last));
        }
    }

    fn take(&mut self, text: &str, marks: &mut Vec<Mark>, heading: bool, out: &mut Vec<Fold>) {
        for v in self.0.values_mut() {
            v.sort_unstable();
        }
        marks.retain(|(l, key)| {
            let v = self.0.get(key).map_or(&[][..], Vec::as_slice);
            let i = v.partition_point(|(at, ..)| at < l);
            let near = v[i.saturating_sub(1)..].iter().take(2);
            let near = near.min_by_key(|(at, ..)| at.abs_diff(*l));
            out.extend(near.map(|&(_, head, last)| Fold::new(text, head, last, heading)));
            near.is_none()
        });
    }
}

fn line_counter(text: &str) -> impl FnMut(usize) -> u32 {
    let (mut line, mut from) = (0, 0);
    move |at| {
        line += memchr::memchr_iter(b'\n', &text.as_bytes()[from..at]).count() as u32;
        from = at;
        line
    }
}

fn title_key(text: &str, head: usize, body: usize) -> u32 {
    let mut h = rustc_hash::FxHasher::default();
    h.write(text[head..body.min(text.len())].trim().as_bytes());
    let n = h.finish();
    (n ^ (n >> 32)) as u32
}

pub(crate) fn run(state: &mut crate::state::CoreMut<'_>, op: FoldOp) {
    let path = match &op {
        FoldOp::At(p, _) => p.clone(),
        _ => match state.tabs.active_path() {
            Some(p) => p.to_path_buf(),
            None => return,
        },
    };
    let caret = state
        .tabs
        .active
        .and_then(|t| state.tabs.tabs.get(t))
        .filter(|t| t.path == path)
        .map(|t| t.sel.primary().head);
    let Some(doc) = state.docs.get_mut(&path) else {
        return;
    };
    let (text, version) = (&doc.text, doc.version);
    match op {
        FoldOp::All => doc.folds.fold_all(text),
        FoldOp::None => doc.folds.unfold_all(),
        FoldOp::Caret => {
            let heads = headings(text);
            let at = caret.unwrap_or(0);
            if let Some(&h) = heads.get(heads.partition_point(|&h| h <= at).wrapping_sub(1)) {
                doc.folds.toggle(text, version, h);
            }
        }
        FoldOp::At(_, h) => {
            doc.folds.toggle(text, version, h);
        }
    }
    let hidden = doc.folds.hidden(text, version);
    for t in state.tabs.tabs.iter_mut().filter(|t| t.path == path) {
        let head = t
            .pending_cursor
            .as_ref()
            .map_or(t.sel.primary().head, |c| c.start);
        if let Some(r) = covering(&hidden, head) {
            let at = r.start - 1;
            match t.pending_cursor {
                Some(_) => t.pending_cursor = Some(at..at),
                None => t.set_sel(crate::editor::selection::Selections::caret(at)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "# A\na1\n## B\nb1\nb2\n## C\nc1\n# D\nd1\n";

    fn at(text: &str, line: &str) -> usize {
        text.find(line).expect("line")
    }

    fn edit(f: &mut Folds, t: &mut String, r: Range<usize>, with: &str) -> Edit {
        let undo = Edit {
            range: r.start..r.start + with.len(),
            insert: t[r.clone()].to_owned(),
        };
        t.replace_range(r, with);
        f.map(std::slice::from_ref(&undo), t);
        undo
    }

    #[test]
    fn folds_come_back_when_their_lines_are_headings_again() {
        let note = "Ü\n\n# A\na\n## Bé\nb\n\nGröße\n===\nc\n\n---\nd\n";
        let mut all = Folds::default();
        all.fold_all(note);
        assert_eq!(all.heads().len(), 3);
        for (at, open, close) in [
            (4, "```\n", "x\n```\n"),
            (4, "<!--\n", "x\n-->\n"),
            (0, "---\n", "x\n---\n"),
            (4, "~~~~ü\n", "~~~~\n"),
            (3, "```\n", "x\n```\n"),
        ] {
            let mut t = note.to_owned();
            let mut f = Folds::default();
            f.fold_all(note);
            let generation = f.generation();
            let mut undo = Vec::new();
            for (i, c) in open.char_indices() {
                let i = at + i;
                undo.push(edit(&mut f, &mut t, i..i, c.encode_utf8(&mut [0; 4])));
            }
            assert!(f.heads().is_empty(), "{open:?}: {:?}", f.heads());
            assert!(!f.is_heading(&t, 1, t.find("# A").expect("A")), "{open:?}");
            assert!(
                f.hidden(&t, 1)
                    .iter()
                    .all(|r| r.start > t.find("===").expect("="))
            );
            assert_eq!(f.generation(), generation, "{open:?}: the same folds");
            let line = |m: &[Mark]| m.iter().map(|m| (m.0 - 1, m.1)).collect::<Vec<_>>();
            assert_eq!(line(&f.marks(&t)), all.marks(note), "{open:?}: saved");
            let mut again = Folds::default();
            again.restore(&t, &f.marks(&t));
            let lasts = |f: &Folds| f.kept.iter().map(|f| f.last).collect::<Vec<_>>();
            assert_eq!(lasts(&again), lasts(&f), "{open:?}: a restart in between");

            let (mut u, mut g) = (t.clone(), again);
            let i = at + open.len();
            edit(&mut g, &mut u, i..i, close);
            let by = open.len() + close.len();
            let moved: Vec<usize> = all.heads().iter().map(|h| h + by).collect();
            assert_eq!(g.heads(), moved, "{open:?} closed");

            for e in undo.iter().rev() {
                edit(&mut f, &mut t, e.range.clone(), &e.insert);
            }
            assert_eq!((&*t, f.heads()), (note, all.heads()), "{open:?} undone");
            f.unfold_all();
            assert!(f.is_empty());
        }
        let mut t = note.to_owned();
        let mut f = Folds::default();
        f.fold_all(note);
        let a = at(&t, "# A");
        edit(&mut f, &mut t, a..a + 1, "");
        assert_eq!(f.heads().len(), 2, "no heading without its #");
        edit(&mut f, &mut t, a..a, "#");
        assert_eq!(f.heads(), all.heads());
        edit(&mut f, &mut t, a..a + 1, "");
        f.fold_all(&t);
        let body = at(&t, "a\n");
        edit(&mut f, &mut t, a..body, "");
        assert_eq!(f.marks(&t).len(), 2, "its line is gone");
    }

    #[test]
    fn a_shift_gives_the_same_folds_as_a_new_scan() {
        let lines = [
            "ü a", "", "===", "---", "- a", "  b", "# c ü", "```", "$$", "> q", "a | b", "***",
            "2. x", "    d", "<!--", "-->", "...", "## é", "text", "~~~",
        ];
        let bits = [
            "x", "ü", "#", " ", "`", "$", "-", "\n", "=", "> ", ".", "<!--", "-->", "", "  ", "|",
        ];
        let mut seed = 7u64;
        let mut rnd = |n: usize| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize % n
        };
        let (mut shifted, mut slept) = (0, 0);
        for _ in 0..4_000 {
            let mut t: String = (0..3 + rnd(12))
                .map(|_| format!("{}\n", lines[rnd(lines.len())]))
                .collect();
            let mut f = Folds::default();
            f.fold_all(&t);
            for _ in 0..8 {
                let mut a = rnd(t.len() + 1);
                let mut b = (a + [0, 0, 1, 2, 5][rnd(5)]).min(t.len());
                while !t.is_char_boundary(a) {
                    a -= 1;
                }
                while !t.is_char_boundary(b) {
                    b += 1;
                }
                let with = bits[rnd(bits.len())];
                let old = t.clone();
                let undo = edit(&mut f, &mut t, a..b, with);
                let same = same_structure(&[undo], &t);
                if same {
                    let heads = |t: &str| -> Vec<usize> {
                        let line = |h: usize| t[..h].matches('\n').count();
                        headings(t).into_iter().map(line).collect()
                    };
                    assert_eq!(heads(&old), heads(&t), "{old:?} -> {t:?}");
                    shifted += 1;
                }
                let mut full = Folds {
                    kept: f.kept.clone(),
                    ..Folds::default()
                };
                full.rescan(&t);
                assert_eq!(full.kept, f.kept, "{old:?} -> {t:?}");
                slept += f.kept.iter().filter(|f| !f.heading).count();
                let ours = headings(&t);
                assert!(f.heads().iter().all(|h| ours.contains(h)));
                let _ = f.marks(&t);
            }
        }
        assert!(shifted > 2_000 && slept > 2_000, "{shifted} {slept}");
    }

    #[test]
    #[ignore = "measurement"]
    fn typing_above_folds_in_a_5mb_note() {
        for (name, line) in [
            (
                "prose",
                "some ordinary text line of a note, fifty chars..\n",
            ),
            ("short", "ab cd\n"),
        ] {
            let mut t = line.repeat(5_000_000 / line.len()) + "# End\nbody\n";
            let mut f = Folds::default();
            f.fold_all(&t);
            for (what, with) in [("text", "x"), ("line break", "\n")] {
                let mut best = f64::MAX;
                for _ in 0..20 {
                    let undo = Edit {
                        range: 1..2,
                        insert: String::new(),
                    };
                    t.insert_str(1, with);
                    let at = std::time::Instant::now();
                    f.map(std::slice::from_ref(&undo), &t);
                    best = best.min(at.elapsed().as_secs_f64() * 1e3);
                }
                eprintln!("{name}, {what}: {best:.4} ms");
            }
        }
    }

    #[test]
    fn levels_follow_atx_rules() {
        assert_eq!(heading_level("# a"), Some(1));
        assert_eq!(heading_level("###### a"), Some(6));
        assert_eq!(heading_level("####### a"), None);
        assert_eq!(heading_level("#a"), None);
        assert_eq!(heading_level("   ## a"), Some(2));
        assert_eq!(heading_level("    ## a"), None);
        assert_eq!(heading_level("##"), Some(2));
        assert_eq!(heading_level("## a\r"), Some(2));
    }

    #[test]
    fn a_section_runs_to_the_next_heading_of_the_same_or_higher_level() {
        let b = at(NOTE, "## B");
        assert_eq!(section(NOTE, b), Some(at(NOTE, "b1")..at(NOTE, "## C")));
        let a = at(NOTE, "# A");
        assert_eq!(section(NOTE, a), Some(at(NOTE, "a1")..at(NOTE, "# D")));
        let d = at(NOTE, "# D");
        assert_eq!(section(NOTE, d), Some(at(NOTE, "d1")..NOTE.len() + 1));
        assert_eq!(section(NOTE, at(NOTE, "a1")), None, "not a heading");
        assert_eq!(section("# A\n## B\n", 0), Some(4..10));
        assert_eq!(section("# A\n# B\n", 0), None, "an empty section");
        assert_eq!(section("# A", 0), None);
    }

    #[test]
    fn a_heading_has_a_body_unless_a_same_or_higher_heading_follows() {
        assert!(has_body(NOTE, at(NOTE, "## B")));
        assert!(has_body("# A\n## B\n", 0));
        assert!(!has_body("# A\n# B\n", 0));
        assert!(!has_body("# A\n", 0));
        assert!(!has_body(NOTE, at(NOTE, "b1")));
        let mut f = Folds::default();
        f.toggle(NOTE, 1, at(NOTE, "# A"));
        f.toggle(NOTE, 1, at(NOTE, "## B"));
        assert!(f.shows_folded(NOTE, 1, at(NOTE, "# A")));
        assert!(!f.shows_folded(NOTE, 1, at(NOTE, "## B")), "inside a fold");
        assert!(!f.shows_folded(NOTE, 1, at(NOTE, "# D")));
    }

    #[test]
    fn setext_headings_fold_below_their_underline() {
        let t = "Größe\nzwei\n===\n\na\n\nKlein 🎉\n---\nb\n\n---\n\n- x\nlazy\n---\n\n# C\n| a |\n---\nc\n```\nno\n===\n```\n";
        let (big, small) = (at(t, "Größe"), at(t, "Klein"));
        assert_eq!(headings(t), vec![big, small, at(t, "# C")]);
        assert_eq!(section(t, big), Some(at(t, "\na\n")..at(t, "# C")));
        assert_eq!(section(t, small), Some(at(t, "b\n")..at(t, "# C")));
        assert!(has_body(t, small) && !has_body(t, at(t, "zwei\n") + 5));
        let mut f = Folds::default();
        assert!(f.toggle(t, 1, small));
        assert!(f.shows_folded(t, 1, small));
        assert!(!f.toggle(t, 1, at(t, "- x")), "a rule after a list item");
        assert_eq!(section("a\n===", 0), None);
        for t in ["", "ü", "ü\n", "ü\nb", "===", "ü\n==="] {
            assert!((0..=t.len() + 1).all(|at| !has_body(t, at)), "{t:?}");
        }
        assert_eq!(headings("---\nx: 1\n---\n"), Vec::<usize>::new());
    }

    #[test]
    fn headings_in_code_fences_and_front_matter_do_not_count() {
        let t = "---\n# yaml\n---\n# A\n```sh\n# comment\n```\nx\n~~~\n# no\n~~~\n# B\n";
        assert_eq!(headings(t), vec![at(t, "# A"), at(t, "# B")]);
        assert_eq!(section(t, at(t, "# A")), Some(at(t, "```sh")..at(t, "# B")));
    }

    #[test]
    fn nested_folds_merge_and_reveal_unfolds_only_what_hides_the_caret() {
        let mut f = Folds::default();
        let (a, b) = (at(NOTE, "# A"), at(NOTE, "## B"));
        assert!(f.toggle(NOTE, 1, b));
        assert!(f.toggle(NOTE, 1, a));
        assert!(!f.toggle(NOTE, 1, at(NOTE, "b1")), "only headings fold");
        assert_eq!(
            f.hidden(NOTE, 1).first(),
            Some(&(at(NOTE, "a1")..at(NOTE, "# D")))
        );
        assert!(!f.reveal(NOTE, 1, at(NOTE, "# D")));
        assert!(f.reveal(NOTE, 1, at(NOTE, "c1")));
        assert_eq!(f.heads(), &[b], "## B does not hide c1");
        assert_eq!(
            f.hidden(NOTE, 1).first(),
            Some(&(at(NOTE, "b1")..at(NOTE, "## C")))
        );
        f.fold_all(NOTE);
        assert_eq!(f.heads().len(), 4);
        f.unfold_all();
        assert!(f.hidden(NOTE, 1).is_empty());
    }

    #[test]
    fn folds_follow_edits_above_and_at_the_heading() {
        let mut f = Folds::default();
        let b = at(NOTE, "## B");
        f.toggle(NOTE, 1, b);
        let mut t = NOTE.to_owned();
        edit(&mut f, &mut t, 0..0, "xx\n");
        assert_eq!(f.heads(), &[b + 3]);
        edit(&mut f, &mut t, b + 3..b + 3, "\n");
        assert_eq!(
            f.heads(),
            &[b + 4],
            "Enter at the heading start moves it down"
        );
        edit(&mut f, &mut t, b + 4..b + 4, "#");
        assert_eq!(f.heads(), &[b + 4], "typing in the heading keeps its line");
        let mut g = Folds::default();
        g.toggle(NOTE, 1, b);
        edit(&mut g, &mut NOTE.to_owned(), b..at(NOTE, "## C"), "");
        assert!(g.is_empty(), "deleting the folded heading drops its fold");
        assert_eq!(f.hidden(&t, 9).first().map(|r| r.start), Some(at(&t, "b1")));
    }

    fn comrak(text: &str) -> Vec<usize> {
        let doc = iron_sheets_md::parse(text);
        let starts: Vec<usize> = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        doc.blocks
            .iter()
            .filter(|b| {
                b.containers.is_empty()
                    && matches!(b.kind, iron_sheets_md::BlockKind::Heading { .. })
            })
            .map(|b| starts[b.lines.start as usize])
            .collect()
    }

    #[test]
    fn headings_agree_with_the_preview() {
        for t in [
            "[^1]: note\nfoo\n---\n",
            "[^1]: note\n\nfoo\n---\n",
            "a | b\n--- | ---\n1 | 2\nfoo\n---\n",
            "- a\n\n  b\n  ---\n\nc\n---\n",
            "- a\n\n  # b\n\n# c\n",
            "1. a\n\n   b\n   ===\n\nx\n===\n",
            "$$\na\n---\n# b\n$$\nc\n---\n",
            "$$\na\n---\n",
            "$$ a $$\n---\n",
            "***\nfoo\n---\n",
            "- - -\nfoo\n---\n",
            "- x\n===\nfoo\n---\n",
            "foo\n2. bar\n===\n",
            "ü\n    é\n===\n",
            "[ü]: /x\n===\n\nb\n===\n",
            "<!--\n\n# x\n-->\n# y\n",
            "a\r\nü\r\n===\r\nb\r\n",
        ] {
            assert_eq!(headings(t), comrak(t), "{t:?}");
        }
        let lines = [
            "ü",
            "",
            "===",
            "---",
            "- a",
            "  b",
            "# c",
            "```",
            "$$",
            "> q",
            "a | b",
            "--- | ---",
            "[^1]: n",
            "***",
            "2. x",
            "    d",
        ];
        let (mut all, mut missed) = (0, 0);
        for n in 0..lines.len().pow(4) {
            let t: String = (0..4)
                .map(|k| format!("{}\n", lines[n / lines.len().pow(k) % lines.len()]))
                .collect();
            let (ours, want) = (headings(&t), comrak(&t));
            if !t.contains("--- |") {
                all += want.len();
                missed += want.iter().filter(|h| !ours.contains(h)).count();
            }
            for h in ours {
                assert!(want.contains(&h), "no heading at {h} in {t:?}");
            }
        }
        for t in [
            "\u{c}\n===\n",
            "\r\r\n---\n",
            " \u{c}",
            "\r",
            "\t\n===",
            "\u{b}\n---\n",
        ] {
            let _ = headings(t);
        }
        assert!(missed * 100 < all, "{missed} of {all} headings missed");
    }

    #[test]
    fn restored_folds_follow_the_heading_text() {
        let mut f = Folds::default();
        f.toggle(NOTE, 1, at(NOTE, "## B"));
        f.toggle(NOTE, 1, at(NOTE, "# D"));
        let marks = f.marks(NOTE);
        let back = |text: &str| {
            let mut g = Folds::default();
            g.restore(text, &marks);
            g.heads().to_vec()
        };
        assert_eq!(back(NOTE), f.heads());
        let t = "# Ü\nneu\n\n# A\na1\n## B\nb1\n## C\nc1\n";
        assert_eq!(back(t), [at(t, "## B")], "moved down, # D is gone");
        let t = "# A\na1\n## X\nb1\nb2\n## C\nc1\n# E\nd1\n";
        assert!(back(t).is_empty(), "other headings on the old lines");
        let t = "## B\n1\n## B\n2\n## C\n3\n## C\n4\n## B\n5\n";
        assert_eq!(back(t), [5 + 2], "the nearest of several");
        assert!(back("é").is_empty());
    }

    #[test]
    fn a_fold_follows_an_underlined_heading_through_typing_above_it() {
        let mut t = "ü\n\nGröße\nzwei\n===\nb\n".to_owned();
        let mut f = Folds::default();
        assert!(f.toggle(&t, 1, at(&t, "Größe")));
        let mut put = |t: &mut String, at: usize, s: &str| {
            edit(&mut f, t, at..at, s);
            f.heads().to_vec()
        };
        assert_eq!(put(&mut t, 3, "é"), [0], "one heading from the first line");
        assert_eq!(put(&mut t, 5, "\n"), [7], "and its own again");
        assert_eq!(put(&mut t, 0, "```\n"), [0; 0], "now inside a fence");
    }

    #[test]
    fn joining_a_folded_heading_with_the_one_above_does_not_fold_that() {
        let mut t = "# A\nx\n## C\n# D\nd1\n".to_owned();
        let mut g = Folds::default();
        assert!(g.toggle(&t, 1, 11));
        edit(&mut g, &mut t, 10..11, "");
        assert!(g.heads().is_empty());
        edit(&mut g, &mut t, 10..10, "\n");
        assert_eq!(g.heads(), [11], "apart again");
    }
}
