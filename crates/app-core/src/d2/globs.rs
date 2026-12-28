use super::rewrite::{Note, NoteKind};
use super::tree::{Key, Map, Path, Span, Val};
use d2_rs_core::ast::keywords::is_reserved_keyword;
use std::collections::HashSet;

pub(super) const APART: [&str; 5] = ["vars", "classes", "layers", "scenarios", "steps"];
pub(super) const ANY: &str = "**";
pub(super) const EXACT: &str = "*****";
pub(super) const NOT: &str = "not";
const LONGEST_NAME: usize = 64;
const OTHER_DEFAULT: &str = "style.stroke-width";

#[derive(Default)]
pub(super) struct Walk<'t> {
    text: &'t str,
    declared: HashSet<String>,
    pub(super) edits: Vec<(Span, String)>,
    pub(super) notes: Vec<Note>,
    pub(super) asked: Vec<(Span, String)>,
}

fn words(p: &Path) -> String {
    let all: Vec<String> = p.segs.iter().map(|s| s.text.to_ascii_lowercase()).collect();
    all.join(".")
}

fn starred(p: &Path) -> bool {
    p.segs.iter().any(|s| !s.quoted && s.text.contains('*'))
}

fn is_glob(k: &Key) -> bool {
    let ends = k.edges.iter().flat_map(|e| [&e.src, &e.dst]);
    matches!(k.index, Some((_, None))) || std::iter::once(&k.path).chain(ends).any(starred)
}

fn values(m: &Map, prefix: &str, skip: usize, out: &mut HashSet<String>) {
    for k in m.keys().filter(|k| k.edges.is_empty() && !k.filter) {
        let own = k.path.segs.iter().skip(skip);
        let own: Vec<String> = own.map(|s| s.text.to_ascii_lowercase()).collect();
        let path = [prefix, &own.join(".")].concat();
        if path.len() > LONGEST_NAME {
            continue;
        }
        if k.text().is_some() && !path.is_empty() {
            out.insert(path.clone());
        }
        if let Some(m) = k.map() {
            let left = skip.saturating_sub(k.path.segs.len());
            let dot = if path.is_empty() { "" } else { "." };
            values(m, &format!("{path}{dot}"), left, out);
        }
    }
}

fn declared(m: &Map, out: &mut HashSet<String>) {
    for k in m.keys().filter(|k| k.edges.is_empty() && !k.filter) {
        let first = k.path.segs.first();
        if !first.is_some_and(|c| !c.quoted && c.text.eq_ignore_ascii_case("classes")) {
            k.map().into_iter().for_each(|m| declared(m, out));
            continue;
        }
        let own = words(&k.path);
        let rest = own.splitn(3, '.').nth(2).unwrap_or_default();
        if k.path.segs.len() > 2 && k.text().is_some() && rest.len() <= LONGEST_NAME {
            out.insert(rest.to_owned());
        }
        if let Some(m) = k.map() {
            let head = if rest.is_empty() || rest.len() > LONGEST_NAME {
                String::new()
            } else {
                format!("{rest}.")
            };
            let skip = 2usize.saturating_sub(k.path.segs.len());
            values(m, &head, skip, out);
        }
    }
}

fn only_sets_values(k: &Key) -> bool {
    let gone = |v: &Option<Val>| matches!(v, Some(Val::Null(_) | Val::Other(_)));
    !gone(&k.primary)
        && !gone(&k.value)
        && k.map().into_iter().flat_map(Map::keys).all(|k| {
            let word = k.path.segs.first().filter(|s| !s.quoted);
            let word = word.map(|s| s.text.to_ascii_lowercase());
            let known =
                |w: String| is_reserved_keyword(&w) || matches!(w.as_str(), "layout" | "grid-map");
            k.filter || (k.edges.is_empty() && word.is_some_and(known))
        })
}

impl<'t> Walk<'t> {
    fn filters(&mut self, k: &'t Key) {
        let free = only_sets_values(k);
        let filters = k.map().into_iter().flat_map(Map::keys);
        for f in filters.filter(|f| f.filter && f.edges.is_empty()) {
            let Some(value) = f.text() else { continue };
            let path = &self.text[f.path.span.clone()];
            let name = words(&f.path);
            let end = name.strip_prefix("src.").or(name.strip_prefix("dst."));
            let name = end.unwrap_or(&name).to_owned();
            let not = self.text[f.span.clone()].starts_with('!');
            let in_class = self.declared.contains(&name);
            if name == "class" {
                continue;
            }
            if in_class || name == OTHER_DEFAULT {
                if free {
                    let word = if not { NOT } else { "is" };
                    let new = format!("&({word} -> x)[*].{path}");
                    self.edits.push((f.span.start..f.path.span.end, new));
                } else {
                    self.differs(k);
                }
                continue;
            }
            if name == "shape" && !free && (not || value.eq_ignore_ascii_case("rectangle")) {
                let gone = |v: &Option<Val>| matches!(v, Some(Val::Null(_) | Val::Other(_)));
                if gone(&k.primary) || gone(&k.value) {
                    self.differs(k);
                }
            }
            let end = f.span.start + self.text[f.span.clone()].trim_end().len();
            self.asked.push((f.span.start..end, name));
        }
    }

    fn differs(&mut self, k: &Key) {
        let start = k.path.span.start.min(k.span.start);
        let end = k.path.span.end.max(start);
        let what = match self.text.get(start..end) {
            Some(t) if !t.is_empty() => t,
            _ => self.text[k.span.clone()].lines().next().unwrap_or_default(),
        };
        self.notes.push(Note {
            span: k.span.start..k.span.start + self.text[k.span.clone()].trim_end().len(),
            what: what.trim().to_owned(),
            kind: NoteKind::Differs,
        });
    }

    fn any_depth(&mut self, k: &Key, own: &[(Span, String)]) {
        let segs = &k.path.segs;
        let Some(i) = segs.iter().position(|s| !s.quoted && s.text == ANY) else {
            return;
        };
        let Some(next) = segs.get(i + 1).filter(|_| k.edges.is_empty()) else {
            return;
        };
        let word = next.text.to_ascii_lowercase();
        let property = is_reserved_keyword(&word) || word == "layout";
        if next.text == ANY || (!next.quoted && property) {
            return;
        }
        let mut form = vec![(segs[i].span.start..next.span.start, String::new())];
        if next.quoted || !next.text.contains('*') {
            let mut letters = next.text.chars();
            let simple = |c: char| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-');
            let first = letters.next().filter(|c| c.is_alphanumeric());
            let Some(first) = first.filter(|_| next.text.chars().all(simple)) else {
                return self.differs(k);
            };
            form.push((
                next.span.clone(),
                format!("{first}{EXACT}{}", letters.as_str()),
            ));
        }
        form.extend(own.iter().cloned());
        form.sort_by_key(|(s, _)| s.start);
        let mut out = String::new();
        let mut at = k.span.start;
        for (span, new) in form {
            out.push_str(&self.text[at..span.start]);
            out.push_str(&new);
            at = span.end;
        }
        out.push_str(self.text[at..k.span.end].trim_end());
        self.edits.push((k.span.start..k.span.start, out + "\n"));
    }

    fn map(&mut self, m: &'t Map) {
        for k in m.keys().filter(|k| !k.filter) {
            let first = k.path.segs.first().filter(|s| !s.quoted);
            let first = first.map(|s| s.text.to_ascii_lowercase());
            if matches!(first.as_deref(), Some("vars" | "classes")) {
                continue;
            }
            if is_glob(k) {
                let before = self.edits.len();
                self.filters(k);
                let own = self.edits[before..].to_vec();
                self.any_depth(k, &own);
            } else if let Some(inner) = k.map() {
                self.map(inner);
            }
        }
    }
}

pub(super) fn walk<'t>(text: &'t str, tree: &'t Map) -> Walk<'t> {
    let mut w = Walk {
        text,
        ..Default::default()
    };
    if text.contains('*') {
        declared(tree, &mut w.declared);
        w.map(tree);
    }
    w
}
