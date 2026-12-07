use crate::model::*;
use rustc_hash::FxHashMap;
use std::fmt::Write;

pub struct TypstOut {
    pub source: String,
    pub lines: Vec<(u32, usize)>,
}

pub struct Hooks<'a> {
    pub resolve: &'a dyn Fn(&str) -> Option<String>,
    pub latex_math: bool,
    pub latex: &'a dyn Fn(&str) -> Result<String, String>,
}

const PREAMBLE: &str = r##"#let md-callout(kind, title, body) = block(
  width: 100%, inset: 8pt, radius: 2pt, fill: luma(246),
  stroke: (left: 3pt + (note: blue, tip: green, important: purple, warning: orange, caution: red).at(kind, default: gray)),
)[#strong(title)

#body]
#let md-missing(body) = text(fill: rgb("#a33"), body)
#let md-task(done) = box(width: 0.7em, height: 0.7em, baseline: 0.05em, stroke: 0.6pt, radius: 1pt, fill: if done { luma(90) } else { none })

"##;

type Item<'b> = (&'b Block, &'b [Container]);

const STYLES: [(Style, &str); 8] = [
    (Style::ITALIC, "emph"),
    (Style::BOLD, "strong"),
    (Style::STRIKE, "strike"),
    (Style::UNDERLINE, "underline"),
    (Style::HIGHLIGHT, "highlight"),
    (Style::SUP, "super"),
    (Style::SUB, "sub"),
    (Style::DIM, "text.with(fill: gray)"),
];

pub fn to_typst(markdown: &str, hooks: &Hooks<'_>) -> TypstOut {
    let doc = crate::parse::parse(markdown);
    let mut w = W {
        hooks,
        notes: FxHashMap::default(),
    };
    let mut defs: Vec<(&str, Vec<Item>)> = Vec::new();
    for b in &doc.blocks {
        if let Some((i, label)) = footnote_of(b) {
            let item = (b, &b.containers[i + 1..]);
            match defs.iter_mut().find(|d| d.0 == label) {
                Some(d) => d.1.push(item),
                None => defs.push((label, vec![item])),
            }
        }
    }
    for (label, items) in defs {
        let mut s = String::new();
        w.blocks(items.into_iter(), &mut s, None);
        w.notes.insert(label.to_owned(), s);
    }
    let mut source = String::with_capacity(PREAMBLE.len() + markdown.len() * 5 / 4);
    source.push_str(PREAMBLE);
    let mut lines = Vec::with_capacity(doc.blocks.len());
    let main = doc
        .blocks
        .iter()
        .filter(|b| footnote_of(b).is_none())
        .map(|b| (b, &b.containers[..]));
    w.blocks(main, &mut source, Some(&mut lines));
    source.push('\n');
    TypstOut { source, lines }
}

fn footnote_of(b: &Block) -> Option<(usize, &str)> {
    b.containers
        .iter()
        .enumerate()
        .find_map(|(i, c)| match &c.kind {
            ContainerKind::Footnote { label } => Some((i, label.as_str())),
            _ => None,
        })
}

struct W<'h, 'a> {
    hooks: &'h Hooks<'a>,
    notes: FxHashMap<String, String>,
}

impl W<'_, '_> {
    fn blocks<'b>(
        &self,
        items: impl Iterator<Item = Item<'b>>,
        out: &mut String,
        mut lines: Option<&mut Vec<(u32, usize)>>,
    ) {
        let mut open: Vec<u32> = Vec::new();
        let mut first = true;
        for (b, cs) in items {
            match &b.kind {
                BlockKind::FrontMatter { .. } => continue,
                BlockKind::Html { text } if text.trim_start().starts_with("<!--") => continue,
                _ => {}
            }
            let common = open
                .iter()
                .zip(cs)
                .take_while(|(id, c)| **id == c.id)
                .count();
            for _ in common..open.len() {
                out.push_str("];");
            }
            open.truncate(common);
            if !first {
                out.push_str(if b.spacing == Spacing::Tight {
                    "\n"
                } else {
                    "\n\n"
                });
            }
            first = false;
            if let Some(l) = lines.as_deref_mut() {
                l.push((b.lines.start, out.len()));
            }
            for c in &cs[common..] {
                open_container(&c.kind, out);
                open.push(c.id);
            }
            self.block(&b.kind, out);
        }
        for _ in open {
            out.push_str("];");
        }
    }

    fn block(&self, kind: &BlockKind, out: &mut String) {
        match kind {
            BlockKind::Paragraph(i) => self.inlines(i, out),
            BlockKind::Heading { level, content, .. } => {
                let _ = write!(out, "#heading(level: {level})[");
                self.inlines(content, out);
                out.push_str("];");
            }
            BlockKind::Code { lang, text } => raw_block(lang, text, out),
            BlockKind::Math { source } => self.math(source, true, out),
            BlockKind::Typst { source } => {
                out.push_str("#[\n");
                out.push_str(source);
                out.push_str("\n];");
            }
            BlockKind::Table {
                aligns,
                header,
                rows,
            } => self.table(aligns, header, rows, out),
            BlockKind::Rule => out.push_str("#line(length: 100%);"),
            BlockKind::Image { src, alt, wiki, .. } => self.image(src, alt, *wiki, false, out),
            BlockKind::Embed { target } => {
                let (note, _, _) = crate::inline::split_wiki(target);
                self.link_to(&note, |o| esc(target, o), out);
            }
            BlockKind::Html { text } => raw_block("html", text, out),
            BlockKind::FrontMatter { .. } => {}
        }
    }

    fn table(&self, aligns: &[Align], header: &[Inlines], rows: &[Vec<Inlines>], out: &mut String) {
        let n = aligns.len().max(header.len());
        let _ = write!(out, "#table(columns: {n}, align: (");
        for i in 0..n {
            if i > 0 {
                out.push_str(", ");
            }
            out.push_str(match aligns.get(i) {
                Some(Align::Left) => "left",
                Some(Align::Center) => "center",
                Some(Align::Right) => "right",
                _ => "auto",
            });
        }
        if n == 1 {
            out.push(',');
        }
        out.push_str("), table.header(");
        self.cells(header, n, out);
        out.push(')');
        for r in rows {
            out.push_str(", ");
            self.cells(r, n, out);
        }
        out.push_str(");");
    }

    fn cells(&self, cells: &[Inlines], n: usize, out: &mut String) {
        for i in 0..n {
            if i > 0 {
                out.push_str(", ");
            }
            out.push('[');
            if let Some(c) = cells.get(i) {
                self.inlines(c, out);
            }
            out.push(']');
        }
    }

    fn inlines(&self, il: &Inlines, out: &mut String) {
        let spans = &il.spans;
        let mut i = 0;
        while i < spans.len() {
            let link = spans[i].link;
            let mut j = i + 1;
            while j < spans.len() && spans[j].link == link {
                j += 1;
            }
            match link.and_then(|l| il.links.get(l as usize)) {
                None => self.spans(il, &spans[i..j], out),
                Some(l) => self.link(il, &spans[i..j], &l.target, out),
            }
            i = j;
        }
    }

    fn link(&self, il: &Inlines, spans: &[Span], target: &LinkTarget, out: &mut String) {
        let inner = |o: &mut String| self.spans(il, spans, o);
        match target {
            LinkTarget::Url(u) if !u.is_empty() && !u.starts_with('#') => {
                out.push_str("#link(");
                str_lit(u, out);
                out.push_str(")[");
                inner(out);
                out.push_str("];");
            }
            LinkTarget::Wiki { note, .. } if !note.is_empty() => self.link_to(note, inner, out),
            LinkTarget::Footnote(name) => match self.notes.get(name) {
                Some(n) => {
                    out.push_str("#footnote[");
                    out.push_str(n);
                    out.push_str("];");
                }
                None => inner(out),
            },
            _ => inner(out),
        }
    }

    fn link_to(&self, target: &str, inner: impl FnOnce(&mut String), out: &mut String) {
        match (self.hooks.resolve)(target) {
            Some(p) => {
                out.push_str("#link(");
                str_lit(&p, out);
                out.push_str(")[");
            }
            None => out.push_str("#md-missing["),
        }
        inner(out);
        out.push_str("];");
    }

    fn spans(&self, il: &Inlines, spans: &[Span], out: &mut String) {
        for sp in spans {
            let text = il
                .text
                .get(sp.range.start as usize..sp.range.end as usize)
                .unwrap_or("");
            let mut at = sp.range.start as usize;
            for (k, seg) in text.split('\u{FFFC}').enumerate() {
                if k > 0 {
                    if let Ok(o) = il.objects.binary_search_by_key(&(at as u32), |o| o.at) {
                        self.object(&il.objects[o].kind, out);
                    }
                    at += '\u{FFFC}'.len_utf8();
                }
                at += seg.len();
                self.styled(seg, sp.style, out);
            }
        }
    }

    fn styled(&self, seg: &str, style: Style, out: &mut String) {
        if seg.is_empty() {
            return;
        }
        if style.contains(Style::SOFT_BREAK) {
            out.push('\n');
            return;
        }
        let code = style.intersects(Style::CODE | Style::KBD);
        let wraps = STYLES.iter().filter(|(s, _)| style.contains(*s)).count();
        if !code && wraps == 0 {
            return text(seg, out);
        }
        let mut expr = String::with_capacity(seg.len() + 16);
        if code {
            expr.push_str("raw(");
            str_lit(seg, &mut expr);
            expr.push(')');
        } else {
            expr.push('[');
            text(seg, &mut expr);
            expr.push(']');
        }
        for (s, name) in STYLES {
            if style.contains(s) {
                expr = if expr.starts_with('[') {
                    format!("{name}{expr}")
                } else {
                    format!("{name}({expr})")
                };
            }
        }
        out.push('#');
        out.push_str(&expr);
        out.push(';');
    }

    fn object(&self, kind: &ObjectKind, out: &mut String) {
        match kind {
            ObjectKind::Math { source } => self.math(source, false, out),
            ObjectKind::Image { src, alt, wiki, .. } => self.image(src, alt, *wiki, true, out),
        }
    }

    fn image(&self, src: &str, alt: &str, wiki: bool, inline: bool, out: &mut String) {
        let shown = |o: &mut String| esc(if alt.is_empty() { src } else { alt }, o);
        if !wiki && (src.contains("://") || src.starts_with("data:")) {
            out.push_str("#link(");
            str_lit(src, out);
            out.push_str(")[");
            shown(out);
            out.push_str("];");
            return;
        }
        let target = if wiki {
            src.to_owned()
        } else {
            percent_decode(src)
        };
        let Some(path) = (self.hooks.resolve)(&target) else {
            out.push_str("#md-missing[");
            shown(out);
            out.push_str("];");
            return;
        };
        if !typst_image(&path) {
            out.push_str("#link(");
            str_lit(&path, out);
            out.push_str(")[");
            shown(out);
            out.push_str("];");
            return;
        }
        out.push_str(if inline { "#box(image(" } else { "#image(" });
        str_lit(&path, out);
        if !alt.is_empty() {
            out.push_str(", alt: ");
            str_lit(alt, out);
        }
        out.push_str(if inline { "));" } else { ");" });
    }

    fn math(&self, source: &str, display: bool, out: &mut String) {
        if source.is_empty() {
            return;
        }
        let conv;
        let src = if self.hooks.latex_math {
            match (self.hooks.latex)(source) {
                Ok(t) => {
                    conv = t;
                    conv.as_str()
                }
                Err(_) if display => return raw_block("", source, out),
                Err(_) => {
                    out.push_str("#raw(");
                    str_lit(source, out);
                    out.push_str(");");
                    return;
                }
            }
        } else {
            source
        };
        out.push_str(if display { "$ " } else { "$" });
        let line_comment = math_body(src, out);
        out.push_str(match (line_comment, display) {
            (true, _) => "\n$",
            (false, true) => " $",
            (false, false) => "$",
        });
    }
}

fn open_container(kind: &ContainerKind, out: &mut String) {
    match kind {
        ContainerKind::Quote => out.push_str("#quote(block: true)["),
        ContainerKind::Alert { kind, title, .. } => {
            let name = match kind {
                AlertKind::Note => "note",
                AlertKind::Tip => "tip",
                AlertKind::Important => "important",
                AlertKind::Warning => "warning",
                AlertKind::Caution => "caution",
                AlertKind::Other(s) => s.as_str(),
            };
            out.push_str("#md-callout(");
            str_lit(name, out);
            out.push_str(", [");
            match title {
                Some(t) => esc(t, out),
                None => {
                    let mut c = name.chars();
                    if let Some(f) = c.next() {
                        out.extend(f.to_uppercase());
                        esc(c.as_str(), out);
                    }
                }
            }
            out.push_str("])[");
        }
        ContainerKind::ListItem { ordered, task } => {
            match ordered {
                Some(n) => {
                    let _ = write!(out, "#enum.item({n})[");
                }
                None => out.push_str("#list.item["),
            }
            if let Some(t) = task {
                out.push_str(if t.checked { "#md-task(true); " } else { "#md-task(false); " });
            }
        }
        ContainerKind::Footnote { .. } => out.push('['),
    }
}

fn raw_block(lang: &str, text: &str, out: &mut String) {
    out.push_str("#raw(block: true, ");
    if !lang.is_empty() {
        out.push_str("lang: ");
        str_lit(lang, out);
        out.push_str(", ");
    }
    str_lit(text, out);
    out.push_str(");");
}

fn text(s: &str, out: &mut String) {
    let mut lines = s.split('\n');
    if let Some(l) = lines.next() {
        esc(l, out);
    }
    for l in lines {
        out.push_str("\\\n");
        esc(l, out);
    }
}

fn esc(s: &str, out: &mut String) {
    let b = s.as_bytes();
    let mut from = 0;
    for (i, &c) in b.iter().enumerate() {
        let next = b.get(i + 1).copied();
        let special = match c {
            b'\\' | b'/' | b'[' | b']' | b'~' | b'*' | b'_' | b'`' | b'$' | b'<' | b'@' | b'#'
            | b'=' | b'+' => true,
            b'-' => !next.is_some_and(|n| n.is_ascii_alphabetic()),
            b'.' => next == Some(b'.') || (i > 0 && b[i - 1].is_ascii_digit()),
            b'\n' | b'\r' => {
                out.push_str(&s[from..i]);
                out.push(' ');
                from = i + 1;
                continue;
            }
            _ => false,
        };
        if special {
            out.push_str(&s[from..i]);
            out.push('\\');
            from = i;
        }
    }
    out.push_str(&s[from..]);
}

fn str_lit(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn math_body(src: &str, out: &mut String) -> bool {
    #[derive(PartialEq)]
    enum St {
        Code,
        Str,
        Line,
        Block(u32),
    }
    let mut st = St::Code;
    let mut it = src.chars().peekable();
    while let Some(c) = it.next() {
        match st {
            St::Code => match c {
                '\\' => {
                    out.push(c);
                    out.push(it.next().unwrap_or(' '));
                    continue;
                }
                '"' => st = St::Str,
                '$' => {
                    out.push_str("\\$");
                    continue;
                }
                '/' if it.peek() == Some(&'/') => st = St::Line,
                '/' if it.peek() == Some(&'*') => {
                    it.next();
                    out.push_str("/*");
                    st = St::Block(1);
                    continue;
                }
                _ => {}
            },
            St::Str => match c {
                '\\' => {
                    out.push(c);
                    out.push(it.next().unwrap_or(' '));
                    continue;
                }
                '"' => st = St::Code,
                _ => {}
            },
            St::Line => {
                if c == '\n' {
                    st = St::Code;
                }
            }
            St::Block(d) => {
                if c == '*' && it.peek() == Some(&'/') {
                    it.next();
                    out.push_str("*/");
                    st = if d == 1 { St::Code } else { St::Block(d - 1) };
                    continue;
                }
                if c == '/' && it.peek() == Some(&'*') {
                    it.next();
                    out.push_str("/*");
                    st = St::Block(d + 1);
                    continue;
                }
            }
        }
        out.push(c);
    }
    match st {
        St::Str => out.push('"'),
        St::Block(d) => (0..d).for_each(|_| out.push_str("*/")),
        St::Line => return true,
        St::Code => {}
    }
    false
}

fn typst_image(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, e)| {
        ["png", "jpg", "jpeg", "gif", "webp", "svg", "svgz"]
            .iter()
            .any(|x| e.eq_ignore_ascii_case(x))
    })
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut v = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%'
            && let (Some(h), Some(l)) = (
                b.get(i + 1).and_then(|&c| hex(c)),
                b.get(i + 2).and_then(|&c| hex(c)),
            )
        {
            v.push((h * 16 + l) as u8);
            i += 3;
        } else {
            v.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(v).unwrap_or_else(|_| s.to_owned())
}
