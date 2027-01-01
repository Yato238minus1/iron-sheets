use crate::imgsize::ImageSize;
use crate::model::*;
use std::fmt::Write;
use std::ops::Range;

pub enum Object<'a> {
    Image {
        src: &'a str,
        alt: &'a str,
        wiki: bool,
        size: Option<ImageSize>,
    },
    Embed(&'a str),
    Math {
        source: &'a str,
        display: bool,
    },
    Code {
        lang: &'a str,
        text: &'a str,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub url: String,
    pub width: u32,
    pub height: u32,
    pub drop: f32,
}

pub trait Hooks {
    fn picture(&mut self, block: usize, o: &Object<'_>) -> Option<Picture>;
    fn code(&mut self, lang: &str, text: &str) -> Vec<(Range<usize>, [u8; 3])>;
    fn alert_color(&self, kind: &AlertKind) -> [u8; 3];
    fn soft_breaks(&self) -> bool;
}

pub const HTML_HEAD: &str =
    "<meta charset=\"utf-8\"><meta name=\"generator\" content=\"iron sheets\">";

pub fn is_own(html: &str) -> bool {
    html[..html.floor_char_boundary(1024)].contains(HTML_HEAD)
}

pub fn to_html(blocks: &[Block], hooks: &mut dyn Hooks) -> String {
    let mut w = W {
        out: HTML_HEAD.to_string(),
        hooks,
        open: Vec::new(),
        block: 0,
        fresh: false,
        close: "",
    };
    let inline = matches!(blocks, [b] if b.containers.is_empty() && b.align == Align::None);
    for (i, b) in blocks.iter().enumerate() {
        w.block = i;
        let joined = i > 0 && b.continues_line_of(&blocks[i - 1]);
        let joins = blocks.get(i + 1).is_some_and(|n| n.continues_line_of(b));
        w.containers(b);
        w.block(b, inline, joined, joins);
    }
    w.leave(0, None);
    w.out
}

pub fn data_url(mime: &str, data: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(mime.len() + 13 + data.len().div_ceil(3) * 4);
    let _ = write!(s, "data:{mime};base64,");
    for c in data.chunks(3) {
        let n = c.iter().fold(0u32, |n, b| (n << 8) | u32::from(*b)) << (8 * (3 - c.len()));
        for k in 0..4 {
            s.push(if k <= c.len() {
                char::from(ABC[(n >> (18 - 6 * k)) as usize & 63])
            } else {
                '='
            });
        }
    }
    s
}

pub fn escape(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\0' => {}
            c => out.push(c),
        }
    }
}

fn portable(url: &str) -> bool {
    let l = url.trim().to_ascii_lowercase();
    ["http://", "https://", "mailto:", "tel:", "ftp://"]
        .iter()
        .any(|p| l.starts_with(p))
}

fn file_name(src: &str) -> &str {
    src.rsplit(['/', '\\']).next().unwrap_or(src)
}

fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn align_attr(a: Align) -> &'static str {
    match a {
        Align::Center => " align=\"center\"",
        Align::Right => " align=\"right\"",
        Align::None | Align::Left => "",
    }
}

const TAGS: [(Style, &str, &str); 10] = [
    (Style::BOLD, "<strong>", "</strong>"),
    (Style::ITALIC, "<em>", "</em>"),
    (Style::STRIKE, "<s>", "</s>"),
    (Style::UNDERLINE, "<u>", "</u>"),
    (
        Style::HIGHLIGHT,
        "<span style=\"background-color:#fff3a3\">",
        "</span>",
    ),
    (Style::SMALL, "<small>", "</small>"),
    (Style::SUP, "<sup>", "</sup>"),
    (Style::SUB, "<sub>", "</sub>"),
    (Style::KBD, "<kbd>", "</kbd>"),
    (Style::CODE, "<code>", "</code>"),
];

const PRE: &str = "<pre style=\"font-family:monospace;background-color:#f6f8fa;padding:8px\">";

struct W<'h, 'b> {
    out: String,
    hooks: &'h mut dyn Hooks,
    open: Vec<&'b Container>,
    block: usize,
    fresh: bool,
    close: &'static str,
}

fn same_list(a: &ContainerKind, b: Option<&Container>) -> bool {
    let (
        ContainerKind::ListItem {
            ordered: a,
            bullet: x,
            ..
        },
        Some(ContainerKind::ListItem {
            ordered: b,
            bullet: y,
            ..
        }),
    ) = (a, b.map(|b| &b.kind))
    else {
        return false;
    };
    match (a, b) {
        (None, None) => x == y,
        (Some(a), Some(b)) => a.checked_add(1) == Some(*b),
        _ => false,
    }
}

impl<'b> W<'_, 'b> {
    fn leave(&mut self, keep: usize, next: Option<&Container>) -> bool {
        let mut goes_on = false;
        while self.open.len() > keep {
            let Some(c) = self.open.pop() else { break };
            match &c.kind {
                ContainerKind::ListItem { ordered, .. } => {
                    self.out.push_str("</li>");
                    goes_on = self.open.len() == keep && same_list(&c.kind, next);
                    if !goes_on {
                        self.out
                            .push_str(if ordered.is_some() { "</ol>" } else { "</ul>" });
                    }
                }
                ContainerKind::Quote | ContainerKind::Alert { .. } => {
                    self.out.push_str("</blockquote>");
                }
                ContainerKind::Footnote { .. } => self.out.push_str("</div>"),
            }
        }
        goes_on
    }

    fn containers(&mut self, b: &'b Block) {
        let keep = self
            .open
            .iter()
            .zip(&b.containers)
            .take_while(|(a, c)| a.id == c.id)
            .count();
        let mut goes_on = self.leave(keep, b.containers.get(keep));
        for c in &b.containers[keep..] {
            self.fresh = false;
            match &c.kind {
                ContainerKind::Quote => self.out.push_str("<blockquote>"),
                ContainerKind::Alert { kind, title, .. } => {
                    let color = hex(self.hooks.alert_color(kind));
                    let _ = write!(
                        self.out,
                        "<blockquote style=\"border-left:4px solid {color};padding-left:10px;margin-left:0\">"
                    );
                    if c.first {
                        let _ = write!(self.out, "<p><strong style=\"color:{color}\">");
                        escape(&alert_title(kind, title.as_deref()), &mut self.out);
                        self.out.push_str("</strong></p>");
                    }
                }
                ContainerKind::ListItem { ordered, task, .. } => {
                    match ordered {
                        _ if goes_on => {}
                        None => self.out.push_str("<ul>"),
                        Some(1) => self.out.push_str("<ol>"),
                        Some(n) => {
                            let _ = write!(self.out, "<ol start=\"{n}\">");
                        }
                    }
                    self.out.push_str(match task {
                        _ if !c.first => "<li style=\"list-style-type:none\">",
                        None => "<li>",
                        Some(t) if t.checked => "<li style=\"list-style-type:none\">\u{2611} ",
                        Some(_) => "<li style=\"list-style-type:none\">\u{2610} ",
                    });
                    self.fresh = true;
                }
                ContainerKind::Footnote { label, number } => {
                    self.out.push_str("<div><sup>");
                    match number {
                        Some(n) => _ = write!(self.out, "[{n}]"),
                        None => escape(label, &mut self.out),
                    }
                    self.out.push_str("</sup> ");
                    self.fresh = true;
                }
            }
            goes_on = false;
            self.open.push(c);
        }
    }

    fn block(&mut self, b: &Block, inline: bool, joined: bool, joins: bool) {
        let bare = std::mem::take(&mut self.fresh) || inline;
        match &b.kind {
            BlockKind::Paragraph(i) => {
                if !joined {
                    self.close = if bare && b.align == Align::None {
                        ""
                    } else {
                        let _ = write!(self.out, "<p{}>", align_attr(b.align));
                        "</p>"
                    };
                }
                self.inlines(i);
                if !joins {
                    self.out.push_str(self.close);
                }
            }
            BlockKind::Heading { level, content, .. } => {
                let level = (*level).clamp(1, 6);
                let _ = write!(self.out, "<h{level}{}>", align_attr(b.align));
                self.inlines(content);
                let _ = write!(self.out, "</h{level}>");
            }
            BlockKind::Code { lang, text } => {
                match self.hooks.picture(self.block, &Object::Code { lang, text }) {
                    Some(p) => self.picture_block(&p, "", "", b.align),
                    None => self.pre(lang, text),
                }
            }
            BlockKind::Typst { source } => self.pre("typst", source),
            BlockKind::Html { text } => match crate::html::remote_embed(text) {
                Some(e) if portable(&e.url) => {
                    self.out.push_str("<p>");
                    self.link(&e.url, &e.url);
                    self.out.push_str("</p>");
                }
                _ => self.pre("", text),
            },
            BlockKind::FrontMatter { text } => self.pre("", text),
            BlockKind::Math { source } => {
                let o = Object::Math {
                    source,
                    display: true,
                };
                match self.hooks.picture(self.block, &o) {
                    Some(p) => {
                        let align = if b.align == Align::None {
                            Align::Center
                        } else {
                            b.align
                        };
                        self.picture_block(&p, "$$", source, align);
                    }
                    None => self.pre("", source),
                }
            }
            BlockKind::Table {
                aligns,
                header,
                rows,
                spans,
            } => self.table(aligns, header, rows, spans),
            BlockKind::Rule => self.out.push_str("<hr>"),
            BlockKind::Image {
                src,
                alt,
                wiki,
                size,
                ..
            } => {
                let _ = write!(self.out, "<p{}>", align_attr(b.align));
                self.image(src, alt, *wiki, *size, false);
                self.out.push_str("</p>");
            }
            BlockKind::Embed { target } => {
                self.out.push_str("<p>");
                let shown = crate::embed::shown(target);
                match self.hooks.picture(self.block, &Object::Embed(target)) {
                    Some(p) => self.picture(&p, "", file_name(shown)),
                    None => escape(file_name(shown), &mut self.out),
                }
                self.out.push_str("</p>");
            }
        }
    }

    fn picture(&mut self, p: &Picture, wrap: &str, alt: &str) {
        let _ = write!(
            self.out,
            "<img src=\"{}\" width=\"{}\" height=\"{}\" alt=\"{wrap}",
            p.url, p.width, p.height
        );
        escape(alt, &mut self.out);
        let _ = write!(self.out, "{wrap}\"");
        if p.drop > 0.0 {
            let _ = write!(self.out, " style=\"vertical-align:-{}px\"", p.drop);
        }
        self.out.push('>');
    }

    fn picture_block(&mut self, p: &Picture, wrap: &str, alt: &str, align: Align) {
        let _ = write!(self.out, "<p{}>", align_attr(align));
        self.picture(p, wrap, alt);
        self.out.push_str("</p>");
    }

    fn image(&mut self, src: &str, alt: &str, wiki: bool, size: Option<ImageSize>, linked: bool) {
        let o = Object::Image {
            src,
            alt,
            wiki,
            size,
        };
        let name = if alt.is_empty() { file_name(src) } else { alt };
        match self.hooks.picture(self.block, &o) {
            Some(p) => self.picture(&p, "", name),
            None if portable(src) && !linked => self.link(src, name),
            None => escape(name, &mut self.out),
        }
    }

    fn link(&mut self, url: &str, text: &str) {
        self.out.push_str("<a href=\"");
        escape(url.trim(), &mut self.out);
        self.out.push_str("\">");
        escape(text, &mut self.out);
        self.out.push_str("</a>");
    }

    fn pre(&mut self, lang: &str, text: &str) {
        let text = text.trim_end_matches('\n');
        self.out.push_str(PRE);
        let mut at = 0;
        for (r, c) in self.hooks.code(lang, text) {
            let (Some(gap), Some(run)) = (text.get(at..r.start), text.get(r.clone())) else {
                continue;
            };
            escape(gap, &mut self.out);
            let _ = write!(self.out, "<span style=\"color:{}\">", hex(c));
            escape(run, &mut self.out);
            self.out.push_str("</span>");
            at = r.end;
        }
        escape(text.get(at..).unwrap_or_default(), &mut self.out);
        self.out.push_str("</pre>");
    }

    fn table(
        &mut self,
        aligns: &[Align],
        header: &[Inlines],
        rows: &[Vec<Inlines>],
        spans: &[CellSpan],
    ) {
        self.out.push_str(
            "<table border=\"1\" cellspacing=\"0\" cellpadding=\"4\" style=\"border-collapse:collapse\">",
        );
        let cols = rows
            .iter()
            .map(Vec::len)
            .chain([header.len()])
            .max()
            .unwrap_or(0);
        let mut covered = rustc_hash::FxHashSet::default();
        let spans: rustc_hash::FxHashMap<_, _> = spans
            .iter()
            .map(|s| ((s.row as usize, s.col as usize), s))
            .collect();
        let all = std::iter::once(header).chain(rows.iter().map(Vec::as_slice));
        for (r, row) in all.enumerate() {
            if r == 0 && header.is_empty() {
                continue;
            }
            self.out.push_str("<tr>");
            for c in 0..cols {
                if covered.contains(&(r, c)) {
                    continue;
                }
                let tag = if r == 0 { "th" } else { "td" };
                let _ = write!(self.out, "<{tag}");
                if let Some(s) = spans.get(&(r, c)) {
                    let down = (s.rows as usize).min(rows.len() + 1 - r);
                    let over = (s.cols as usize).min(cols - c);
                    for (n, name) in [(over, "colspan"), (down, "rowspan")] {
                        if n > 1 {
                            let _ = write!(self.out, " {name}=\"{n}\"");
                        }
                    }
                    covered.extend((r..r + down).flat_map(|r| (c..c + over).map(move |c| (r, c))));
                }
                self.out
                    .push_str(align_attr(aligns.get(c).copied().unwrap_or(Align::None)));
                self.out.push('>');
                if let Some(i) = row.get(c) {
                    self.inlines(i);
                }
                let _ = write!(self.out, "</{tag}>");
            }
            self.out.push_str("</tr>");
        }
        self.out.push_str("</table>");
    }

    fn inlines(&mut self, i: &Inlines) {
        let whole = [Span {
            range: 0..i.text.len() as u32,
            style: Style::EMPTY,
            link: None,
            color: None,
        }];
        let spans = if i.spans.is_empty() {
            &whole[..]
        } else {
            &i.spans[..]
        };
        let mut objects = i.objects.iter().peekable();
        for sp in spans {
            let range = sp.range.start as usize..sp.range.end as usize;
            let Some(text) = i.text.get(range.clone()) else {
                continue;
            };
            let target = sp
                .link
                .and_then(|l| i.links.get(usize::from(l)))
                .map(|l| &l.target);
            let mut ends = Vec::new();
            let mut linked = false;
            if let Some(LinkTarget::Url(u)) = target
                && portable(u)
            {
                self.out.push_str("<a href=\"");
                escape(u.trim(), &mut self.out);
                self.out.push_str("\">");
                ends.push("</a>");
                linked = true;
            }
            if let Some(c) = sp.color {
                let _ = write!(self.out, "<span style=\"color:{}\">", hex(c));
                ends.push("</span>");
            }
            for (s, open, close) in TAGS {
                if sp.style.contains(s) {
                    self.out.push_str(open);
                    ends.push(close);
                }
            }
            if sp.style.contains(Style::SOFT_BREAK) && !self.hooks.soft_breaks() {
                self.out.push(' ');
            } else {
                let mut at = 0;
                for (k, c) in text
                    .char_indices()
                    .filter(|(_, c)| matches!(c, '\n' | '\u{FFFC}'))
                {
                    escape(&text[at..k], &mut self.out);
                    at = k + c.len_utf8();
                    if c == '\n' {
                        self.out.push_str("<br>");
                        continue;
                    }
                    let here = (range.start + k) as u32;
                    while objects.next_if(|o| o.at < here).is_some() {}
                    if let Some(o) = objects.next_if(|o| o.at == here) {
                        self.object(&o.kind, linked);
                    }
                }
                escape(&text[at..], &mut self.out);
            }
            ends.iter().rev().for_each(|e| self.out.push_str(e));
        }
    }

    fn object(&mut self, o: &ObjectKind, linked: bool) {
        match o {
            ObjectKind::Math { source } => {
                let o = Object::Math {
                    source,
                    display: false,
                };
                if let Some(p) = self.hooks.picture(self.block, &o) {
                    self.picture(&p, "$", source);
                } else {
                    self.out.push_str("<code>");
                    escape(source, &mut self.out);
                    self.out.push_str("</code>");
                }
            }
            ObjectKind::Image {
                src,
                alt,
                wiki,
                size,
                ..
            } => self.image(src, alt, *wiki, *size, linked),
        }
    }
}

pub fn alert_title(kind: &AlertKind, title: Option<&str>) -> String {
    if let Some(t) = title.filter(|t| !t.is_empty()) {
        return t.to_owned();
    }
    let name = match kind {
        AlertKind::Note => "Note",
        AlertKind::Tip => "Tip",
        AlertKind::Important => "Important",
        AlertKind::Warning => "Warning",
        AlertKind::Caution => "Caution",
        AlertKind::Details => "Details",
        AlertKind::Other(o) => o.as_str(),
    };
    let mut cs = name.chars();
    match cs.next() {
        Some(c) => c.to_uppercase().chain(cs).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake;

    impl Hooks for Fake {
        fn picture(&mut self, _: usize, o: &Object<'_>) -> Option<Picture> {
            let url = match o {
                Object::Image { src, .. } if src.starts_with("ok") => format!("data:{src}"),
                Object::Embed(t) if t.starts_with("ok") => format!("data:{t}"),
                Object::Math { source, .. } if *source != "bad" => "data:math".into(),
                Object::Code {
                    lang: "mermaid", ..
                } => "data:dia".into(),
                _ => return None,
            };
            Some(Picture {
                url,
                width: 10,
                height: 5,
                drop: if matches!(o, Object::Math { display: false, .. }) {
                    2.5
                } else {
                    0.0
                },
            })
        }
        fn code(&mut self, lang: &str, _: &str) -> Vec<(Range<usize>, [u8; 3])> {
            if lang == "rs" {
                vec![(0..2, [255, 0, 16])]
            } else {
                vec![]
            }
        }
        fn alert_color(&self, _: &AlertKind) -> [u8; 3] {
            [9, 105, 218]
        }
        fn soft_breaks(&self) -> bool {
            true
        }
    }

    fn html(md: &str) -> String {
        let h = to_html(&crate::parse(md).blocks, &mut Fake);
        let body = h.strip_prefix(HTML_HEAD).unwrap_or("no head");
        body.to_string()
    }

    #[test]
    fn inline_styles_links_and_escaping() {
        assert_eq!(
            html("a **b** *c* ~~d~~ `e<&` [f](https://x.y/?a=1&b=\"2\")"),
            "a <strong>b</strong> <em>c</em> <s>d</s> <code>e&lt;&amp;</code> \
             <a href=\"https://x.y/?a=1&amp;b=&quot;2&quot;\">f</a>"
        );
        assert_eq!(html("one\ntwo"), "one<br>two");
        assert_eq!(html("# T *x*\n\npara"), "<h1>T <em>x</em></h1><p>para</p>");
    }

    #[test]
    fn only_web_and_mail_links_leave_the_machine() {
        for l in [
            "[a](/home/me/secret.md)",
            "[a](file:///home/me/x)",
            "[a](other.md)",
            "[a](#head)",
            "[a](javascript:alert)",
            "[[a]]",
            "![a](/home/me/x.png)",
        ] {
            assert_eq!(html(l).replace("<p>", "").replace("</p>", ""), "a", "{l}");
        }
        assert_eq!(html("![](/home/me/x.png)"), "<p>x.png</p>");
        assert_eq!(html("t ![](/home/me/x.png)"), "t x.png");
        assert_eq!(html("![](C:\\me\\x.png)"), "<p>x.png</p>");
        assert_eq!(html("[a](mailto:a@b.c)"), "<a href=\"mailto:a@b.c\">a</a>");
    }

    #[test]
    fn lists_nest_and_tasks_keep_their_state() {
        assert_eq!(
            html("- a\n  - b\n- c\n\nx"),
            "<ul><li>a<ul><li>b</li></ul></li><li>c</li></ul><p>x</p>"
        );
        assert_eq!(
            html("3. a\n4. b"),
            "<ol start=\"3\"><li>a</li><li>b</li></ol>"
        );
        assert_eq!(
            html("- [x] a\n- [ ] b"),
            "<ul><li style=\"list-style-type:none\">\u{2611} a</li>\
             <li style=\"list-style-type:none\">\u{2610} b</li></ul>"
        );
        assert_eq!(
            html("- a\n\n1. b"),
            "<ul><li>a</li></ul><ol><li>b</li></ol>"
        );
    }

    #[test]
    fn quotes_and_callouts() {
        assert_eq!(
            html("> a\n>\n> b"),
            "<blockquote><p>a</p><p>b</p></blockquote>"
        );
        assert_eq!(
            html("> [!note] Hey & x\n> body"),
            "<blockquote style=\"border-left:4px solid #0969da;padding-left:10px;margin-left:0\">\
             <p><strong style=\"color:#0969da\">Hey &amp; x</strong></p><p>body</p></blockquote>"
        );
    }

    #[test]
    fn tables_keep_alignment_and_spans() {
        const T: &str = "<table border=\"1\" cellspacing=\"0\" cellpadding=\"4\" style=\"border-collapse:collapse\">";
        assert_eq!(
            html("|a|b|\n|-|-:|\n|**c**|d|"),
            format!(
                "{T}<tr><th>a</th><th align=\"right\">b</th></tr>\
                 <tr><td><strong>c</strong></td><td align=\"right\">d</td></tr></table>"
            )
        );
        let h =
            html("<table><tr><td colspan=\"2\">x</td></tr><tr><td>1</td><td>2</td></tr></table>");
        assert!(h.contains("colspan=\"2\">x</td></tr>"), "{h}");
        assert!(h.contains("1</td><td>2</td>"), "{h}");
    }

    #[test]
    fn code_math_images_and_diagrams() {
        const PRE: &str =
            "<pre style=\"font-family:monospace;background-color:#f6f8fa;padding:8px\">";
        assert_eq!(
            html("```rs\nfn a<T>()\n```"),
            format!("{PRE}<span style=\"color:#ff0010\">fn</span> a&lt;T&gt;()</pre>")
        );
        assert_eq!(
            html("t $x$ ![p](ok.png)"),
            "t <img src=\"data:math\" width=\"10\" height=\"5\" alt=\"$x$\" style=\"vertical-align:-2.5px\"> \
             <img src=\"data:ok.png\" width=\"10\" height=\"5\" alt=\"p\">"
        );
        assert_eq!(html("t $bad$"), "t <code>bad</code>");
        assert_eq!(
            html("$$y$$"),
            "<p align=\"center\"><img src=\"data:math\" width=\"10\" height=\"5\" alt=\"$$y$$\"></p>"
        );
        assert!(html("```mermaid\ngraph\n```").contains("data:dia"));
        assert_eq!(
            html("![p](https://a.b/x.png)"),
            "<p><a href=\"https://a.b/x.png\">p</a></p>"
        );
    }

    #[test]
    fn unknown_html_stays_text_and_base64_is_right() {
        let h = html("<script>alert(1)</script>\n\n<form action=x>\n<input>\n</form>\n");
        assert!(!h.contains("<script") && !h.contains("<form"), "{h}");
        assert_eq!(data_url("a/b", b"Man"), "data:a/b;base64,TWFu");
        assert_eq!(data_url("a/b", b"Ma"), "data:a/b;base64,TWE=");
        assert_eq!(data_url("a/b", b"M"), "data:a/b;base64,TQ==");
    }

    #[test]
    fn own_html_is_told_apart_also_behind_a_wrapper() {
        assert!(is_own(&format!("<html><body>{HTML_HEAD}<p>x</p>")));
        assert!(!is_own("<meta charset=\"utf-8\"><p>iron sheets</p>"));
        assert!(!is_own(&"ä".repeat(2000)));
        assert!(!is_own(""));
    }

    #[test]
    fn a_picture_that_is_missing_inside_a_link_is_only_its_text() {
        assert_eq!(
            html("[![b & c](https://a.b/x.svg)](https://a.b)"),
            "<a href=\"https://a.b\">b &amp; c</a>"
        );
    }

    #[test]
    fn a_list_item_cut_at_its_start_gets_no_second_marker() {
        let doc = crate::parse("- [x] a\n\n  b\n- [ ] c");
        let h = to_html(&doc.blocks[1..], &mut Fake);
        let h = h.strip_prefix(HTML_HEAD).expect("head");
        assert_eq!(
            h,
            "<ul><li style=\"list-style-type:none\">b</li>\
             <li style=\"list-style-type:none\">\u{2610} c</li></ul>"
        );
    }
}
