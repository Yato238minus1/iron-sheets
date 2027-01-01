use crate::html_block;
use crate::inline::{self, build, is_image_target, plain_text, split_wiki};
use crate::model::*;
use comrak::nodes::{AlertType, CalloutFold, Node, NodeValue, Sourcepos, TableAlignment};
use comrak::{Anchorizer, Arena, Options};
use rustc_hash::{FxHashMap, FxHasher};
use smallvec::SmallVec;
use std::hash::{Hash, Hasher};

#[cfg(test)]
pub(crate) const PANIC_MARK: &str = "%%parser panics here%%";

pub fn parse(text: &str) -> Document {
    std::panic::catch_unwind(|| parse_full(text, &Pre::new(text), true).0).unwrap_or_else(|_| {
        let line_count = text.split('\n').count() as u32;
        let mut blocks = fallback(text);
        fix_lines(&mut blocks, line_count);
        Document { blocks, line_count }
    })
}

pub(crate) struct Pre {
    pub line_count: u32,
    pub masked: Option<String>,
    pub display: Vec<crate::math::DisplayBlock>,
    pub fenced: Option<String>,
}

impl Pre {
    pub fn new(text: &str) -> Pre {
        #[cfg(test)]
        assert!(!text.contains(PANIC_MARK));
        let line_count = memchr::memchr_iter(b'\n', text.as_bytes()).count() as u32 + 1;
        let masked = crate::math::mask_relaxed(text);
        let display = crate::math::display_blocks(text);
        let fenced = (!display.is_empty())
            .then(|| fence_display(masked.as_deref().unwrap_or(text), &display));
        let fenced =
            crate::spaced::wrap(fenced.as_deref().or(masked.as_deref()).unwrap_or(text)).or(fenced);
        Pre {
            line_count,
            masked,
            display,
            fenced,
        }
    }
}

pub(crate) fn parse_full(text: &str, pre: &Pre, split: bool) -> (Document, Vec<String>, Vec<u32>) {
    let src = pre.masked.as_deref().unwrap_or(text);
    let result = std::panic::catch_unwind(|| {
        parse_inner(
            pre.fenced.as_deref().unwrap_or(src),
            src,
            &pre.display,
            split,
        )
    });
    let (mut blocks, plains, html_open) = match result {
        Ok(o) => (o.blocks, o.plains, o.html_open),
        Err(_) => (fallback(text), Vec::new(), Vec::new()),
    };
    assign_slugs(&mut blocks, plains.iter().map(String::as_str));
    fix_lines(&mut blocks, pre.line_count);
    (
        Document {
            blocks,
            line_count: pre.line_count,
        },
        plains,
        html_open,
    )
}

pub(crate) fn assign_slugs<'p>(blocks: &mut [Block], mut plains: impl Iterator<Item = &'p str>) {
    let mut a = Anchorizer::new();
    for b in blocks {
        if let BlockKind::Heading { slug, .. } = &mut b.kind
            && let Some(p) = plains.next()
        {
            *slug = a.anchorize(p);
        }
    }
}

pub(crate) fn options() -> Options<'static> {
    let mut o = Options::default();
    let e = &mut o.extension;
    e.strikethrough = true;
    e.table = true;
    e.autolink = true;
    e.tasklist = true;
    e.footnotes = true;
    e.inline_footnotes = true;
    e.alerts = true;
    e.ofm_callouts = true;
    e.math_dollars = true;
    e.math_code = true;
    e.shortcodes = true;
    e.wikilinks_title_after_pipe = true;
    e.highlight = true;
    e.ofm_comments = true;
    e.front_matter_delimiter = Some("---".to_owned());
    o.parse.leave_footnote_definitions = true;
    o
}

fn fence_display(text: &str, display: &[crate::math::DisplayBlock]) -> String {
    let mut out = String::with_capacity(text.len() + 8 * display.len());
    let mut at = 0;
    for d in display {
        let fence = format!("{}```", " ".repeat(d.indent.min(3)));
        out.push_str(&text[at..d.bytes.start]);
        out.push_str(&fence);
        out.extend(std::iter::repeat_n('\n', d.lines.len() - 1));
        out.push_str(&fence);
        at = d.bytes.end;
    }
    out.push_str(&text[at..]);
    out
}

pub(crate) struct Out {
    pub blocks: Vec<Block>,
    pub plains: Vec<String>,
    pub frames: u32,
    pub open_leaf: bool,
    pub html_open: Vec<u32>,
}

pub(crate) fn parse_inner(
    text: &str,
    orig: &str,
    display: &[crate::math::DisplayBlock],
    split: bool,
) -> Out {
    let arena = Arena::new();
    let root = comrak::parse_document(&arena, text, &options());
    let mut numbers = FxHashMap::default();
    if text.contains("[^") || text.contains("^[") {
        for n in root.descendants() {
            if let NodeValue::FootnoteReference(f) = &n.data().value
                && f.ix > 0
            {
                numbers.insert(f.name.clone(), f.ix);
            }
        }
    }
    let mut cx = Cx {
        numbers,
        at_end: None,
        text: orig,
        display,
        blocks: Vec::new(),
        stack: Vec::new(),
        lists: Vec::new(),
        next_id: 0,
        plains: Vec::new(),
        open_leaf: false,
        line_starts: None,
        title_depth: 0,
        prev_heading: false,
        split,
        html: html_block::HtmlState::default(),
        piece_align: None,
        html_open: Vec::new(),
    };
    cx.walk(root);
    cx.open_leaf |= cx.html.is_open();
    while cx.stack.last().is_some_and(|f| f.html) {
        cx.pop_frame();
    }
    Out {
        blocks: cx.blocks,
        plains: cx.plains,
        frames: cx.next_id,
        open_leaf: cx.open_leaf,
        html_open: cx.html_open,
    }
}

fn fallback(text: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut start: Option<u32> = None;
    let mut buf = String::new();
    let flush = |start: &mut Option<u32>, end: u32, buf: &mut String, blocks: &mut Vec<Block>| {
        if let Some(s) = start.take() {
            let mut b = inline::Builder::new();
            b.push_str(buf.trim());
            let kind = BlockKind::Paragraph(b.finish(false));
            let spacing = if blocks.is_empty() {
                Spacing::None
            } else {
                Spacing::Normal
            };
            blocks.push(make_block(kind, s..end, SmallVec::new(), spacing));
            buf.clear();
        }
    };
    let mut n = 0u32;
    for (i, line) in text.split('\n').enumerate() {
        n = i as u32;
        if line.trim().is_empty() {
            flush(&mut start, n, &mut buf, &mut blocks);
        } else {
            if start.is_none() {
                start = Some(n);
            } else {
                buf.push(' ');
            }
            buf.push_str(line.trim());
        }
    }
    flush(&mut start, n + 1, &mut buf, &mut blocks);
    blocks
}

fn make_block(
    kind: BlockKind,
    lines: std::ops::Range<u32>,
    containers: SmallVec<[Container; 2]>,
    spacing: Spacing,
) -> Block {
    let hash = block_hash(&kind, &containers);
    Block {
        kind,
        lines,
        containers,
        spacing,
        hash,
        col: 0,
        align: Align::None,
    }
}

fn set_align(b: &mut Block, align: Align) {
    if align != Align::None {
        b.align = align;
        b.hash ^= (align as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
}

fn block_hash(kind: &BlockKind, containers: &[Container]) -> u64 {
    let mut h = FxHasher::default();
    match kind {
        BlockKind::Heading { level, content, .. } => {
            0xA5u8.hash(&mut h);
            level.hash(&mut h);
            content.hash(&mut h);
        }
        k => k.hash(&mut h),
    }
    containers.hash(&mut h);
    h.finish()
}

pub(crate) fn fix_lines(blocks: &mut [Block], line_count: u32) {
    let mut prev = 0..0u32;
    for b in blocks {
        let floor = if b.spacing == Spacing::None {
            prev.start
        } else {
            prev.end
        };
        let s = b.lines.start.max(floor).min(line_count);
        let e = b.lines.end.max(s).max(prev.end).min(line_count.max(s));
        b.lines = s..e;
        prev = b.lines.clone();
    }
}

const MAX_DEPTH: usize = 32;
const SPLIT_BYTES: usize = 16 * 1024;
const CHUNK_LINES: usize = 64;
const CHUNK_BYTES: u32 = 4 * 1024;

struct Src<'a> {
    breaks: &'a [(u32, u32)],
    marks: &'a [inline::Mark],
    text: &'a str,
    starts: &'a [u32],
    cur: std::cell::Cell<(usize, u32, u32, bool, bool)>,
}

impl Src<'_> {
    fn col(&self, inl: &Inlines, x: u32) -> Option<(u32, u32)> {
        let i = self.marks.partition_point(|m| m.at < x);
        if let Some(m) = self.marks.get(i).filter(|m| m.at == x) {
            return Some((m.line, m.col));
        }
        let j = i.checked_sub(1)?;
        let m = self.marks[j];
        let k = x.checked_sub(m.at).filter(|&k| m.len > 0 && k <= m.len)?;
        if m.skip > 0 {
            return (m.src_len == m.len + 2 * m.skip).then_some((m.line, m.col + m.skip + k));
        }
        let s = *self.starts.get(m.line as usize)? as usize + m.col as usize;
        let src = self.text.as_bytes().get(s..s + m.src_len as usize)?;
        let lit = inl
            .text
            .as_bytes()
            .get(m.at as usize..(m.at + m.len) as usize)?;
        let (cj, mut li, mut si, dead, same) = self.cur.get();
        let same = if cj == j { same } else { lit == src };
        if same {
            self.cur.set((j, 0, 0, false, true));
            return Some((m.line, m.col + k));
        }
        if cj != j || li > k {
            (li, si) = (0, 0);
        } else if dead {
            return None;
        }
        loop {
            if li == k {
                self.cur.set((j, li, si, false, false));
                return Some((m.line, m.col + si));
            }
            match step(lit, src, li as usize, si as usize) {
                Some((l, n)) if l as u32 <= k => (li, si) = (l as u32, n as u32),
                r => {
                    self.cur.set((j, li, si, r.is_none(), false));
                    return None;
                }
            }
        }
    }
}

pub(crate) fn step(lit: &[u8], src: &[u8], li: usize, si: usize) -> Option<(usize, usize)> {
    let (l, s) = (lit.get(li..)?, src.get(si..)?);
    let first = *l.first()?;
    if s.first() == Some(&b'\\') && s.get(1).is_some_and(u8::is_ascii_punctuation) {
        return (s.get(1) == Some(&first)).then_some((li + 1, si + 2));
    }
    if let Some(e) = entity_len(s) {
        let width = |b: u8| match b {
            0..0xc0 => 1,
            0xc0..0xe0 => 2,
            0xe0..0xf0 => 3,
            _ => 4,
        };
        let one = width(first);
        let lines_up = |w: usize| w <= l.len() && s.get(e) == l.get(w);
        let decoded = if s[1] == b'#' {
            Some(one)
        } else {
            let two = l.get(one).map(|&c| one + width(c));
            match (lines_up(one), two.filter(|&w| lines_up(w))) {
                (true, None) => Some(one),
                (false, Some(w)) => Some(w),
                _ => None,
            }
        };
        return match (l.starts_with(&s[..e]), decoded) {
            (false, Some(w)) => Some((li + w, si + e)),
            (true, None) => Some((li + 1, si + 1)),
            _ => None,
        };
    }
    (s.first() == Some(&first)).then_some((li + 1, si + 1))
}

fn entity_len(s: &[u8]) -> Option<usize> {
    if s.first() != Some(&b'&') {
        return None;
    }
    let (from, ok): (usize, fn(&u8) -> bool) = match (s.get(1), s.get(2)) {
        (Some(b'#'), Some(b'x' | b'X')) => (3, u8::is_ascii_hexdigit),
        (Some(b'#'), _) => (2, u8::is_ascii_digit),
        _ => (1, u8::is_ascii_alphanumeric),
    };
    let n = s.iter().skip(from).take(32).take_while(|&c| ok(c)).count();
    (n > 0 && s.get(from + n) == Some(&b';')).then_some(from + n + 1)
}

fn chunks(b: Block, src: &Src<'_>, out: &mut Vec<Block>) {
    let BlockKind::Paragraph(inl) = &b.kind else {
        out.push(b);
        return;
    };
    let len = inl.text.len() as u32;
    let last_line = b.lines.end.saturating_sub(1).max(b.lines.start);
    let breaks = src.breaks;
    let line_at = |at: u32| match breaks.partition_point(|&(o, _)| o < at) {
        0 => b.lines.start,
        k => (breaks[k - 1].1 + 1).clamp(b.lines.start, last_line),
    };
    let on = |line: u32| line.clamp(b.lines.start, last_line);
    let (mut start, mut si, mut oi, mut k) = (0u32, 0, 0, 0);
    let mut at: Option<(u32, u32)> = None;
    while start < len {
        let (end, next, next_at) = cut(inl, src, start);
        let first = match at {
            Some((line, _)) => on(line),
            None if k == 0 => b.lines.start,
            None => line_at(start),
        };
        let lines = match next_at {
            _ if end >= len => first..b.lines.end,
            Some((line, _)) => first..on(line) + 1,
            None => first..line_at(next),
        };
        let (containers, spacing) = if k == 0 {
            (b.containers.clone(), b.spacing)
        } else {
            let mut c = b.containers.clone();
            c.iter_mut().for_each(|c| c.first = false);
            (c, Spacing::None)
        };
        let kind = BlockKind::Paragraph(sub(inl, start..end, &mut si, &mut oi));
        let mut block = make_block(kind, lines, containers, spacing);
        set_align(&mut block, b.align);
        block.col = at.map_or(0, |a| a.1);
        out.push(block);
        (start, k, at) = (next, k + 1, next_at);
    }
}

fn cut(inl: &Inlines, src: &Src<'_>, start: u32) -> (u32, u32, Option<(u32, u32)>) {
    let len = inl.text.len() as u32;
    let breaks = src.breaks;
    let after = &breaks[breaks.partition_point(|&(o, _)| o <= start)..];
    let limit = start + CHUNK_BYTES;
    let nth = after.get(CHUNK_LINES - 1).map_or(len, |b| b.0);
    if nth <= limit {
        return (nth, nth + 1, None);
    }
    let k = after.partition_point(|&(o, _)| o <= limit);
    if k > 0 {
        return (after[k - 1].0, after[k - 1].0 + 1, None);
    }
    let stop = after.first().map_or(len, |b| b.0);
    let window = &inl.text.as_bytes()[limit as usize..stop.min(limit + CHUNK_BYTES) as usize];
    let plain = |at: u32| {
        let i = inl.spans.partition_point(|s| s.range.end <= at);
        inl.spans
            .get(i)
            .is_none_or(|s| !s.style.contains(Style::CODE) && s.link.is_none())
    };
    let at = |x: u32| src.col(inl, x).map(|c| (x, c));
    let end = memchr::memchr_iter(b' ', window)
        .map(|x| limit + x as u32)
        .filter(|&x| plain(x))
        .find_map(|x| at(x + 1))
        .or_else(|| {
            (limit..stop)
                .filter(|&x| inl.text.is_char_boundary(x as usize))
                .find_map(at)
        });
    match end {
        Some((e, c)) if e < stop => (e, e, Some(c)),
        _ => (stop, stop + 1, None),
    }
}

fn sub(inl: &Inlines, r: std::ops::Range<u32>, si: &mut usize, oi: &mut usize) -> Inlines {
    let (mut spans, mut links, mut map) = (Vec::new(), Vec::new(), Vec::<(u16, u16)>::new());
    while let Some(s) = inl.spans.get(*si) {
        if s.range.start >= r.end {
            break;
        }
        let (a, e) = (s.range.start.max(r.start), s.range.end.min(r.end));
        if a < e {
            let link = s.link.and_then(|l| {
                if let Some(m) = map.iter().find(|m| m.0 == l) {
                    return Some(m.1);
                }
                let n = links.len() as u16;
                links.push(inl.links.get(l as usize)?.clone());
                map.push((l, n));
                Some(n)
            });
            spans.push(Span {
                range: a - r.start..e - r.start,
                style: s.style,
                link,
                color: s.color,
            });
        }
        if s.range.end > r.end {
            break;
        }
        *si += 1;
    }
    let mut objects = Vec::new();
    while let Some(o) = inl.objects.get(*oi).filter(|o| o.at < r.end) {
        if o.at >= r.start {
            objects.push(InlineObject {
                at: o.at - r.start,
                kind: o.kind.clone(),
            });
        }
        *oi += 1;
    }
    Inlines {
        text: inl.text[r.start as usize..r.end as usize].to_string(),
        spans,
        links,
        objects,
    }
}

struct Frame {
    kind: ContainerKind,
    id: u32,
    pending_first: bool,
    emitted: bool,
    line: u32,
    html: bool,
    saved: Option<html_block::HtmlState>,
}

struct ListState {
    ordered: bool,
    next: u32,
    bullet: u8,
    digits: u8,
}

struct Cx<'t> {
    numbers: FxHashMap<String, u32>,
    at_end: Option<std::ops::Range<u32>>,
    text: &'t str,
    display: &'t [crate::math::DisplayBlock],
    blocks: Vec<Block>,
    stack: Vec<Frame>,
    lists: Vec<ListState>,
    next_id: u32,
    plains: Vec<String>,
    open_leaf: bool,
    line_starts: Option<Vec<u32>>,
    title_depth: u32,
    prev_heading: bool,
    split: bool,
    html: html_block::HtmlState,
    piece_align: Option<Align>,
    html_open: Vec<u32>,
}

fn written_cells(row: impl Iterator<Item = Inlines>) -> Vec<Inlines> {
    let mut cells: Vec<Inlines> = row.collect();
    let last = cells.iter().rposition(|c| *c != Inlines::default());
    cells.truncate(last.map_or(0, |i| i + 1));
    cells.shrink_to_fit();
    cells
}

fn lines_of(sp: Sourcepos) -> std::ops::Range<u32> {
    let s = sp.start.line.saturating_sub(1) as u32;
    let e = (sp.end.line as u32).max(s + 1);
    s..e
}

impl Cx<'_> {
    fn walk(&mut self, root: Node<'_>) {
        let mut node = root;
        let mut entering = true;
        loop {
            if entering {
                if self.enter(node) {
                    if let Some(c) = node.first_child() {
                        node = c;
                        continue;
                    }
                    self.exit(node);
                }
            } else {
                self.exit(node);
            }
            if node.same_node(root) {
                break;
            }
            if let Some(n) = node.next_sibling() {
                node = n;
                entering = true;
                continue;
            }
            match node.parent() {
                Some(p) => {
                    node = p;
                    entering = false;
                }
                None => break,
            }
        }
    }

    fn push_frame(&mut self, kind: ContainerKind, sp: Sourcepos) {
        self.next_id += 1;
        self.stack.push(Frame {
            kind,
            id: self.next_id,
            pending_first: true,
            emitted: false,
            line: sp.start.line.saturating_sub(1) as u32,
            html: false,
            saved: Some(self.html.enter()),
        });
    }

    fn is_inline_note(&mut self, sp: Sourcepos) -> bool {
        self.line_start(sp.start.line.saturating_sub(1))
            .and_then(|at| {
                self.text
                    .as_bytes()
                    .get(at + sp.start.column.checked_sub(1)?)
            })
            == Some(&b'^')
    }

    fn emit(&mut self, kind: BlockKind, lines: std::ops::Range<u32>) {
        let lines = self.at_end.clone().unwrap_or(lines);
        let mut containers: SmallVec<[Container; 2]> = SmallVec::new();
        for f in &mut self.stack {
            containers.push(Container {
                id: f.id,
                kind: f.kind.clone(),
                first: f.pending_first,
            });
            f.pending_first = false;
            f.emitted = true;
        }
        let is_heading = matches!(kind, BlockKind::Heading { .. });
        let spacing = if self.at_end.is_some() {
            Spacing::Normal
        } else if self.blocks.last().is_none_or(|b| lines.start < b.lines.end) {
            Spacing::None
        } else if is_heading || self.prev_heading {
            Spacing::Loose
        } else if self
            .stack
            .last()
            .is_some_and(|f| matches!(f.kind, ContainerKind::ListItem { .. }))
            && self
                .blocks
                .last()
                .is_some_and(|b| b.lines.end >= lines.start)
        {
            Spacing::Tight
        } else {
            Spacing::Normal
        };
        self.prev_heading = is_heading;
        if is_heading && self.html.is_open() {
            self.html_open.push(lines.start);
        }
        let align = self.piece_align.take().unwrap_or_else(|| self.html.align());
        let mut b = make_block(kind, lines, containers, spacing);
        set_align(&mut b, align);
        self.blocks.push(b);
    }

    fn line_start(&mut self, line0: usize) -> Option<usize> {
        let text = self.text;
        let ls = self.line_starts.get_or_insert_with(|| {
            let b = text.as_bytes();
            let mut v = vec![0u32];
            for p in memchr::memchr2_iter(b'\n', b'\r', b) {
                if b[p] == b'\r' && b.get(p + 1) == Some(&b'\n') {
                    continue;
                }
                v.push(p as u32 + 1);
            }
            v
        });
        ls.get(line0).map(|&x| x as usize)
    }

    fn task_offset(&mut self, sp: Sourcepos, item: Sourcepos) -> u32 {
        let valid = |t: &str, off: usize| {
            off > 0
                && t.is_char_boundary(off)
                && t.as_bytes().get(off - 1) == Some(&b'[')
                && t[off..]
                    .chars()
                    .next()
                    .is_some_and(|c| t.as_bytes().get(off + c.len_utf8()) == Some(&b']'))
        };
        if sp.start.line >= 1
            && let Some(ls) = self.line_start(sp.start.line - 1)
        {
            let off = ls + sp.start.column.saturating_sub(1);
            if valid(self.text, off) {
                return off as u32;
            }
        }
        if let Some(ls) = self.line_start(item.start.line.saturating_sub(1)) {
            let rest = &self.text[ls..];
            let line = rest.split(['\n', '\r']).next().unwrap_or("");
            for pat in ["[ ]", "[x]", "[X]"] {
                if let Some(p) = line.find(pat) {
                    return (ls + p + 1) as u32;
                }
            }
        }
        0
    }

    fn enter(&mut self, node: Node<'_>) -> bool {
        let sp;
        enum Act {
            Descend,
            Leaf,
        }
        let act = {
            let data = node.data();
            sp = data.sourcepos;
            self.open_leaf |= match &data.value {
                NodeValue::CodeBlock(c) => c.fenced && !c.closed,
                NodeValue::HtmlBlock(h) => html_open(h.block_type, &h.literal),
                _ => false,
            };
            match &data.value {
                NodeValue::Document => Act::Descend,
                NodeValue::FrontMatter(s) => {
                    let t = strip_front_matter(&crate::math::unmask(s));
                    self.emit(BlockKind::FrontMatter { text: t }, lines_of(sp));
                    Act::Leaf
                }
                NodeValue::BlockQuote | NodeValue::MultilineBlockQuote(_) => {
                    self.push_frame(ContainerKind::Quote, sp);
                    Act::Descend
                }
                NodeValue::Alert(a) => {
                    let kind = match a.alert_type {
                        AlertType::Tip => AlertKind::Tip,
                        AlertType::Important => AlertKind::Important,
                        AlertType::Warning => AlertKind::Warning,
                        AlertType::Caution => AlertKind::Caution,
                        _ => AlertKind::Note,
                    };
                    self.push_frame(
                        ContainerKind::Alert {
                            kind,
                            title: a
                                .title
                                .as_deref()
                                .map(|t| crate::math::unmask(t).into_owned()),
                            folded: None,
                        },
                        sp,
                    );
                    Act::Descend
                }
                NodeValue::Callout(c) => {
                    let kind = match c.callout_type.as_str() {
                        "note" => AlertKind::Note,
                        "tip" => AlertKind::Tip,
                        "important" => AlertKind::Important,
                        "warning" => AlertKind::Warning,
                        "caution" => AlertKind::Caution,
                        other => AlertKind::Other(other.to_owned()),
                    };
                    let folded = match c.fold {
                        CalloutFold::None => None,
                        CalloutFold::Expanded => Some(false),
                        CalloutFold::Collapsed => Some(true),
                    };
                    self.push_frame(
                        ContainerKind::Alert {
                            kind,
                            title: None,
                            folded,
                        },
                        sp,
                    );
                    Act::Descend
                }
                NodeValue::CalloutTitle => {
                    self.title_depth += 1;
                    Act::Descend
                }
                NodeValue::List(l) => {
                    let ordered = l.list_type == comrak::nodes::ListType::Ordered;
                    let last = l
                        .start
                        .saturating_add(node.children().count().saturating_sub(1));
                    self.lists.push(ListState {
                        ordered,
                        next: l.start.min(u32::MAX as usize) as u32,
                        bullet: l.bullet_char,
                        digits: if ordered {
                            (last.max(1).ilog10() + 1) as u8
                        } else {
                            0
                        },
                    });
                    Act::Descend
                }
                NodeValue::Item(_) | NodeValue::TaskItem(_) => {
                    let (ordered, bullet, digits) = match self.lists.last_mut() {
                        Some(l) => {
                            let n = l.next;
                            l.next = l.next.saturating_add(1);
                            (l.ordered.then_some(n), l.bullet, l.digits)
                        }
                        None => (None, b'-', 0),
                    };
                    let task = if let NodeValue::TaskItem(t) = &data.value {
                        let tsp = t.symbol_sourcepos;
                        Some((t.symbol.is_some(), tsp))
                    } else {
                        None
                    };
                    let task = task.map(|(checked, tsp)| Task {
                        checked,
                        offset: self.task_offset(tsp, sp),
                    });
                    self.push_frame(
                        ContainerKind::ListItem {
                            ordered,
                            bullet,
                            digits,
                            task,
                        },
                        sp,
                    );
                    Act::Descend
                }
                NodeValue::FootnoteDefinition(d) => {
                    let number = self.numbers.remove(&d.name);
                    if self.at_end.is_none() && self.is_inline_note(sp) {
                        let last = self.line_starts.as_ref().map_or(1, Vec::len) as u32;
                        self.at_end = Some(last - 1..last);
                    }
                    self.push_frame(
                        ContainerKind::Footnote {
                            label: d.name.clone(),
                            number,
                        },
                        sp,
                    );
                    Act::Descend
                }
                NodeValue::Paragraph => {
                    drop(data);
                    self.paragraph(node, sp);
                    Act::Leaf
                }
                NodeValue::Heading(h) if h.setext && h.level == 2 && self.empty_sub_bullet(sp) => {
                    drop(data);
                    let (mut text, mut bullet) = (sp, sp);
                    text.end.line = sp.end.line.saturating_sub(1);
                    bullet.start = sp.end;
                    self.paragraph(node, text);
                    self.emit_empty_item(b"-", bullet);
                    Act::Leaf
                }
                NodeValue::Heading(h) => {
                    let level = h.level.clamp(1, 6);
                    drop(data);
                    if self.stack.is_empty() {
                        self.html.forget_plain();
                    }
                    let content = build(node, false);
                    let mut plain = content.text.clone();
                    for sp in content
                        .spans
                        .iter()
                        .filter(|s| s.style.contains(Style::SOFT_BREAK))
                    {
                        plain.replace_range(sp.range.start as usize..sp.range.end as usize, " ");
                    }
                    self.plains.push(plain.replace('\u{FFFC}', ""));
                    self.emit(
                        BlockKind::Heading {
                            level,
                            content,
                            slug: String::new(),
                        },
                        lines_of(sp),
                    );
                    Act::Leaf
                }
                NodeValue::CodeBlock(_)
                    if let Ok(i) = self
                        .display
                        .binary_search_by_key(&lines_of(sp).start, |d| d.lines.start) =>
                {
                    let display = self.display;
                    let d = &display[i];
                    self.emit(
                        BlockKind::Math {
                            source: d.source.clone(),
                        },
                        d.lines.clone(),
                    );
                    Act::Leaf
                }
                NodeValue::CodeBlock(cb) => {
                    let lang = cb
                        .info
                        .split_whitespace()
                        .next()
                        .unwrap_or("")
                        .to_lowercase();
                    let mut body = crate::math::unmask(&cb.literal).into_owned();
                    if body.ends_with('\n') {
                        body.pop();
                    }
                    let kind = match lang.as_str() {
                        "math" => BlockKind::Math { source: body },
                        "typst" => BlockKind::Typst { source: body },
                        _ => BlockKind::Code { lang, text: body },
                    };
                    self.emit(kind, lines_of(sp));
                    Act::Leaf
                }
                NodeValue::HtmlBlock(h) => {
                    let lit = crate::math::unmask(&h.literal).into_owned();
                    drop(data);
                    self.html_block(&lit, sp);
                    Act::Leaf
                }
                NodeValue::ThematicBreak(_) => {
                    self.emit(BlockKind::Rule, lines_of(sp));
                    Act::Leaf
                }
                NodeValue::Table(t) => {
                    let aligns: Vec<Align> = t
                        .alignments
                        .iter()
                        .map(|a| match a {
                            TableAlignment::None => Align::None,
                            TableAlignment::Left => Align::Left,
                            TableAlignment::Center => Align::Center,
                            TableAlignment::Right => Align::Right,
                        })
                        .collect();
                    drop(data);
                    let mut header = Vec::new();
                    let mut rows = Vec::new();
                    for row in node.children() {
                        let is_header =
                            matches!(row.data().value, NodeValue::TableRow(ref r) if r.header);
                        let cells = row.children().map(|c| build(c, false));
                        if is_header {
                            header = cells.collect();
                        } else {
                            rows.push(written_cells(cells));
                        }
                    }
                    self.emit(
                        BlockKind::Table {
                            aligns,
                            header,
                            rows,
                            spans: Vec::new(),
                        },
                        lines_of(sp),
                    );
                    Act::Leaf
                }
                NodeValue::MultilineComment(_) => Act::Leaf,
                _ => Act::Descend,
            }
        };
        matches!(act, Act::Descend)
    }

    fn exit(&mut self, node: Node<'_>) {
        let is_frame = {
            let d = node.data();
            match &d.value {
                NodeValue::CalloutTitle => {
                    self.title_depth = self.title_depth.saturating_sub(1);
                    return;
                }
                NodeValue::List(_) => {
                    self.lists.pop();
                    return;
                }
                NodeValue::BlockQuote
                | NodeValue::MultilineBlockQuote(_)
                | NodeValue::Alert(_)
                | NodeValue::Callout(_)
                | NodeValue::Item(_)
                | NodeValue::TaskItem(_)
                | NodeValue::FootnoteDefinition(_) => true,
                _ => false,
            }
        };
        if is_frame {
            while self.stack.last().is_some_and(|f| f.html) {
                self.pop_frame();
            }
            self.pop_frame();
        }
    }

    fn pop_frame(&mut self) {
        if let Some(f) = self.stack.last()
            && !f.emitted
        {
            let l = f.line;
            self.emit(BlockKind::Paragraph(Inlines::default()), l..l + 1);
        }
        if let Some(saved) = self.stack.pop().and_then(|f| f.saved) {
            self.html = saved;
        }
    }

    fn empty_sub_bullet(&mut self, sp: Sourcepos) -> bool {
        if !matches!(
            self.stack.last(),
            Some(Frame {
                kind: ContainerKind::ListItem { .. },
                ..
            })
        ) {
            return false;
        }
        let Some(start) = self.line_start(sp.end.line.saturating_sub(1)) else {
            return false;
        };
        let line = self.text[start..].split(['\n', '\r']).next().unwrap_or("");
        line.trim_end()
            .strip_suffix('-')
            .is_some_and(|rest| !rest.ends_with('-'))
    }

    fn emit_empty_item(&mut self, marker: &[u8], sp: Sourcepos) {
        let number = marker[0].is_ascii_digit();
        let item = ContainerKind::ListItem {
            ordered: number.then_some(1),
            bullet: if number { 0 } else { marker[0] },
            digits: u8::from(number),
            task: None,
        };
        self.push_frame(item, sp);
        self.emit(BlockKind::Paragraph(Inlines::default()), lines_of(sp));
        self.pop_frame();
    }

    fn lazy_sub_bullet(&mut self, node: Node<'_>, sp: Sourcepos) -> Option<&'static str> {
        let last = node.last_child()?;
        let marker = match &last.data().value {
            NodeValue::Text(t) => ["*", "+", "1.", "1)"]
                .into_iter()
                .find(|m| t.trim() == *m)?,
            _ => return None,
        };
        let item = |f: &Frame| matches!(f.kind, ContainerKind::ListItem { .. });
        let own_line = matches!(
            last.previous_sibling()?.data().value,
            NodeValue::SoftBreak | NodeValue::LineBreak
        );
        if !own_line || self.title_depth > 0 || !self.stack.last().is_some_and(item) {
            return None;
        }
        let start = self.line_start(sp.end.line.checked_sub(1)?)?;
        let line = self.text[start..].split(['\n', '\r']).next()?.trim_end();
        let before = line.strip_suffix(marker)?;
        before.ends_with([' ', '\t']).then_some(marker)
    }

    fn paragraph<'a>(&mut self, node: Node<'a>, sp: Sourcepos) {
        let kids: Vec<Node<'a>> = node.children().collect();
        let Some(marker) = self.lazy_sub_bullet(node, sp) else {
            return self.paragraph_of(node, &kids, sp);
        };
        let (mut text, mut bullet) = (sp, sp);
        text.end.line = sp.end.line.saturating_sub(1);
        bullet.start = sp.end;
        self.paragraph_of(node, &kids[..kids.len().saturating_sub(2)], text);
        self.emit_empty_item(marker.as_bytes(), bullet);
    }

    fn paragraph_of<'a>(&mut self, node: Node<'a>, kids: &[Node<'a>], sp: Sourcepos) {
        let lines = lines_of(sp);
        if self.title_depth > 0 {
            let inl = build(node, false);
            let title = inl.text.replace('\u{FFFC}', "").trim().to_owned();
            if let Some(Frame {
                kind: ContainerKind::Alert { title: t, .. },
                ..
            }) = self.stack.last_mut()
                && !title.is_empty()
            {
                *t = Some(title);
            }
            return;
        }
        if let &[only] = kids {
            let special = match &only.data().value {
                NodeValue::Math(m) if m.dollar_math && m.display_math => Some(BlockKind::Math {
                    source: crate::math::unmask(&m.literal).trim().to_owned(),
                }),
                _ => embed_kind(only),
            };
            if let Some(k) = special {
                self.emit(k, lines);
                return;
            }
        }
        let is_break = |n: Option<Node<'a>>| {
            n.is_none_or(|n| matches!(n.data().value, NodeValue::SoftBreak | NodeValue::LineBreak))
        };
        let embed_line = |n: Node<'a>| {
            matches!(embed_kind(n), Some(BlockKind::Embed { .. }))
                && is_break(n.previous_sibling())
                && is_break(n.next_sibling())
        };
        if kids.iter().any(|&n| embed_line(n)) {
            let (mut start, mut line) = (0, lines.start);
            for (i, &n) in kids.iter().enumerate() {
                let Some(k) = Some(n).filter(|&n| embed_line(n)).and_then(embed_kind) else {
                    continue;
                };
                let l = lines_of(n.data().sourcepos)
                    .start
                    .max(line)
                    .min(lines.end - 1);
                if start + 1 < i {
                    self.emit_run(&kids[start..i - 1], line..l.max(line + 1));
                }
                self.emit(k, l..l + 1);
                (start, line) = (i + 2, l + 1);
            }
            if start < kids.len() {
                self.emit_run(&kids[start..], line..lines.end);
            }
            return;
        }
        self.emit_run(kids, lines);
    }

    fn emit_run(&mut self, nodes: &[Node<'_>], lines: std::ops::Range<u32>) {
        self.emit_para(inline::build_lines(nodes.iter().copied()), lines);
    }

    fn emit_para(
        &mut self,
        (inl, breaks, marks): (Inlines, Vec<(u32, u32)>, Vec<inline::Mark>),
        lines: std::ops::Range<u32>,
    ) {
        if inl.is_empty() {
            return;
        }
        let long = self.split && inl.text.len() > SPLIT_BYTES;
        self.emit(BlockKind::Paragraph(inl), lines);
        if long && let Some(b) = self.blocks.pop() {
            self.line_start(0);
            let src = Src {
                breaks: &breaks,
                marks: &marks,
                text: self.text,
                starts: self.line_starts.as_deref().unwrap_or_default(),
                cur: std::cell::Cell::new((usize::MAX, 0, 0, false, false)),
            };
            chunks(b, &src, &mut self.blocks);
        }
    }

    fn html_block(&mut self, literal: &str, sp: Sourcepos) {
        let lines = lines_of(sp);
        let pieces = html_block::simplify(literal, lines.start, &mut self.html);
        match pieces {
            None => {
                let t = literal.trim_end_matches(['\n', '\r']).to_owned();
                self.emit(BlockKind::Html { text: t }, lines);
            }
            Some(pieces) => {
                for p in pieces {
                    let mut r = p.lines;
                    r.end = r.end.min(lines.end).max(r.start + 1);
                    let before = self.blocks.len();
                    let col = (self.blocks.last().is_some_and(|b| b.lines.start == r.start))
                        .then(|| (sp.start.column.saturating_sub(1) as u32).saturating_add(p.col));
                    match p.kind {
                        html_block::Piece::Rule => self.emit(BlockKind::Rule, r),
                        html_block::Piece::Open(_) if self.stack.len() >= MAX_DEPTH => {
                            self.html.deep += 1;
                        }
                        html_block::Piece::Open(kind) => {
                            self.next_id += 1;
                            self.stack.push(Frame {
                                kind,
                                id: self.next_id,
                                pending_first: true,
                                emitted: false,
                                line: r.start,
                                html: true,
                                saved: None,
                            });
                        }
                        html_block::Piece::Close if self.html.deep > 0 => self.html.deep -= 1,
                        html_block::Piece::Close => {
                            if self.stack.last().is_some_and(|f| f.html) {
                                self.pop_frame();
                            }
                        }
                        html_block::Piece::Table {
                            aligns,
                            header,
                            rows,
                            spans,
                        } => self.emit(
                            BlockKind::Table {
                                aligns,
                                header,
                                rows,
                                spans,
                            },
                            r,
                        ),
                        html_block::Piece::Content {
                            inlines,
                            heading,
                            align,
                        } => {
                            self.piece_align = Some(align);
                            if let Some(level) = heading {
                                self.plains.push(inlines.text.replace('\u{FFFC}', ""));
                                self.emit(
                                    BlockKind::Heading {
                                        level,
                                        content: inlines,
                                        slug: String::new(),
                                    },
                                    r,
                                );
                            } else if inlines.objects.len() == 1
                                && inlines.text == "\u{FFFC}"
                                && inlines.spans.iter().all(|s| s.link.is_none())
                                && matches!(inlines.objects[0].kind, ObjectKind::Image { .. })
                            {
                                if let ObjectKind::Image {
                                    src,
                                    alt,
                                    title,
                                    wiki,
                                    size,
                                } = inlines.objects[0].kind.clone()
                                {
                                    self.emit(
                                        BlockKind::Image {
                                            src,
                                            alt,
                                            title,
                                            wiki,
                                            size,
                                        },
                                        r,
                                    );
                                }
                            } else {
                                self.emit(BlockKind::Paragraph(inlines), r);
                            }
                        }
                    }
                    if let Some(c) = col
                        && self.blocks.len() > before
                        && let Some(b) = self.blocks.last_mut()
                    {
                        b.col = c;
                    }
                }
            }
        }
    }
}

fn embed_kind(node: Node<'_>) -> Option<BlockKind> {
    match &node.data().value {
        NodeValue::Image(l) => {
            let (alt, size) = crate::imgsize::strip(&plain_text(node), false);
            let url = crate::math::unmask(&l.url);
            if let Some(target) = crate::embed::target(&url, &alt, size) {
                return Some(BlockKind::Embed { target });
            }
            Some(BlockKind::Image {
                src: url.into_owned(),
                alt,
                title: (!l.title.is_empty()).then(|| crate::math::unmask(&l.title).into_owned()),
                wiki: false,
                size,
            })
        }
        NodeValue::WikiLink(w) if w.embed => {
            if is_image_target(&w.url) {
                let (src, _, _) = split_wiki(&w.url);
                let alias = plain_text(node);
                let (alt, size) = if alias == w.url {
                    (String::new(), None)
                } else {
                    crate::imgsize::strip(&alias, true)
                };
                Some(BlockKind::Image {
                    src,
                    alt,
                    title: None,
                    wiki: true,
                    size,
                })
            } else {
                Some(BlockKind::Embed {
                    target: w.url.clone(),
                })
            }
        }
        _ => None,
    }
}

fn html_open(kind: u8, lit: &str) -> bool {
    let after = |start: &str, end: &str| {
        lit.find(start)
            .is_some_and(|i| lit[i + start.len()..].contains(end))
    };
    match kind {
        1 => {
            let l = lit.to_ascii_lowercase();
            !["</script>", "</pre>", "</style>", "</textarea>"]
                .iter()
                .any(|e| l.contains(e))
        }
        2 => !after("<!--", "-->"),
        3 => !after("<?", "?>"),
        4 => !after("<!", ">"),
        5 => !after("<![CDATA[", "]]>"),
        _ => false,
    }
}

fn strip_front_matter(s: &str) -> String {
    let s = s.trim_end_matches(['\n', '\r']);
    let body = match s.split_once('\n') {
        Some((_, rest)) => rest,
        None => "",
    };
    let body = match body.rsplit_once('\n') {
        Some((b, last)) if last.trim_end() == "---" => b,
        None if body.trim_end() == "---" => "",
        _ => body,
    };
    body.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_that_breaks_the_parser_is_shown_as_plain_text() {
        let bad = format!("# One\n\n{PANIC_MARK}\n\nlast line\n");
        let good = "# One\n\ntext\n".to_owned();
        let mut p = crate::IncrementalParser::new();
        for (text, blocks) in [(&good, 2), (&bad, 3), (&good, 2), (&bad, 3)] {
            assert_eq!(p.parse(text).blocks.len(), blocks);
            assert_eq!(parse(text).blocks.len(), blocks);
        }
        assert_eq!(parse(&bad).line_count, 6);
        assert!(crate::parse_head(&bad.repeat(50), 200).is_none());
    }
}
