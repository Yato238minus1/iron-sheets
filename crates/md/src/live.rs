use crate::highlight::Tok;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Hide,
    Glyph(char),
    Heading(u8),
    Callout(u8),
    Html(crate::model::Style),
}

pub fn callout_group(kind: &str) -> u8 {
    match kind.to_ascii_lowercase().as_str() {
        "abstract" | "summary" | "tldr" | "tip" | "hint" | "important" => 1,
        "success" | "check" | "done" => 2,
        "question" | "help" | "faq" | "warning" | "caution" | "attention" => 3,
        "failure" | "fail" | "missing" | "danger" | "error" | "bug" => 4,
        "example" => 5,
        "quote" | "cite" => 6,
        _ => 0,
    }
}

fn callout(b: &[u8]) -> Option<(usize, Range<usize>, usize)> {
    let mut q = 0;
    let mut quoted = false;
    loop {
        while matches!(b.get(q), Some(b' ' | b'\t')) {
            q += 1;
        }
        if b.get(q) != Some(&b'>') {
            break;
        }
        quoted = true;
        q += 1;
    }
    if !quoted || !b[q..].starts_with(b"[!") {
        return None;
    }
    let close = q + 2 + memchr::memchr(b']', &b[q + 2..])?;
    let kind = q + 2..close;
    if kind.is_empty()
        || !b[kind.clone()]
            .iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    {
        return None;
    }
    let end = if matches!(b.get(close + 1), Some(b'+' | b'-')) {
        close + 2
    } else {
        close + 1
    };
    Some((q, kind, end))
}

fn quote_depth(b: &[u8]) -> usize {
    let mut depth = 0;
    for &c in b {
        match c {
            b'>' => depth += 1,
            b' ' | b'\t' => {}
            _ => break,
        }
    }
    depth
}

pub fn callout_kind(line: &str) -> Option<&str> {
    callout(line.as_bytes()).map(|(_, kind, _)| &line[kind])
}

pub fn callout_marker(line: &str) -> Option<Range<usize>> {
    callout(line.as_bytes()).map(|(q, _, end)| q..end)
}

pub fn in_quote_callout(text: &str, at: usize) -> bool {
    let mut ls = text[..at.min(text.len())].rfind('\n').map_or(0, |i| i + 1);
    let mut depth = usize::MAX;
    for _ in 0..QUOTE_CALLOUT_LOOKBACK {
        let le = text[ls..].find('\n').map_or(text.len(), |i| ls + i);
        let line = &text[ls..le];
        let d = quote_depth(line.as_bytes());
        if d == 0 {
            return false;
        }
        match callout(line.as_bytes()) {
            Some((_, kind, _)) if d <= depth => return callout_group(&line[kind]) == 6,
            Some(_) => {}
            None => depth = depth.min(d),
        }
        if ls == 0 {
            return false;
        }
        ls = text[..ls - 1].rfind('\n').map_or(0, |i| i + 1);
    }
    false
}

const QUOTE_CALLOUT_LOOKBACK: usize = 64;

pub fn marks(line: &str, toks: &[(u32, Tok)], out: &mut Vec<(Range<usize>, Mark)>) {
    marks_with(line, toks, crate::html::inline_html(), out);
}

fn marks_with(line: &str, toks: &[(u32, Tok)], html: bool, out: &mut Vec<(Range<usize>, Mark)>) {
    let from = out.len();
    let content = line.trim_end_matches(['\n', '\r']).len();
    let b = line.as_bytes();
    let heading = toks.iter().find_map(|&(_, t)| {
        if let Tok::Heading(n) = t {
            Some(n)
        } else {
            None
        }
    });
    let mut push = |r: Range<usize>, m: Mark| {
        let r = r.start.min(content)..r.end.min(content);
        if !r.is_empty() {
            out.push((r, m));
        }
    };
    let (mut at, mut first_heading_mark) = (0usize, true);
    let mut link_tail: Option<(u8, usize)> = None;
    let mut tags: Vec<(String, Range<usize>, crate::model::Style)> = Vec::new();
    let mut paired = false;
    for (k, &(len, tok)) in toks.iter().enumerate() {
        let r = at..at + len as usize;
        at = r.end;
        if let Some((close, from)) = link_tail {
            if tok == Tok::MarkupPunct && b[r.start.max(from).min(r.end)..r.end].contains(&close) {
                link_tail = None;
            }
            push(r, Mark::Hide);
            continue;
        }
        match tok {
            Tok::MarkupPunct => push(r, Mark::Hide),
            Tok::LinkText => {
                link_tail = Some((
                    if b.get(r.end + 1) == Some(&b'(') {
                        b')'
                    } else {
                        b']'
                    },
                    r.end + 2,
                ));
            }
            Tok::HeadingMark => {
                let Some(n) = heading else { continue };
                if first_heading_mark {
                    first_heading_mark = false;
                    push(r.start..content, Mark::Heading(n));
                    let end = if matches!(b.get(r.end), Some(b' ' | b'\t')) {
                        r.end + 1
                    } else {
                        r.end
                    };
                    push(r.start..end, Mark::Hide);
                } else {
                    push(r, Mark::Hide);
                }
            }
            Tok::Code | Tok::HighlightCode => {
                let s = &b[r.clone()];
                let open = s.iter().take_while(|&&c| c == b'`').count();
                let close = s.iter().rev().take_while(|&&c| c == b'`').count();
                if open > 0 && open + close < s.len() {
                    push(r.start..r.start + open, Mark::Hide);
                    push(r.end - close..r.end, Mark::Hide);
                }
            }
            Tok::WikiLink
                if b[r.clone()].starts_with(b"[[")
                    && b[r.clone()].ends_with(b"]]")
                    && r.len() > 4 =>
            {
                let inner = r.start + 2..r.end - 2;
                let shown = memchr::memchr(b'|', &b[inner.clone()])
                    .map_or(inner.start, |p| inner.start + p + 1);
                push(r.start..shown, Mark::Hide);
                push(inner.end..r.end, Mark::Hide);
            }
            Tok::ListMark if matches!(&b[r.clone()], b"-" | b"*" | b"+") => {
                match task_box_after(&b[r.end..], &toks[k + 1..]) {
                    Some(gap) => push(r.start..r.end + gap, Mark::Hide),
                    None => push(r, Mark::Glyph('•')),
                }
            }
            Tok::TaskMark if r.len() == 3 => {
                push(
                    r.start..r.start + 1,
                    Mark::Glyph(if b[r.start + 1] == b' ' { '☐' } else { '☑' }),
                );
                push(r.start + 1..r.end, Mark::Hide);
            }
            Tok::QuoteMark => push(r, Mark::Glyph('│')),
            Tok::Rule => push(r, Mark::Glyph('─')),
            Tok::Escape if r.len() > 1 => push(r.start..r.start + 1, Mark::Hide),
            Tok::Html if html => {
                for p in memchr::memchr_iter(b'<', &b[r.clone()]) {
                    let open = r.start + p;
                    let Some((tag, len)) = crate::html::parse_tag(&line[open..]) else {
                        continue;
                    };
                    let t = open..open + len;
                    let Some(style) = crate::html::inline_style(&tag.name) else {
                        continue;
                    };
                    if !tag.closing {
                        tags.push((tag.name, t, style));
                    } else if let Some(k) = tags.iter().rposition(|o| o.0 == tag.name) {
                        let (_, open, style) = tags.remove(k);
                        tags.truncate(k);
                        push(open.clone(), Mark::Hide);
                        push(open.end..t.start, Mark::Html(style));
                        push(t, Mark::Hide);
                        paired = true;
                    }
                }
            }
            _ => {}
        }
    }
    if paired {
        out[from..].sort_by_key(|m| (m.0.start, m.1 == Mark::Hide));
    }
    if let Some((open, kind, end)) =
        callout(&b[..content]).filter(|_| toks.iter().any(|t| t.1 == Tok::QuoteMark))
    {
        let keep: Vec<_> = out
            .drain(from..)
            .filter(|m| m.0.end <= open || m.0.start >= end)
            .collect();
        out.extend(keep);
        let g = callout_group(&line[kind.clone()]);
        out.extend([
            (open..kind.start, Mark::Hide),
            (kind.clone(), Mark::Callout(g)),
            (kind.end..end, Mark::Hide),
        ]);
        out[from..].sort_by_key(|m| m.0.start);
    }
    let hidden: usize = out[from..]
        .iter()
        .filter(|m| m.1 == Mark::Hide)
        .map(|m| m.0.len())
        .sum();
    if content > 0 && hidden == content {
        if let Some(last) = out[from..].iter_mut().rev().find(|m| m.1 == Mark::Hide) {
            let keep = line[..last.0.end]
                .chars()
                .next_back()
                .map_or(1, char::len_utf8);
            last.0.end -= keep;
        }
        out.retain(|m| !m.0.is_empty());
    }
}

fn task_box_after(rest: &[u8], toks: &[(u32, Tok)]) -> Option<usize> {
    match toks {
        [(_, Tok::TaskMark), ..] => Some(0),
        [(n, Tok::Text), (_, Tok::TaskMark), ..]
            if rest[..*n as usize]
                .iter()
                .all(|c| *c == b' ' || *c == b'\t') =>
        {
            Some(*n as usize)
        }
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub range: Range<usize>,
    pub kind: BlockKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Math {
        source: Range<usize>,
    },
    Image {
        src: Range<usize>,
        alt: Range<usize>,
        wiki: bool,
    },
    Code {
        closed: bool,
    },
    Embed {
        name: Range<usize>,
        heading: Option<Range<usize>>,
        wiki: bool,
    },
    Callout {
        group: u8,
    },
    Table,
    FrontMatter,
}

fn is_blank(b: &[u8]) -> bool {
    b.iter().all(u8::is_ascii_whitespace)
}

fn trimmed(b: &[u8], mut r: Range<usize>) -> Range<usize> {
    while r.start < r.end && b[r.start].is_ascii_whitespace() {
        r.start += 1;
    }
    while r.end > r.start && b[r.end - 1].is_ascii_whitespace() {
        r.end -= 1;
    }
    r
}

pub fn blocks(h: &crate::IncrementalHighlighter) -> Vec<Block> {
    scan(h).0
}

pub type Formula = (Range<usize>, u8);

pub fn kbd_spans(line: &str) -> Vec<Range<usize>> {
    let (mut out, mut open) = (Vec::new(), None);
    for (i, _) in line.match_indices('<') {
        let Some((tag, len)) = crate::html::parse_tag(&line[i..]) else {
            continue;
        };
        match (tag.name.eq_ignore_ascii_case("kbd"), tag.closing, open) {
            (true, false, _) => open = Some(i + len),
            (true, true, Some(s)) => {
                out.push(s..i);
                open = None;
            }
            _ => {}
        }
    }
    out
}

impl Block {
    pub fn shift(&mut self, d: isize) {
        let mv = |r: &mut Range<usize>| {
            *r = (r.start as isize + d) as usize..(r.end as isize + d) as usize;
        };
        mv(&mut self.range);
        match &mut self.kind {
            BlockKind::Math { source } => mv(source),
            BlockKind::Image { src, alt, .. } => {
                mv(src);
                mv(alt);
            }
            BlockKind::Embed { name, heading, .. } => {
                mv(name);
                if let Some(h) = heading {
                    mv(h);
                }
            }
            BlockKind::Code { .. }
            | BlockKind::Callout { .. }
            | BlockKind::Table
            | BlockKind::FrontMatter => {}
        }
    }
}

fn front_matter(h: &crate::IncrementalHighlighter) -> usize {
    h.tokens()
        .iter()
        .take_while(|t| t.1 == Tok::FrontMatter)
        .map(|t| t.0 as usize)
        .sum()
}

pub fn scan(h: &crate::IncrementalHighlighter) -> (Vec<Block>, Vec<Formula>) {
    let r = Scanner::default().update(h);
    (r.blocks, r.inline)
}

const MARK_EVERY: usize = 32;

#[derive(Default)]
pub struct Scanner {
    marks: Vec<usize>,
    seen: Option<(usize, u64, usize, usize)>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Rescan {
    pub from: usize,
    pub old_end: usize,
    pub delta: isize,
    pub blocks: Vec<Block>,
    pub inline: Vec<Formula>,
}

impl Scanner {
    pub fn update(&mut self, h: &crate::IncrementalHighlighter) -> Rescan {
        let text = h.text();
        let n = text.len();
        let (edits, p, s, old_len) = h.last_edit();
        let me = h as *const _ as usize;
        let fm = front_matter(h);
        match self.seen.replace((me, edits, n, fm)) {
            Some(x) if x == (me, edits, n, fm) => {
                return Rescan {
                    from: n,
                    old_end: n,
                    delta: 0,
                    blocks: Vec::new(),
                    inline: Vec::new(),
                };
            }
            Some((a, e, l, f)) if a == me && e + 1 == edits && l == old_len && f == fm => {}
            _ => return self.full(h, fm),
        }
        let redo = h.last_redo();
        let k = self.marks.partition_point(|&m| m <= p.min(redo.start));
        let Some(&from) = k.checked_sub(1).and_then(|k| self.marks.get(k)) else {
            return self.full(h, fm);
        };
        let delta = n as isize - old_len as isize;
        let stop_min = (n - s).max(redo.end) as isize;
        let old = std::mem::take(&mut self.marks);
        let mut j = old.partition_point(|&m| (m as isize + delta) < stop_min);
        let mut marks = old[..k].to_vec();
        let mut sc = Scan {
            dollar: true,
            ..Scan::default()
        };
        let (mut since, mut stop) = (0, None);
        h.lines_from(from, |r, toks| {
            if r.start > from && sc.neutral() {
                while old
                    .get(j)
                    .is_some_and(|&m| (m as isize + delta) < r.start as isize)
                {
                    j += 1;
                }
                if old
                    .get(j)
                    .is_some_and(|&m| (m as isize + delta) == r.start as isize)
                {
                    stop = Some(r.start);
                    return false;
                }
                if since >= MARK_EVERY {
                    marks.push(r.start);
                    since = 0;
                }
            }
            since += 1;
            sc.line(text, r, toks);
            true
        });
        let old_end = match stop {
            Some(at) => {
                marks.extend(old[j..].iter().map(|&m| (m as isize + delta) as usize));
                (at as isize - delta) as usize
            }
            None => old_len,
        };
        self.marks = marks;
        let (blocks, inline) = sc.finish();
        Rescan {
            from,
            old_end,
            delta,
            blocks,
            inline,
        }
    }

    fn full(&mut self, h: &crate::IncrementalHighlighter, fm: usize) -> Rescan {
        let text = h.text();
        let mut s = Scan {
            dollar: memchr::memchr(b'$', text.as_bytes()).is_some(),
            ..Scan::default()
        };
        if fm > 0 {
            s.out.push(Block {
                range: 0..text[..fm].trim_end_matches(['\n', '\r']).len(),
                kind: BlockKind::FrontMatter,
            });
        }
        self.marks.clear();
        let mut since = MARK_EVERY;
        h.for_each_line(|r, toks| {
            if r.start < fm {
                return;
            }
            if s.neutral() && since >= MARK_EVERY {
                self.marks.push(r.start);
                since = 0;
            }
            since += 1;
            s.line(text, r, toks);
        });
        let (blocks, inline) = s.finish();
        Rescan {
            from: 0,
            old_end: usize::MAX,
            delta: 0,
            blocks,
            inline,
        }
    }
}

#[derive(Default)]
struct Scan {
    dollar: bool,
    inline: Vec<Formula>,
    out: Vec<Block>,
    table: Option<(usize, usize)>,
    prev: Option<(usize, Tok)>,
    callout_at: Option<(usize, usize, u8)>,
    fence: Option<(usize, bool)>,
    math: Option<(usize, usize)>,
    last_end: usize,
}

impl Scan {
    fn neutral(&self) -> bool {
        self.table.is_none()
            && self.prev.is_none()
            && self.callout_at.is_none()
            && self.fence.is_none()
            && self.math.is_none()
    }

    fn line(&mut self, text: &str, r: Range<usize>, toks: &[(u32, Tok)]) {
        let b = text.as_bytes();
        if self.dollar {
            inline_math(b, r.start, toks, &mut self.inline);
        }
        let out = &mut self.out;
        let end = r.start + text[r.clone()].trim_end_matches(['\n', '\r']).len();
        self.last_end = end;
        if let Some((start, last, group)) = self.callout_at {
            if b[r.start..end].iter().find(|c| !c.is_ascii_whitespace()) == Some(&b'>') {
                self.callout_at = Some((start, end, group));
            } else {
                out.push(Block {
                    range: start..last,
                    kind: BlockKind::Callout { group },
                });
                self.callout_at = None;
            }
        }
        let has_fence = toks.iter().any(|t| t.1 == Tok::CodeFence);
        if let Some((start, shown)) = self.fence {
            if has_fence {
                if shown {
                    out.push(Block {
                        range: start..end,
                        kind: BlockKind::Code { closed: true },
                    });
                }
                self.fence = None;
            }
            return;
        }
        if let Some((start, from)) = self.math {
            if let Some(p) = memchr::memmem::find(&b[r.start..end], b"$$") {
                self.math = None;
                let close = r.start + p;
                if is_blank(&b[close + 2..end]) {
                    out.push(Block {
                        range: start..end,
                        kind: BlockKind::Math {
                            source: trimmed(b, from..close),
                        },
                    });
                }
            }
            return;
        }
        let mut at = r.start;
        let lead = toks.iter().find_map(|&(len, t)| {
            let tr = at..at + len as usize;
            at = tr.end;
            (!(t == Tok::Text && is_blank(&b[tr.clone()]))).then_some((tr, t))
        });
        if let Some((start, last)) = self.table {
            let other = lead.as_ref().is_some_and(|l| {
                matches!(
                    l.1,
                    Tok::HeadingMark | Tok::QuoteMark | Tok::ListMark | Tok::CodeFence
                ) || b[l.0.start..].starts_with(b"```")
                    || b[l.0.start..].starts_with(b"~~~")
            });
            if !has_fence && !other && memchr::memchr(b'|', &b[r.start..end]).is_some() {
                self.table = Some((start, end));
                return;
            }
            out.push(Block {
                range: start..last,
                kind: BlockKind::Table,
            });
            self.table = None;
        }
        let Some((tr, tok)) = lead else {
            self.prev = None;
            return;
        };
        let header = self.prev.replace((r.start, tok));
        if tok == Tok::TableSep
            && let Some((hs, ht)) = header
            && !matches!(
                ht,
                Tok::HeadingMark
                    | Tok::QuoteMark
                    | Tok::ListMark
                    | Tok::CodeBlock
                    | Tok::CodeFence
                    | Tok::Math
            )
            && {
                let head = text[hs..r.start].trim_end_matches(['\n', '\r']);
                let n = crate::table::columns(head);
                n > 0 && n == crate::table::columns(&text[r.start..end])
            }
        {
            self.table = Some((hs, end));
            self.prev = None;
            return;
        }
        let tr = tr.start..tr.end.min(end);
        if has_fence {
            self.fence = Some((r.start, tok == Tok::CodeFence));
            return;
        }
        match tok {
            Tok::QuoteMark if self.callout_at.is_none() => {
                if let Some((_, kind, _)) = callout(&b[r.start..end]) {
                    self.callout_at = Some((
                        r.start,
                        end,
                        callout_group(&text[r.start + kind.start..r.start + kind.end]),
                    ));
                }
            }
            Tok::Math => {
                let q = trimmed(b, tr).start;
                if !b[q..].starts_with(b"$$") {
                    return;
                }
                match memchr::memmem::find(&b[q + 2..end], b"$$") {
                    None => self.math = Some((r.start, q + 2)),
                    Some(p) => {
                        let close = q + 2 + p;
                        if close > q + 2 && is_blank(&b[close + 2..end]) {
                            out.push(Block {
                                range: r.start..end,
                                kind: BlockKind::Math {
                                    source: trimmed(b, q + 2..close),
                                },
                            });
                        }
                    }
                }
            }
            Tok::Image if is_blank(&b[tr.end..end]) => {
                if let Some(kind) = image(b, tr) {
                    out.push(Block {
                        range: r.start..end,
                        kind,
                    });
                }
            }
            _ => {}
        }
    }

    fn finish(mut self) -> (Vec<Block>, Vec<Formula>) {
        let out = &mut self.out;
        if let Some((start, last)) = self.table {
            out.push(Block {
                range: start..last,
                kind: BlockKind::Table,
            });
        }
        if let Some((start, last, group)) = self.callout_at {
            out.push(Block {
                range: start..last,
                kind: BlockKind::Callout { group },
            });
        }
        if let Some((start, true)) = self.fence {
            out.push(Block {
                range: start..self.last_end,
                kind: BlockKind::Code { closed: false },
            });
        }
        let tables: Vec<Range<usize>> = out
            .iter()
            .filter(|x| x.kind == BlockKind::Table)
            .map(|x| x.range.clone())
            .collect();
        if !tables.is_empty() {
            self.inline.retain(|m| {
                !tables
                    .get(tables.partition_point(|t| t.end < m.0.start))
                    .is_some_and(|t| t.start <= m.0.start)
            });
        }
        (self.out, self.inline)
    }
}

fn inline_math(b: &[u8], mut at: usize, toks: &[(u32, Tok)], out: &mut Vec<Formula>) {
    let level = toks
        .iter()
        .find_map(|&(_, t)| match t {
            Tok::Heading(n) => Some(n),
            _ => None,
        })
        .filter(|_| toks.iter().any(|t| t.1 == Tok::HeadingMark))
        .unwrap_or(0);
    for &(len, t) in toks {
        let r = at..at + len as usize;
        at = r.end;
        if t != Tok::Math || b[r.clone()].contains(&b'\n') {
            continue;
        }
        let mut p = r.start;
        while p + 1 < r.end && b[p] == b'$' && b[p + 1] != b'$' {
            let Some(m) = crate::math::inline_end(b, p, r.end).filter(|m| m.end > p + 2) else {
                break;
            };
            out.push((p..m.end, level));
            p = m.end;
        }
    }
}

pub fn property(line: &str) -> Option<(Range<usize>, Range<usize>)> {
    let b = line.trim_end_matches(['\n', '\r']).as_bytes();
    if b.first()
        .is_none_or(|c| c.is_ascii_whitespace() || matches!(c, b'-' | b'#' | b'.'))
    {
        return None;
    }
    let c = (0..b.len())
        .find(|&i| b[i] == b':' && b.get(i + 1).is_none_or(|n| matches!(n, b' ' | b'\t')))?;
    Some((0..c + 1, trimmed(b, c + 1..b.len())))
}

fn strip_containers(b: &[u8], mut r: Range<usize>) -> Range<usize> {
    loop {
        let s = r.start;
        while r.start < r.end && matches!(b[r.start], b' ' | b'\t') {
            r.start += 1;
        }
        let t = &b[r.start..r.end];
        let gap = |k: usize| t.get(k).is_some_and(|c| matches!(c, b' ' | b'\t'));
        let digits = t.iter().take_while(|c| c.is_ascii_digit()).count();
        if t.first() == Some(&b'>') {
            r.start += 1;
        } else if matches!(t.first(), Some(b'-' | b'*' | b'+')) && gap(1) {
            r.start += 2;
        } else if (1..10).contains(&digits)
            && matches!(t.get(digits), Some(b'.' | b')'))
            && gap(digits + 1)
        {
            r.start += digits + 2;
        } else if [b"[ ]", b"[x]", b"[X]"].iter().any(|m| t.starts_with(*m)) && gap(3) {
            r.start += 4;
        }
        if r.start == s {
            return r;
        }
    }
}

fn attr_value(tag: &str, name: &str) -> Option<Range<usize>> {
    let b = tag.as_bytes();
    let n = name.len();
    (1..b.len().saturating_sub(n)).find_map(|i| {
        if !b[i - 1].is_ascii_whitespace() || !b[i..i + n].eq_ignore_ascii_case(name.as_bytes()) {
            return None;
        }
        let mut k = i + n;
        while b.get(k).is_some_and(u8::is_ascii_whitespace) {
            k += 1;
        }
        if b.get(k) != Some(&b'=') {
            return None;
        }
        k += 1;
        while b.get(k).is_some_and(u8::is_ascii_whitespace) {
            k += 1;
        }
        match b.get(k) {
            Some(&q @ (b'"' | b'\'')) => {
                let end = memchr::memchr(q, &b[k + 1..])?;
                Some(k + 1..k + 1 + end)
            }
            Some(_) => {
                let end = b[k..]
                    .iter()
                    .position(|c| c.is_ascii_whitespace() || matches!(c, b'>' | b'/'))
                    .unwrap_or(b.len() - k);
                Some(k..k + end)
            }
            None => None,
        }
    })
}

pub fn image_resize_at(
    text: &str,
    line: Range<usize>,
    w: u32,
    h: u32,
) -> Option<(Range<usize>, String)> {
    let b = text.as_bytes();
    let r = trimmed(b, line.start.min(b.len())..line.end.min(b.len()));
    let r = strip_containers(b, r);
    if let Some(BlockKind::Image { alt, wiki, .. }) = b[r.clone()]
        .starts_with(b"![")
        .then(|| image(b, r.clone()))
        .flatten()
    {
        return Some(crate::imgsize::resize(text, alt, wiki, w, h));
    }
    let tag = text.get(r.clone())?;
    if !(tag.len() > 4 && tag[..4].eq_ignore_ascii_case("<img") && tag.ends_with('>')) {
        return None;
    }
    let mut edits = Vec::new();
    match attr_value(tag, "width") {
        Some(v) => edits.push((v, w.to_string())),
        None => edits.push((4..4, format!(" width=\"{w}\""))),
    }
    if let Some(v) = attr_value(tag, "height") {
        edits.push((v, h.to_string()));
    }
    edits.sort_by_key(|e| std::cmp::Reverse(e.0.start));
    let mut new = tag.to_owned();
    for (range, s) in edits {
        new.replace_range(range, &s);
    }
    Some((r, new))
}

fn image(b: &[u8], r: Range<usize>) -> Option<BlockKind> {
    let t = &b[r.clone()];
    if t.starts_with(b"![[") && t.ends_with(b"]]") {
        let inner = r.start + 3..r.end - 2;
        let bar = memchr::memchr(b'|', &b[inner.clone()]).map_or(inner.end, |p| inner.start + p);
        let src = trimmed(b, inner.start..bar);
        let name = std::str::from_utf8(&b[src.clone()]).ok()?;
        let lower = name
            .split('#')
            .next()
            .unwrap_or(name)
            .trim_end()
            .to_ascii_lowercase();
        if [".excalidraw", ".excalidraw.md"]
            .iter()
            .any(|e| lower.ends_with(e))
        {
            return None;
        }
        if !crate::inline::is_image_target(name) {
            let (n, heading) = match memchr::memchr(b'#', &b[src.clone()]) {
                None => (src, None),
                Some(p) => (
                    trimmed(b, src.start..src.start + p),
                    Some(trimmed(b, src.start + p + 1..src.end)),
                ),
            };
            let heading = heading.filter(|h| !h.is_empty());
            if n.is_empty() || heading.as_ref().is_some_and(|h| b[h.start] == b'^') {
                return None;
            }
            return Some(BlockKind::Embed {
                name: n,
                heading,
                wiki: true,
            });
        }
        let src = memchr::memchr(b'#', &b[src.clone()])
            .map_or(src.clone(), |p| trimmed(b, src.start..src.start + p));
        return Some(BlockKind::Image {
            src,
            alt: trimmed(b, (bar + 1).min(inner.end)..inner.end),
            wiki: true,
        });
    }
    let mut depth = 0usize;
    let mid = r.start
        + 1
        + t[1..].iter().position(|&c| {
            depth = match c {
                b'[' => depth + 1,
                b']' => depth - 1,
                _ => depth,
            };
            c == b']' && depth == 0
        })?;
    let inner = trimmed(b, mid + 2..r.end - 1);
    let src = if b.get(inner.start) == Some(&b'<') {
        let close =
            memchr::memchr(b'>', &b[inner.clone()]).map_or(inner.end, |p| inner.start + p + 1);
        inner.start..close
    } else {
        inner.start
            ..std::str::from_utf8(&b[inner.start..r.end])
                .ok()
                .and_then(crate::spaced::spaced_dest)
                .or_else(|| b[inner.clone()].iter().position(u8::is_ascii_whitespace))
                .map_or(inner.end, |p| inner.start + p)
    };
    let bare = if b.get(src.start) == Some(&b'<') {
        src.start + 1..src.end.saturating_sub(1).max(src.start + 1)
    } else {
        src.clone()
    };
    let hash = memchr::memchr(b'#', &b[bare.clone()]).map(|p| bare.start + p);
    let name = bare.start..hash.unwrap_or(bare.end);
    if std::str::from_utf8(&b[name.clone()])
        .ok()
        .and_then(crate::embed::note_path)
        .is_some_and(|p| !p.to_ascii_lowercase().ends_with(".excalidraw"))
    {
        let heading = hash.map(|h| h + 1..bare.end).filter(|h| !h.is_empty());
        if heading.as_ref().is_some_and(|h| b[h.start] == b'^') {
            return None;
        }
        return Some(BlockKind::Embed {
            name,
            heading,
            wiki: false,
        });
    }
    Some(BlockKind::Image {
        src,
        alt: r.start + 2..mid,
        wiki: false,
    })
}

pub fn heading_section(text: &str, name: &str, at: Option<usize>) -> Option<Range<usize>> {
    let want = name.trim().to_lowercase();
    let slug = comrak::Anchorizer::new().anchorize(name.trim());
    let mut heads: Vec<(usize, usize, bool)> = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    let mut pos = 0;
    for line in text.split_inclusive('\n') {
        let start = pos;
        pos += line.len();
        let l = line.trim_end_matches(['\n', '\r']);
        let t = l.trim_start_matches(' ');
        let tb = t.as_bytes();
        if l.len() - t.len() > 3 {
            continue;
        }
        if let Some(&c) = tb.first().filter(|c| matches!(c, b'`' | b'~')) {
            let n = tb.iter().take_while(|&&x| x == c).count();
            if n >= 3 {
                match fence {
                    None => fence = Some((c, n)),
                    Some((fc, fnum)) if fc == c && n >= fnum && t[n..].trim().is_empty() => {
                        fence = None;
                    }
                    _ => {}
                }
                continue;
            }
        }
        let level = tb.iter().take_while(|&&c| c == b'#').count();
        if fence.is_some()
            || !(1..=6).contains(&level)
            || !matches!(tb.get(level), None | Some(b' ' | b'\t'))
        {
            continue;
        }
        let title = t[level..].trim().trim_end_matches('#').trim();
        heads.push((
            start,
            level,
            title.to_lowercase() == want || comrak::Anchorizer::new().anchorize(title) == slug,
        ));
    }
    let i = heads
        .iter()
        .position(|h| h.2)
        .or_else(|| heads.iter().position(|h| Some(h.0) == at))?;
    let (start, level, _) = heads[i];
    Some(
        start
            ..heads[i + 1..]
                .iter()
                .find(|h| h.1 <= level)
                .map_or(text.len(), |h| h.0 - 1),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn lines_of_quote_and_cite_callouts_are_found() {
        let t = "p\n> [!QUOTE] Title\n> body\n>\n> more\n\n> [!note]\n> n\n> plain\n> [!cite]-\n> c\nafter\n";
        let at = |s: &str| super::in_quote_callout(t, t.find(s).expect("line"));
        assert!(at("[!QUOTE]") && at("body") && at("more"));
        assert!(!at("p\n") && !at("n\n> plain") && !at("plain") && !at("after"));
        assert!(at("> c") && at("[!cite]"));
        let t = "> [!note]\n> > [!quote]\n> > inner\n> outer\n\n> [!quote]\n> > nested\n";
        let at = |s: &str| super::in_quote_callout(t, t.find(s).expect("line"));
        assert!(at("> > [!quote]") && at("inner") && at("nested"));
        assert!(!at("[!note]") && !at("outer"), "the outer note callout");
        assert_eq!(super::callout_marker("> [!QUOTE]- Title"), Some(2..11));
        assert_eq!(super::callout_marker("> plain"), None);
        assert_eq!(super::callout_kind("> > [!Quote] x"), Some("Quote"));
        assert!(
            !super::in_quote_callout("> [!quote]\n", 99),
            "past the end: last line"
        );
    }

    use super::*;

    fn shown(line: &str) -> String {
        let mut spans = Vec::new();
        crate::highlight(line, &mut spans);
        let toks: Vec<(u32, Tok)> = spans
            .iter()
            .map(|s| (s.range.len() as u32, s.tok))
            .collect();
        let mut m = Vec::new();
        marks(line, &toks, &mut m);
        line.char_indices()
            .filter_map(|(i, c)| {
                match m
                    .iter()
                    .filter(|(r, _)| r.contains(&i))
                    .map(|x| x.1)
                    .find(|k| !matches!(k, Mark::Heading(_)))
                {
                    Some(Mark::Hide) => None,
                    Some(Mark::Glyph(g)) => Some(g),
                    _ => Some(c),
                }
            })
            .collect()
    }

    #[test]
    fn conceals_inline_markers() {
        assert_eq!(shown("# Title"), "Title");
        assert_eq!(shown("### Three ###"), "Three ");
        assert_eq!(shown("**b** and *i* ~~s~~ ==h=="), "b and i s h");
        assert_eq!(shown("a `code` b"), "a code b");
        assert_eq!(shown("[text](http://x \"t\") and [r][ref]."), "text and r.");
        assert_eq!(shown("[a][] b [c](u)[d](v) e"), "a b cd e");
        assert_eq!(shown("**[bold link](u)** x"), "bold link x");
        assert_eq!(shown("[[Note|alias]] [[Other#H]]"), "alias Other#H");
        assert_eq!(
            shown("bare https://x.org stays"),
            "bare https://x.org stays"
        );
        assert_eq!(shown("\\*not em\\*"), "*not em*");
        assert_eq!(shown("# "), " ", "a line of markers only keeps a char");
        assert_eq!(shown("#"), "#");
    }

    #[test]
    fn inline_html_tags_hide_and_style_their_text() {
        let line = "press <kbd>Ctrl</kbd>+<kbd>C</kbd>, x<sup>2</sup> <span>s</span> <kbd>open";
        assert_eq!(shown(line), "press Ctrl+C, x2 <span>s</span> <kbd>open");
        fn styled(line: &str) -> Vec<(&str, crate::model::Style)> {
            let mut spans = Vec::new();
            crate::highlight(line, &mut spans);
            let toks: Vec<(u32, Tok)> = spans
                .iter()
                .map(|s| (s.range.len() as u32, s.tok))
                .collect();
            let mut m = Vec::new();
            marks(line, &toks, &mut m);
            m.into_iter()
                .filter_map(|(r, k)| {
                    if let Mark::Html(s) = k {
                        Some((&line[r], s))
                    } else {
                        None
                    }
                })
                .collect()
        }
        use crate::model::Style;
        assert_eq!(
            styled(line),
            [("Ctrl", Style::KBD), ("C", Style::KBD), ("2", Style::SUP)]
        );
        assert_eq!(
            styled("x <b>a <i>b</i></b>"),
            [("a <i>b</i>", Style::BOLD), ("b", Style::ITALIC)]
        );
        assert_eq!(
            styled("<kbd>K</kbd> at the line start"),
            [("K", Style::KBD)]
        );
        let (mut spans, mut m) = (Vec::new(), Vec::new());
        crate::highlight("<kbd>K</kbd>", &mut spans);
        let toks: Vec<(u32, Tok)> = spans
            .iter()
            .map(|s| (s.range.len() as u32, s.tok))
            .collect();
        marks_with("<kbd>K</kbd>", &toks, false, &mut m);
        assert!(m.is_empty(), "module off: the tags stay as written");
    }

    fn box_lines(text: &str) -> Vec<usize> {
        let mut h = crate::IncrementalHighlighter::new();
        h.update(text);
        let (mut lines, mut n) = (Vec::new(), 0);
        h.for_each_line(|r, toks| {
            n += 1;
            let mut m = Vec::new();
            marks_with(&text[r], toks, false, &mut m);
            if m.iter().any(|x| matches!(x.1, Mark::Glyph('☐' | '☑'))) {
                lines.push(n);
            }
        });
        lines
    }

    fn comrak_task_lines(text: &str) -> Vec<usize> {
        let arena = comrak::Arena::new();
        let root = comrak::parse_document(&arena, text, &crate::parse::options());
        root.descendants()
            .filter(|n| matches!(n.data().value, comrak::nodes::NodeValue::TaskItem(_)))
            .map(|n| n.data().sourcepos.start.line)
            .collect()
    }

    #[test]
    fn task_boxes_only_on_lines_comrak_parses_as_task_items() {
        for text in [
            "top\n- [a] note\n-[ ] x\n1.[ ] y\n\npara\n\n    - [ ] indented\n\n```\n- [ ] code\n```\n",
            "- [ ] a\n  - [x] nested\n\n    - [ ] deeper\n",
            "para\n    - [ ] continuation\n",
            "- item\n\n      - [ ] code in item\n",
            "\t- [ ] tab code\n",
            "    code\n- [ ] after code\n",
            "- a\n\n  b\n\n    - [ ] nested after para\n",
            "- a\n\nplain\n\n    - [ ] code again\n",
            "~~~\n- [ ] fenced\n~~~\n- [x] real\n",
            "> - [ ] quoted\n",
            "1. [ ] one\n   - [x] sub\n",
            "> para\n>     - [ ] x\n",
            ">\n>     - [ ] x\n",
            "> - a\n>\n>       - [ ] x\n",
            "> - a\n>   - [ ] nested\n",
        ] {
            assert_eq!(box_lines(text), comrak_task_lines(text), "{text:?}");
        }
    }

    #[test]
    fn draws_block_markers_as_glyphs() {
        assert_eq!(shown("- item"), "• item");
        assert_eq!(
            shown("  * [ ] todo"),
            "  ☐ todo",
            "a task item shows its box, not the bullet"
        );
        assert_eq!(shown("+ [x] done"), "☑ done");
        assert_eq!(shown("- [link](u)"), "• link");
        assert_eq!(shown("1. first"), "1. first");
        assert_eq!(
            shown("1. [x] done"),
            "1. ☑ done",
            "a numbered task item keeps its number"
        );
        assert_eq!(shown("2) [ ] todo"), "2) ☐ todo");
        assert_eq!(
            shown("1. [x]done"),
            "1. [x]done",
            "no box without the space after it"
        );
        assert_eq!(shown("> quote"), "│ quote");
        assert_eq!(shown("---\n"), "───\n");
    }

    fn line_marks(text: &str, prefix: &str) -> Vec<(Range<usize>, Mark)> {
        let mut h = crate::IncrementalHighlighter::new();
        h.update(text);
        let mut m = Vec::new();
        let mut done = false;
        h.for_each_line(|r, t| {
            if !done && text[r.clone()].starts_with(prefix) {
                done = true;
                marks(&text[r], t, &mut m);
            }
        });
        m
    }

    #[test]
    fn heading_mark_covers_the_line_and_code_lines_have_none() {
        let text = "## Two\n```\n# not a heading **x**\n```\n";
        assert_eq!(
            line_marks(text, "## Two"),
            [(0..6, Mark::Heading(2)), (0..3, Mark::Hide)]
        );
        assert!(
            line_marks(text, "# not").is_empty(),
            "a fenced code line is shown as it is"
        );
    }

    #[test]
    fn image_resize_rewrites_quoted_listed_and_html_images() {
        let apply = |t: &str, w: u32, h: u32| {
            let (r, new) = super::image_resize_at(t, 0..t.len(), w, h).expect(t);
            let mut t = t.to_owned();
            t.replace_range(r, &new);
            t
        };
        assert_eq!(apply("> ![a|300](x.png)\n", 120, 60), "> ![a|120](x.png)\n");
        assert_eq!(apply("- ![a](x.png)\n", 120, 60), "- ![a|120](x.png)\n");
        assert_eq!(
            apply("> - [ ] ![[x.png|9x9]]", 120, 60),
            "> - [ ] ![[x.png|120x60]]"
        );
        assert_eq!(apply("1. ![[x.png]]", 120, 60), "1. ![[x.png|120]]");
        assert_eq!(
            apply("<img src=\"x.png\" width=\"300\" height='150'>", 120, 60),
            "<img src=\"x.png\" width=\"120\" height='60'>"
        );
        assert_eq!(
            apply("> <IMG SRC=x.png WIDTH=300px/>", 120, 60),
            "> <IMG SRC=x.png WIDTH=120/>"
        );
        assert_eq!(
            apply("<img src=\"x.png\">", 120, 60),
            "<img width=\"120\" src=\"x.png\">"
        );
        assert_eq!(
            super::image_resize_at("text ![a](x.png)", 0..16, 1, 1),
            None
        );
    }

    fn blocks_of(text: &str) -> Vec<(&str, String)> {
        let mut h = crate::IncrementalHighlighter::new();
        h.update(text);
        blocks(&h)
            .into_iter()
            .map(|b| {
                let k = match b.kind {
                    BlockKind::Math { source } => text[source].to_string(),
                    BlockKind::Image { src, alt, wiki } => format!(
                        "{}|{}{}",
                        &text[src],
                        &text[alt],
                        if wiki { " wiki" } else { "" }
                    ),
                    BlockKind::Code { closed } => {
                        if closed { "code" } else { "open code" }.to_string()
                    }
                    BlockKind::Embed { name, heading, .. } => format!(
                        "embed {}{}",
                        &text[name],
                        heading.map_or(String::new(), |h| format!("#{}", &text[h]))
                    ),
                    BlockKind::Table => "table".to_string(),
                    BlockKind::Callout { group } => format!("callout {group}"),
                    BlockKind::FrontMatter => "front matter".to_string(),
                };
                (&text[b.range], k)
            })
            .collect()
    }

    #[test]
    fn finds_display_math_images_and_fences_on_their_own_lines() {
        let text = "a\n$$\nx^2\n  + y\n$$\n\n$$ e = m c^2 $$\r\n![alt text](pics/a.png \"t\")\n  ![[b.png|200]]  \n```rs\nfn a() {}\n```\nz\n";
        assert_eq!(
            blocks_of(text),
            [
                ("$$\nx^2\n  + y\n$$", "x^2\n  + y".to_string()),
                ("$$ e = m c^2 $$", "e = m c^2".to_string()),
                (
                    "![alt text](pics/a.png \"t\")",
                    "pics/a.png|alt text".to_string()
                ),
                ("  ![[b.png|200]]  ", "b.png|200 wiki".to_string()),
                ("```rs\nfn a() {}\n```", "code".to_string()),
            ]
        );
    }

    #[test]
    fn wiki_image_src_drops_the_fragment() {
        assert_eq!(
            blocks_of("![[My Pics/img 1.png#x|200]]\n![[v1.2 b.png#y]]\n"),
            [
                (
                    "![[My Pics/img 1.png#x|200]]",
                    "My Pics/img 1.png|200 wiki".to_string()
                ),
                ("![[v1.2 b.png#y]]", "v1.2 b.png| wiki".to_string()),
            ]
        );
    }

    #[test]
    fn callouts_show_their_type_as_a_label() {
        assert_eq!(shown("> [!note] Title"), "│ note Title");
        assert_eq!(
            shown("> [!WARNING]- Careful **now**"),
            "│ WARNING Careful now"
        );
        assert_eq!(shown("> > [!tip]+"), "│ │ tip");
        assert_eq!(shown("> [!not a type] x"), "│ [!not a type] x");
        assert_eq!(shown("[!note] not quoted"), "[!note] not quoted");
        assert!(
            line_marks("```\n> [!note] x\n```\n", "> [!").is_empty(),
            "not in fenced code"
        );
        let m = line_marks("> [!Bug] x\n", ">");
        assert_eq!(
            m.iter().find(|x| matches!(x.1, Mark::Callout(_))),
            Some(&(4..7, Mark::Callout(4))),
            "{m:?}"
        );
        assert_eq!(callout_group("Danger"), 4);
        assert_eq!(callout_group("whatever"), 0);
    }

    #[test]
    fn finds_callouts_through_their_quoted_lines() {
        let text =
            "p\n> [!note] T\n> body\n>\n> ```\n> x\n> ```\nafter\n> plain quote\n> [!quote]\n";
        assert_eq!(
            blocks_of(text),
            [
                (
                    "> [!note] T\n> body\n>\n> ```\n> x\n> ```",
                    "callout 0".to_string()
                ),
                ("> [!quote]", "callout 6".to_string())
            ]
        );
    }

    #[test]
    fn a_table_ends_at_a_line_that_starts_another_block() {
        for after in [
            "> [!note] a | b",
            "# h | x",
            "- a | b",
            "1. a | b",
            "```x|y",
        ] {
            let text = format!("| a | b |\n|---|---|\n| 1 | 2 |\n{after}\n");
            let b = blocks_of(&text);
            assert_eq!(
                b.first(),
                Some(&("| a | b |\n|---|---|\n| 1 | 2 |", "table".to_string())),
                "{after:?}"
            );
        }
        let text = "| a | b |\n|---|---|\nc | d\n";
        assert_eq!(
            blocks_of(text),
            [("| a | b |\n|---|---|\nc | d", "table".to_string())],
            "a row without outer pipes goes on"
        );
    }

    #[test]
    fn finds_tables_outside_quotes_lists_and_fences() {
        let text = "p\n| a | b |\n|---|---|\n| 1 | 2 |\nafter\n\n> | q |\n> |---|\n- | l |\n  |---|\n```\n| f |\n|---|\n```\n# h | i\n|-|-|\n\n| x | y |\n|---|\nc | d\r\n-|-\r\ne | f\r\n";
        assert_eq!(
            blocks_of(text),
            [
                ("| a | b |\n|---|---|\n| 1 | 2 |", "table".to_string()),
                ("```\n| f |\n|---|\n```", "code".to_string()),
                ("c | d\r\n-|-\r\ne | f", "table".to_string())
            ],
            "a table ends at a line without a pipe; none in quotes, list items, fences, under a heading, or with a short delimiter row"
        );
    }

    fn math_of(text: &str) -> Vec<&str> {
        let mut h = crate::IncrementalHighlighter::new();
        h.update(text);
        scan(&h).1.into_iter().map(|r| &text[r.0]).collect()
    }

    #[test]
    fn finds_inline_math_on_one_line_outside_code() {
        assert_eq!(math_of("a $x^2$ b and $y$\n"), ["$x^2$", "$y$"]);
        assert_eq!(
            math_of("so $ x $ done\r\nnext $z$\r\n"),
            ["$ x $", "$z$"],
            "spaced as Typst writes it, CRLF"
        );
        assert_eq!(
            math_of("see $a$$b$ now\n"),
            ["$a$", "$b$"],
            "two formulas back to back"
        );
        assert_eq!(
            math_of("| $a$ | b |\n|---|---|\n| $c$ | d |\n\n$e$\n"),
            ["$e$"],
            "none in tables"
        );
        for text in [
            "costs $5 and $10\n",
            "echo $HOME and $PATH\n",
            "`$x$` code\n",
            "\\$x$ escaped\n",
            "```\n$x$\n```\n",
            "$$x$$ display\n",
            "$$\n$x$\n$$\n",
            "$a +\nb$ two lines\n",
            "$ 5 and $ 10\n",
        ] {
            assert_eq!(math_of(text), Vec::<&str>::new(), "{text:?}");
        }
    }

    #[test]
    fn finds_front_matter_at_the_text_start_only() {
        assert_eq!(
            blocks_of("---\ntitle: T\ntags: [a]\n---\n# H\n").first(),
            Some(&("---\ntitle: T\ntags: [a]\n---", "front matter".to_string()))
        );
        assert_eq!(
            blocks_of("---\r\na: 1\r\n...\r\nx\r\n"),
            [("---\r\na: 1\r\n...", "front matter".to_string())],
            "CRLF, `...` closes"
        );
        for text in [
            "x\n---\na: 1\n---\n",
            "---\na: 1\n",
            "\u{feff}---\na: 1\n---\n",
        ] {
            assert!(
                blocks_of(text).iter().all(|b| b.1 != "front matter"),
                "{text:?}"
            );
        }
        assert_eq!(
            math_of("---\nprice: $x$\n---\n"),
            Vec::<&str>::new(),
            "no formulas in front matter"
        );
    }

    #[test]
    fn splits_front_matter_lines_into_key_and_value() {
        let p = |l: &'static str| property(l).map(|(k, v)| (&l[k], &l[v]));
        assert_eq!(p("title: My note\n"), Some(("title:", "My note")));
        assert_eq!(p("url: http://x.org\r\n"), Some(("url:", "http://x.org")));
        assert_eq!(p("tags:"), Some(("tags:", "")));
        for l in [
            "  nested: x",
            "- item",
            "# comment: x",
            "a:b",
            "---",
            "plain",
        ] {
            assert_eq!(p(l), None, "{l:?}");
        }
    }

    #[test]
    fn heading_sections_end_before_the_next_heading_of_their_level() {
        let text = "intro\n# A\na1\n## A 1 ##\ndeep\n```\n# not a heading\n```\n# B\nb1\n";
        let sec = |name: &str, at: Option<usize>| heading_section(text, name, at).map(|r| &text[r]);
        assert_eq!(
            sec("A", None),
            Some("# A\na1\n## A 1 ##\ndeep\n```\n# not a heading\n```")
        );
        assert_eq!(
            sec("a 1", None),
            Some("## A 1 ##\ndeep\n```\n# not a heading\n```"),
            "any case, closing hashes dropped"
        );
        assert_eq!(
            sec("a-1", None),
            Some("## A 1 ##\ndeep\n```\n# not a heading\n```"),
            "the slug"
        );
        assert_eq!(
            sec("B", None),
            Some("# B\nb1\n"),
            "the last one runs to the text end"
        );
        assert_eq!(
            sec("not a heading", None),
            None,
            "fenced code has no headings"
        );
        assert_eq!(
            sec("Renamed", text.find("# B")),
            Some("# B\nb1\n"),
            "a heading renamed meanwhile, found by its line"
        );
        assert_eq!(sec("Renamed", Some(0)), None, "that line is no heading");
    }

    #[test]
    fn finds_note_embeds_alone_on_their_line() {
        let text = "![[Note]]\n  ![[Other note#Some heading|alias]] \n![[A#]]\n![[B#^id]]\n![[c.png]]\n![[d.typ]]\n![[e.PDF]]\n![[g.pdf#page=2]]\n![[f.excalidraw]]\nsee ![[Note]]\n> ![[Q]]\n```\n![[InFence]]\n```\n";
        assert_eq!(
            blocks_of(text),
            [
                ("![[Note]]", "embed Note".to_string()),
                (
                    "  ![[Other note#Some heading|alias]] ",
                    "embed Other note#Some heading".to_string()
                ),
                ("![[A#]]", "embed A".to_string()),
                ("![[c.png]]", "c.png| wiki".to_string()),
                ("![[d.typ]]", "embed d.typ".to_string()),
                ("![[e.PDF]]", "embed e.PDF".to_string()),
                ("![[g.pdf#page=2]]", "embed g.pdf#page=2".to_string()),
                ("```\n![[InFence]]\n```", "code".to_string()),
            ],
            "block references, drawings, embeds after text, in quotes and fences are no embed blocks"
        );
    }

    #[test]
    fn leaves_inline_quoted_and_embedded_things_alone() {
        let text = "x $$a$$ y\nsee ![i](a.png)\n![[d.excalidraw]]\n$$a$$ b\n```\n$$\n![i](a.png)\n```\n> ```\n> q\n> ```\n$$\nopen\n";
        assert_eq!(
            blocks_of(text),
            [("```\n$$\n![i](a.png)\n```", "code".to_string())]
        );
        assert_eq!(
            blocks_of("t\n```py\nx\n"),
            [("```py\nx", "open code".to_string())],
            "an open fence runs to the end"
        );
        assert_eq!(
            blocks_of("![](<my pic.png>)\n"),
            [("![](<my pic.png>)", "<my pic.png>|".to_string())]
        );
        assert_eq!(
            blocks_of("![see [x](y) here](a.png)\n"),
            [(
                "![see [x](y) here](a.png)",
                "a.png|see [x](y) here".to_string()
            )]
        );
        assert_eq!(
            blocks_of("  $$\nx\n$$\n\n$$\ny\n$$\n"),
            [
                ("  $$\nx\n$$", "x".to_string()),
                ("$$\ny\n$$", "y".to_string())
            ]
        );
        assert_eq!(
            blocks_of("$$\n\nA + B = C\n\n$$\n"),
            [("$$\n\nA + B = C\n\n$$", "A + B = C".to_string())]
        );
        for t in [
            "> ```\n> q\n> ```\nt\n```\nc\n```\nafter\n",
            "- ```\n  x\n  ```\nt\n```\nc\n```\nafter\n",
        ] {
            assert_eq!(blocks_of(t), [("```\nc\n```", "code".to_string())], "{t:?}");
        }
    }

    fn apply(r: Rescan, blocks: &mut Vec<Block>, inline: &mut Vec<Formula>) {
        let i0 = blocks.partition_point(|b| b.range.start < r.from);
        let i1 = blocks.partition_point(|b| b.range.start < r.old_end);
        blocks[i1..].iter_mut().for_each(|b| b.shift(r.delta));
        blocks.splice(i0..i1, r.blocks);
        let i0 = inline.partition_point(|f| f.0.start < r.from);
        let i1 = inline.partition_point(|f| f.0.start < r.old_end);
        let d = r.delta;
        inline[i1..]
            .iter_mut()
            .for_each(|f| f.0 = (f.0.start as isize + d) as usize..(f.0.end as isize + d) as usize);
        inline.splice(i0..i1, r.inline);
    }

    #[test]
    fn incremental_scan_equals_a_full_scan_after_every_edit() {
        let mut text = String::from("---\na: 1\n---\n");
        for i in 0..60 {
            text.push_str(&format!(
                "## H {i} $x$\n\nText $a_{i}$ and $b$.\n\n| a | b |\n|-|-|\n| {i} | $y$ |\n\n$$\nx^{i}\n$$\n\n```rust\nfn f() {{}}\n```\n\n> [!note] t\n> body\n\n![](p{i}.png)\n\n"
            ));
        }
        let snippets = [
            "```\n",
            "$$\n",
            "| q |\n|-|\n",
            "\n\n",
            "x",
            "> [!tip]\n",
            "$z$",
            "---\n",
            "# ",
        ];
        let mut h = crate::IncrementalHighlighter::new();
        let mut sc = Scanner::default();
        h.update(&text);
        let (mut blocks, mut inline) = (Vec::new(), Vec::new());
        apply(sc.update(&h), &mut blocks, &mut inline);
        let mut seed: u64 = 7;
        let mut rnd = |n: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n.max(1)
        };
        let (mut partial, mut rescanned) = (0usize, 0usize);
        for step in 0..600 {
            let mut at = rnd(text.len() + 1);
            while !text.is_char_boundary(at) {
                at -= 1;
            }
            if rnd(3) == 0 {
                let mut end = (at + rnd(12)).min(text.len());
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                text.replace_range(at..end, "");
            } else {
                text.insert_str(at, snippets[rnd(snippets.len())]);
            }
            h.update(&text);
            let r = sc.update(&h);
            if r.old_end != usize::MAX {
                partial += 1;
                rescanned += r.old_end - r.from;
            }
            apply(r, &mut blocks, &mut inline);
            let (want_b, want_i) = scan(&h);
            assert_eq!(blocks, want_b, "step {step}");
            assert_eq!(inline, want_i, "step {step}");
        }
        assert!(
            sc.update(&h).blocks.is_empty(),
            "no edit, nothing rescanned"
        );
        assert!(partial > 400, "most edits rescan a part: {partial} of 600");
        assert!(
            rescanned / partial < text.len() / 10,
            "a part is small: {} bytes of {}",
            rescanned / partial,
            text.len()
        );
    }

    #[test]
    #[ignore]
    fn bench_blocks_per_edit() {
        for kb in [100, 1024] {
            let mut text = String::new();
            let mut i = 0;
            while text.len() < kb * 1024 {
                text.push_str(&format!("## Section {i}\n\nParagraph {i} with **bold** text and $x$.\n\n$$\nx_{i}^2\n$$\n\n```rust\nfn f{i}() {{}}\n```\n\n| a | b |\n|-|-|\n| {i} | 2 |\n\n- [ ] task {i}\n\n"));
                i += 1;
            }
            let mut h = crate::IncrementalHighlighter::new();
            let mut sc = Scanner::default();
            h.update(&text);
            sc.update(&h);
            let (mut full, mut part) = (Vec::new(), Vec::new());
            for k in 0..200 {
                let at = text.len() / 2 + k;
                text.insert(at, 'a');
                h.update(&text);
                let t = std::time::Instant::now();
                std::hint::black_box(sc.update(&h));
                part.push(t.elapsed());
                let t = std::time::Instant::now();
                std::hint::black_box(scan(&h));
                full.push(t.elapsed());
            }
            full.sort();
            part.sort();
            eprintln!(
                "{kb} KB, {} lines: blocks per edit, full scan {:?} -> rescan {:?} (medians)",
                text.lines().count(),
                full[100],
                part[100]
            );
        }
    }

    #[test]
    fn kbd_spans_are_the_text_between_paired_tags() {
        let l = "a <kbd>Ctrl</kbd>+<KBD>C</KBD> <kbd>open <b>x</b>";
        let got: Vec<&str> = kbd_spans(l).into_iter().map(|r| &l[r]).collect();
        assert_eq!(got, ["Ctrl", "C"]);
    }

    #[test]
    fn inline_math_in_a_heading_carries_its_level() {
        let mut h = crate::IncrementalHighlighter::new();
        h.update("## T $x^2$\n\nb $y$\n");
        assert_eq!(scan(&h).1, [(5..10, 2), (14..17, 0)]);
    }
}
