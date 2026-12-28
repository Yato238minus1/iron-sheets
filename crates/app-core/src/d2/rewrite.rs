use super::ends::{LINE, TIED};
use super::globs;
use super::layouts::OLD_MAP;
use super::rank::NULL;
use super::tree::{Item, Key, Map, Path, Seg, Span, Val, parse};
use crate::i18n::{fill, tr};
use d2_rs_core::ast::keywords::STYLE_KEYWORDS;
use d2_rs_core::ast::{Child, Shared};
use std::borrow::Cow;
use std::collections::HashSet;

const PROPERTIES: [&str; 12] = [
    "label",
    "shape",
    "icon",
    "tooltip",
    "link",
    "near",
    "width",
    "height",
    "direction",
    "top",
    "left",
    "class",
];
const DEPTH: usize = 8;
const MAX_PAIRS: usize = 1024;
pub(super) const MAX_NESTED: usize = 128;
pub(super) const LIST: &str = "d2-endpoints-";
pub(super) const LIST_END: &str = "-\u{2063}";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteKind {
    Refused,
    Original,
    Differs,
    Nested,
}

impl NoteKind {
    pub fn stops(self) -> bool {
        matches!(self, Self::Refused | Self::Original | Self::Nested)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub span: Span,
    pub what: String,
    pub kind: NoteKind,
}

impl Note {
    pub fn message(&self) -> String {
        let text = match self.kind {
            NoteKind::Refused => tr("{what}: not in the built-in D2 (new in D2 0.11 or 0.12)"),
            NoteKind::Original => "{what}",
            NoteKind::Nested => tr("the diagram is nested too deeply"),
            NoteKind::Differs => tr(
                "{what}: D2 0.12 may match other shapes here than the built-in D2; write the value on the shape itself",
            ),
        };
        fill(text, &[("what", &self.what)])
    }
}

#[derive(Clone, Debug)]
struct Edit {
    old: Span,
    new: Span,
}

#[derive(Debug)]
pub struct Rewritten<'a> {
    pub text: Cow<'a, str>,
    pub notes: Vec<Note>,
    pub(super) asked: Vec<(Span, String)>,
    passes: Vec<Vec<Edit>>,
}

impl Rewritten<'_> {
    pub fn original(&self, at: usize) -> usize {
        self.passes.iter().rev().fold(at, |at, p| back(p, at))
    }

    pub(super) fn into_owned(self) -> Rewritten<'static> {
        Rewritten {
            text: Cow::Owned(self.text.into_owned()),
            notes: self.notes,
            asked: self.asked,
            passes: self.passes,
        }
    }

    pub fn refused(&self) -> Option<&Note> {
        self.notes.iter().find(|n| n.kind.stops())
    }
}

fn back(edits: &[Edit], at: usize) -> usize {
    match edits[..edits.partition_point(|e| e.new.start <= at)].last() {
        Some(e) if at < e.new.end => e.old.start,
        Some(e) => e.old.end + (at - e.new.end),
        None => at,
    }
}

fn apply(text: &str, mut edits: Vec<(Span, String)>) -> (String, Vec<Edit>) {
    edits.sort_by_key(|(s, _)| (s.start, s.end));
    let (mut out, mut done) = (String::with_capacity(text.len()), Vec::new());
    let mut at = 0;
    for (old, new) in edits {
        if old.start < at {
            continue;
        }
        let (Some(keep), Some(_)) = (text.get(at..old.start), text.get(old.clone())) else {
            continue;
        };
        out.push_str(keep);
        let start = out.len();
        out.push_str(&new);
        at = old.end;
        done.push(Edit {
            old,
            new: start..out.len(),
        });
    }
    out.push_str(text.get(at..).unwrap_or_default());
    (out, done)
}

pub fn rewrite(source: &str) -> Rewritten<'_> {
    let mut out = Rewritten {
        text: Cow::Borrowed(source),
        notes: Vec::new(),
        asked: Vec::new(),
        passes: Vec::new(),
    };
    if source.len() > super::MAX_BYTES {
        return out;
    }
    pass(&mut out, lines(source));
    expand_lists(&mut out);
    let edits = one_star(&out.text);
    pass(&mut out, edits);
    let globs::Walk {
        edits,
        notes,
        mut asked,
        ..
    } = globs::walk(&out.text, &parse(&out.text));
    let original = |s: &Span| out.original(s.start)..out.original(s.end);
    asked.iter_mut().for_each(|(s, _)| *s = original(s));
    let notes: Vec<Note> = notes
        .into_iter()
        .map(|n| Note {
            span: original(&n.span),
            ..n
        })
        .collect();
    out.notes.extend(notes);
    out.asked = asked;
    pass(&mut out, edits);
    let tree = parse(&out.text);
    if let Some(span) = too_deep(&tree, 0) {
        let span = out.original(span.start)..out.original(span.end);
        out.notes.push(Note {
            span,
            what: String::new(),
            kind: NoteKind::Nested,
        });
        return out;
    }
    let mut w = Walk {
        text: &out.text,
        edits: Vec::new(),
        notes: Vec::new(),
        variable: false,
    };
    w.map(&tree, Place::Shapes);
    let (edits, notes) = (w.edits, w.notes);
    for mut n in notes {
        n.span = out.original(n.span.start)..out.original(n.span.end);
        out.notes.push(n);
    }
    pass(&mut out, edits);
    out
}

fn pass(out: &mut Rewritten<'_>, edits: Vec<(Span, String)>) {
    if !edits.is_empty() {
        let (text, done) = apply(&out.text, edits);
        out.text = Cow::Owned(text);
        out.passes.push(done);
    }
}

fn each_key<'t>(m: &'t Map, f: &mut impl FnMut(&'t Key)) {
    for k in m.keys() {
        f(k);
        for m in [&k.value, &k.primary]
            .into_iter()
            .flatten()
            .filter_map(Val::map)
        {
            each_key(m, f);
        }
    }
}

fn one_star(text: &str) -> Vec<(Span, String)> {
    let mut edits = Vec::new();
    if !text.contains("**") {
        return edits;
    }
    each_key(&parse(text), &mut |k| {
        for s in paths(k).chain([&k.edge_path]).flat_map(|p| &p.segs) {
            let own = &text[s.span.clone()];
            if s.quoted || !own.contains("**") || own.trim().chars().all(|c| c == '*') {
                continue;
            }
            let mut new = String::with_capacity(own.len());
            let (mut escaped, mut star) = (false, false);
            for c in own.chars() {
                let again = c == '*' && !escaped;
                if !(again && star) {
                    new.push(c);
                }
                star = again;
                escaped = c == '\\' && !escaped;
            }
            edits.push((s.span.clone(), new));
        }
    });
    edits
}

fn too_deep(m: &Map, depth: usize) -> Option<Span> {
    m.keys().find_map(|k| {
        let ends = paths(k).chain([&k.edge_path]);
        let depth = depth + ends.map(|p| p.segs.len()).max().unwrap_or_default();
        if depth > MAX_NESTED {
            return Some(k.span.clone());
        }
        let maps = [&k.value, &k.primary].into_iter().flatten();
        maps.filter_map(Val::map).find_map(|m| too_deep(m, depth))
    })
}

fn paths(k: &Key) -> impl Iterator<Item = &Path> {
    std::iter::once(&k.path).chain(k.edges.iter().flat_map(|e| [&e.src, &e.dst]))
}

fn bracket(text: &str, at: usize) -> Option<(usize, Vec<Span>)> {
    let mut quote = None;
    let mut items = Vec::new();
    let mut from = at + 1;
    let mut parted = false;
    let mut push = |s: usize, e: usize| {
        let part = &text[s..e];
        let t = part.trim();
        if !t.is_empty() {
            let s = s + part.len() - part.trim_start().len();
            items.push(s..s + t.len());
        }
    };
    let mut chars = text.get(from..)?.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let i = at + 1 + i;
        match (quote, c) {
            (_, '\\') => {
                chars.next();
            }
            (Some(q), c) if q == c => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, ';' | '\n') => {
                push(from, i);
                from = i + 1;
                parted = true;
            }
            (None, ']') => {
                push(from, i);
                return parted.then_some((i + 1, items));
            }
            (None, '#') if text[from..i].is_empty() || text[..i].ends_with([' ', '\t']) => {
                push(from, i);
                while chars.next_if(|(_, c)| *c != '\n').is_some() {}
                from = chars.peek().map_or(text.len(), |(i, _)| at + 1 + i);
            }
            (None, '[' | '{' | '}' | '|') => return None,
            _ => {}
        }
    }
    None
}

fn group(text: &str, at: usize) -> Option<(usize, usize)> {
    let mut depth = 0;
    let mut quote = None;
    let mut chars = text.get(at..)?.char_indices();
    while let Some((i, c)) = chars.next() {
        match (quote, c) {
            (_, '\\') => {
                chars.next();
            }
            (_, '\n') => return None,
            (Some(q), c) if q == c => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, ';' | '{' | '}' | ':' | '|' | '#') => return None,
            (None, '(') if depth == DEPTH => return None,
            (None, '(') => depth += 1,
            (None, ')') => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            let close = at + i;
            let index = text[close + 1..].trim_start_matches([' ', '\t']);
            let index = index.strip_prefix('[')?.trim_start_matches([' ', '\t']);
            let digits = index.trim_start_matches(|c: char| c.is_ascii_digit());
            let rest = match index.strip_prefix('*') {
                None if digits.len() < index.len() => digits,
                star => star?,
            };
            let rest = rest.trim_start_matches([' ', '\t']).strip_prefix(']')?;
            return Some((close, text.len() - rest.len()));
        }
    }
    None
}

fn lines(text: &str) -> Vec<(Span, String)> {
    let mut groups: Vec<(usize, usize, usize)> = Vec::new();
    for (at, _) in text.match_indices('(') {
        if groups.last().is_none_or(|g| g.2 <= at)
            && let Some((close, end)) = group(text, at)
        {
            groups.push((at, close, end));
        }
    }
    let arrow = |t: &str| t.trim_start_matches([' ', '\t']).starts_with(['-', '<']);
    let (mut at, mut after) = (0, false);
    let near = |g: &(usize, usize, usize)| {
        for b in text[at..g.0].bytes() {
            after = b != b'\n' && (after || matches!(b, b'-' | b'<'));
        }
        at = g.0;
        after || arrow(&text[g.2..])
    };
    let mut ends = HashSet::new();
    if groups.iter().any(near) {
        let mut masked = text.to_owned();
        for g in &groups {
            masked.replace_range(g.0..g.2, &"_".repeat(g.2 - g.0));
        }
        each_key(&parse(&masked), &mut |k| {
            let paths = k.edges.iter().flat_map(|e| [&e.src, &e.dst]);
            ends.extend(paths.flat_map(|p| &p.segs).map(|s| s.span.start));
        });
    }
    let mut out = Vec::new();
    for (at, close, end) in groups {
        let inner = lines(&text[at + 1..close]);
        let shift = |s: Span| s.start + at + 1..s.end + at + 1;
        if !ends.contains(&at) {
            out.extend(inner.into_iter().map(|(s, name)| (shift(s), name)));
            continue;
        }
        let own = |s: Span| s.start + 1..s.end + 1;
        let inner = inner.into_iter().map(|(s, name)| (own(s), name));
        let (whole, _) = apply(&text[at..end], inner.collect());
        let name = match d2_rs_language::parse_map_key(whole.as_bytes()) {
            Ok(k) => {
                let text = d2_rs_language::format::format(&Child::Key(Shared::new(k)));
                String::from_utf8_lossy(&text).into_owned()
            }
            Err(_) => whole,
        };
        let name = name.replace('\'', "''");
        out.push((at..end, format!("'{LINE}{name}'")));
    }
    out
}

fn mark(i: usize) -> String {
    format!("{LIST}{i}{LIST_END}")
}

fn marked(text: &str) -> Option<(usize, &str)> {
    let (i, rest) = text.split_once(LIST_END)?;
    Some((i.parse().ok()?, rest))
}

type List = (Span, Vec<Span>);

fn lists(text: &str) -> (Vec<List>, Vec<Span>) {
    let (mut found, mut wrong): (Vec<List>, _) = (Vec::new(), Vec::new());
    if !text.contains('[') || !text.contains(['-', '<', '>']) {
        return (found, wrong);
    }
    let mut last = 0;
    each_key(&parse(text), &mut |k| {
        if text[k.span.clone()].starts_with('(') {
            return;
        }
        for path in paths(k) {
            for (i, s) in path.segs.iter().enumerate() {
                let open = !s.quoted && text[s.span.clone()].starts_with('[');
                if !open || s.span.start < last {
                    continue;
                }
                let Some((end, items)) = bracket(text, s.span.start) else {
                    continue;
                };
                if items.is_empty() {
                    continue;
                }
                let rest = text[end..].trim_start_matches([' ', '\t']);
                let arrow = rest.starts_with(['-', '<']);
                if k.edges.is_empty() && !arrow && !rest.starts_with('.') {
                    continue;
                }
                last = end;
                let ends = ['\n', '\r', ':', ';', '{', '}', '#', '\\'];
                let own = rest.split(&ends[..4]).next().unwrap_or_default();
                let joins = ["->", "<-", "--"].iter().any(|a| own.contains(a));
                if i == 0 && (arrow || rest.is_empty() || rest.starts_with(ends)) {
                    found.push((s.span.start..end, items));
                } else if !k.edges.is_empty() || joins {
                    wrong.push(s.span.start..end);
                }
            }
        }
    });
    (found, wrong)
}

fn marked_text(text: &str, found: &[List]) -> (String, Vec<Edit>) {
    let marks = found.iter().enumerate();
    apply(
        text,
        marks.map(|(i, (s, _))| (s.clone(), mark(i))).collect(),
    )
}

pub(super) fn hidden(text: &str) -> (String, Vec<String>) {
    let mut names: Vec<String> = Vec::new();
    let mut hide = |text: &str, spans: Vec<Span>| {
        let first = names.len();
        let marks = spans.into_iter().enumerate();
        let marks = marks.map(|(i, s)| (s, mark(first + i))).collect();
        let (new, edits) = apply(text, marks);
        names.extend(edits.iter().map(|e| text[e.old.clone()].to_owned()));
        new
    };
    let new = hide(text, lines(text).into_iter().map(|l| l.0).collect());
    let new = hide(&new, lists(&new).0.into_iter().map(|a| a.0).collect());
    (new, names)
}

pub(super) fn shown(text: &str, names: &[String]) -> String {
    let mut parts = text.split(LIST);
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        match marked(part).and_then(|(i, rest)| Some((i, names.get(i)?, rest))) {
            Some((i, name, rest)) => out += &(shown(name, &names[..i]) + rest),
            None => out += &format!("{LIST}{part}"),
        }
    }
    out
}

fn expand_lists(out: &mut Rewritten<'_>) {
    let text = out.text.clone();
    let (found, wrong) = lists(&text);
    let refused = |out: &Rewritten<'_>, at: Span, what: &str| Note {
        span: out.original(at.start)..out.original(at.end),
        what: what.into(),
        kind: NoteKind::Refused,
    };
    for at in wrong {
        let what = tr("a list has to be a whole end of a connection");
        out.notes.push(refused(out, at, what));
    }
    if found.is_empty() || !out.notes.is_empty() {
        return;
    }
    let (masked, first) = marked_text(&text, &found);
    let items = |p: &Path| -> Vec<&str> {
        let list = match &p.segs[..] {
            [s] => s.text.strip_prefix(LIST).and_then(marked),
            _ => None,
        };
        match list.and_then(|(i, rest)| found.get(i).filter(|_| rest.is_empty())) {
            Some((_, items)) => items.iter().map(|s| &text[s.clone()]).collect(),
            None => vec![&masked[p.span.clone()]],
        }
    };
    let mut edits = Vec::new();
    let mut over = None;
    let (mut total, mut size) = (0, 0);
    each_key(&parse(&masked), &mut |k| {
        let (Some(a), Some(z)) = (k.edges.first(), k.edges.last()) else {
            return;
        };
        let bare = |e: &super::tree::Edge| e.src.segs.is_empty() || e.dst.segs.is_empty();
        if over.is_some() || k.edges.iter().any(bare) {
            return;
        }
        if !masked[a.src.span.start..z.dst.span.end].contains(LIST) {
            return;
        }
        let head = &masked[k.span.start..a.src.span.start];
        let tail = masked[z.dst.span.end..k.span.end].trim_end();
        let mut lines = Vec::new();
        for e in &k.edges {
            let arrow = &masked[e.src.span.end..e.dst.span.start];
            let (from, to) = (items(&e.src), items(&e.dst));
            let long = |all: &[&str]| all.iter().map(|t| t.len()).sum::<usize>();
            total += from.len() * to.len();
            size += from.len() * to.len() * (head.len() + arrow.len() + tail.len() + 2)
                + long(&from) * to.len()
                + long(&to) * from.len();
            if total > MAX_PAIRS || size > super::MAX_BYTES {
                over = Some(back(&first, k.span.start)..back(&first, k.span.end));
                return;
            }
            for (s, d) in from.iter().flat_map(|s| to.iter().map(move |d| (s, d))) {
                lines.push([head, s, arrow, d, tail].concat());
            }
        }
        let sep = if tail.contains('\n') { "\n" } else { "; " };
        let end = k.span.start + masked[k.span.clone()].trim_end().len();
        edits.push((k.span.start..end, lines.join(sep)));
    });
    if let Some(at) = over {
        let what = tr("too many connections from lists");
        out.notes.push(refused(out, at, what));
        return;
    }
    let used = |at: usize| {
        let before = &edits[..edits.partition_point(|(s, _)| s.start <= at)];
        before.last().is_some_and(|(s, _)| s.contains(&at))
    };
    let left: Vec<_> = first
        .iter()
        .filter(|e| !used(e.new.start))
        .map(|e| (e.new.clone(), text[e.old.clone()].to_string()))
        .collect();
    edits.extend(left);
    out.text = Cow::Owned(masked);
    out.passes.push(first);
    pass(out, edits);
}

#[derive(Clone, Copy, PartialEq)]
enum Place {
    Shapes,
    Boards,
    Classes,
    Style,
    Edge,
    Vars,
    Config,
}

struct Walk<'t> {
    text: &'t str,
    edits: Vec<(Span, String)>,
    notes: Vec<Note>,
    variable: bool,
}

fn word(s: &Seg) -> String {
    if s.quoted {
        String::new()
    } else {
        s.text.to_ascii_lowercase()
    }
}

fn wrong_end(k: &Key) -> Option<(Span, &'static str)> {
    let line = |p: &Path| {
        let last = p.segs.last().filter(|s| s.quoted)?;
        last.text.strip_prefix(LINE).map(str::to_owned)
    };
    for e in &k.edges {
        let ends = [&e.src, &e.dst].map(line);
        for name in ends.iter().flatten() {
            if name.ends_with("[*]") {
                let why = "a connection endpoint requires a numeric index, e.g. (a -> b)[0]";
                return Some((k.span.clone(), why));
            }
            if name.contains(LINE) {
                return Some((k.span.clone(), TIED));
            }
        }
        let globbed = |p: &&Path| p.segs.iter().any(|s| !s.quoted && s.text.contains('*'));
        if let Some(p) = [&e.src, &e.dst].into_iter().find(globbed)
            && ends.iter().any(Option::is_some)
        {
            let why = "connection endpoints require explicit paths";
            return Some((p.span.clone(), why));
        }
    }
    None
}

fn layout_in(segs: &[Seg]) -> Option<usize> {
    let i = segs.iter().position(|s| word(s) == "layout")?;
    let named = |s: &Seg| {
        matches!(
            word(s).as_str(),
            "layers" | "scenarios" | "steps" | "classes"
        )
    };
    let variable = segs[..i].iter().any(|s| word(s) == "vars");
    (!variable && (i == 0 || !named(&segs[i - 1]))).then_some(i)
}

pub(super) fn layout_at(k: &Key) -> Option<usize> {
    if !k.edges.is_empty() {
        return None;
    }
    layout_in(&k.path.segs)
}

impl<'t> Walk<'t> {
    fn note(&mut self, span: &Span, what: impl Into<String>, kind: NoteKind) {
        let text = self.text.get(span.clone()).unwrap_or_default();
        self.notes.push(Note {
            span: span.start..span.start + text.trim_end().len(),
            what: what.into(),
            kind,
        });
    }

    fn map(&mut self, m: &'t Map, place: Place) {
        if place == Place::Shapes {
            m.keys().for_each(|k| self.layout(k));
        }
        for i in &m.items {
            if let Item::Key(k) = i {
                self.key(k, place);
            }
        }
    }

    fn key(&mut self, k: &'t Key, mut place: Place) {
        if k.filter {
            return;
        }
        let mut segs = &k.path.segs[..];
        if !k.edges.is_empty() {
            place = Place::Edge;
            segs = &k.edge_path.segs;
            if let Some((span, why)) = wrong_end(k) {
                self.note(&span, why, NoteKind::Original);
                return;
            }
            let mut ends = k.edges.iter().flat_map(|e| [&e.src, &e.dst]);
            if ends.any(|p| layout_in(&p.segs).is_some()) {
                let why = "reserved keywords are prohibited in edges. If \"layout\" is the name of a shape here, quote it";
                self.note(&k.span, why, NoteKind::Original);
                return;
            }
        } else if place == Place::Shapes && layout_at(k).is_some() {
            return;
        }
        let mut last = String::new();
        let outside = self.variable;
        for s in segs {
            last = word(s);
            self.variable |= last == "vars";
            place = match (place, last.as_str()) {
                (Place::Shapes | Place::Edge | Place::Classes | Place::Vars, "style") => {
                    Place::Style
                }
                (Place::Shapes, "classes") => Place::Classes,
                (Place::Shapes, "layers" | "scenarios" | "steps") => Place::Boards,
                (Place::Shapes, "vars") => Place::Vars,
                (Place::Shapes, "source-arrowhead" | "target-arrowhead") => Place::Edge,
                (Place::Vars, "d2-config") => Place::Config,
                (Place::Config, name) if !matches!(name, "title" | "description") => Place::Vars,
                (Place::Boards | Place::Classes, _) => Place::Shapes,
                (p, _) => p,
            };
        }
        if let Some(Val::Null(v)) = &k.value
            && (!self.variable || self.text.contains("...${"))
            && match place {
                Place::Style => STYLE_KEYWORDS.contains(&last.as_str()),
                Place::Shapes | Place::Edge => PROPERTIES.contains(&last.as_str()),
                _ => false,
            }
        {
            self.edits.push((v.clone(), NULL.into()));
        }
        match place {
            Place::Config if matches!(last.as_str(), "title" | "description") => {
                if let Some(s) = segs.last() {
                    self.edits
                        .push((s.span.start..s.span.start, "data.".into()));
                }
            }
            Place::Style => self.style(segs),
            Place::Edge if layout_in(segs).is_some() => {
                let why = "connections and arrowheads cannot declare a layout";
                self.note(&k.span, why, NoteKind::Original);
            }
            _ => {}
        }
        if let Some(m) = k.map() {
            if place == Place::Edge {
                for k in m.keys().filter(|k| k.edges.is_empty()) {
                    self.key(k, Place::Edge);
                }
            } else {
                self.map(m, place);
            }
        }
        self.variable = outside;
    }

    fn style(&mut self, segs: &[Seg]) {
        if let [.., p, c] = segs
            && (word(p).as_str(), word(c).as_str()) == ("fill-pattern", "color")
        {
            self.edits.push((p.span.end..c.span.start, "-".into()));
        }
    }

    fn null(&mut self, k: &Key) {
        if let Some(Val::Null(v)) = &k.value {
            self.edits.push((v.clone(), NULL.into()));
        }
    }

    fn layout(&mut self, k: &Key) {
        let segs = &k.path.segs;
        if let Some(i) = layout_at(k) {
            if k.value.is_none() && k.primary.is_none() && !k.filter {
                let why = "layout is reserved. Quote \"layout\" to use it as an object name";
                return self.note(&k.span, why, NoteKind::Original);
            }
            match segs.get(i + 1) {
                Some(o) => self.option(k, &word(o)),
                None if matches!(k.value, Some(Val::Array(..))) => {
                    let why = "layout expects a mode and optional settings";
                    self.note(&k.span, why, NoteKind::Original);
                }
                None => {
                    let inner = k.map().into_iter().flat_map(Map::keys);
                    for k in inner.filter(|k| k.edges.is_empty()) {
                        self.option(k, k.path.last().unwrap_or_default());
                    }
                }
            }
            let at = segs[i].span.start;
            self.edits.push((at..at, "shape.".into()));
            match &k.value {
                Some(Val::Null(v)) if i + 1 == segs.len() => {
                    let shape = &self.text[k.path.span.clone()];
                    self.edits
                        .push((v.clone(), format!("{NULL}; {shape}: null")));
                }
                _ => self.null(k),
            }
            k.map()
                .into_iter()
                .flat_map(Map::keys)
                .for_each(|k| self.null(k));
        } else if let Some(s) = segs.last().filter(|s| word(s) == OLD_MAP) {
            self.option(k, "map");
            self.edits
                .push((s.span.clone(), format!("shape.layout.{OLD_MAP}")));
            self.null(k);
        }
    }

    fn option(&mut self, k: &Key, name: &str) {
        let name = name.to_ascii_lowercase();
        let value = k.value.as_ref().or(k.primary.as_ref());
        match (name.as_str(), value) {
            (_, Some(Val::Array(..))) => {
                let why = format!("layout.{name} expects a single value");
                self.note(&k.span, why, NoteKind::Original);
            }
            ("map", Some(Val::Scalar(s))) => {
                let text = self.text.get(s.span.clone()).unwrap_or_default();
                let tag = text.trim_start_matches(|c: char| !c.is_alphanumeric());
                let tag = tag.split(char::is_whitespace).next().unwrap_or_default();
                let tagged = text
                    .find(tag)
                    .is_some_and(|i| !text[..i].contains(char::is_whitespace));
                if !text.starts_with('|') && !text.contains("${") {
                    let why = "grid-map expects a block of cell names between | delimiters";
                    self.note(&k.span, why, NoteKind::Original);
                } else if text.starts_with('|') && !tag.is_empty() && tagged {
                    let why = format!("grid-map requires an untagged block, found tag \"{tag}\"");
                    self.note(&s.span, why, NoteKind::Original);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(src: &str) -> String {
        let r = rewrite(src);
        assert_eq!(r.notes, [], "{src}");
        compiles(&r.text);
        r.text.into_owned()
    }

    fn compiles(src: &str) {
        let p = d2_rs_language::parse("", src.as_bytes(), None);
        assert!(p.error.is_none(), "{src}: {:?}", p.error);
        let ir = d2_rs_language::compiler::compile_ir(d2_rs_core::ast::Shared::new(p.map));
        let (mut c, root) = ir.unwrap_or_else(|e| panic!("{src}: {e}"));
        assert!(c.errors.is_empty(), "{src}: {:?}", c.errors);
        crate::d2::newer::settle(&mut c, root, &|| false);
        if let Err(e) = d2_rs_language::compiler::lower_graph(&c, root) {
            panic!("{src}: {e}");
        }
    }

    fn notes(src: &str) -> Vec<(String, NoteKind, String)> {
        let r = rewrite(src);
        let n = r.notes.iter();
        n.map(|n| (n.what.clone(), n.kind, src[n.span.clone()].to_string()))
            .collect()
    }

    #[test]
    fn what_the_library_knows_stays_as_it_is() {
        for src in [
            "",
            "a -> b",
            "\"layout\" -> x\n\"layout\": My page",
            "vars.layout: grid\na: ${layout}",
            "vars.layout: elk\na",
            "layers.layout: {a}",
            "vars: {l: grid}\nx.y: ${l}",
            "a: [1; 2]\nvars: {l: [x; y]}",
            "x: |md [a; b] -> c |",
            "# [a;b] -> c\na",
            "\"[a\" -> \"b]\"",
            "a.style.stroke-width: 3",
            "(a -> b)[0]: null",
        ] {
            let r = rewrite(src);
            assert!(
                matches!(r.text, Cow::Borrowed(_)) && r.notes.is_empty(),
                "{src}: {r:?}"
            );
        }
    }

    #[test]
    fn layouts_move_below_the_shape_where_the_library_merges_them() {
        for (src, want) in [
            (
                "x: { layout: sequence { numbered: true }; a -> b }",
                "x: { shape.layout: sequence { numbered: true }; a -> b }",
            ),
            (
                "x: { layout: grid; layout.rows: 2 }",
                "x: { shape.layout: grid; shape.layout.rows: 2 }",
            ),
            (
                "x.layout: grid {\n  columns: 3\n}\nx.a",
                "x.shape.layout: grid {\n  columns: 3\n}\nx.a",
            ),
            (
                "classes: { g: { layout: { rows: 1 } } }",
                "classes: { g: { shape.layout: { rows: 1 } } }",
            ),
            (
                "steps: { 1: { layout.map: | a b | } }\na; b",
                "steps: { 1: { shape.layout.map: | a b | } }\na; b",
            ),
            (
                "grid-map: | a b |\na; b",
                "shape.layout.grid-map: | a b |\na; b",
            ),
            (
                "*: { &layout: grid; style.fill: red }",
                "*: { &shape.layout: grid; style.fill: red }",
            ),
            (
                "**.layout: grid\nx: { a }",
                "**.shape.layout: grid\nx: { a }",
            ),
        ] {
            assert_eq!(text(src), want);
        }
        assert_eq!(
            text("x.layout: null\ny.layout.gap: null"),
            format!("x.shape.layout: {NULL}; x.layout: null\ny.shape.layout.gap: {NULL}")
        );
    }

    #[test]
    fn lists_of_endpoints_become_one_connection_each() {
        assert_eq!(text("A -> [B; C]"), "A -> B; A -> C");
        assert_eq!(
            text("[A; B] -> [C; D]: hi"),
            "A -> C: hi; A -> D: hi; B -> C: hi; B -> D: hi"
        );
        let same = "[Server]: {shape: cylinder}\n[Server] -> x\n[Apple, Pear] -> y";
        assert_eq!(text(same), same);
        assert_eq!(
            text("a -> [b; \"c;]\"] -> d"),
            "a -> b; a -> \"c;]\"; b -> d; \"c;]\" -> d"
        );
        assert_eq!(
            text("a -> [b; c]: {\n  style.stroke: red\n}\nd"),
            "a -> b: {\n  style.stroke: red\n}\na -> c: {\n  style.stroke: red\n}\nd"
        );
        for (src, want) in [
            ("[\n  a\n  b\n] -> c", "a -> c; b -> c"),
            ("a -> [\n  b\n  c\n]: hi\nd", "a -> b: hi; a -> c: hi\nd"),
            (
                "a -> [\n  b # n]ote\n  c\n] -> d",
                "a -> b; a -> c; b -> d; c -> d",
            ),
            ("a -> [b; c] # note", "a -> b; a -> c # note"),
            ("x: {[a; b] -> _.c}", "x: {a -> _.c; b -> _.c}"),
        ] {
            assert_eq!(text(src), want, "{src}");
        }
        for src in [
            "[a; b].[c; d] -> e",
            "x.[a; b] -> c",
            "a -> n.[b; c]",
            "[a; b].c -> d",
            "a -> [b; c] x",
            "a -> [\n  b\n  c\n] x",
            "a -> [b; c] x -> d",
        ] {
            let n = notes(src);
            assert!(n[0].0.contains("whole end"), "{src}: {n:?}");
            assert_eq!(n[0].1, NoteKind::Refused, "{src}");
        }
    }

    #[test]
    fn a_name_like_a_list_is_judged_by_its_own_statement() {
        for src in [
            "[a; b].c: hello\nx -> y",
            "x -> y\n[a; b].c: hello",
            "[a; b].c: a -> b",
        ] {
            assert_eq!(text(src), src);
        }
    }

    #[test]
    fn a_variable_may_be_called_like_a_word_of_ours() {
        for src in [
            "layers: {a: {x: ${layout}}}\nlayers.a.vars.layout: grid",
            "scenarios.s.vars.layout: grid\nscenarios.s.x: ${layout}",
            "x.vars.layout: grid",
        ] {
            assert_eq!(rewrite(src).text, src);
        }
        let null = "vars: {style: {fill: null}}\na: x ${style.fill}";
        assert_eq!(rewrite(null).text, null);
        let spread = "vars: {s: {style: {fill: null}}}\na: {...${s}}";
        assert!(rewrite(spread).text.contains(NULL));
    }

    #[test]
    fn small_differences_are_taken_out_and_named() {
        assert_eq!(
            text("vars: { d2-config: { title: X; description: Y; pad: 5 } }\na"),
            "vars: { d2-config: { data.title: X; data.description: Y; pad: 5 } }\na"
        );
        let own = "vars: { d2-config: { data: { title: X }; data.description: Y } }\na";
        assert_eq!(text(own), own);
        assert_eq!(
            text("a.style.fill-pattern.color: red"),
            "a.style.fill-pattern-color: red"
        );
        for style in ["paired", "filled", "tinted", "inline"] {
            text(&format!("layout: sequence {{ numbered: {style} }}\na -> b"));
        }
    }

    #[test]
    fn what_cannot_be_drawn_is_named_at_its_place() {
        for (src, what, at) in [
            (
                "layout\na",
                "layout is reserved. Quote \"layout\" to use it as an object name",
                "layout",
            ),
            (
                "x.layout: [grid]\na",
                "layout expects a mode and optional settings",
                "x.layout: [grid]",
            ),
            (
                "layout -> a",
                "reserved keywords are prohibited in edges. If \"layout\" is the name of a shape here, quote it",
                "layout -> a",
            ),
            (
                "a -> b: {target-arrowhead: {layout: grid}}",
                "connections and arrowheads cannot declare a layout",
                "layout: grid",
            ),
            (
                "a -> b\n(a -> b)[0].layout: grid",
                "connections and arrowheads cannot declare a layout",
                "(a -> b)[0].layout: grid",
            ),
            (
                "x.layout: grid {widths: [1; 2]}",
                "layout.widths expects a single value",
                "widths: [1; 2]",
            ),
            (
                "x: {layout: grid {map: a b}}",
                "grid-map expects a block of cell names between | delimiters",
                "map: a b",
            ),
            (
                "grid-map: |md a b |\na",
                "grid-map requires an untagged block, found tag \"md\"",
                "|md a b |",
            ),
        ] {
            assert_eq!(
                notes(src),
                [(what.into(), NoteKind::Original, at.into())],
                "{src}"
            );
        }
        assert_eq!(notes("a.shape: port\nb.shape.icon: x\na -> _: x"), []);
    }

    #[test]
    fn a_place_in_the_new_text_leads_back_to_the_old_one() {
        let src = "[a; b] -> c\nlayout: hierarchical\nzz -> yy";
        let r = rewrite(src);
        for word in ["yy", "hierarchical", "layout"] {
            let at = r.text.find(word).unwrap_or_default();
            assert_eq!(r.original(at), src.find(word).unwrap_or_default());
        }
        let at = r.text.find("shape.").unwrap_or_default();
        assert_eq!(r.original(at), src.find("layout").unwrap_or_default());
        assert_eq!(r.original(r.text.len()), src.len());
    }

    #[test]
    fn broken_text_never_panics() {
        let src = "x: { layout: grid { rows: 2 }; [ä; b] -> [c; \"d\"]: {style.stroke-width: 1.5}; (a -> b)[0] -> c }\nvars: {d2-config: {title: é}}";
        for (i, _) in src.char_indices() {
            let _ = rewrite(&src[..i]);
            let _ = rewrite(&src[i..]);
        }
    }
}
