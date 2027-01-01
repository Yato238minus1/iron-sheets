use crate::html::{self, Tag};
use crate::model::*;
use comrak::nodes::{Node, NodeValue};

#[derive(Default)]
pub(crate) struct Builder {
    text: String,
    spans: Vec<Span>,
    links: Vec<Link>,
    objects: Vec<InlineObject>,
    node_cnt: [u16; Style::COUNT],
    html_cnt: [u16; Style::COUNT],
    cur: Style,
    link: Option<u16>,
    link_stack: Vec<Option<u16>>,
    breaks: Vec<(u32, u32)>,
    marks: Vec<Mark>,
    lines: bool,
    pub html: bool,
    color: Option<[u8; 3]>,
    colors: Vec<Option<[u8; 3]>>,
    abbrs: u32,
}

#[derive(Clone, Copy)]
pub(crate) struct Mark {
    pub at: u32,
    pub line: u32,
    pub col: u32,
    pub len: u32,
    pub src_len: u32,
    pub skip: u32,
    pub end: (u32, u32),
}

const ALL_STYLES: [Style; Style::COUNT] = [
    Style::BOLD,
    Style::ITALIC,
    Style::STRIKE,
    Style::CODE,
    Style::SUP,
    Style::SUB,
    Style::UNDERLINE,
    Style::HIGHLIGHT,
    Style::KBD,
    Style::TAG,
    Style::DIM,
    Style::SMALL,
];

impl Builder {
    pub fn new() -> Self {
        Self {
            html: crate::html::inline_html(),
            ..Self::default()
        }
    }

    pub fn text_len(&self) -> usize {
        self.text.len()
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    fn recompute(&mut self) {
        let mut s = Style::EMPTY;
        for (i, st) in ALL_STYLES.iter().enumerate() {
            if self.node_cnt[i] > 0 || self.html_cnt[i] > 0 {
                s |= *st;
            }
        }
        self.cur = s;
    }

    fn idx(s: Style) -> usize {
        s.bits().trailing_zeros() as usize
    }

    pub fn node_open(&mut self, s: Style) {
        let i = Self::idx(s);
        self.node_cnt[i] = self.node_cnt[i].saturating_add(1);
        self.recompute();
    }

    pub fn node_close(&mut self, s: Style) {
        let i = Self::idx(s);
        self.node_cnt[i] = self.node_cnt[i].saturating_sub(1);
        self.recompute();
    }

    pub fn html_open(&mut self, s: Style) {
        let i = Self::idx(s);
        self.html_cnt[i] = self.html_cnt[i].saturating_add(1);
        self.recompute();
    }

    pub fn html_close(&mut self, s: Style) {
        let i = Self::idx(s);
        self.html_cnt[i] = self.html_cnt[i].saturating_sub(1);
        self.recompute();
    }

    pub fn push_link(&mut self, target: LinkTarget, title: Option<String>) {
        self.link_stack.push(self.link);
        if self.links.len() < u16::MAX as usize {
            self.links.push(Link { target, title });
            self.link = Some((self.links.len() - 1) as u16);
        }
    }

    pub fn pop_link(&mut self) {
        if let Some(l) = self.link_stack.pop() {
            self.link = l;
        }
    }

    pub fn push_str(&mut self, s: &str) {
        self.push_str_with(s, Style::EMPTY);
    }

    pub fn push_str_with(&mut self, s: &str, extra: Style) {
        let s = crate::math::unmask(s);
        if s.is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(&s);
        self.extend_span(start, extra);
    }

    fn extend_span(&mut self, start: usize, extra: Style) {
        let end = self.text.len();
        let style = self.cur | extra;
        let (start, end) = (start as u32, end as u32);
        if let Some(last) = self.spans.last_mut()
            && last.style == style
            && last.link == self.link
            && last.color == self.color
            && last.range.end == start
        {
            last.range.end = end;
            return;
        }
        self.spans.push(Span {
            range: start..end,
            style,
            link: self.link,
            color: self.color,
        });
    }

    pub fn push_object(&mut self, kind: ObjectKind) {
        let at = self.text.len() as u32;
        self.text.push('\u{FFFC}');
        self.extend_span(at as usize, Style::EMPTY);
        self.objects.push(InlineObject { at, kind });
    }

    pub fn html_tag(&mut self, tag: &Tag, raw: &str) {
        if let Some(style) = crate::html::inline_style(&tag.name) {
            if !self.html {
                self.push_str(raw);
            } else if tag.closing {
                self.html_close(style);
            } else {
                self.html_open(style);
            }
            return;
        }
        if !self.html && matches!(tag.name.as_str(), "span" | "font" | "q" | "abbr") {
            self.push_str(raw);
            return;
        }
        match tag.name.as_str() {
            "span" | "font" if tag.closing => {
                if let Some(c) = self.colors.pop() {
                    self.color = c;
                }
            }
            "span" | "font" => {
                self.colors.push(self.color);
                if let Some(c) = html::css_color(tag) {
                    self.color = Some(c);
                }
            }
            "q" => self.push_str(if tag.closing { "\u{201D}" } else { "\u{201C}" }),
            "abbr" if tag.closing => {
                if self.abbrs > 0 {
                    self.abbrs -= 1;
                    self.pop_link();
                }
            }
            "abbr" => {
                self.abbrs = self.abbrs.saturating_add(1);
                match tag
                    .attr("title")
                    .filter(|t| !t.is_empty() && self.link.is_none())
                {
                    Some(t) => self.push_link(LinkTarget::Abbr, Some(t.to_owned())),
                    None => self.link_stack.push(self.link),
                }
            }
            "br" => {
                if !tag.closing {
                    self.push_str("\n");
                }
            }
            "a" => {
                if tag.closing {
                    self.pop_link();
                } else {
                    match tag.attr("href") {
                        Some(h) if !h.is_empty() => self.push_link(
                            LinkTarget::Url(h.to_owned()),
                            tag.attr("title")
                                .filter(|t| !t.is_empty())
                                .map(str::to_owned),
                        ),
                        _ => self.link_stack.push(self.link),
                    }
                }
            }
            "img" => {
                if !tag.closing
                    && let Some(src) = tag.attr("src")
                {
                    self.push_object(ObjectKind::Image {
                        src: src.to_owned(),
                        alt: tag.attr("alt").unwrap_or("").to_owned(),
                        title: tag
                            .attr("title")
                            .filter(|t| !t.is_empty())
                            .map(str::to_owned),
                        wiki: false,
                        size: crate::ImageSize::html(tag.attr("width"), tag.attr("height")),
                    });
                }
            }
            _ => {}
        }
    }

    pub fn finish(mut self, paragraph: bool) -> Inlines {
        self.post_process(paragraph);
        self.spans.shrink_to_fit();
        self.links.shrink_to_fit();
        self.objects.shrink_to_fit();
        Inlines {
            text: self.text,
            spans: self.spans,
            links: self.links,
            objects: self.objects,
        }
    }

    fn post_process(&mut self, paragraph: bool) {
        let mut ranges: Vec<(u32, u32, Style, Option<u16>)> = Vec::new();
        let mut tag_names: Vec<(usize, String)> = Vec::new();
        let text = self.text.as_str();
        let bytes = text.as_bytes();
        if memchr::memchr(b'#', bytes).is_some() {
            let mut from = 0;
            while let Some(p) = memchr::memchr(b'#', &bytes[from..]) {
                let i = from + p;
                from = i + 1;
                if i > 0
                    && !text[..i]
                        .chars()
                        .next_back()
                        .is_some_and(char::is_whitespace)
                {
                    continue;
                }
                let mut j = i + 1;
                for c in text[j..].chars() {
                    if c.is_alphanumeric() || matches!(c, '_' | '-' | '/') {
                        j += c.len_utf8();
                    } else {
                        break;
                    }
                }
                if j == i + 1 || text[i + 1..j].bytes().all(|b| b.is_ascii_digit()) {
                    continue;
                }
                if !self.plain_range(i, j) {
                    continue;
                }
                tag_names.push((ranges.len(), text[i + 1..j].to_owned()));
                ranges.push((i as u32, j as u32, Style::TAG, None));
                from = j;
            }
        }
        if paragraph {
            let t = text.trim_end();
            let (start, tail) = match t.rfind(char::is_whitespace) {
                Some(p) => {
                    let ws = t[p..].chars().next().map_or(1, char::len_utf8);
                    (p + ws, &t[p + ws..])
                }
                None => (0, t),
            };
            if tail.len() > 1
                && tail.starts_with('^')
                && tail[1..]
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                && self.plain_range(start, t.len())
            {
                ranges.push((start as u32, t.len() as u32, Style::DIM, None));
            }
        }
        if ranges.is_empty() {
            return;
        }
        for (ri, name) in tag_names {
            if self.links.len() >= u16::MAX as usize {
                break;
            }
            self.links.push(Link {
                target: LinkTarget::Tag(name),
                title: None,
            });
            ranges[ri].3 = Some((self.links.len() - 1) as u16);
        }
        let old = std::mem::take(&mut self.spans);
        self.spans = apply_ranges(old, &ranges);
    }

    fn plain_range(&self, a: usize, b: usize) -> bool {
        let (a, b) = (a as u32, b as u32);
        let first = self.spans.partition_point(|s| s.range.end <= a);
        self.spans[first..]
            .iter()
            .take_while(|s| s.range.start < b)
            .all(|s| !s.style.contains(Style::CODE) && s.link.is_none())
    }
}

fn apply_ranges(spans: Vec<Span>, ranges: &[(u32, u32, Style, Option<u16>)]) -> Vec<Span> {
    let mut out = Vec::with_capacity(spans.len() + ranges.len() * 2);
    let mut ri = 0;
    for sp in spans {
        let mut start = sp.range.start;
        let end = sp.range.end;
        while start < end {
            while ri < ranges.len() && ranges[ri].1 <= start {
                ri += 1;
            }
            if ri == ranges.len() || ranges[ri].0 >= end {
                out.push(Span {
                    range: start..end,
                    ..sp
                });
                break;
            }
            let r = ranges[ri];
            if r.0 > start {
                out.push(Span {
                    range: start..r.0,
                    ..sp.clone()
                });
                start = r.0;
            }
            let e = r.1.min(end);
            out.push(Span {
                range: start..e,
                style: sp.style | r.2,
                link: r.3.or(sp.link),
                color: sp.color,
            });
            start = e;
        }
    }
    out
}

pub(crate) fn plain_text(node: Node<'_>) -> String {
    let mut s = String::new();
    for d in node.descendants() {
        match &d.data().value {
            NodeValue::Text(t) => s.push_str(t),
            NodeValue::Code(c) => s.push_str(&c.literal),
            NodeValue::SoftBreak | NodeValue::LineBreak => s.push(' '),
            NodeValue::ShortCode(sc) => s.push_str(&sc.emoji),
            _ => {}
        }
    }
    match crate::math::unmask(&s) {
        std::borrow::Cow::Owned(s) => s,
        std::borrow::Cow::Borrowed(_) => s,
    }
}

static EXCALIDRAW: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(cfg!(feature = "excalidraw"));

pub fn set_excalidraw(on: bool) {
    let on = on && cfg!(feature = "excalidraw");
    EXCALIDRAW.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn is_image_target(target: &str) -> bool {
    let name = target.split(['#', '|']).next().unwrap_or(target).trim();
    let drawings = EXCALIDRAW.load(std::sync::atomic::Ordering::Relaxed);
    if drawings
        && name.len() > 14
        && name.as_bytes()[name.len() - 14..].eq_ignore_ascii_case(b".excalidraw.md")
    {
        return true;
    }
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => {
            const EXTS: [&str; 9] = [
                "png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "avif", "ico",
            ];
            EXTS.iter().any(|e| ext.eq_ignore_ascii_case(e))
                || (drawings && ext.eq_ignore_ascii_case("excalidraw"))
        }
        _ => false,
    }
}

pub(crate) fn split_wiki(url: &str) -> (String, Option<String>, Option<String>) {
    match url.split_once('#') {
        None => (url.trim().to_owned(), None, None),
        Some((note, rest)) => {
            let rest = rest.trim();
            if let Some(b) = rest.strip_prefix('^') {
                (note.trim().to_owned(), None, Some(b.to_owned()))
            } else if rest.is_empty() {
                (note.trim().to_owned(), None, None)
            } else {
                (note.trim().to_owned(), Some(rest.to_owned()), None)
            }
        }
    }
}

pub(crate) fn build(root: Node<'_>, paragraph: bool) -> Inlines {
    let mut b = Builder::new();
    walk(&mut b, root);
    b.finish(paragraph)
}

pub(crate) fn build_lines<'a>(
    nodes: impl IntoIterator<Item = Node<'a>>,
) -> (Inlines, Vec<(u32, u32)>, Vec<Mark>) {
    let mut b = Builder::new();
    b.lines = true;
    for n in nodes {
        if enter(&mut b, n) {
            walk(&mut b, n);
            exit(&mut b, n);
        }
    }
    let breaks = std::mem::take(&mut b.breaks);
    let marks = std::mem::take(&mut b.marks);
    (b.finish(true), breaks, marks)
}

pub(crate) fn walk(b: &mut Builder, root: Node<'_>) {
    let Some(mut node) = root.first_child() else {
        return;
    };
    let mut entering = true;
    loop {
        if entering {
            if enter(b, node) {
                if let Some(c) = node.first_child() {
                    node = c;
                    continue;
                }
                exit(b, node);
            }
        } else {
            exit(b, node);
        }
        if let Some(n) = node.next_sibling() {
            node = n;
            entering = true;
            continue;
        }
        match node.parent() {
            Some(p) if !p.same_node(root) => {
                node = p;
                entering = false;
            }
            _ => break,
        }
    }
}

fn nonempty(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_owned())
}

fn mark(b: &mut Builder, value: &NodeValue, sp: comrak::nodes::Sourcepos) {
    let src_len = if sp.start.line == sp.end.line {
        (sp.end.column + 1).saturating_sub(sp.start.column) as u32
    } else {
        0
    };
    let (len, skip) = match value {
        NodeValue::Text(t) => (t.len() as u32, 0),
        NodeValue::Code(c) => {
            let (len, ticks) = (c.literal.len() as u32, c.num_backticks as u32);
            let pad = src_len.saturating_sub(len + 2 * ticks) / 2;
            (len, ticks + pad)
        }
        _ => (0, 0),
    };
    b.marks.push(Mark {
        at: b.text.len() as u32,
        line: sp.start.line.saturating_sub(1) as u32,
        col: sp.start.column.saturating_sub(1) as u32,
        len,
        src_len,
        skip,
        end: (sp.end.line.saturating_sub(1) as u32, sp.end.column as u32),
    });
}

fn enter(b: &mut Builder, node: Node<'_>) -> bool {
    let data = node.data();
    if b.lines {
        mark(b, &data.value, data.sourcepos);
    }
    match &data.value {
        NodeValue::Text(t) => b.push_str(t),
        NodeValue::SoftBreak | NodeValue::LineBreak => {
            if b.lines {
                let line = data.sourcepos.start.line.saturating_sub(1) as u32;
                b.breaks.push((b.text.len() as u32, line));
            }
            let soft = matches!(data.value, NodeValue::SoftBreak);
            b.push_str_with(
                "\n",
                if soft {
                    Style::SOFT_BREAK
                } else {
                    Style::EMPTY
                },
            );
        }
        NodeValue::Code(c) => b.push_str_with(&c.literal, Style::CODE),
        NodeValue::HtmlInline(h) => {
            let h = crate::math::unmask(h);
            if !h.starts_with("<!--")
                && let Some((tag, _)) = html::parse_tag(&h)
            {
                b.html_tag(&tag, &h);
            }
        }
        NodeValue::ShortCode(sc) => b.push_str(&sc.emoji),
        NodeValue::Math(m) => b.push_object(ObjectKind::Math {
            source: crate::math::unmask(&m.literal).trim().to_owned(),
        }),
        NodeValue::Image(l) => {
            let (alt, size) = crate::imgsize::strip(&plain_text(node), false);
            b.push_object(ObjectKind::Image {
                src: crate::math::unmask(&l.url).into_owned(),
                alt,
                title: nonempty(&crate::math::unmask(&l.title)),
                wiki: false,
                size,
            });
        }
        NodeValue::FootnoteReference(f) => {
            b.push_link(LinkTarget::Footnote(f.name.clone()), None);
            let label = if f.ix > 0 {
                format!("[{}]", f.ix)
            } else {
                format!("[{}]", f.name)
            };
            b.push_str_with(&label, Style::SUP);
            b.pop_link();
        }
        NodeValue::WikiLink(w) => {
            let alias = plain_text(node);
            if w.embed && is_image_target(&w.url) {
                let (src, _, _) = split_wiki(&w.url);
                let src = src.split('|').next().unwrap_or("").to_owned();
                let (alt, size) = if alias == w.url {
                    (String::new(), None)
                } else {
                    crate::imgsize::strip(&alias, true)
                };
                b.push_object(ObjectKind::Image {
                    src,
                    alt,
                    title: None,
                    wiki: true,
                    size,
                });
            } else {
                let (note, heading, block) = split_wiki(&w.url);
                let shown = if alias != w.url {
                    alias
                } else {
                    match (&heading, note.is_empty()) {
                        (Some(h), true) => h.clone(),
                        (Some(h), false) => format!("{note} > {h}"),
                        (None, true) => block.clone().map(|x| format!("^{x}")).unwrap_or_default(),
                        (None, false) => note.clone(),
                    }
                };
                b.push_link(
                    LinkTarget::Wiki {
                        note,
                        heading,
                        block,
                    },
                    None,
                );
                b.push_str(&shown);
                b.pop_link();
            }
            return false;
        }
        NodeValue::Link(l) => {
            b.push_link(
                LinkTarget::Url(crate::math::unmask(&l.url).into_owned()),
                nonempty(&crate::math::unmask(&l.title)),
            );
            return true;
        }
        NodeValue::Emph(_) => {
            b.node_open(Style::ITALIC);
            return true;
        }
        NodeValue::Strong(_) => {
            b.node_open(Style::BOLD);
            return true;
        }
        NodeValue::Strikethrough(_) => {
            b.node_open(Style::STRIKE);
            return true;
        }
        NodeValue::Highlight => {
            b.node_open(Style::HIGHLIGHT);
            return true;
        }
        NodeValue::Underline | NodeValue::Insert => {
            b.node_open(Style::UNDERLINE);
            return true;
        }
        NodeValue::Superscript => {
            b.node_open(Style::SUP);
            return true;
        }
        NodeValue::Subscript => {
            b.node_open(Style::SUB);
            return true;
        }
        NodeValue::CommentInline(_) => {}
        _ => return true,
    }
    false
}

fn exit(b: &mut Builder, node: Node<'_>) {
    match &node.data().value {
        NodeValue::Link(_) => b.pop_link(),
        NodeValue::Emph(_) => b.node_close(Style::ITALIC),
        NodeValue::Strong(_) => b.node_close(Style::BOLD),
        NodeValue::Strikethrough(_) => b.node_close(Style::STRIKE),
        NodeValue::Highlight => b.node_close(Style::HIGHLIGHT),
        NodeValue::Underline | NodeValue::Insert => b.node_close(Style::UNDERLINE),
        NodeValue::Superscript => b.node_close(Style::SUP),
        NodeValue::Subscript => b.node_close(Style::SUB),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_html_module_on_and_off() {
        for html in [true, false] {
            let mut b = Builder {
                html,
                ..Builder::default()
            };
            for (raw, text) in [("<kbd>", None), ("", Some("K")), ("</kbd>", None)] {
                match text {
                    Some(t) => b.push_str(t),
                    None => b.html_tag(&crate::html::parse_tag(raw).expect("tag").0, raw),
                }
            }
            if html {
                assert_eq!(
                    (
                        b.text(),
                        b.spans.iter().map(|s| s.style).collect::<Vec<_>>()
                    ),
                    ("K", vec![Style::KBD])
                );
            } else {
                assert_eq!(b.text(), "<kbd>K</kbd>");
            }
        }
    }
}
