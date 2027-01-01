use crate::model::*;
use rustc_hash::FxHashMap;
use std::cell::{Cell, RefCell};
use std::fmt::Write;

pub struct TypstOut {
    pub source: String,
    pub lines: Vec<(u32, usize)>,
    pub missing: Vec<String>,
}

pub struct Hooks<'a> {
    pub resolve: &'a dyn Fn(&str) -> Option<String>,
    pub latex_math: bool,
    pub latex: &'a dyn Fn(&str) -> Result<String, String>,
    pub math_ok: &'a dyn Fn(&str) -> bool,
}

const PREAMBLE: &str = r##"#let md-callout(kind, title, body) = block(
  width: 100%, inset: 8pt, radius: 2pt, fill: luma(246),
  stroke: (left: 3pt + (note: blue, tip: green, important: purple, warning: orange, caution: red).at(kind, default: gray)),
)[#strong(title)

#body]
#let md-image(w, h, img) = layout(area => {
  let w = if type(w) == ratio { w * area.width } else { w }
  let own = measure(img(auto, auto))
  let (w, h) = if w == auto and h == auto { (own.width, own.height) } else if h == auto { (w, w * (own.height / own.width)) } else if w == auto { (h * (own.width / own.height), h) } else { (w, h) }
  let k = calc.min(1, area.width / w, area.height / h)
  img(w * k, h * k)
})
#let md-missing(body) = text(fill: rgb("#a33"), body)
#let md-task(done) = box(width: 0.7em, height: 0.7em, baseline: 0.05em, stroke: 0.6pt, radius: 1pt, fill: if done { luma(90) } else { none })

"##;

#[derive(Clone, Copy, PartialEq)]
enum Cover {
    Free,
    Covered,
    Origin(CellSpan),
}

type Item<'b> = (usize, &'b Block, &'b [Container]);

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
    let doc = crate::parse::parse_full(markdown, &crate::parse::Pre::new(markdown), false).0;
    let mut w = W {
        hooks,
        notes: FxHashMap::default(),
        labels: RefCell::new(None),
        line: Cell::new(None),
        marks: RefCell::new(Vec::new()),
        abbrs: RefCell::default(),
        doc: &doc,
        heads: RefCell::default(),
        linked: RefCell::default(),
        missing: RefCell::default(),
    };
    let mut defs: Vec<(&str, Vec<Item>)> = Vec::new();
    for (at, b) in doc.blocks.iter().enumerate() {
        if let Some((i, label)) = footnote_of(b) {
            let item = (at, b, &b.containers[i + 1..]);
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
    w.labels = RefCell::new(Some(FxHashMap::default()));
    let mut source = String::with_capacity(PREAMBLE.len() + markdown.len() * 5 / 4);
    source.push_str(PREAMBLE);
    let mut lines = Vec::with_capacity(doc.blocks.len());
    let main = doc
        .blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| footnote_of(b).is_none())
        .map(|(i, b)| (i, b, &b.containers[..]));
    w.blocks(main, &mut source, Some(&mut lines));
    for (i, at) in w.heads.into_inner().into_iter().rev() {
        if w.linked.borrow().contains(&i) {
            let label = format!("<md-h-{i}>");
            source.replace_range(at..=at, &label);
            for l in lines.iter_mut().rev().take_while(|l| l.1 > at) {
                l.1 += label.len() - 1;
            }
        }
    }
    source.push('\n');
    TypstOut {
        source,
        lines,
        missing: w.missing.into_inner(),
    }
}

fn footnote_of(b: &Block) -> Option<(usize, &str)> {
    b.containers
        .iter()
        .enumerate()
        .find_map(|(i, c)| match &c.kind {
            ContainerKind::Footnote { label, .. } => Some((i, label.as_str())),
            _ => None,
        })
}

struct W<'h, 'a> {
    hooks: &'h Hooks<'a>,
    notes: FxHashMap<String, String>,
    labels: RefCell<Option<FxHashMap<String, usize>>>,
    line: Cell<Option<(u32, u32)>>,
    marks: RefCell<Vec<(u32, usize)>>,
    abbrs: RefCell<rustc_hash::FxHashSet<String>>,
    doc: &'h Document,
    heads: RefCell<Vec<(usize, usize)>>,
    linked: RefCell<rustc_hash::FxHashSet<usize>>,
    missing: RefCell<Vec<String>>,
}

impl W<'_, '_> {
    fn mark(&self, newlines: usize, at: usize) {
        let Some((mut line, end)) = self.line.get() else {
            return;
        };
        let mut marks = self.marks.borrow_mut();
        for _ in 0..newlines {
            if line + 1 >= end {
                break;
            }
            line += 1;
            marks.push((line, at));
        }
        self.line.set(Some((line, end)));
    }

    fn blocks<'b>(
        &self,
        items: impl Iterator<Item = Item<'b>>,
        out: &mut String,
        mut lines: Option<&mut Vec<(u32, usize)>>,
    ) {
        let mut open: Vec<u32> = Vec::new();
        let mut first = true;
        for (i, b, cs) in items {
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
            let inner = lines.is_some() && matches!(b.kind, BlockKind::Paragraph(_));
            if inner {
                self.line.set(Some((b.lines.start, b.lines.end)));
            }
            let align = match b.align {
                Align::Center => Some("center"),
                Align::Right => Some("right"),
                _ => None,
            };
            if let Some(a) = align {
                let _ = write!(out, "#align({a})[");
            }
            self.block(&b.kind, out);
            if lines.is_some() && matches!(b.kind, BlockKind::Heading { .. }) {
                self.heads.borrow_mut().push((i, out.len() - 1));
            }
            if align.is_some() {
                out.push_str("];");
            }
            if inner {
                self.line.set(None);
                if let Some(l) = lines.as_deref_mut() {
                    l.append(&mut self.marks.borrow_mut());
                }
            }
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
                spans,
            } => self.table(aligns, header, rows, spans, out),
            BlockKind::Rule => out.push_str("#line(length: 100%);"),
            BlockKind::Image {
                src,
                alt,
                wiki,
                size,
                ..
            } => self.image((src, alt, *size), *wiki, false, out),
            BlockKind::Embed { target } => {
                let (note, _, _) = crate::inline::split_wiki(target);
                self.link_to(&note, |o| esc(crate::embed::shown(target), o), out);
            }
            BlockKind::Html { text } => raw_block("html", text, out),
            BlockKind::FrontMatter { .. } => {}
        }
    }

    fn table(
        &self,
        aligns: &[Align],
        header: &[Inlines],
        rows: &[Vec<Inlines>],
        spans: &[CellSpan],
        out: &mut String,
    ) {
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
        out.push(')');
        let mut grid = Vec::new();
        if !spans.is_empty() {
            grid = vec![Cover::Free; (rows.len() + 1) * n];
            for s in spans {
                let (r, c) = (s.row as usize, s.col as usize);
                for rr in r..(r + s.rows as usize).min(rows.len() + 1) {
                    for cc in c..(c + s.cols as usize).min(n) {
                        grid[rr * n + cc] = Cover::Covered;
                    }
                }
                if let Some(g) = grid.get_mut(r * n + c) {
                    *g = Cover::Origin(*s);
                }
            }
        }
        let row_grid = |r: usize| grid.get(r * n..(r + 1) * n).unwrap_or_default();
        if !header.is_empty() {
            let notes = || self.labels.borrow().as_ref().map(FxHashMap::len);
            out.push_str(", table.header(");
            let (seen, at) = (notes(), out.len());
            self.cells(header, true, n, row_grid(0), out);
            if notes() != seen {
                out.insert_str(at, "repeat: false, ");
            }
            out.push(')');
        }
        for (r, cells) in rows.iter().enumerate() {
            self.cells(cells, false, n, row_grid(r + 1), out);
        }
        out.push_str(");");
    }

    fn cells(&self, cells: &[Inlines], first: bool, n: usize, grid: &[Cover], out: &mut String) {
        let mut first = first;
        for i in 0..n {
            let g = grid.get(i).copied().unwrap_or(Cover::Free);
            if g == Cover::Covered {
                continue;
            }
            if !first {
                out.push_str(", ");
            }
            first = false;
            if let Cover::Origin(s) = g {
                out.push_str("table.cell(");
                match (s.cols > 1, s.rows > 1) {
                    (true, true) => {
                        let _ = write!(out, "colspan: {}, rowspan: {}", s.cols, s.rows);
                    }
                    (true, false) => {
                        let _ = write!(out, "colspan: {}", s.cols);
                    }
                    _ => {
                        let _ = write!(out, "rowspan: {}", s.rows);
                    }
                }
                out.push(')');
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
                Some(l) => self.link(il, &spans[i..j], l, out),
            }
            i = j;
        }
    }

    fn link(&self, il: &Inlines, spans: &[Span], l: &Link, out: &mut String) {
        let inner = |o: &mut String| self.spans(il, spans, o);
        match &l.target {
            LinkTarget::Url(u) if u.starts_with('#') => {
                self.link_here(&crate::embed::percent_decode(&u[1..]), inner, out);
            }
            LinkTarget::Url(u) if !u.is_empty() => {
                out.push_str("#link(");
                str_lit(u, out);
                out.push_str(")[");
                inner(out);
                out.push_str("];");
            }
            LinkTarget::Wiki { note, .. } if !note.is_empty() => self.link_to(note, inner, out),
            LinkTarget::Wiki {
                heading: Some(h), ..
            } => self.link_here(h, inner, out),
            LinkTarget::Footnote(name) => match self.notes.get(name) {
                Some(n) => {
                    let mut labels = self.labels.borrow_mut();
                    let new = labels.as_ref().map(FxHashMap::len);
                    match labels.as_mut().and_then(|l| l.get(name)) {
                        Some(i) => {
                            let _ = write!(out, "#footnote(<md-fn-{i}>);");
                        }
                        None => {
                            out.push_str("#footnote[");
                            out.push_str(n);
                            out.push(']');
                            match (labels.as_mut(), new) {
                                (Some(l), Some(i)) => {
                                    let _ = write!(out, "<md-fn-{i}>");
                                    l.insert(name.clone(), i);
                                }
                                _ => out.push(';'),
                            }
                        }
                    }
                }
                None => inner(out),
            },
            LinkTarget::Abbr => {
                inner(out);
                if let Some(t) = l.title.as_deref()
                    && self.abbrs.borrow_mut().insert(t.to_owned())
                {
                    out.push_str(" (");
                    esc(t, out);
                    out.push(')');
                }
            }
            _ => inner(out),
        }
    }

    fn link_here(&self, heading: &str, inner: impl FnOnce(&mut String), out: &mut String) {
        let found = self.doc.find_heading(heading);
        let Some(i) = found.filter(|&i| footnote_of(&self.doc.blocks[i]).is_none()) else {
            return inner(out);
        };
        self.linked.borrow_mut().insert(i);
        let _ = write!(out, "#link(<md-h-{i}>)[");
        inner(out);
        out.push_str("];");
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
                self.styled(seg, sp.style, sp.color, out);
            }
        }
    }

    fn styled(&self, seg: &str, style: Style, color: Option<[u8; 3]>, out: &mut String) {
        if seg.is_empty() {
            return;
        }
        if style.contains(Style::SOFT_BREAK) {
            out.push('\n');
            self.mark(1, out.len());
            return;
        }
        let code = style.intersects(Style::CODE | Style::KBD);
        let mut names: Vec<String> = STYLES
            .iter()
            .filter(|(s, _)| style.contains(*s))
            .map(|(_, n)| (*n).to_owned())
            .collect();
        if style.contains(Style::SMALL) {
            names.push("text.with(size: 0.8em)".to_owned());
        }
        if let Some([r, g, b]) = color {
            names.push(format!("text.with(fill: rgb({r}, {g}, {b}))"));
        }
        if !code && names.is_empty() {
            let mut parts = seg.split('\n');
            if let Some(l) = parts.next() {
                esc(l, out);
            }
            for l in parts {
                out.push_str("\\\n");
                self.mark(1, out.len());
                esc(l, out);
            }
            return;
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
        for name in names {
            expr = if expr.starts_with('[') {
                format!("{name}{expr}")
            } else {
                format!("{name}({expr})")
            };
        }
        out.push('#');
        out.push_str(&expr);
        out.push(';');
        self.mark(seg.matches('\n').count(), out.len());
    }

    fn object(&self, kind: &ObjectKind, out: &mut String) {
        match kind {
            ObjectKind::Math { source } => {
                self.math(source, false, out);
                self.mark(source.matches('\n').count(), out.len());
            }
            ObjectKind::Image {
                src,
                alt,
                wiki,
                size,
                ..
            } => self.image((src, alt, *size), *wiki, true, out),
        }
    }

    fn image(
        &self,
        (src, alt, size): (&str, &str, Option<crate::ImageSize>),
        wiki: bool,
        inline: bool,
        out: &mut String,
    ) {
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
            crate::embed::relative(&crate::embed::percent_decode(src))
        };
        let part = src.split_once('#').filter(|p| !wiki && !p.0.is_empty());
        let whole = || {
            let file = crate::embed::percent_decode(part?.0);
            (self.hooks.resolve)(&crate::embed::relative(&file))
        };
        let Some(path) = (self.hooks.resolve)(&target).or_else(whole) else {
            out.push_str("#md-missing[");
            shown(out);
            out.push_str("];");
            if !src.is_empty() {
                self.missing.borrow_mut().push(target);
            }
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
        out.push_str(if inline { "#box(" } else { "#" });
        if let Some(size) = size {
            let pt = |px: u32| format!("{}pt", f64::from(px) * 0.75);
            let w = match size.width {
                crate::Width::Px(w) => pt(w),
                crate::Width::Percent(p) => format!("{p}%"),
                crate::Width::Auto => "auto".to_owned(),
            };
            let h = size.height.map_or("auto".to_owned(), pt);
            let _ = write!(out, "md-image({w}, {h}, (w, h) => ");
        }
        out.push_str("image(");
        str_lit(&path, out);
        if !alt.is_empty() {
            out.push_str(", alt: ");
            str_lit(alt, out);
        }
        if size.is_some() {
            out.push_str(", width: w, height: h, fit: \"stretch\")");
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
        let mut eq = String::with_capacity(src.len() + 4);
        eq.push_str(if display { "$ " } else { "$" });
        let line_comment = math_body(src, &mut eq);
        eq.push_str(match (line_comment, display) {
            (true, _) => "\n$",
            (false, true) => " $",
            (false, false) => "$",
        });
        if (self.hooks.math_ok)(&eq) {
            out.push_str(&eq);
        } else if display {
            raw_block("", source, out);
        } else {
            out.push_str("#raw(");
            str_lit(source, out);
            out.push_str(");");
        }
    }
}

fn open_container(kind: &ContainerKind, out: &mut String) {
    match kind {
        ContainerKind::Quote => out.push_str("#quote(block: true)["),
        ContainerKind::Alert {
            kind: AlertKind::Details,
            title,
            ..
        } => {
            out.push_str("#block[#strong[");
            esc(title.as_deref().unwrap_or("Details"), out);
            out.push_str("]\n\n");
        }
        ContainerKind::Alert { kind, title, .. } => {
            let name = match kind {
                AlertKind::Note => "note",
                AlertKind::Tip => "tip",
                AlertKind::Important => "important",
                AlertKind::Warning => "warning",
                AlertKind::Caution => "caution",
                AlertKind::Details => "details",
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
        ContainerKind::ListItem { ordered, task, .. } => {
            match ordered {
                Some(n) => {
                    let _ = write!(out, "#enum.item({n})[");
                }
                None => out.push_str("#list.item["),
            }
            if let Some(t) = task {
                out.push_str(if t.checked {
                    "#md-task(true); "
                } else {
                    "#md-task(false); "
                });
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
