use crate::html_block;
use crate::inline::{self, build, is_image_target, plain_text, split_wiki};
use crate::model::*;
use comrak::nodes::{AlertType, CalloutFold, Node, NodeValue, Sourcepos, TableAlignment};
use comrak::{Anchorizer, Arena, Options};
use rustc_hash::FxHasher;
use smallvec::SmallVec;
use std::hash::{Hash, Hasher};

pub fn parse(text: &str) -> Document {
    parse_full(text, &Pre::new(text)).0
}

pub(crate) struct Pre {
    pub line_count: u32,
    pub masked: Option<String>,
    pub display: Vec<crate::math::DisplayBlock>,
    pub fenced: Option<String>,
}

impl Pre {
    pub fn new(text: &str) -> Pre {
        let line_count = memchr::memchr_iter(b'\n', text.as_bytes()).count() as u32 + 1;
        let masked = crate::math::mask_relaxed(text);
        let display = crate::math::display_blocks(text);
        let fenced = (!display.is_empty())
            .then(|| fence_display(masked.as_deref().unwrap_or(text), &display));
        Pre {
            line_count,
            masked,
            display,
            fenced,
        }
    }
}

pub(crate) fn parse_full(text: &str, pre: &Pre) -> (Document, Vec<String>) {
    let src = pre.masked.as_deref().unwrap_or(text);
    let result = std::panic::catch_unwind(|| {
        parse_inner(pre.fenced.as_deref().unwrap_or(src), src, &pre.display)
    });
    let (mut blocks, plains) = match result {
        Ok(o) => (o.blocks, o.plains),
        Err(_) => (fallback(text), Vec::new()),
    };
    assign_slugs(&mut blocks, plains.iter().map(String::as_str));
    fix_lines(&mut blocks, pre.line_count);
    (
        Document {
            blocks,
            line_count: pre.line_count,
        },
        plains,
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

fn options() -> Options<'static> {
    let mut o = Options::default();
    let e = &mut o.extension;
    e.strikethrough = true;
    e.table = true;
    e.autolink = true;
    e.tasklist = true;
    e.footnotes = true;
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
}

pub(crate) fn parse_inner(text: &str, orig: &str, display: &[crate::math::DisplayBlock]) -> Out {
    let arena = Arena::new();
    let root = comrak::parse_document(&arena, text, &options());
    let mut cx = Cx {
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
    };
    cx.walk(root);
    Out {
        blocks: cx.blocks,
        plains: cx.plains,
        frames: cx.next_id,
        open_leaf: cx.open_leaf,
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
    let mut prev_end = 0u32;
    for b in blocks {
        let s = b.lines.start.max(prev_end).min(line_count);
        let e = b.lines.end.max(s).min(line_count.max(s));
        b.lines = s..e;
        prev_end = e;
    }
}

struct Frame {
    kind: ContainerKind,
    id: u32,
    pending_first: bool,
    emitted: bool,
    tight: bool,
    line: u32,
}

struct ListState {
    ordered: bool,
    next: u32,
    tight: bool,
}

struct Cx<'t> {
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
}

fn lines_of(sp: Sourcepos) -> std::ops::Range<u32> {
    let s = sp.start.line.saturating_sub(1) as u32;
    let e = (sp.end.line as u32).max(s + 1);
    s..e
}

impl<'t> Cx<'t> {
    fn walk<'a>(&mut self, root: Node<'a>) {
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

    fn push_frame(&mut self, kind: ContainerKind, tight: bool, sp: Sourcepos) {
        self.next_id += 1;
        self.stack.push(Frame {
            kind,
            id: self.next_id,
            pending_first: true,
            emitted: false,
            tight,
            line: sp.start.line.saturating_sub(1) as u32,
        });
    }

    fn emit(&mut self, kind: BlockKind, lines: std::ops::Range<u32>) {
        let mut containers: SmallVec<[Container; 2]> = SmallVec::new();
        for f in self.stack.iter_mut() {
            containers.push(Container {
                id: f.id,
                kind: f.kind.clone(),
                first: f.pending_first,
            });
            f.pending_first = false;
            f.emitted = true;
        }
        let is_heading = matches!(kind, BlockKind::Heading { .. });
        let spacing = if self.blocks.is_empty() {
            Spacing::None
        } else if is_heading || self.prev_heading {
            Spacing::Loose
        } else if self
            .stack
            .last()
            .is_some_and(|f| f.tight && matches!(f.kind, ContainerKind::ListItem { .. }))
        {
            Spacing::Tight
        } else {
            Spacing::Normal
        };
        self.prev_heading = is_heading;
        self.blocks
            .push(make_block(kind, lines, containers, spacing));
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

    fn enter<'a>(&mut self, node: Node<'a>) -> bool {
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
                    let t = strip_front_matter(s);
                    self.emit(BlockKind::FrontMatter { text: t }, lines_of(sp));
                    Act::Leaf
                }
                NodeValue::BlockQuote | NodeValue::MultilineBlockQuote(_) => {
                    self.push_frame(ContainerKind::Quote, false, sp);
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
                            title: a.title.clone(),
                            folded: None,
                        },
                        false,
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
                        false,
                        sp,
                    );
                    Act::Descend
                }
                NodeValue::CalloutTitle => {
                    self.title_depth += 1;
                    Act::Descend
                }
                NodeValue::List(l) => {
                    self.lists.push(ListState {
                        ordered: l.list_type == comrak::nodes::ListType::Ordered,
                        next: l.start.min(u32::MAX as usize) as u32,
                        tight: l.tight,
                    });
                    Act::Descend
                }
                NodeValue::Item(_) | NodeValue::TaskItem(_) => {
                    let (ordered, tight) = match self.lists.last_mut() {
                        Some(l) => {
                            let n = l.next;
                            l.next = l.next.saturating_add(1);
                            (l.ordered.then_some(n), l.tight)
                        }
                        None => (None, true),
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
                    self.push_frame(ContainerKind::ListItem { ordered, task }, tight, sp);
                    Act::Descend
                }
                NodeValue::FootnoteDefinition(d) => {
                    self.push_frame(
                        ContainerKind::Footnote {
                            label: d.name.clone(),
                        },
                        false,
                        sp,
                    );
                    Act::Descend
                }
                NodeValue::Paragraph => {
                    drop(data);
                    self.paragraph(node, sp);
                    Act::Leaf
                }
                NodeValue::Heading(h)
                    if h.setext && h.level == 2 && self.empty_sub_bullet(sp) =>
                {
                    drop(data);
                    let (mut text, mut bullet) = (sp, sp);
                    text.end.line = sp.end.line.saturating_sub(1);
                    bullet.start = sp.end;
                    self.paragraph(node, text);
                    let item = ContainerKind::ListItem {
                        ordered: None,
                        task: None,
                    };
                    self.push_frame(item, true, bullet);
                    self.emit(BlockKind::Paragraph(Inlines::default()), lines_of(bullet));
                    self.stack.pop();
                    Act::Leaf
                }
                NodeValue::Heading(h) => {
                    let level = h.level.clamp(1, 6);
                    drop(data);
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
                        let cells: Vec<Inlines> = row.children().map(|c| build(c, false)).collect();
                        if is_header {
                            header = cells;
                        } else {
                            rows.push(cells);
                        }
                    }
                    self.emit(
                        BlockKind::Table {
                            aligns,
                            header,
                            rows,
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

    fn exit<'a>(&mut self, node: Node<'a>) {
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
            if let Some(f) = self.stack.last()
                && !f.emitted
            {
                let l = f.line;
                self.emit(BlockKind::Paragraph(Inlines::default()), l..l + 1);
            }
            self.stack.pop();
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

    fn paragraph<'a>(&mut self, node: Node<'a>, sp: Sourcepos) {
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
        if let Some(only) = node.first_child()
            && only.next_sibling().is_none()
        {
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
            n.is_none_or(|n| {
                matches!(n.data().value, NodeValue::SoftBreak | NodeValue::LineBreak)
            })
        };
        let embed_line = |n: Node<'a>| {
            matches!(&n.data().value, NodeValue::WikiLink(w) if w.embed && !is_image_target(&w.url))
                && is_break(n.previous_sibling())
                && is_break(n.next_sibling())
        };
        if node.children().any(embed_line) {
            let kids: Vec<Node<'a>> = node.children().collect();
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
        let inl = build(node, true);
        if inl.is_empty() {
            return;
        }
        self.emit(BlockKind::Paragraph(inl), lines);
    }

    fn emit_run<'a>(&mut self, nodes: &[Node<'a>], lines: std::ops::Range<u32>) {
        let inl = inline::build_nodes(nodes);
        if !inl.is_empty() {
            self.emit(BlockKind::Paragraph(inl), lines);
        }
    }

    fn html_block(&mut self, literal: &str, sp: Sourcepos) {
        let lines = lines_of(sp);
        let pieces = html_block::simplify(literal, lines.start);
        match pieces {
            None => {
                let t = literal.trim_end_matches(['\n', '\r']).to_owned();
                self.emit(BlockKind::Html { text: t }, lines);
            }
            Some(pieces) => {
                for p in pieces {
                    let mut r = p.lines;
                    r.end = r.end.min(lines.end).max(r.start + 1);
                    match p.kind {
                        html_block::Piece::Rule => self.emit(BlockKind::Rule, r),
                        html_block::Piece::Content { inlines, heading } => {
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
                }
            }
        }
    }
}

fn embed_kind(node: Node<'_>) -> Option<BlockKind> {
    match &node.data().value {
        NodeValue::Image(l) => {
            let (alt, size) = crate::imgsize::strip(&plain_text(node), false);
            Some(BlockKind::Image {
                src: l.url.clone(),
                alt,
                title: (!l.title.is_empty()).then(|| l.title.clone()),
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
