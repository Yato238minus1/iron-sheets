use super::{
    El, Error, MAX_NAME, Stop, Zip, attr, damaged, go_on, guarded, is, open_zip, part, tree,
};
use roxmltree::Node;
use rustc_hash::{FxHashMap, FxHashSet};
use std::fmt::Write;
use std::path::Path;
use std::rc::Rc;

const MAX_OUT: usize = 16 << 20;
const MAX_COLS: usize = 256;
const MAX_CELLS: usize = 1_000_000;
const MAX_SLIDES: usize = 2000;

type Link = Option<Rc<str>>;

#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Look {
    bold: bool,
    italic: bool,
    strike: bool,
}

enum Piece {
    Text(String, Look, Link),
    Image(String, Rc<str>, u32),
    Note(usize),
    Break,
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Kind {
    #[default]
    Plain,
    Heading(usize),
    Item(usize, bool),
    Quote,
}

struct Out {
    md: String,
    file: String,
    level: Option<usize>,
    cell: bool,
    text_left: usize,
    cells_left: usize,
    stop: Stop,
}

fn escape(out: &mut String, text: &str) {
    for c in text.chars() {
        if c.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(if c.is_control() { ' ' } else { c });
    }
}

fn percent(out: &mut String, text: &str) {
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/') {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
}

fn web(url: &str) -> Link {
    if url.len() > MAX_NAME {
        return None;
    }
    let scheme = url.split_once(':')?.0.to_ascii_lowercase();
    let safe = |c: char| !c.is_whitespace() && !c.is_control() && !"<>\\\"`|".contains(c);
    matches!(scheme.as_str(), "http" | "https" | "mailto")
        .then(|| url.trim())
        .filter(|u| u.chars().all(safe))
        .map(Rc::from)
}

fn styled(out: &mut String, text: &str, look: Look, before: Option<char>, after: Option<char>) {
    let marks: String = [(look.strike, "~~"), (look.bold, "**"), (look.italic, "*")]
        .iter()
        .filter(|m| m.0)
        .map(|m| m.1)
        .collect();
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let outside = |near: Option<char>| {
        move |c: char| c.is_whitespace() || (word(near) && !c.is_alphanumeric())
    };
    let core = text.trim_start_matches(outside(before));
    let head = &text[..text.len() - core.len()];
    let core = core.trim_end_matches(outside(after));
    let tail = &text[head.len() + core.len()..];
    escape(out, head);
    if !core.is_empty() {
        out.push_str(&marks);
        escape(out, core);
        out.extend(marks.chars().rev());
    }
    escape(out, tail);
}

fn merge(pieces: Vec<Piece>) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::with_capacity(pieces.len());
    for p in pieces {
        match (&p, out.last_mut()) {
            (Piece::Text(t, ..), _) if t.is_empty() => {}
            (Piece::Text(t, look, link), Some(Piece::Text(s, l, k))) if l == look && k == link => {
                s.push_str(t);
            }
            _ => out.push(p),
        }
    }
    out
}

impl Out {
    fn inline(&mut self, pieces: Vec<Piece>, brk: &str) -> Result<String, Error> {
        let pieces = merge(pieces);
        let near = |i: Option<usize>, last: bool| match i.and_then(|i| pieces.get(i)) {
            Some(Piece::Text(t, ..)) if last => t.chars().next_back(),
            Some(Piece::Text(t, ..)) => t.chars().next(),
            _ => None,
        };
        let mut out = String::new();
        let mut open: Option<&Rc<str>> = None;
        let close = |out: &mut String, open: &mut Option<&Rc<str>>| {
            if let Some(url) = open.take() {
                let _ = write!(out, "](<{url}>)");
            }
        };
        for (i, p) in pieces.iter().enumerate() {
            let link = match p {
                Piece::Text(_, _, l) => l.as_ref(),
                _ => None,
            };
            if link != open {
                close(&mut out, &mut open);
                if link.is_some() {
                    out.push('[');
                    open = link;
                }
            }
            match p {
                Piece::Text(t, look, _) => {
                    let (a, z) = (near(i.checked_sub(1), true), near(Some(i + 1), false));
                    let t = if out.is_empty() { t.trim_start() } else { t };
                    styled(&mut out, t, *look, a, z);
                }
                Piece::Image(alt, entry, width) => {
                    out.push_str("![");
                    escape(&mut out, alt);
                    if *width > 0 {
                        let bar = if self.cell { "\\|" } else { "|" };
                        let _ = write!(out, "{bar}{width}");
                    }
                    out.push_str("](");
                    percent(&mut out, &format!("{}/{entry}", self.file));
                    out.push(')');
                }
                Piece::Note(n) => {
                    let _ = write!(out, "[^{n}]");
                }
                Piece::Break => out.push_str(brk),
            }
            if out.len() > self.text_left {
                return Err(Error::TooLarge);
            }
        }
        close(&mut out, &mut open);
        let end = out.trim_end();
        let keep = end.len() + usize::from(end.ends_with('\\') && end.len() < out.len());
        out.truncate(keep);
        self.text_left = self.text_left.saturating_sub(out.len());
        Ok(out)
    }

    fn para(&mut self, kind: Kind, pieces: Vec<Piece>) -> Result<(), Error> {
        let brk = match kind {
            Kind::Heading(_) => " ",
            Kind::Quote => "\\\n> ",
            _ if self.cell => "<br>",
            _ => "\\\n",
        };
        let text = self.inline(pieces, brk)?;
        if text.is_empty() {
            return Ok(());
        }
        if self.cell {
            if !self.md.is_empty() {
                self.md.push_str("<br>");
            }
            self.md.push_str(&text);
            return self.check();
        }
        let level = match kind {
            Kind::Item(l, _) => Some(l.min(self.level.map_or(0, |p| p + 1))),
            _ => None,
        };
        if !self.md.is_empty() {
            let tight = level.is_some() && self.level.is_some();
            self.md.push_str(if tight { "\n" } else { "\n\n" });
        }
        self.level = level;
        match kind {
            Kind::Plain => {}
            Kind::Heading(n) => {
                let _ = write!(self.md, "{} ", "#".repeat(n.clamp(1, 6)));
            }
            Kind::Item(_, ordered) => {
                let mark = if ordered { "1.  " } else { "-   " };
                let _ = write!(self.md, "{:1$}{mark}", "", level.unwrap_or(0) * 4);
            }
            Kind::Quote => self.md.push_str("> "),
        }
        self.md.push_str(&text);
        self.check()
    }

    fn check(&self) -> Result<(), Error> {
        go_on(&self.stop)?;
        if self.md.len() > MAX_OUT {
            return Err(Error::TooLarge);
        }
        Ok(())
    }

    fn row(&mut self, cells: usize) -> Result<(), Error> {
        self.cells_left = self.cells_left.checked_sub(cells).ok_or(Error::TooLarge)?;
        self.check()
    }

    fn table(&mut self, rows: &[Vec<String>]) -> Result<(), Error> {
        let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
        if cols == 0 {
            return Ok(());
        }
        if self.cell {
            let text: Vec<_> = rows
                .iter()
                .flatten()
                .filter(|c| !c.is_empty())
                .cloned()
                .collect();
            if !self.md.is_empty() {
                self.md.push_str("<br>");
            }
            self.md.push_str(&text.join(" "));
            return self.check();
        }
        if !self.md.is_empty() {
            self.md.push_str("\n\n");
        }
        self.level = None;
        for (i, row) in rows.iter().enumerate() {
            self.md.push_str(if i == 0 { "|" } else { "\n|" });
            for c in 0..cols {
                let _ = write!(self.md, " {} |", row.get(c).map_or("", |c| c));
            }
            if i == 0 {
                self.md.push_str("\n|");
                self.md.push_str(&" --- |".repeat(cols));
            }
            self.check()?;
        }
        Ok(())
    }

    fn in_cell(&mut self, f: impl FnOnce(&mut Self) -> Result<(), Error>) -> Result<String, Error> {
        let mut inner = Out {
            md: String::new(),
            file: self.file.clone(),
            level: None,
            cell: true,
            stop: self.stop.clone(),
            ..*self
        };
        f(&mut inner)?;
        (self.text_left, self.cells_left) = (inner.text_left, inner.cells_left);
        Ok(inner.md)
    }
}

fn child<'a>(n: El<'a>, name: &str) -> Option<El<'a>> {
    n.children().find(|c| is(*c, name))
}

fn val<'a>(n: El<'a>, name: &str) -> Option<&'a str> {
    attr(child(n, name)?, "val")
}

fn on(props: El<'_>, name: &str) -> Option<bool> {
    let e = child(props, name)?;
    Some(!matches!(
        attr(e, "val"),
        Some("0" | "false" | "none" | "off")
    ))
}

fn resolve(base: &str, target: &str) -> String {
    let mut out: Vec<&str> = match target.strip_prefix('/') {
        Some(_) => Vec::new(),
        None => base
            .split('/')
            .rev()
            .skip(1)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect(),
    };
    for s in target.split('/') {
        match s {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            s => out.push(s),
        }
    }
    out.join("/")
}

fn relations(zip: &mut Zip, of: &str) -> Result<FxHashMap<String, Rc<str>>, Error> {
    let (dir, name) = of.rsplit_once('/').unwrap_or(("", of));
    let rels = resolve("", &format!("{dir}/_rels/{name}.rels"));
    let mut out = FxHashMap::default();
    let Some(xml) = part(zip, &rels)? else {
        return Ok(out);
    };
    for r in tree(&xml)?.root_element().children() {
        let (Some(id), Some(target)) = (attr(r, "Id"), attr(r, "Target")) else {
            continue;
        };
        if target.len() > MAX_NAME {
            continue;
        }
        let to = if attr(r, "TargetMode") == Some("External") {
            web(target)
        } else {
            Some(resolve(of, target).into())
        };
        out.extend(to.map(|t| (id.to_string(), t)));
    }
    Ok(out)
}

fn main_part(zip: &mut Zip, usual: &str) -> Result<String, Error> {
    if let Some(xml) = part(zip, "_rels/.rels")? {
        let doc = tree(&xml)?;
        let main = |n: &El<'_>| attr(*n, "Type").is_some_and(|t| t.ends_with("/officeDocument"));
        let target = doc.root_element().children().find(main);
        if let Some(target) = target.and_then(|n| attr(n, "Target")) {
            return Ok(resolve("", target));
        }
    }
    Ok(usual.into())
}

pub fn load(path: &Path, stop: &Stop) -> Result<String, Error> {
    guarded(|| {
        let mut out = Out {
            md: String::new(),
            file: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            level: None,
            cell: false,
            text_left: MAX_OUT,
            cells_left: MAX_CELLS,
            stop: stop.clone(),
        };
        let mut zip = open_zip(path, stop, false)?;
        let ext = path.extension().unwrap_or_default().to_ascii_lowercase();
        if ext == "odt" {
            odt(&mut zip, &mut out)?;
        } else if ext == "pptx" {
            pptx(&mut zip, &mut out)?;
        } else {
            docx(&mut zip, &mut out)?;
        }
        if !out.md.is_empty() {
            out.md.push('\n');
        }
        Ok(out.md)
    })
}

#[derive(Debug, Default, Clone)]
struct Style {
    base: Option<String>,
    heading: Option<usize>,
    quote: bool,
    look: Look,
    list: Option<(u32, usize)>,
}

#[derive(Default)]
struct Docx {
    links: FxHashMap<String, Rc<str>>,
    styles: FxHashMap<String, Style>,
    ordered: FxHashMap<(u32, usize), bool>,
    notes: FxHashMap<String, usize>,
}

fn list_of(props: El<'_>) -> Option<(u32, usize)> {
    let n = child(props, "numPr")?;
    let level = val(n, "ilvl").and_then(|v| v.parse().ok()).unwrap_or(0);
    let id = val(n, "numId").and_then(|v| v.parse().ok()).unwrap_or(0);
    Some((id, level))
}

fn look_of(props: Option<El<'_>>, base: Look) -> Look {
    let Some(p) = props else { return base };
    let strike = on(p, "strike").or_else(|| on(p, "dstrike"));
    Look {
        bold: on(p, "b").unwrap_or(base.bold),
        italic: on(p, "i").unwrap_or(base.italic),
        strike: strike.unwrap_or(base.strike),
    }
}

fn outline(props: El<'_>) -> Option<usize> {
    let n: usize = val(props, "outlineLvl")?.parse().ok()?;
    (n < 9).then_some(n + 1)
}

impl Docx {
    fn read_styles(&mut self, xml: &str) -> Result<(), Error> {
        for s in tree(xml)?.root_element().children() {
            let Some(id) = attr(s, "styleId") else {
                continue;
            };
            let name = val(s, "name").unwrap_or_default().to_ascii_lowercase();
            let props = child(s, "pPr");
            let heading = name.strip_prefix("heading ").and_then(|n| n.parse().ok());
            let heading = heading.or_else(|| outline(props?));
            self.styles.insert(
                id.to_string(),
                Style {
                    base: val(s, "basedOn").map(String::from),
                    heading: if name == "title" { Some(1) } else { heading },
                    quote: matches!(name.as_str(), "quote" | "intense quote"),
                    look: look_of(child(s, "rPr"), Look::default()),
                    list: props.and_then(list_of),
                },
            );
        }
        Ok(())
    }

    fn style(&self, id: Option<&str>) -> Style {
        let mut out = Style::default();
        let mut at = id;
        for _ in 0..16 {
            let Some(s) = at.and_then(|id| self.styles.get(id)) else {
                break;
            };
            out.heading = out.heading.or(s.heading);
            out.quote |= s.quote;
            out.look.bold |= s.look.bold;
            out.look.italic |= s.look.italic;
            out.look.strike |= s.look.strike;
            out.list = out.list.or(s.list);
            at = s.base.as_deref();
        }
        out
    }

    fn read_lists(&mut self, xml: &str) -> Result<(), Error> {
        let doc = tree(xml)?;
        let mut kinds: FxHashMap<&str, Vec<bool>> = FxHashMap::default();
        for n in doc.root_element().children() {
            if is(n, "abstractNum") {
                let ordered =
                    |l: El<'_>| !matches!(val(l, "numFmt"), Some("bullet" | "none") | None);
                let levels = n.children().filter(|c| is(*c, "lvl")).take(9).map(ordered);
                kinds.insert(
                    attr(n, "abstractNumId").unwrap_or_default(),
                    levels.collect(),
                );
            } else if is(n, "num") {
                let of = val(n, "abstractNumId").and_then(|a| kinds.get(a));
                let id = attr(n, "numId").and_then(|v| v.parse().ok()).unwrap_or(0);
                for (i, o) in of.into_iter().flatten().enumerate() {
                    self.ordered.insert((id, i), *o);
                }
            }
        }
        Ok(())
    }

    fn blocks(&self, n: El<'_>, out: &mut Out) -> Result<(), Error> {
        for c in n.children().filter(Node::is_element) {
            out.check()?;
            match c.tag_name().name() {
                "p" => self.para(c, out)?,
                "tbl" => {
                    let mut rows = Vec::new();
                    self.rows(c, &mut rows, out)?;
                    out.table(&rows)?;
                }
                "sdt" | "sdtContent" | "customXml" | "ins" | "moveTo" => {
                    self.blocks(c, out)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn rows(&self, n: El<'_>, rows: &mut Vec<Vec<String>>, out: &mut Out) -> Result<(), Error> {
        for c in n.children().filter(Node::is_element) {
            match c.tag_name().name() {
                "tr" => {
                    let mut row = Vec::new();
                    self.cells(c, &mut row, out)?;
                    out.row(row.len())?;
                    rows.push(row);
                }
                "sdt" | "sdtContent" | "customXml" | "ins" => self.rows(c, rows, out)?,
                _ => {}
            }
        }
        Ok(())
    }

    fn cells(&self, n: El<'_>, row: &mut Vec<String>, out: &mut Out) -> Result<(), Error> {
        for c in n.children().filter(Node::is_element) {
            match c.tag_name().name() {
                "tc" if row.len() < MAX_COLS => {
                    let props = child(c, "tcPr");
                    let span = props.and_then(|p| val(p, "gridSpan")?.parse().ok());
                    let merged = props.and_then(|p| child(p, "vMerge"));
                    let hidden = merged.is_some_and(|m| attr(m, "val") != Some("restart"));
                    row.push(if hidden {
                        String::new()
                    } else {
                        out.in_cell(|o| self.blocks(c, o))?
                    });
                    let to = row.len() + span.unwrap_or(1usize).clamp(1, MAX_COLS) - 1;
                    row.resize(to.min(MAX_COLS), String::new());
                }
                "sdt" | "sdtContent" | "customXml" => self.cells(c, row, out)?,
                _ => {}
            }
        }
        Ok(())
    }

    fn para(&self, p: El<'_>, out: &mut Out) -> Result<(), Error> {
        let props = child(p, "pPr");
        let style = self.style(props.and_then(|p| val(p, "pStyle")));
        let heading = props.and_then(outline).or(style.heading);
        let list = props.and_then(list_of).or(style.list).filter(|l| l.0 != 0);
        let kind = if let Some(n) = heading {
            Kind::Heading(n)
        } else if let Some((id, level)) = list {
            let level = level.min(8);
            let ordered = self.ordered.get(&(id, level)).copied();
            Kind::Item(level, ordered.unwrap_or(false))
        } else if style.quote {
            Kind::Quote
        } else {
            Kind::Plain
        };
        let look = if heading.is_some() {
            Look::default()
        } else {
            style.look
        };
        let mut pieces = Vec::new();
        self.runs(p, look, None, &mut pieces)?;
        if heading.is_some() {
            for p in &mut pieces {
                if let Piece::Text(_, l, _) = p {
                    l.bold = false;
                }
            }
        }
        out.para(kind, pieces)
    }

    fn runs(
        &self,
        n: El<'_>,
        look: Look,
        link: Option<&Rc<str>>,
        out: &mut Vec<Piece>,
    ) -> Result<(), Error> {
        let text = |t: &str| Piece::Text(t.to_string(), look, link.cloned());
        for c in n.children().filter(Node::is_element) {
            match c.tag_name().name() {
                "r" => {
                    let props = child(c, "rPr");
                    let own = self.style(props.and_then(|p| val(p, "rStyle"))).look;
                    let base = Look {
                        bold: look.bold | own.bold,
                        italic: look.italic | own.italic,
                        strike: look.strike | own.strike,
                    };
                    self.runs(c, look_of(props, base), link, out)?;
                }
                "t" => out.push(text(c.text().unwrap_or_default())),
                "tab" => out.push(text(" ")),
                "noBreakHyphen" => out.push(text("\u{2011}")),
                "br" | "cr" if !matches!(attr(c, "type"), Some("page" | "column")) => {
                    out.push(Piece::Break);
                }
                "hyperlink" => {
                    let to = attr(c, "id").and_then(|id| self.links.get(id));
                    let to = to.filter(|t| web(t).is_some());
                    self.runs(c, look, to.or(link), out)?;
                }
                "drawing" | "pict" | "object" => out.extend(self.picture(c)),
                "footnoteReference" | "endnoteReference" => {
                    out.extend(self.notes.get(&note_key(c)).map(|i| Piece::Note(*i)));
                }
                "oMath" => {
                    let t: String = c
                        .descendants()
                        .filter(|t| is(*t, "t"))
                        .filter_map(|t| t.text())
                        .collect();
                    out.push(text(&t));
                }
                "AlternateContent" => {
                    if let Some(first) = c.first_element_child() {
                        self.runs(first, look, link, out)?;
                    }
                }
                "ins" | "moveTo" | "smartTag" | "sdt" | "sdtContent" | "fldSimple"
                | "customXml" | "oMathPara" | "dir" | "bdo" => {
                    self.runs(c, look, link, out)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn picture(&self, n: El<'_>) -> Option<Piece> {
        let find = |names: &[&str]| n.descendants().find(|d| names.iter().any(|x| is(*d, x)));
        let blip = find(&["blip", "imagedata"])?;
        let entry = self
            .links
            .get(attr(blip, "embed").or_else(|| attr(blip, "id"))?)?;
        let entry = Some(entry).filter(|e| web(e).is_none())?;
        let props = find(&["docPr"]);
        let alt = props.and_then(|p| attr(p, "descr").or_else(|| attr(p, "name")));
        let emu = find(&["extent"]).and_then(|e| attr(e, "cx")?.parse::<u32>().ok());
        Some(Piece::Image(
            alt.unwrap_or_default().into(),
            entry.clone(),
            emu.unwrap_or(0) / 9525,
        ))
    }
}

fn note_key(n: El<'_>) -> String {
    let end = n.tag_name().name().starts_with("end");
    format!("{end}{}", attr(n, "id").unwrap_or_default())
}

fn docx(zip: &mut Zip, out: &mut Out) -> Result<(), Error> {
    let main = main_part(zip, "word/document.xml")?;
    let mut d = Docx {
        links: relations(zip, &main)?,
        ..Default::default()
    };
    if let Some(xml) = part(zip, "word/styles.xml")? {
        d.read_styles(&xml)?;
    }
    if let Some(xml) = part(zip, "word/numbering.xml")? {
        d.read_lists(&xml)?;
    }
    let xml = part(zip, &main)?.ok_or_else(|| damaged(format!("no {main}")))?;
    let doc = tree(&xml)?;
    let reference = |n: &El<'_>| is(*n, "footnoteReference") || is(*n, "endnoteReference");
    for n in doc.descendants().filter(reference) {
        let next = d.notes.len() + 1;
        d.notes.entry(note_key(n)).or_insert(next);
    }
    let body = child(doc.root_element(), "body");
    d.blocks(body.ok_or_else(|| damaged("no text"))?, out)?;
    for file in ["foot", "end"] {
        let name = format!("word/{file}notes.xml");
        let Some(xml) = part(zip, &name)? else {
            continue;
        };
        d.links = relations(zip, &name)?;
        for n in tree(&xml)?.root_element().children() {
            let Some(i) = d.notes.get(&note_key(n)) else {
                continue;
            };
            let text = out.in_cell(|o| d.blocks(n, o))?;
            let _ = write!(out.md, "\n\n[^{i}]: {text}");
            out.check()?;
        }
    }
    Ok(())
}

fn pptx(zip: &mut Zip, out: &mut Out) -> Result<(), Error> {
    let main = main_part(zip, "ppt/presentation.xml")?;
    let links = relations(zip, &main)?;
    let xml = part(zip, &main)?.ok_or_else(|| damaged(format!("no {main}")))?;
    let doc = tree(&xml)?;
    let ids = doc.descendants().filter(|n| is(*n, "sldId"));
    let ids = ids.filter_map(|n| {
        n.attributes()
            .find(|a| a.name() == "id" && a.namespace().is_some())
            .map(|a| a.value())
    });
    let mut seen = FxHashSet::default();
    for slide in ids.filter_map(|id| links.get(id)) {
        if !seen.insert(slide) {
            continue;
        }
        if seen.len() > MAX_SLIDES {
            return Err(Error::TooLarge);
        }
        out.check()?;
        let Some(xml) = part(zip, slide)? else {
            continue;
        };
        let d = Docx {
            links: relations(zip, slide)?,
            ..Default::default()
        };
        let number = seen.len().to_string();
        let number = Piece::Text(number, Look::default(), None);
        out.para(Kind::Heading(2), vec![number])?;
        slide_blocks(&d, tree(&xml)?.root_element(), None, out)?;
    }
    Ok(())
}

fn slide_blocks(d: &Docx, n: El<'_>, title: Option<bool>, out: &mut Out) -> Result<(), Error> {
    for c in n.children().filter(Node::is_element) {
        match c.tag_name().name() {
            "p" => {
                let mut pieces = Vec::new();
                slide_text(d, c, &mut pieces);
                let kind = match title {
                    Some(true) => Kind::Heading(3),
                    _ => Kind::Plain,
                };
                out.para(kind, pieces)?;
            }
            "pic" => out.para(Kind::Plain, d.picture(c).into_iter().collect())?,
            "sp" if title.is_none() => {
                let holder = c.descendants().find(|d| is(*d, "ph"));
                let kind = holder.and_then(|p| attr(p, "type"));
                let title = matches!(kind, Some("title" | "ctrTitle"));
                slide_blocks(d, c, Some(title), out)?;
            }
            "tbl" => {
                let mut rows = Vec::new();
                for r in c.children().filter(|c| is(*c, "tr")) {
                    let mut row = Vec::new();
                    for c in r.children().filter(|c| is(*c, "tc")).take(MAX_COLS) {
                        row.push(out.in_cell(|o| {
                            c.descendants().filter(|p| is(*p, "p")).try_for_each(|p| {
                                let mut pieces = Vec::new();
                                slide_text(d, p, &mut pieces);
                                o.para(Kind::Plain, pieces)
                            })
                        })?);
                    }
                    out.row(row.len())?;
                    rows.push(row);
                }
                out.table(&rows)?;
            }
            _ => slide_blocks(d, c, title, out)?,
        }
    }
    Ok(())
}

fn slide_text(d: &Docx, p: El<'_>, out: &mut Vec<Piece>) {
    for r in p.children().filter(Node::is_element) {
        if is(r, "br") {
            out.push(Piece::Break);
        }
        let Some(t) = child(r, "t").and_then(|t| t.text()) else {
            continue;
        };
        let props = child(r, "rPr");
        let flag = |n| props.and_then(|p| attr(p, n));
        let look = Look {
            bold: flag("b") == Some("1"),
            italic: flag("i") == Some("1"),
            strike: flag("strike").is_some_and(|s| s != "noStrike"),
        };
        let link = props.and_then(|p| d.links.get(attr(child(p, "hlinkClick")?, "id")?));
        let link = link.filter(|l| web(l).is_some()).cloned();
        out.push(Piece::Text(t.to_string(), look, link));
    }
}

#[derive(Default)]
struct Odt {
    looks: FxHashMap<String, Look>,
    ordered: FxHashMap<String, bool>,
    notes: Vec<String>,
}

fn odt(zip: &mut Zip, out: &mut Out) -> Result<(), Error> {
    let mut d = Odt::default();
    let styles = part(zip, "styles.xml")?;
    if let Some(xml) = &styles {
        d.read_styles(&tree(xml)?);
    }
    let xml = part(zip, "content.xml")?.ok_or_else(|| damaged("no content.xml"))?;
    let doc = tree(&xml)?;
    d.read_styles(&doc);
    let text = doc.descendants().find(|n| is(*n, "body"));
    let text = text.and_then(|b| child(b, "text"));
    d.blocks(text.ok_or_else(|| damaged("no text"))?, out, None)?;
    for (i, n) in std::mem::take(&mut d.notes).iter().enumerate() {
        let _ = write!(out.md, "\n\n[^{}]: {n}", i + 1);
        out.check()?;
    }
    Ok(())
}

impl Odt {
    fn read_styles(&mut self, doc: &roxmltree::Document<'_>) {
        for s in doc.descendants().filter(Node::is_element) {
            let Some(name) = attr(s, "name") else {
                continue;
            };
            if is(s, "style") {
                let base = attr(s, "parent-style-name").and_then(|p| self.looks.get(p));
                let mut look = base.copied().unwrap_or_default();
                if let Some(p) = child(s, "text-properties") {
                    let set = |n: &str, off: &str, was| attr(p, n).map_or(was, |v| v != off);
                    look.bold = set("font-weight", "normal", look.bold);
                    look.italic = set("font-style", "normal", look.italic);
                    look.strike = set("text-line-through-style", "none", look.strike);
                }
                self.looks.insert(name.to_string(), look);
            } else if is(s, "list-style") {
                let first = s.first_element_child();
                let ordered = first.is_some_and(|f| is(f, "list-level-style-number"));
                self.ordered.insert(name.to_string(), ordered);
            }
        }
    }

    fn blocks(
        &mut self,
        n: El<'_>,
        out: &mut Out,
        list: Option<(usize, bool)>,
    ) -> Result<(), Error> {
        for c in n.children().filter(Node::is_element) {
            out.check()?;
            match c.tag_name().name() {
                kind @ ("h" | "p") => {
                    let look = attr(c, "style-name").and_then(|s| self.looks.get(s));
                    let mut look = look.copied().unwrap_or_default();
                    let kind = match list {
                        _ if kind == "h" => {
                            look = Look::default();
                            let level = attr(c, "outline-level").and_then(|l| l.parse().ok());
                            Kind::Heading(level.unwrap_or(1))
                        }
                        Some((level, ordered)) => Kind::Item(level, ordered),
                        None => Kind::Plain,
                    };
                    let mut pieces = Vec::new();
                    self.runs(c, look, None, &mut pieces, out)?;
                    out.para(kind, pieces)?;
                }
                "list" => {
                    let own = attr(c, "style-name").and_then(|s| self.ordered.get(s));
                    let ordered = own.copied().or(list.map(|l| l.1)).unwrap_or(false);
                    let level = list.map_or(0, |l| l.0 + 1).min(8);
                    self.blocks(c, out, Some((level, ordered)))?;
                }
                "table" => {
                    let mut rows = Vec::new();
                    let mut found = Vec::new();
                    table_rows(c, &mut found);
                    for r in found {
                        let mut row = Vec::new();
                        for t in r.children().filter(Node::is_element).take(MAX_COLS) {
                            row.push(out.in_cell(|o| self.blocks(t, o, None))?);
                        }
                        out.row(row.len())?;
                        rows.push(row);
                    }
                    out.table(&rows)?;
                }
                "list-item" | "list-header" | "section" | "index-body" | "table-of-content" => {
                    self.blocks(c, out, list)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn runs(
        &mut self,
        n: El<'_>,
        look: Look,
        link: Option<&Rc<str>>,
        out: &mut Vec<Piece>,
        o: &mut Out,
    ) -> Result<(), Error> {
        for c in n.children() {
            if let Some(t) = c.text().filter(|_| c.is_text()) {
                out.push(Piece::Text(t.to_string(), look, link.cloned()));
                continue;
            }
            match c.tag_name().name() {
                "span" => {
                    let own = attr(c, "style-name")
                        .and_then(|s| self.looks.get(s))
                        .copied();
                    let own = own.unwrap_or_default();
                    let look = Look {
                        bold: look.bold | own.bold,
                        italic: look.italic | own.italic,
                        strike: look.strike | own.strike,
                    };
                    self.runs(c, look, link, out, o)?;
                }
                "a" => {
                    let to = attr(c, "href").and_then(web);
                    self.runs(c, look, to.as_ref().or(link), out, o)?;
                }
                "s" => {
                    let count = attr(c, "c").and_then(|n| n.parse().ok()).unwrap_or(1);
                    let t = " ".repeat(usize::min(count, 100));
                    out.push(Piece::Text(t, look, link.cloned()));
                }
                "tab" => out.push(Piece::Text(" ".into(), look, link.cloned())),
                "line-break" => out.push(Piece::Break),
                "frame" => {
                    let entry = child(c, "image").and_then(|i| attr(i, "href"));
                    let entry = entry.filter(|e| !e.contains(':') && e.len() <= MAX_NAME);
                    let alt = child(c, "desc")
                        .or_else(|| child(c, "title"))
                        .and_then(|d| d.text());
                    let alt = alt.or_else(|| attr(c, "name")).unwrap_or_default();
                    let width = attr(c, "width").map_or(0, pixels);
                    out.extend(
                        entry.map(|e| Piece::Image(alt.into(), resolve("", e).into(), width)),
                    );
                }
                "note" => {
                    if let Some(body) = child(c, "note-body") {
                        let text = o.in_cell(|o| self.blocks(body, o, None))?;
                        self.notes.push(text);
                        out.push(Piece::Note(self.notes.len()));
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

fn table_rows<'a>(n: El<'a>, out: &mut Vec<El<'a>>) {
    for c in n.children().filter(Node::is_element) {
        match c.tag_name().name() {
            "table-row" => out.push(c),
            "table-header-rows" | "table-rows" | "table-row-group" => table_rows(c, out),
            _ => {}
        }
    }
}

fn pixels(length: &str) -> u32 {
    let at = length.find(|c: char| c.is_ascii_alphabetic());
    let (n, unit) = length.split_at(at.unwrap_or(length.len()));
    let per = match unit {
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        "in" => 96.0,
        "pt" => 96.0 / 72.0,
        _ => 1.0,
    };
    n.parse::<f64>().map_or(0, |n| (n * per) as u32)
}

#[cfg(test)]
mod tests;
