use super::filters::refs;
use super::layouts::Spot;
use super::newer::{of_a_class, scalar};
use super::rewrite::{MAX_NESTED, Note, NoteKind, Rewritten, rewrite};
use super::tree::{Item, Map, Span, Val, parse};
use crate::i18n::tr;
use d2_rs_core::LayoutError;
use d2_rs_core::ast::{self, ScalarBox, Shared};
use d2_rs_core::ir::{Node, NodeId};
use d2_rs_language::compiler::{self, CompileLimits, CompileOptions, Compiler, GraphCompileError};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub type Opener = Arc<dyn Fn(&str) -> Result<Vec<u8>, String> + Send + Sync>;

pub const MAX_IMPORTS: usize = 64;
pub const MAX_IMPORT_BYTES: usize = 1 << 20;
const MAX_LEVELS: usize = 2 * MAX_NESTED;
const MAX_PROBLEMS: usize = 100;
const OLD_SHAPES: [(&str, &str); 2] = [
    ("hierarchy", "layout: hierarchical"),
    ("sequence-diagram", "layout: sequence"),
];
const NEW_WORDS: [(&str, &str); 2] = [
    (
        "use \"sequence-diagram\" and",
        "use \"layout: sequence\" and",
    ),
    (
        "Set grid-columns or grid-rows on",
        "Set grid-columns, grid-rows or grid-map on",
    ),
];
const LIMIT: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub span: Span,
    pub message: String,
    pub warning: bool,
}

fn place(text: &str, at: usize) -> (usize, usize) {
    let head = text.get(..at).unwrap_or(text);
    let line = head.rfind('\n').map_or(0, |i| i + 1);
    (head.matches('\n').count() + 1, head.len() - line + 1)
}

fn byte(text: &str, line: usize, column: usize) -> usize {
    let start = text
        .split_inclusive('\n')
        .take(line.saturating_sub(1))
        .map(str::len)
        .sum::<usize>();
    (start + column.saturating_sub(1)).min(text.len())
}

fn split_place(message: &str) -> Option<(usize, usize, &str)> {
    let mut parts = message.splitn(3, ':');
    let line = parts.next()?.trim().parse().ok()?;
    let column = parts.next()?.trim().parse().ok()?;
    Some((line, column, parts.next()?.trim_start()))
}

pub fn prepare(source: &str) -> Result<Rewritten<'_>, String> {
    let r = rewrite(source);
    match r.refused() {
        Some(n) => {
            let (line, column) = place(source, n.span.start);
            Err(format!("{line}:{column}: {}", n.message()))
        }
        None => Ok(r),
    }
}

impl Rewritten<'_> {
    pub fn located(&self, source: &str, message: &str) -> String {
        let Some((line, column, rest)) = split_place(message) else {
            return message.to_string();
        };
        let at = self.original(byte(&self.text, line, column));
        let (line, column) = place(source, at);
        format!("{line}:{column}: {rest}")
    }

    pub fn original_place(&self, source: &str, line: u32, columns: &Span) -> (u32, Span) {
        let at = |c: usize| {
            let at = self.original(byte(&self.text, line as usize + 1, c + 1));
            let (l, c) = place(source, at);
            (l - 1, c - 1)
        };
        let (start, end) = (at(columns.start), at(columns.end));
        let last = if end.0 == start.0 { end.1 } else { 0 };
        (start.0 as u32, start.1..last.max(start.1 + 1))
    }
}

fn name_of_file(path: &str) -> &str {
    let path = path.trim_start_matches("./");
    path.strip_suffix(".d2").unwrap_or(path)
}

fn import_of(text: &str, tree: &Map, path: &str) -> Option<Span> {
    let own = |s: &Span| {
        let (_, file) = text.get(s.clone())?.split_once('@')?;
        let file = file.trim().trim_matches(['"', '\'']);
        let (file, path) = (name_of_file(file), name_of_file(path));
        let part = file.strip_prefix(path);
        part.is_some_and(|p| p.is_empty() || p.starts_with('.'))
            .then(|| s.clone())
    };
    tree.items.iter().find_map(|i| match i {
        Item::Import(s) => own(s),
        Item::Key(k) => [&k.primary, &k.value]
            .into_iter()
            .flatten()
            .find_map(|v| match v {
                Val::Other(s) => own(s),
                Val::Map(m) => import_of(text, m, path),
                _ => None,
            }),
        _ => None,
    })
}

type File = (String, Rewritten<'static>);

#[derive(Clone, Default)]
pub struct Imports(Rc<RefCell<HashMap<String, File>>>);

impl Imports {
    pub fn opener(
        &self,
        open: impl Fn(&str) -> Result<Vec<u8>, String> + 'static,
        mut allow: impl FnMut(&str, &[u8]) -> Result<(), String> + 'static,
    ) -> compiler::imports::ImportOpener {
        let files = self.0.clone();
        let mut left = (MAX_IMPORTS, MAX_IMPORT_BYTES);
        Box::new(move |path| {
            if left.0 == 0 {
                return Err(tr("a diagram can import 64 files at most").into());
            }
            let mut bytes = open(path)?;
            if let Ok(source) = std::str::from_utf8(&bytes) {
                let new = prepare(source).map_err(|e| format!("{path}:{e}"))?;
                let file = (source.to_owned(), new.into_owned());
                bytes = file.1.text.as_bytes().to_vec();
                files.borrow_mut().insert(path.to_owned(), file);
            }
            if bytes.len() > left.1 {
                return Err(tr("the imported files are larger than 1 MB in all").into());
            }
            left = (left.0 - 1, left.1 - bytes.len());
            allow(path, &bytes)?;
            Ok(Box::new(std::io::Cursor::new(bytes)))
        })
    }

    fn notes(&self, c: &Compiler, root: NodeId) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for (path, (source, new)) in self.0.borrow().iter() {
            let own = new.notes.iter().map(|n| (n.span.start, n.message()));
            let seen = unseen(c, root, source, &new.asked);
            for (at, message) in own.chain(seen.map(|n| (n.span.start, n.message()))) {
                let (line, column) = place(source, at);
                out.push((path.clone(), format!("{path}:{line}:{column}: {message}")));
                if out.len() == MAX_PROBLEMS {
                    return out;
                }
            }
        }
        out.sort();
        out
    }

    pub fn located(&self, message: &str) -> String {
        let files = self.0.borrow();
        let of = files.iter().filter_map(|(path, file)| {
            let rest = message.strip_prefix(path.as_str())?.strip_prefix(':')?;
            Some((path, file, rest))
        });
        match of.max_by_key(|f| f.0.len()) {
            Some((path, (source, new), rest)) => format!("{path}:{}", new.located(source, rest)),
            None => message.to_owned(),
        }
    }
}

pub fn too_deep(c: &Compiler, root: NodeId) -> bool {
    let mut todo = vec![(root, 0)];
    while let Some((id, above)) = todo.pop() {
        let depth = above + usize::from(matches!(c.arena.node(id), Node::Field(_)));
        if depth > MAX_LEVELS {
            return true;
        }
        todo.extend(c.arena.children(id).into_iter().map(|c| (c, depth)));
    }
    false
}

fn unseen<'a>(
    c: &Compiler,
    root: NodeId,
    source: &'a str,
    asked: &[(Span, String)],
) -> impl Iterator<Item = Note> + use<'a> {
    let spans = super::rank::unseen_classes(c, root, asked);
    spans.into_iter().map(|span| Note {
        what: source[span.clone()].to_owned(),
        kind: NoteKind::Differs,
        span,
    })
}

fn problem(n: &Note) -> Problem {
    Problem {
        span: n.span.clone(),
        message: n.message(),
        warning: !n.kind.stops(),
    }
}

fn own_warnings(c: &Compiler, root: NodeId) -> Vec<ast::Error> {
    let mut out = Vec::new();
    let mut tell = |range: ast::Range, why: String| {
        let message = format!("{range}: {why}");
        out.push(ast::Error { range, message });
    };
    let mut todo = vec![root];
    while let Some(id) = todo.pop() {
        let node = c.arena.node(id);
        if let Node::Field(f) = node {
            let name = super::rank::word(f);
            if matches!(name.as_str(), "vars" | "classes") {
                continue;
            }
            let shape = scalar(c, id).filter(|_| name == "shape");
            let shape = shape.map(|s| s.to_lowercase());
            for (old, new) in OLD_SHAPES {
                if shape.as_deref() == Some(old) {
                    let why = format!(
                        "shape \"{old}\" is deprecated and will be removed in D2 1.0. Use \"{new}\" instead."
                    );
                    tell(Spot::last(c, id).value, why);
                }
            }
        }
        if let Node::Edge(e) = node {
            let direct = |path: &[&str]| {
                let f = c.arena.get_field_unquoted(c.arena.map(id)?, path)?;
                let value = scalar(c, f)?;
                let own = refs(c, f).iter().any(|r| !r.glob) && !of_a_class(c, f);
                own.then(|| (Spot::last(c, f).key, value))
            };
            let ends = e.id.as_ref().map(|id| {
                let id = id.read();
                [("source", id.src_arrow), ("target", id.dst_arrow)]
            });
            for (end, _) in ends.into_iter().flatten().filter(|e| !e.1) {
                if let Some((at, shape)) = direct(&[&format!("{end}-arrowhead"), "shape"]) {
                    let why = format!(
                        "The {end} end has no arrowhead to draw shape \"{shape}\". Add an arrow at this end or style a marked end."
                    );
                    tell(at, why);
                }
            }
            if let Some((at, _)) = direct(&["width"]).filter(|_| !lost(c, id)) {
                let why = "D2 ignores width on a connection. Set style.stroke-width to a value from 0 to 15 to change line thickness.";
                tell(at, why.to_owned());
            }
        }
        todo.extend(c.arena.children(id));
    }
    out.sort_by_key(|e| e.range.start.byte);
    out
}

fn lost(c: &Compiler, edge: NodeId) -> bool {
    let Node::Edge(e) = c.arena.node(edge) else {
        return false;
    };
    let to_itself = e.id.as_ref().is_some_and(|id| {
        let id = id.read();
        let [from, to] = [&id.src_path, &id.dst_path].map(|path| {
            let all = path.iter().flatten().cloned();
            all.map(|p| ScalarBox::from_child(p).scalar_string())
                .collect::<Vec<_>>()
        });
        from == to
    });
    let arrows = e.id.as_ref().map(|id| {
        let id = id.read();
        [
            ("source-arrowhead", id.src_arrow),
            ("target-arrowhead", id.dst_arrow),
        ]
    });
    let mut on = arrows.into_iter().flatten().filter(|a| a.1);
    let (Some((end, _)), None) = (on.next(), on.next()) else {
        return false;
    };
    let given = |path: &[&str]| {
        let f = c.arena.get_field_unquoted(c.arena.map(edge)?, path)?;
        scalar(c, f)
    };
    let least = given(&["width"]).is_some_and(|w| !w.starts_with('-'));
    given(&[end, "shape"]).as_deref() == Some("cross") && least && !to_itself
}

pub fn check(text: &str, open: Opener) -> Vec<Problem> {
    let end = Instant::now() + LIMIT;
    let over = move || (Instant::now() > end).then_some(LayoutError::DeadlineExceeded);
    let r = rewrite(text);
    let mut notes: Vec<&Note> = r.notes.iter().collect();
    notes.sort_by_key(|n| !n.kind.stops());
    notes.truncate(MAX_PROBLEMS);
    let mut out: Vec<Problem> = notes.into_iter().map(problem).collect();
    let mut late = Vec::new();
    if r.refused().is_some() {
        return out;
    }
    let imports = Imports::default();
    let mut add = |range: &ast::Range, message: &str, warning: bool| {
        let b = |p: ast::Position| usize::try_from(p.byte).unwrap_or(0).min(r.text.len());
        let message = imports.located(message);
        let message = split_place(&message).map_or(message.as_str(), |p| p.2);
        let own = range.path.is_empty();
        let span = if own {
            r.original(b(range.start))..r.original(b(range.end))
        } else {
            0..0
        };
        let marked = text.get(span.clone()).unwrap_or_default().trim_end();
        out.push(Problem {
            span: span.start..span.start + marked.len(),
            message: message.lines().next().unwrap_or_default().to_string(),
            warning,
        });
    };
    let parsed = d2_rs_language::parse("", r.text.as_bytes(), None);
    if let Some(e) = parsed.error {
        for e in e.errors.iter().flatten().take(MAX_PROBLEMS) {
            add(&e.range, &e.message, false);
        }
        return out;
    }
    let mut reread = match super::limits::source(&parsed.map) {
        Ok(reread) => reread,
        Err(why) => {
            add(&ast::Range::default(), &why, false);
            return out;
        }
    };
    let mut all = reread.for_imports();
    let allow = move |path: &str, bytes: &[u8]| {
        let part = d2_rs_language::parse(path, bytes, None);
        match part.error {
            None => all.import(&super::limits::source(&part.map)?),
            Some(_) => Ok(()),
        }
    };
    let context = move || {
        let text = || reread.check().err().map(LayoutError::D2GraphValidation);
        over().or_else(text)
    };
    let tree = Shared::new(parsed.map);
    let ir = compiler::compile_ir_with_source_checks(
        tree.clone(),
        CompileOptions {
            import_opener: Some(imports.opener(move |p| open(p), allow)),
            ..Default::default()
        },
        CompileLimits::default(),
        Some(Box::new(context)),
        Some(Box::new(compiler::imports::native_import_path)),
        compiler::SourceCheckOptions::default(),
    );
    if over().is_some() {
        return out;
    }
    let (mut c, root) = match ir {
        Ok(x) => x,
        Err(e) => {
            add(&ast::Range::default(), &e.to_string(), false);
            return out;
        }
    };
    if too_deep(&c, root) {
        let why = tr("the diagram is nested too deeply");
        add(&ast::Range::default(), why, false);
        return out;
    }
    let mut said = own_warnings(&c, root);
    let mut newer = super::newer::Newer::default();
    if c.errors.is_empty() {
        newer = super::newer::settle(&mut c, root, &|| over().is_some());
        if over().is_some() {
            return out;
        }
        for e in newer.idle.iter().take(MAX_PROBLEMS) {
            add(&e.range, &e.message, true);
        }
        let own = unseen(&c, root, text, &r.asked).map(|n| problem(&n));
        late.extend(own.take(MAX_PROBLEMS));
        let of_files = imports.notes(&c, root);
        let written = (!of_files.is_empty()).then(|| parse(&r.text));
        late.extend(of_files.into_iter().map(|(path, message)| {
            let at = written.as_ref().and_then(|t| import_of(&r.text, t, &path));
            Problem {
                span: at.map_or(0..0, |s| r.original(s.start)..r.original(s.end)),
                message,
                warning: true,
            }
        }));
    }
    c.collect_source_warnings(root);
    if c.errors.is_empty()
        && newer.wrong.is_empty()
        && let Ok(gaps) = c.grid_gap_warnings(root, &tree)
    {
        c.warnings.extend(gaps);
    }
    let all = c.warnings.iter().map(|w| ast::Error {
        range: w.range.clone(),
        message: NEW_WORDS
            .iter()
            .fold(w.message.clone(), |m, (old, new)| m.replace(old, new)),
    });
    said.extend(all);
    for w in said.iter().take(MAX_PROBLEMS) {
        add(&w.range, &w.message, true);
    }
    let mut errors: Vec<ast::Error> = std::mem::take(&mut c.errors);
    errors.extend(newer.wrong.iter().cloned());
    if errors.is_empty() {
        match compiler::extract_config_checked(&c, root) {
            Err(e) => errors.extend(e),
            Ok(config) => {
                let engine = config.and_then(|c| c.layout_engine);
                let missing = newer.engine_missing(engine.as_deref());
                errors.extend(missing.map(|message| ast::Error {
                    range: ast::Range::default(),
                    message,
                }));
            }
        }
    }
    let boards = compiler::board_targets(&c, root);
    if errors.is_empty() {
        for id in std::iter::once(root).chain(boards.into_iter().map(|b| b.1)) {
            if over().is_some() {
                break;
            }
            match compiler::lower_graph(&c, id) {
                Ok(_) => {}
                Err(GraphCompileError::InvalidAttributes(e)) => errors.extend(e),
                Err(e) => errors.push(ast::Error {
                    range: ast::Range::default(),
                    message: e.to_string(),
                }),
            }
        }
    }
    for e in errors.iter().take(MAX_PROBLEMS) {
        add(&e.range, &e.message, false);
    }
    late.truncate(MAX_PROBLEMS);
    out.extend(late);
    let mut seen = HashSet::new();
    out.retain(|p| seen.insert((p.span.clone(), p.message.clone())));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> Vec<(String, String, bool)> {
        let open: Opener = Arc::new(|p: &str| match p {
            "lib.d2" => Ok(b"lib: { layout: grid; q; r }\n".to_vec()),
            "bad.d2" => Ok(b"x.width: fit 2 1\n".to_vec()),
            "lines.d2" => {
                Ok(b"[a; b] -> c: {\n  style.stroke: red\n}\nx: {shape: nope}\n".to_vec())
            }
            "part.d2" => {
                Ok(b"a: {*: {!&shape: circle; style.fill: red}; b.class: round}\n".to_vec())
            }
            "round.d2" => Ok(b"round.shape: circle\n".to_vec()),
            "ports.d2" => Ok(b"y: 1\nx.shape: port\n".to_vec()),
            _ => Err(format!("cannot open {p}")),
        });
        check(text, open)
            .into_iter()
            .map(|p| (text[p.span.clone()].to_string(), p.message, p.warning))
            .collect()
    }

    #[test]
    fn a_right_diagram_has_no_problems() {
        for t in [
            "",
            "a -> b",
            "...@lib\nlib -> c",
            "layout: grid\na; b",
            "layers: { x: { a } }",
        ] {
            assert_eq!(run(t), [], "{t}");
        }
    }

    #[test]
    fn errors_sit_at_their_place_in_the_text_the_user_wrote() {
        let p = run("[a; b] -> c\nx: { shape: nope }");
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(p[0].0.contains("nope") && !p[0].2, "{p:?}");
        assert!(p[0].1.starts_with("unknown shape"), "{p:?}");
        let p = run("ä -> b: {\n  style.opacity: 7\n}");
        assert!(p[0].0.contains('7') || p[0].0.contains("opacity"), "{p:?}");
        assert!(!run("a: {")[0].2);
        assert!(
            run("layers: { l: { a.shape: nope } }")[0]
                .0
                .contains("nope")
        );
    }

    #[test]
    fn what_the_built_in_version_lacks_is_an_error_or_a_warning() {
        let p = run("a.shape: icon");
        assert!(p[0].0.contains("icon") && !p[0].2, "{p:?}");
        assert!(run("b.a: {shape: port; direction: down}").is_empty());
        let p = run("classes: {c: {shape: port; shape.icon: star}}");
        assert!(p[0].0 == "icon" && !p[0].2, "{p:?}");
        for t in [
            "a: hi {label.near: top-left}",
            "a -> b: hi {label.near: top-left; height: 30}",
            "b.a: {shape: port}\nc -> b.a\n(c -> b.a)[0] -> d",
            "a.style.stroke-width: 1.5",
            "a.style.fill-pattern: dots { color: red }",
        ] {
            assert_eq!(run(t), [], "{t}");
        }
        assert!(!run("a.style.stroke-width: 15.5")[0].2);
    }

    #[test]
    fn old_words_and_useless_values_are_warnings_as_in_the_original() {
        let old = |what: &str, new: &str| {
            format!(
                "shape \"{what}\" is deprecated and will be removed in D2 1.0. Use \"{new}\" instead."
            )
        };
        let thick = "D2 ignores width on a connection. Set style.stroke-width to a value from 0 to 15 to change line thickness.";
        let none = "The source end has no arrowhead to draw shape \"cross\". Add an arrow at this end or style a marked end.";
        let legacy = "shape \"sequence_diagram\" uses the legacy sequence rules and will be removed in D2 1.0. To migrate, use \"layout: sequence\" and mark message groups with \"shape: edge-group\".";
        let gap = "grid-gap has no effect here. Set grid-columns, grid-rows or grid-map on this container, or remove grid-gap.";
        for (src, want) in [
            ("a.shape: stored_data", vec![old("stored_data", "stored-data")]),
            ("a: {shape: hierarchy; b}", vec![old("hierarchy", "layout: hierarchical")]),
            ("a: {shape: sequence-diagram; b -> c}", vec![old("sequence-diagram", "layout: sequence")]),
            ("a: {shape: sequence_diagram; b -> c}", vec![legacy.into()]),
            ("a: {layout: sequence; b -> c}", vec![]),
            ("a: {layout: hierarchical; b}", vec![]),
            ("a: {grid-gap: 4; b}", vec![gap.into()]),
            ("a: {grid-gap: 4; layout: grid; b}", vec![]),
            ("a -> b: {width: 40}", vec![thick.into()]),
            ("classes: {k: {width: 40}}\na -> b: {class: k}", vec![]),
            ("layout: sequence\na -> b: {target-arrowhead.shape: cross; width: 200}", vec![]),
            ("a -> b: {source-arrowhead.shape: cross}", vec![none.into()]),
            ("a <- b: {source-arrowhead.shape: cross}", vec![]),
            (
                "vars.d2-config.theme-id: 4\na",
                vec!["config key \"theme-id\" is deprecated and will be removed in D2 1.0. Use \"theme\" instead.".into()],
            ),
        ] {
            let p = run(src);
            assert!(p.iter().all(|p| p.2), "{src}: {p:?}");
            let said: Vec<&String> = p.iter().map(|p| &p.1).collect();
            assert_eq!(said, want.iter().collect::<Vec<_>>(), "{src}");
        }
    }

    #[test]
    fn marks_have_an_upper_limit() {
        let filters = "*: {!&shape: circle; style.fill: red}\n".repeat(3 * MAX_PROBLEMS);
        let open: Opener = Arc::new(|_| Ok(b"round.shape: circle\n".to_vec()));
        let found = check(&format!("{filters}classes: @classes\na.class: round"), open);
        assert_eq!(found.len(), MAX_PROBLEMS);
    }

    #[test]
    fn imports_are_read_through_the_caller_with_the_same_syntax() {
        assert!(run("...@gone")[0].1.contains("gone"));
        let p = run("...@bad");
        assert!(p[0].1.contains("width \"fit 2 1\""), "{p:?}");
        let p = run("...@ports");
        assert!(p[0].1.contains("ports.d2:2:1: a port must"), "{p:?}");
        let p = run("classes: @round\nx: @part.a");
        assert_eq!(p[0].0, "@part.a", "{p:?}");
        let p = run("...@lines");
        assert!(p[0].1.contains("lines.d2:4:"), "{p:?}");
    }

    #[test]
    fn an_error_text_names_the_line_the_user_sees() {
        let src = "[a; b] -> c: {\n  style.opacity: 1\n}\nx: { shape: nope }";
        let r = prepare(src).unwrap();
        let (line, _) = place(&r.text, r.text.find("nope").unwrap());
        assert_eq!(line, 7);
        assert_eq!(r.located(src, "7:13: unknown"), "4:13: unknown");
        assert_eq!(r.located(src, "no place"), "no place");
        assert_eq!(r.original_place(src, 6, &(12..16)), (3, 12..16));
        assert!(
            prepare("a\nlayout")
                .unwrap_err()
                .starts_with("2:1: layout is reserved")
        );
    }
}
