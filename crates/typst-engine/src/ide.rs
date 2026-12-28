use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use typst::WorldExt;
use typst::foundations::{Repr, Value};
use typst::syntax::{Side, Source, VirtualPath};
use typst_ide::{CompletionKind, Definition, Tooltip};
use typst_layout::PagedDocument;

use crate::SourceTarget;
use crate::shared::Shared;
use crate::world::{DocFiles, DocWorld};

pub const FOLDER: &str = "folder";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdeAsk {
    Complete { explicit: bool },
    Tooltip,
    Definition,
}

#[derive(Clone, Debug)]
pub struct IdeRequest {
    pub doc: Option<crate::DocId>,
    pub path: Option<PathBuf>,
    pub root: Option<PathBuf>,
    pub text: String,
    pub version: u64,
    pub cursor: usize,
    pub ask: IdeAsk,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdeItem {
    pub label: String,
    pub insert: String,
    pub stops: Vec<Range<usize>>,
    pub detail: Option<String>,
    pub kind: &'static str,
    pub glyph: Option<char>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdeAnswer {
    Complete { from: usize, items: Vec<IdeItem> },
    Tooltip { text: String, code: bool },
    Definition(SourceTarget),
    Builtin(String),
    Nothing,
}

#[derive(Clone, Debug)]
pub struct IdeReply {
    pub ask: IdeAsk,
    pub version: u64,
    pub cursor: usize,
    pub answer: IdeAnswer,
    pub ms: f32,
}

#[derive(Default)]
pub(crate) struct IdeCache {
    files: Arc<DocFiles>,
    source: Option<Source>,
    epoch: u64,
}

fn expand_snippet(apply: &str) -> (String, Vec<Range<usize>>) {
    let mut out = String::with_capacity(apply.len());
    let mut stops = Vec::new();
    let mut rest = apply;
    while let Some(i) = rest.find("${") {
        let Some(j) = rest[i + 2..].find('}') else {
            break;
        };
        out.push_str(&rest[..i]);
        let start = out.len();
        let inner = &rest[i + 2..i + 2 + j];
        let inner = match inner.split_once(':') {
            Some((n, text)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => text,
            _ => inner,
        };
        out.push_str(inner);
        stops.push(start..out.len());
        rest = &rest[i + 3 + j..];
    }
    out.push_str(rest);
    let end = out.len();
    if stops.last().is_none_or(|r| r.end < end) {
        stops.push(end..end);
    }
    (out, stops)
}

fn end_stop(insert: &str) -> Vec<Range<usize>> {
    std::iter::once(insert.len()..insert.len()).collect()
}

fn kind_tag(kind: &CompletionKind) -> (&'static str, Option<char>) {
    match kind {
        CompletionKind::Syntax => ("syntax", None),
        CompletionKind::Func => ("fn", None),
        CompletionKind::Type => ("type", None),
        CompletionKind::Param => ("param", None),
        CompletionKind::Constant => ("const", None),
        CompletionKind::Path => ("path", None),
        CompletionKind::Package => ("package", None),
        CompletionKind::Label => ("label", None),
        CompletionKind::Font => ("font", None),
        CompletionKind::Symbol(s) => {
            let mut chars = s.chars();
            let one = chars.next().filter(|_| chars.next().is_none());
            ("symbol", crate::complete::drawable(one))
        }
    }
}

fn first_paragraph(docs: &str) -> String {
    let para = docs.trim().split("\n\n").next().unwrap_or("");
    para.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn floor(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn close_string(text: &str, cursor: usize) -> Option<String> {
    let line_start = text[..cursor].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[cursor..].find('\n').map_or(text.len(), |i| cursor + i);
    let (mut open, mut parens) = (false, 0usize);
    let mut chars = text[line_start..cursor].chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if open => {
                chars.next();
            }
            '"' => open = !open,
            '/' if !open && chars.peek() == Some(&'/') => return None,
            '(' if !open => parens += 1,
            ')' if !open => parens = parens.saturating_sub(1),
            _ => {}
        }
    }
    (open && !text[cursor..line_end].contains('"')).then(|| {
        format!(
            "{}\"{}{}",
            &text[..cursor],
            ")".repeat(parens),
            &text[cursor..]
        )
    })
}

fn rooted(dir: &VirtualPath, quoted: &str) -> Option<String> {
    let rel = quoted.strip_prefix('"')?;
    let (rel, close) = rel.strip_suffix('"').map_or((rel, ""), |r| (r, "\""));
    Some(format!("\"{}{close}", dir.join(rel).ok()?.get_with_slash()))
}

fn folders(items: &[IdeItem]) -> Vec<IdeItem> {
    let mut found = std::collections::BTreeSet::new();
    for it in items.iter().filter(|it| it.kind == "path") {
        for (i, _) in it.label.match_indices('/').filter(|&(i, _)| i > 1) {
            found.insert(&it.label[..=i]);
        }
    }
    found
        .into_iter()
        .map(|dir| IdeItem {
            label: dir.into(),
            insert: dir.into(),
            stops: end_stop(dir),
            detail: None,
            kind: FOLDER,
            glyph: None,
        })
        .collect()
}

pub(crate) fn answer(
    shared: &Arc<Shared>,
    cache: &mut IdeCache,
    doc: Option<&PagedDocument>,
    req: &IdeRequest,
) -> IdeAnswer {
    let (id, root) = crate::doc::main_id(&req.path, &req.root);
    let source = match &mut cache.source {
        Some(source) if source.id() == id => {
            source.replace(&req.text);
            source.clone()
        }
        _ => {
            let source = Source::new(id, req.text.clone());
            cache.source = Some(source.clone());
            source
        }
    };
    cache.epoch += 1;
    let world_of = |source: &Source| {
        DocWorld::new(
            shared.clone(),
            shared.fonts(),
            source.clone(),
            root.clone(),
            cache.files.clone(),
            cache.epoch,
        )
    };
    let world = world_of(&source);
    let cursor = floor(&req.text, req.cursor);
    match req.ask {
        IdeAsk::Complete { explicit } => {
            let mut retried = false;
            let found = typst_ide::autocomplete(&world, doc, &source, cursor, explicit)
                .filter(|(_, list)| !list.is_empty())
                .or_else(|| {
                    let mut closed = source.clone();
                    closed.replace(&close_string(&req.text, cursor)?);
                    retried = true;
                    typst_ide::autocomplete(&world_of(&closed), doc, &closed, cursor, explicit)
                });
            let Some((from, list)) = found else {
                return IdeAnswer::Nothing;
            };
            let from = floor(&req.text, from);
            let dir = req
                .text
                .get(from..cursor)
                .is_some_and(|typed| typed.starts_with("\"/"))
                .then(|| id.vpath().parent())
                .flatten();
            let mut items: Vec<IdeItem> = list
                .into_iter()
                .map(|c| {
                    let mut label = c.label.to_string();
                    let mut apply = c.apply.as_deref().unwrap_or(&c.label).to_string();
                    if let (Some(dir), CompletionKind::Path) = (&dir, &c.kind) {
                        label = rooted(dir, &label).unwrap_or(label);
                        apply = rooted(dir, &apply).unwrap_or(apply);
                    }
                    let (mut insert, mut stops) = expand_snippet(&apply);
                    if retried && label.starts_with('"') && !insert.ends_with('"') {
                        insert.push('"');
                        stops = end_stop(&insert);
                    }
                    let (kind, glyph) = kind_tag(&c.kind);
                    IdeItem {
                        label,
                        insert,
                        stops,
                        detail: c.detail.map(|d| d.to_string()),
                        kind,
                        glyph,
                    }
                })
                .collect();
            let folders = folders(&items);
            items.splice(0..0, folders);
            IdeAnswer::Complete { from, items }
        }
        IdeAsk::Tooltip => match typst_ide::tooltip(&world, doc, &source, cursor, Side::After) {
            Some(Tooltip::Text(t)) => IdeAnswer::Tooltip {
                text: t.to_string(),
                code: false,
            },
            Some(Tooltip::Code(t)) => IdeAnswer::Tooltip {
                text: t.to_string(),
                code: true,
            },
            None => match typst_ide::definition(&world, doc, &source, cursor, Side::After) {
                Some(Definition::Std(value)) => {
                    value
                        .docs()
                        .map_or(IdeAnswer::Nothing, |d| IdeAnswer::Tooltip {
                            text: first_paragraph(d),
                            code: false,
                        })
                }
                _ => IdeAnswer::Nothing,
            },
        },
        IdeAsk::Definition => {
            let found = typst_ide::definition(&world, doc, &source, cursor, Side::After)
                .or_else(|| typst_ide::definition(&world, doc, &source, cursor, Side::Before));
            match found {
                Some(Definition::Span(span)) => match (span.id(), world.range(span)) {
                    (Some(file), Some(range)) => {
                        IdeAnswer::Definition(world.target(file, range.start))
                    }
                    _ => IdeAnswer::Nothing,
                },
                Some(Definition::File(file)) => IdeAnswer::Definition(world.target(file, 0)),
                Some(Definition::Std(value)) => IdeAnswer::Builtin(match &value {
                    Value::Func(f) => f.name().unwrap_or("function").to_string(),
                    v => v.repr().chars().take(60).collect(),
                }),
                None => IdeAnswer::Nothing,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{IdeItem, close_string, end_stop, expand_snippet, folders, rooted};
    use typst::syntax::VirtualPath;

    #[test]
    fn an_open_string_is_closed_at_the_caret_only() {
        assert_eq!(
            close_string("#image(\"im\n", 10).as_deref(),
            Some("#image(\"im\")\n")
        );
        assert_eq!(close_string("#image(\"im\")", 10), None);
        assert_eq!(
            close_string("#import \"a", 10).as_deref(),
            Some("#import \"a\"")
        );
        assert_eq!(close_string("#a(\"x\") #b(", 11), None);
        assert_eq!(
            close_string("#read(\"a\\\"b", 11).as_deref(),
            Some("#read(\"a\\\"b\")")
        );
        assert_eq!(close_string("#a(\"x\\\"\") // \"im", 16), None);
        assert_eq!(
            close_string("#f(\"(\") #image(\"im", 18).as_deref(),
            Some("#f(\"(\") #image(\"im\")")
        );
    }

    #[test]
    fn every_folder_on_the_way_to_a_file_is_offered_once() {
        let item = |label: &str, kind| IdeItem {
            label: label.into(),
            insert: label.into(),
            stops: Vec::new(),
            detail: None,
            kind,
            glyph: None,
        };
        let items = [
            item("\"a/b/x.png\"", "path"),
            item("\"a/y.png\"", "path"),
            item("\"/r/z.png\"", "path"),
            item("\"@preview/pkg:1.0.0\"", "package"),
        ];
        let got: Vec<String> = folders(&items).into_iter().map(|f| f.insert).collect();
        assert_eq!(got, ["\"/r/", "\"a/", "\"a/b/"]);
    }

    #[test]
    fn rooted_paths_start_at_the_project_root() {
        let dir = VirtualPath::new("sub").unwrap();
        assert_eq!(
            rooted(&dir, "\"../img/a.png\"").as_deref(),
            Some("\"/img/a.png\"")
        );
        assert_eq!(rooted(&dir, "\"p.typ\"").as_deref(), Some("\"/sub/p.typ\""));
        assert_eq!(rooted(&dir, "\"p.typ").as_deref(), Some("\"/sub/p.typ"));
        assert_eq!(rooted(&dir, "p.typ"), None);
    }

    #[test]
    fn snippets_keep_placeholder_text_and_stop_at_each_and_the_end() {
        let got = |s: &str| expand_snippet(s);
        assert_eq!(got("list(${})"), ("list()".into(), vec![5..5, 6..6]));
        assert_eq!(
            got("#let ${name} = ${value}"),
            ("#let name = value".into(), vec![5..9, 12..17])
        );
        assert_eq!(
            got("linebreak()"),
            ("linebreak()".into(), end_stop("linebreak()"))
        );
        assert_eq!(got("a ${b"), ("a ${b".into(), end_stop("a ${b")));
        assert_eq!(got("${x}_${2:2}"), ("x_2".into(), vec![0..1, 2..3]));
        assert_eq!(got("${12:ab} "), ("ab ".into(), vec![0..2, 3..3]));
    }
}
