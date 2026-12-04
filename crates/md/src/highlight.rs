use std::ops::Range;

mod inline;
mod window;
pub use window::WindowHighlighter;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tok {
    Text,
    HeadingMark,
    Heading(u8),
    Bold,
    Italic,
    BoldItalic,
    Strike,
    Code,
    CodeFence,
    CodeBlock,
    LinkText,
    LinkUrl,
    WikiLink,
    Image,
    ListMark,
    TaskMark,
    QuoteMark,
    Rule,
    Html,
    Math,
    Tag,
    FrontMatter,
    Footnote,
    Escape,
    Comment,
    Highlight,
    TableSep,
    MarkupPunct,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HlSpan {
    pub range: Range<usize>,
    pub tok: Tok,
}

pub fn highlight(text: &str, out: &mut Vec<HlSpan>) {
    out.clear();
    let mut h = Hl {
        s: text,
        b: text.as_bytes(),
        out,
        pos: 0,
        state: State::Normal,
        in_table: false,
        line_end: 0,
    };
    h.run();
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum State {
    Normal,
    Fence { ch: u8, len: usize, quote: bool },
    Math,
    HtmlComment,
    PercentComment,
}

struct Hl<'a, 'o> {
    s: &'a str,
    b: &'a [u8],
    out: &'o mut Vec<HlSpan>,
    pos: usize,
    state: State,
    in_table: bool,
    line_end: usize,
}

const fn specials() -> [bool; 256] {
    let mut t = [false; 256];
    let list = b"\\`*_~=[!<$#%h|";
    let mut i = 0;
    while i < list.len() {
        t[list[i] as usize] = true;
        i += 1;
    }
    t
}
static SPECIAL: [bool; 256] = specials();

#[inline]
fn is_ws(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r')
}

#[inline]
fn is_alnum_or_high(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c >= 0x80
}

fn combine(base: Tok, add: Tok) -> Tok {
    match (base, add) {
        (Tok::Bold, Tok::Italic)
        | (Tok::Italic, Tok::Bold)
        | (Tok::BoldItalic, Tok::Bold | Tok::Italic) => Tok::BoldItalic,
        (_, x) => x,
    }
}

impl<'a, 'o> Hl<'a, 'o> {
    #[inline]
    fn emit(&mut self, end: usize, tok: Tok) {
        if end <= self.pos {
            return;
        }
        match self.out.last_mut() {
            Some(l) if l.tok == tok && l.range.end == self.pos => l.range.end = end,
            _ => self.out.push(HlSpan {
                range: self.pos..end,
                tok,
            }),
        }
        self.pos = end;
    }

    fn task_box(&mut self, p: usize, le: usize) -> usize {
        let b = self.b;
        let t = self.skip_ws(p, le);
        if t + 3 <= le
            && b[t] == b'['
            && matches!(b[t + 1], b' ' | b'x' | b'X')
            && b[t + 2] == b']'
            && (t + 3 == le || matches!(b[t + 3], b' ' | b'\t'))
        {
            self.emit(t, Tok::Text);
            self.emit(t + 3, Tok::TaskMark);
            return t + 3;
        }
        p
    }

    fn skip_ws(&self, mut i: usize, e: usize) -> usize {
        while i < e && matches!(self.b[i], b' ' | b'\t') {
            i += 1;
        }
        i
    }

    fn run(&mut self) {
        let n = self.b.len();
        let mut ls = 0;
        if let Some(end) = self.front_matter_end() {
            self.emit(end, Tok::FrontMatter);
            ls = end;
        }
        while ls < n {
            let nl = memchr::memchr(b'\n', &self.b[ls..]).map(|p| ls + p);
            let end = nl.map_or(n, |p| p + 1);
            let mut le = nl.unwrap_or(n);
            if le > ls && self.b[le - 1] == b'\r' {
                le -= 1;
            }
            self.line_end = le;
            self.line(ls, le, end);
            ls = end;
        }
        self.emit(n, Tok::Text);
    }

    fn front_matter_end(&self) -> Option<usize> {
        let b = self.b;
        if !b.starts_with(b"---") {
            return None;
        }
        let nl = memchr::memchr(b'\n', b)?;
        if !b[3..nl].iter().all(|&c| matches!(c, b' ' | b'\t' | b'\r')) {
            return None;
        }
        let mut ls = nl + 1;
        while ls < b.len() {
            let e = memchr::memchr(b'\n', &b[ls..]).map_or(b.len(), |p| ls + p);
            let line = self.s[ls..e].trim_end();
            if line == "---" || line == "..." {
                return Some((e + 1).min(b.len()));
            }
            ls = e + 1;
        }
        None
    }

    fn quote_prefix(&mut self, ls: usize, le: usize) -> usize {
        let mut p = ls;
        loop {
            let q = self.skip_ws(p, le);
            if q < le && self.b[q] == b'>' {
                self.emit(q, Tok::CodeBlock);
                self.emit(q + 1, Tok::QuoteMark);
                p = q + 1;
            } else {
                return p;
            }
        }
    }

    fn line(&mut self, ls: usize, le: usize, end: usize) {
        match self.state {
            State::Fence { ch, len, quote } => {
                let cs = if quote { self.quote_prefix(ls, le) } else { ls };
                let q = self.skip_ws(cs, le);
                let run = self.b[q..le].iter().take_while(|&&c| c == ch).count();
                if run >= len && self.s[q + run..le].trim().is_empty() {
                    self.emit(end, Tok::CodeFence);
                    self.state = State::Normal;
                } else {
                    self.emit(end, Tok::CodeBlock);
                }
            }
            State::Math => {
                self.emit(end, Tok::Math);
                if memchr::memmem::find(&self.b[ls..le], b"$$").is_some() {
                    self.state = State::Normal;
                }
            }
            State::HtmlComment | State::PercentComment => {
                let pat: &[u8] = if self.state == State::HtmlComment {
                    b"-->"
                } else {
                    b"%%"
                };
                match memchr::memmem::find(&self.b[ls..le], pat) {
                    Some(p) => {
                        self.emit(ls + p + pat.len(), Tok::Comment);
                        self.state = State::Normal;
                        self.in_table = false;
                        self.inline(self.pos, le, Tok::Text, 0);
                        self.emit_eol(end);
                    }
                    None => self.emit(end, Tok::Comment),
                }
            }
            State::Normal => self.block_line(ls, le, end),
        }
    }

    fn is_delim_row(&self, s: usize, e: usize) -> bool {
        let l = &self.b[s..e];
        l.contains(&b'-')
            && l.contains(&b'|')
            && l.iter()
                .all(|&c| matches!(c, b'|' | b'-' | b':' | b' ' | b'\t' | b'\r'))
    }

    fn block_line(&mut self, ls: usize, le: usize, end: usize) {
        let b = self.b;
        let j = self.skip_ws(ls, le);
        if j >= le {
            self.in_table = false;
            self.emit(end, Tok::Text);
            return;
        }
        let first = b[j];
        if matches!(first, b'-' | b'*' | b'_') {
            let mut cnt = 0;
            let mut ok = true;
            for &c in &b[j..le] {
                if c == first {
                    cnt += 1;
                } else if !matches!(c, b' ' | b'\t') {
                    ok = false;
                    break;
                }
            }
            if ok && cnt >= 3 {
                self.in_table = false;
                self.emit(end, Tok::Rule);
                return;
            }
        } else if first == b'='
            && b[j..le]
                .iter()
                .all(|&c| c == b'=' || c == b' ' || c == b'\t')
            && le - j >= 3
        {
            self.emit(end, Tok::HeadingMark);
            return;
        }
        let has_pipe = memchr::memchr(b'|', &b[j..le]).is_some();
        if has_pipe {
            if self.is_delim_row(ls, le) {
                self.in_table = true;
                self.emit(end, Tok::TableSep);
                return;
            }
            if !self.in_table {
                let next_delim = if end < b.len() {
                    let ne = memchr::memchr(b'\n', &b[end..]).map_or(b.len(), |p| end + p);
                    self.is_delim_row(end, ne)
                } else {
                    false
                };
                self.in_table = first == b'|' || next_delim;
            }
        } else {
            self.in_table = false;
        }
        let mut p = ls;
        let mut quoted = false;
        loop {
            let q = self.skip_ws(p, le);
            if q >= le {
                break;
            }
            match b[q] {
                b'>' => {
                    self.emit(q, Tok::Text);
                    self.emit(q + 1, Tok::QuoteMark);
                    p = q + 1;
                    quoted = true;
                }
                b'-' | b'*' | b'+' if q + 1 == le || matches!(b[q + 1], b' ' | b'\t') => {
                    self.emit(q, Tok::Text);
                    self.emit(q + 1, Tok::ListMark);
                    p = self.task_box(q + 1, le);
                }
                b'0'..=b'9' => {
                    let mut k = q;
                    while k < le && k - q < 9 && b[k].is_ascii_digit() {
                        k += 1;
                    }
                    if k < le
                        && matches!(b[k], b'.' | b')')
                        && (k + 1 == le || matches!(b[k + 1], b' ' | b'\t'))
                    {
                        self.emit(q, Tok::Text);
                        self.emit(k + 1, Tok::ListMark);
                        p = self.task_box(k + 1, le);
                    } else {
                        break;
                    }
                }
                _ => break,
            }
        }
        let q = self.skip_ws(p, le);
        if q >= le {
            self.emit(end, Tok::Text);
            return;
        }
        let c = b[q];
        if (c == b'`' || c == b'~') && !self.in_table {
            let run = b[q..le].iter().take_while(|&&x| x == c).count();
            if run >= 3 && (c == b'~' || memchr::memchr(b'`', &b[q + run..le]).is_none()) {
                self.emit(q, Tok::Text);
                self.emit(end, Tok::CodeFence);
                self.state = State::Fence {
                    ch: c,
                    len: run,
                    quote: quoted,
                };
                return;
            }
        }
        if c == b'#' {
            let h = b[q..le].iter().take_while(|&&x| x == b'#').count();
            if (1..=6).contains(&h) && (q + h == le || matches!(b[q + h], b' ' | b'\t')) {
                let tok = Tok::Heading(h as u8);
                self.emit(q, Tok::Text);
                self.emit(q + h, Tok::HeadingMark);
                let mut ce = le;
                while ce > q + h && matches!(b[ce - 1], b' ' | b'\t') {
                    ce -= 1;
                }
                let mut cs = ce;
                while cs > q + h && b[cs - 1] == b'#' {
                    cs -= 1;
                }
                if cs < ce && cs > q + h && matches!(b[cs - 1], b' ' | b'\t') {
                    self.inline(self.pos, cs, tok, 0);
                    self.emit(ce, Tok::HeadingMark);
                } else {
                    self.inline(self.pos, ce, tok, 0);
                }
                self.emit(end, tok);
                return;
            }
        }
        if c == b'$'
            && !quoted
            && b[q..le].starts_with(b"$$")
            && p == ls
            && memchr::memmem::find(&b[q + 2..le], b"$$").is_none()
        {
            self.emit(end, Tok::Math);
            self.state = State::Math;
            return;
        }
        self.inline(p, le, Tok::Text, 0);
        self.emit_eol(end);
    }

    fn emit_eol(&mut self, end: usize) {
        let tok = if matches!(self.state, State::HtmlComment | State::PercentComment) {
            Tok::Comment
        } else {
            Tok::Text
        };
        self.emit(end, tok);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct LineState {
    state: State,
    in_table: bool,
}

const LINE_START: LineState = LineState {
    state: State::Normal,
    in_table: false,
};

#[derive(Clone, Copy, Debug)]
struct Line {
    len: u32,
    nspans: u32,
    st: LineState,
    fm: bool,
}

fn common_prefix(a: &[u8], b: &[u8]) -> usize {
    let n = a.len().min(b.len());
    let mut i = 0;
    while i + 4096 <= n && a[i..i + 4096] == b[i..i + 4096] {
        i += 4096;
    }
    while i + 64 <= n && a[i..i + 64] == b[i..i + 64] {
        i += 64;
    }
    while i < n && a[i] == b[i] {
        i += 1;
    }
    i
}

fn common_suffix(a: &[u8], b: &[u8], max: usize) -> usize {
    let (la, lb) = (a.len(), b.len());
    let n = max.min(la).min(lb);
    let mut i = 0;
    while i + 4096 <= n && a[la - i - 4096..la - i] == b[lb - i - 4096..lb - i] {
        i += 4096;
    }
    while i + 64 <= n && a[la - i - 64..la - i] == b[lb - i - 64..lb - i] {
        i += 64;
    }
    while i < n && a[la - 1 - i] == b[lb - 1 - i] {
        i += 1;
    }
    i
}

pub fn diff_texts(old: &str, new: &str) -> (usize, usize) {
    let (ob, nb) = (old.as_bytes(), new.as_bytes());
    let mut p = common_prefix(ob, nb);
    while p > 0 && !(new.is_char_boundary(p) && old.is_char_boundary(p)) {
        p -= 1;
    }
    let mut s = common_suffix(ob, nb, ob.len().min(nb.len()) - p);
    while s > 0 && !(new.is_char_boundary(nb.len() - s) && old.is_char_boundary(ob.len() - s)) {
        s -= 1;
    }
    (p, s)
}

#[derive(Default)]
pub struct IncrementalHighlighter {
    text: String,
    lines: Vec<Line>,
    spans: Vec<(u32, Tok)>,
    fm_end: Option<usize>,
    redone: usize,
    edits: u64,
    edit: (usize, usize, usize),
    redo: Range<usize>,
}

impl IncrementalHighlighter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn last_edit(&self) -> (u64, usize, usize, usize) {
        (self.edits, self.edit.0, self.edit.1, self.edit.2)
    }

    pub fn lines_redone(&self) -> usize {
        self.redone
    }

    pub fn last_redo(&self) -> Range<usize> {
        self.redo.clone()
    }

    pub fn similarity(&self, new: &str) -> usize {
        let (p, s) = self.diff(new);
        p + s
    }

    fn diff(&self, new: &str) -> (usize, usize) {
        diff_texts(&self.text, new)
    }

    pub fn update(&mut self, new: &str) {
        let old_len = self.text.len();
        let (p, s) = self.diff(new);
        if p == old_len && p == new.len() {
            self.redone = 0;
            return;
        }
        self.edits += 1;
        self.edit = (p, s, old_len);
        let nb = new.as_bytes();
        let n = nb.len();
        let mut scratch = Vec::new();
        let mut h = Hl {
            s: new,
            b: nb,
            out: &mut scratch,
            pos: 0,
            state: State::Normal,
            in_table: false,
            line_end: 0,
        };
        let recompute = match self.fm_end {
            Some(e) => p <= e,
            None => nb.starts_with(b"---"),
        };
        let fm_new = if recompute {
            h.front_matter_end()
        } else {
            self.fm_end
        };
        let fm_end = fm_new.unwrap_or(0);

        let (mut start, mut sidx, mut a0) = (0usize, 0usize, 0usize);
        let mut prev = (0usize, 0usize);
        while a0 < self.lines.len() && start + self.lines[a0].len as usize <= p {
            prev = (start, sidx);
            start += self.lines[a0].len as usize;
            sidx += self.lines[a0].nspans as usize;
            a0 += 1;
        }
        let dirty = if fm_new != self.fm_end {
            start = 0;
            sidx = 0;
            0
        } else if a0 > 0 {
            start = prev.0;
            sidx = prev.1;
            a0 - 1
        } else {
            a0
        };

        let sfx = n - s;
        let delta = n as isize - old_len as isize;
        let mut state = self.lines.get(dirty).map_or(LINE_START, |l| l.st);
        let (mut oi, mut old_start, mut old_sidx) = (dirty, start, sidx);
        let mut ns = start;
        let cold = self.lines.is_empty();
        let mut mid_lines: Vec<Line> = Vec::with_capacity(if cold { n / 40 + 8 } else { 16 });
        let mut mid_spans: Vec<(u32, Tok)> = Vec::with_capacity(if cold { n / 10 + 8 } else { 64 });
        loop {
            if ns >= n {
                oi = self.lines.len();
                old_sidx = self.spans.len();
                break;
            }
            if ns >= sfx {
                let target = (ns as isize - delta) as usize;
                while oi < self.lines.len() && old_start < target {
                    old_start += self.lines[oi].len as usize;
                    old_sidx += self.lines[oi].nspans as usize;
                    oi += 1;
                }
                if oi < self.lines.len()
                    && old_start == target
                    && !self.lines[oi].fm
                    && self.lines[oi].st == state
                    && ns >= fm_end
                {
                    break;
                }
            }
            let nl = memchr::memchr(b'\n', &nb[ns..]).map(|q| ns + q);
            let end = nl.map_or(n, |q| q + 1);
            if ns < fm_end {
                mid_lines.push(Line {
                    len: (end - ns) as u32,
                    nspans: 1,
                    st: state,
                    fm: true,
                });
                mid_spans.push(((end - ns) as u32, Tok::FrontMatter));
                state = LINE_START;
            } else {
                let mut le = nl.unwrap_or(n);
                if le > ns && nb[le - 1] == b'\r' {
                    le -= 1;
                }
                h.out.clear();
                h.pos = ns;
                h.state = state.state;
                h.in_table = state.in_table;
                h.line_end = le;
                h.line(ns, le, end);
                h.emit(end, Tok::Text);
                for sp in h.out.iter() {
                    mid_spans.push(((sp.range.end - sp.range.start) as u32, sp.tok));
                }
                mid_lines.push(Line {
                    len: (end - ns) as u32,
                    nspans: h.out.len() as u32,
                    st: state,
                    fm: false,
                });
                state = LineState {
                    state: h.state,
                    in_table: h.in_table,
                };
            }
            ns = end;
        }
        self.redone = mid_lines.len();
        self.redo = start..ns.min(n);
        if cold {
            self.lines = mid_lines;
            self.spans = mid_spans;
        } else {
            self.lines.splice(dirty..oi, mid_lines);
            self.spans.splice(sidx..old_sidx, mid_spans);
        }
        self.text.replace_range(p..old_len - s, &new[p..n - s]);
        self.fm_end = fm_new;
    }

    pub fn tokens(&self) -> &[(u32, Tok)] {
        &self.spans
    }

    pub fn for_each_line(&self, mut f: impl FnMut(Range<usize>, &[(u32, Tok)])) {
        let (mut at, mut si) = (0usize, 0usize);
        for l in &self.lines {
            let end = at + l.len as usize;
            f(at..end, &self.spans[si..si + l.nspans as usize]);
            at = end;
            si += l.nspans as usize;
        }
    }

    pub fn lines_from(&self, from: usize, mut f: impl FnMut(Range<usize>, &[(u32, Tok)]) -> bool) {
        let (mut at, mut si) = (0usize, 0usize);
        for l in &self.lines {
            let end = at + l.len as usize;
            let spans = &self.spans[si..si + l.nspans as usize];
            si += l.nspans as usize;
            if end > from && !f(at..end, spans) {
                return;
            }
            at = end;
        }
    }

    pub fn spans(&self, out: &mut Vec<HlSpan>) {
        out.clear();
        self.for_each_line(|r, spans| {
            let mut at = r.start;
            for &(len, tok) in spans {
                let end = at + len as usize;
                match out.last_mut() {
                    Some(l) if l.tok == tok && l.range.end == at => l.range.end = end,
                    _ => out.push(HlSpan {
                        range: at..end,
                        tok,
                    }),
                }
                at = end;
            }
        });
    }
}
