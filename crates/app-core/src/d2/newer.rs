use super::arrange::{self, Arrange, Shape};
use super::ends::{self, Ends, MARK, MARKS, PORT, SIDE, SIDES};
use super::filters::{Filters, refs};
use super::layouts::{self, Layouts};
use super::rank;
use crate::i18n::{fill, tr};
use d2_rs_core::ast::{Error, Range, ScalarBox, raw_string_box};
use d2_rs_core::ir::{Array, Field, Map, Node, NodeId};
use d2_rs_language::compiler::{self, Compiler};
use std::collections::{HashMap, HashSet};

const MAX_WIDTH: f64 = 15.0;
pub const COLOUR: &str = "style.fill-pattern-color";
pub const NUMBERED: &str = "shape.numbered";
pub const AFTER: &str = "vertical-gap";
pub const FIT: &str = "fit";
pub const SHOWN: &str = "shape.shown";
pub(super) const NUMBERS: [&str; 4] = ["paired", "filled", "tinted", "inline"];

#[derive(Default)]
pub struct Newer {
    told: HashMap<(NodeId, String), String>,
    pub(super) layouts: Layouts,
    pub arranged: Vec<Arrange>,
    pub ends: Ends,
    pub needs_tala: Option<&'static str>,
    fits: Vec<(NodeId, NodeId, String, Range)>,
    pub(super) sequences: HashSet<NodeId>,
    pub wrong: Vec<Error>,
    pub idle: Vec<Error>,
}

pub fn range(c: &Compiler, node: NodeId) -> Option<Range> {
    match c.arena.node(node) {
        Node::Edge(e) => e.references.iter().flatten().find_map(|r| {
            let r = r.read();
            let c = r.context.as_ref()?.read();
            Some(c.edge.as_ref()?.read().range.clone())
        }),
        Node::Field(f) => f.references.iter().flatten().find_map(|r| {
            let r = r.read();
            let c = r.context.as_ref()?.read();
            Some(c.key.as_ref()?.read().range.clone())
        }),
        _ => None,
    }
}

pub(super) fn complain(c: &Compiler, node: NodeId, why: &str) -> Error {
    let range = range(c, node).unwrap_or_default();
    Error {
        message: format!("{range}: {why}"),
        range,
    }
}

pub fn scalar(c: &Compiler, id: NodeId) -> Option<String> {
    match c.arena.node(c.arena.primary(id)?) {
        Node::Scalar(s) => Some(s.value.scalar_string()),
        _ => None,
    }
}

pub(super) fn plain(c: &Compiler, map: NodeId, path: &str) -> Option<String> {
    let path: Vec<&str> = path.split('.').collect();
    scalar(c, c.arena.get_field_unquoted(map, &path)?)
}

pub(super) fn remove(c: &mut Compiler, field: NodeId) {
    let Some(map) = c.arena.parent_map(field) else {
        return;
    };
    let Node::Map(m) = c.arena.node(map) else {
        return;
    };
    if let Some(i) = m.fields.iter().flatten().position(|f| *f == field) {
        c.arena.remove_field(map, i);
    }
    let bare = matches!(c.arena.node(map), Node::Map(m)
        if m.fields.iter().flatten().next().is_none() && m.edges.iter().flatten().next().is_none());
    let above = c.arena.parent(map).filter(|_| bare);
    if let Some(f) = above
        && let Node::Field(style) = c.arena.node(f)
        && style.primary.is_none()
        && style.name.unquoted_string.is_some()
        && style.name.scalar_string().eq_ignore_ascii_case("style")
    {
        remove(c, f);
    }
}

fn set(c: &mut Compiler, field: NodeId, text: &str) {
    let Some(p) = c.arena.primary(field) else {
        return;
    };
    let new = raw_string_box(text, false);
    if let Node::Scalar(s) = c.arena.node_mut(p) {
        s.value = ScalarBox {
            unquoted_string: new.unquoted_string,
            double_quoted_string: new.double_quoted_string,
            ..Default::default()
        };
    }
}

impl Newer {
    pub(super) fn tell(&mut self, map: NodeId, path: &str, text: String) {
        self.told.insert((map, path.to_owned()), text);
    }

    pub(super) fn left_out(&mut self, c: &Compiler, node: NodeId, what: &str) {
        let why = tr("{what}: the built-in D2 has no such setting, left out");
        self.idle
            .push(complain(c, node, &fill(why, &[("what", what)])));
    }

    fn own(&self, c: &Compiler, map: NodeId, path: &str) -> Option<String> {
        self.told
            .get(&(map, path.to_owned()))
            .cloned()
            .or_else(|| plain(c, map, path))
    }

    pub fn is_sequence(&self, c: &Compiler, node: NodeId) -> bool {
        c.arena
            .map(node)
            .is_some_and(|m| self.sequences.contains(&m))
    }

    fn arrange(&self, c: &Compiler, map: NodeId) -> Option<&Arrange> {
        let gap: usize = plain(c, map, "grid-gap")?.parse().ok()?;
        self.arranged.get(gap.checked_sub(arrange::MARK)?)
    }

    pub fn engine_missing(&self, engine: Option<&str>) -> Option<String> {
        let (kind, engine) = (self.needs_tala?, engine?);
        (!engine.eq_ignore_ascii_case("tala")).then(|| {
            format!(
                "layout: {kind} requires TALA, but \"{engine}\" was selected. Remove the engine setting or use tala"
            )
        })
    }

    pub(super) fn is_port(&self, c: &Compiler, board: NodeId, id: NodeId) -> bool {
        let shape = self.text(c, board, id, "shape");
        shape.is_some_and(|s| s.eq_ignore_ascii_case(PORT))
    }

    pub fn text(&self, c: &Compiler, board: NodeId, node: NodeId, path: &str) -> Option<String> {
        let map = c.arena.map(node)?;
        self.own(c, map, path).or_else(|| {
            classes(c, board, map)
                .into_iter()
                .rev()
                .find_map(|m| self.own(c, m, path))
        })
    }
}

pub(super) fn classes(c: &Compiler, board: NodeId, map: NodeId) -> Vec<NodeId> {
    let Some(field) = c.arena.get_field_unquoted(map, &["class"]) else {
        return Vec::new();
    };
    let names: Vec<String> = match (scalar(c, field), c.arena.node(field)) {
        (Some(one), _) => vec![one],
        (None, Node::Field(f)) => match f.composite.map(|a| c.arena.node(a)) {
            Some(Node::Array(Array { values })) => values
                .iter()
                .flatten()
                .filter_map(|v| scalar(c, *v))
                .collect(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    classes_named(c, board, names)
}

pub(super) fn classes_named(c: &Compiler, board: NodeId, names: Vec<String>) -> Vec<NodeId> {
    let all = c.arena.map(board);
    let all = all.and_then(|m| c.arena.get_field_unquoted(m, &["classes"]));
    let Some(all) = all.and_then(|f| c.arena.map(f)) else {
        return Vec::new();
    };
    names
        .into_iter()
        .filter_map(|n| c.arena.get_field(all, &[raw_string_box(n, true)]))
        .filter_map(|f| c.arena.map(f))
        .collect()
}

fn made_from(c: &Compiler, board: NodeId) -> Option<NodeId> {
    let kind = c.arena.board_kind(board);
    let group = c.arena.parent_map(board)?;
    if kind == "step"
        && let Node::Map(m) = c.arena.node(group)
    {
        let maps: Vec<_> = m.fields.iter().flatten().map(|f| c.arena.map(*f)).collect();
        let own = maps.iter().position(|m| *m == Some(board))?;
        if let Some(before) = maps[..own].iter().rev().find_map(|m| *m) {
            return Some(before);
        }
    }
    matches!(kind, "step" | "scenario").then(|| c.arena.parent_map(group))?
}

fn boards(c: &Compiler, root: NodeId) -> (Vec<NodeId>, Vec<(NodeId, NodeId)>) {
    let mut out = vec![root];
    for (_, id) in compiler::board_targets(c, root) {
        if id != root {
            out.push(id);
        }
    }
    let frames = out.iter().filter_map(|b| Some((c.step_tween(*b)?, *b)));
    let frames = frames.flat_map(|(t, b)| t.frames.iter().map(move |f| (*f, b)));
    let frames = frames.collect();
    (out, frames)
}

pub fn settle(c: &mut Compiler, root: NodeId, stop: &dyn Fn() -> bool) -> Newer {
    let mut out = Newer::default();
    let (all, frames) = boards(c, root);
    let mut filters = Filters::default();
    for &b in &all {
        if let Some(base) = made_from(c, b) {
            filters.made_from(b, base, false);
        }
    }
    for &(f, b) in &frames {
        filters.made_from(f, b, true);
    }
    let frames: Vec<NodeId> = frames.into_iter().map(|f| f.0).collect();
    let every = [&all[..], &frames].concat();
    let mut seen = HashSet::new();
    let mut objects = Vec::new();
    for (i, &board) in every.iter().enumerate() {
        let mut todo = vec![board];
        while let Some(id) = todo.pop() {
            if stop() {
                return out;
            }
            let new = c.arena.map(id).is_none_or(|m| seen.insert(m));
            if new {
                if !rank::settle(c, &mut filters, (board, i >= all.len()), id) {
                    continue;
                }
                inside(c, id, &mut todo);
            }
            objects.push((board, id, new));
        }
    }
    for &(board, id, new) in &objects {
        if stop() {
            return out;
        }
        if new {
            object(c, &mut out, board, id);
        }
        if matches!(c.arena.node(id), Node::Field(_)) {
            let port = out.is_port(c, board, id);
            out.ends.note(c, id, port);
        }
    }
    for (board, id, _) in objects.into_iter().filter(|o| o.2) {
        if stop() {
            return out;
        }
        if of_a_class(c, id) {
            layouts::no_map_in_a_class(c, &mut out, id);
        } else {
            layouts::settle(c, &mut out, board, id);
        }
    }
    for (board, map, side, range) in std::mem::take(&mut out.fits) {
        let field = c.arena.parent(map).filter(|f| !of_a_class(c, *f));
        let Some(above) = field.and_then(|f| c.arena.parent_map(f)) else {
            continue;
        };
        let ring = |a: &Arrange| matches!(a.shape, Shape::Cycle { .. });
        if !layouts::is_grid(c, board, above) || out.arrange(c, above).is_some_and(ring) {
            let message = format!("{range}: {side}: fit can only be used on a grid cell");
            out.wrong.push(Error { range, message });
        }
    }
    ends::settle(c, &mut out, root, &every, stop);
    out
}

fn inside(c: &Compiler, id: NodeId, todo: &mut Vec<NodeId>) {
    let object = |f: &&NodeId| match c.arena.node(**f) {
        Node::Field(f) => !rank::reserved(f) || rank::word(f) == "classes",
        _ => true,
    };
    let map = c.arena.map(id).map(|m| c.arena.node(m));
    if let Some(Node::Map(Map { fields, edges, .. })) = map {
        let all = fields.iter().flatten().chain(edges.iter().flatten());
        todo.extend(all.filter(object));
    }
}

pub(super) fn of_a_class(c: &Compiler, id: NodeId) -> bool {
    let above = c.arena.parent_field(id);
    above.is_some_and(|p| matches!(c.arena.node(p), Node::Field(f) if rank::word(f) == "classes"))
}

fn object(c: &mut Compiler, out: &mut Newer, board: NodeId, id: NodeId) {
    let Some(map) = c.arena.map(id) else { return };
    let edge = matches!(c.arena.node(id), Node::Edge(_));
    if edge
        && let Some(f) = c.arena.get_field_unquoted(map, &[AFTER])
        && let Some(t) = scalar(c, f)
        && t.trim().parse::<i64>().is_ok_and(|n| n < 0)
    {
        set(c, f, "0");
        out.tell(map, AFTER, t);
    }
    if !edge {
        out.layouts.take(c, map);
        if let Some(f) = c.arena.get_field_unquoted(map, &["shape", "orthogonal"]) {
            if scalar(c, f).is_some_and(|t| t == "false") {
                out.left_out(c, f, "shape.orthogonal");
            }
            remove(c, f);
            bare_shape(c, map);
        }
    }
    port(c, out, board, id, map);
    styles(c, out, (board, map), "");
    for end in ["source-arrowhead", "target-arrowhead"] {
        styles(c, out, (board, map), end);
    }
}

pub(super) fn bare_shape(c: &mut Compiler, map: NodeId) {
    let Some(f) = c.arena.get_field_unquoted(map, &["shape"]) else {
        return;
    };
    let inner = c.arena.map(f).map(|m| c.arena.node(m));
    if matches!(inner, Some(Node::Map(m)) if m.fields.iter().flatten().next().is_none()) {
        match c.arena.primary(f) {
            Some(_) => c.arena.set_composite(f, None),
            None => remove(c, f),
        }
    }
}

fn port(c: &mut Compiler, out: &mut Newer, board: NodeId, id: NodeId, map: NodeId) {
    let field = |c: &Compiler, p: &str| {
        let p: Vec<&str> = p.split('.').collect();
        c.arena.get_field_unquoted(map, &p)
    };
    let said =
        field(c, "shape").filter(|f| scalar(c, *f).is_some_and(|t| t.eq_ignore_ascii_case(PORT)));
    if let Some(f) = said {
        set(c, f, "rectangle");
        out.tell(map, "shape", PORT.into());
    }
    let own = of_a_class(c, id) || out.is_port(c, board, id);
    for (path, known, why) in [
        (
            SIDE,
            &SIDES[..],
            "port shape.side must be auto, left, right, top or bottom",
        ),
        (MARK, &MARKS, "port shape.icon must be square, tab or none"),
    ] {
        if let Some(f) = field(c, path).filter(|_| own)
            && let Some(t) = scalar(c, f)
        {
            if !known.contains(&t.to_ascii_lowercase().as_str())
                && (said.is_some() || !of_a_class(c, id))
            {
                let last = refs(c, f).into_iter().rev().find_map(|r| r.segment());
                let range = last.unwrap_or_default();
                let message = format!("{range}: {why}");
                out.wrong.push(Error { range, message });
            }
            out.tell(map, path, t);
            remove(c, f);
        }
    }
    if own {
        bare_shape(c, map);
    }
}

fn styles(c: &mut Compiler, out: &mut Newer, (board, map): (NodeId, NodeId), part: &str) {
    let path = |p: &str| match part {
        "" => p.to_owned(),
        part => format!("{part}.{p}"),
    };
    let find = |c: &Compiler, p: &str| {
        let p = path(p);
        let p: Vec<&str> = p.split('.').collect();
        c.arena.get_field_unquoted(map, &p)
    };
    if let Some(f) = find(c, "style.stroke-width")
        && let Some(t) = scalar(c, f)
        && let Ok(w) = t.parse::<f64>()
        && t.contains('.')
        && (0.0..=MAX_WIDTH).contains(&w)
    {
        set(c, f, &format!("{}", w.ceil()));
        out.tell(map, &path("style.stroke-width"), t);
    }
    if let Some(f) = find(c, NUMBERED)
        && let Some(t) = scalar(c, f)
    {
        let kind = find(c, "shape").and_then(|f| scalar(c, f));
        if kind.is_some_and(|k| k.eq_ignore_ascii_case("edge-group")) {
            if matches!(t.as_str(), "true" | "false") {
                remove(c, f);
                out.tell(map, NUMBERED, t);
            }
        } else if NUMBERS.contains(&t.as_str()) {
            set(c, f, "true");
            out.tell(map, NUMBERED, t);
        }
    }
    for side in ["width", "height"] {
        if let Some(f) = find(c, side).filter(|_| part.is_empty())
            && scalar(c, f).is_some_and(|t| t == FIT)
        {
            if refs(c, f).iter().any(|r| !r.glob) {
                let range = range(c, f).unwrap_or_default();
                out.fits.push((board, map, side.to_owned(), range));
            }
            remove(c, f);
            out.tell(map, side, FIT.into());
        }
    }
    for p in ["style.fill-pattern.color", COLOUR] {
        if let Some(f) = find(c, p) {
            if let Some(t) = scalar(c, f) {
                out.tell(map, &path(COLOUR), t);
            }
            remove(c, f);
        }
    }
}

pub fn about(c: &Compiler, root: NodeId) -> [Option<String>; 2] {
    let map = c.arena.map(root);
    ["title", "description"].map(|name| {
        let text = plain(c, map?, &format!("vars.d2-config.data.{name}"))?;
        Some(text.trim().to_owned()).filter(|t| !t.is_empty())
    })
}

pub fn plain_name(c: &Compiler, field: NodeId) -> Option<String> {
    match c.arena.node(field) {
        Node::Field(f) if f.name.unquoted_string.is_some() => Some(rank::word(f)),
        _ => None,
    }
}

pub fn field(c: &Compiler, node: NodeId, path: &str) -> Option<NodeId> {
    let path: Vec<&str> = path.split('.').collect();
    c.arena.get_field_unquoted(c.arena.map(node)?, &path)
}

pub fn only_in_connections(c: &Compiler, field: NodeId) -> bool {
    let Node::Field(f) = c.arena.node(field) else {
        return false;
    };
    let own = f.references.iter().flatten();
    own.filter(|r| !r.read().due_to_glob)
        .all(|r| match &r.read().context {
            Some(at) => at.read().edge.is_some(),
            None => false,
        })
}

pub fn names(c: &Compiler, field: NodeId) -> Option<(String, String)> {
    let Node::Field(Field { name, .. }) = c.arena.node(field) else {
        return None;
    };
    let key = d2_rs_language::format::format_key_path(std::slice::from_ref(name));
    let key = String::from_utf8_lossy(&key).into_owned();
    Some((key, name.scalar_string()))
}

pub fn shapes(c: &Compiler, board: NodeId) -> HashMap<String, NodeId> {
    let mut out = HashMap::new();
    let mut todo: Vec<(NodeId, String)> = c
        .arena
        .map(board)
        .map(|m| (m, String::new()))
        .into_iter()
        .collect();
    while let Some((map, prefix)) = todo.pop() {
        let Node::Map(m) = c.arena.node(map) else {
            continue;
        };
        for &id in m.fields.iter().flatten() {
            let Node::Field(Field { name, .. }) = c.arena.node(id) else {
                continue;
            };
            let Some((text, _)) = names(c, id) else {
                continue;
            };
            if name.unquoted_string.is_some()
                && d2_rs_core::ast::keywords::is_reserved_keyword(&text)
            {
                continue;
            }
            let path = match prefix.as_str() {
                "" => text,
                p => format!("{p}.{text}"),
            };
            if let Some(m) = c.arena.map(id) {
                todo.push((m, path.clone()));
            }
            out.insert(path, id);
        }
    }
    out
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::d2::{Imports, prepare};
    use d2_rs_core::ast::Shared;
    use d2_rs_language::compiler::{CompileLimits, CompileOptions, imports};

    pub(in crate::d2) struct Settled {
        pub c: Compiler,
        pub root: NodeId,
        pub newer: Newer,
    }

    fn file(path: &str) -> Result<Vec<u8>, String> {
        let text = match path {
            "palette.d2" => "style.fill: blue\n",
            "nulls.d2" => "style.fill: null\n",
            "named.d2" => "a: Label of a\n",
            "lib.d2" => "a.style.fill: blue\n",
            "globs.d2" => "*.style.fill: green\n",
            "grid.d2" => "layout: grid {rows: 1; padding: 3}\na; b\n",
            "ring.d2" => "layout: cycle\na -> b -> c -> d -> a\n",
            _ => return Err(format!("no {path}")),
        };
        Ok(text.as_bytes().to_vec())
    }

    pub(in crate::d2) fn settled(src: &str) -> Settled {
        let text = prepare(src).unwrap().text.into_owned();
        let p = d2_rs_language::parse("", text.as_bytes(), None);
        assert!(p.error.is_none(), "{text}: {:?}", p.error);
        let options = CompileOptions {
            import_opener: Some(Imports::default().opener(file, |_, _| Ok(()))),
            ..Default::default()
        };
        let (mut c, root) = compiler::compile_ir_with_import_resolver(
            Shared::new(p.map),
            options,
            CompileLimits::default(),
            None,
            Some(Box::new(imports::native_import_path)),
        )
        .unwrap();
        assert!(c.errors.is_empty(), "{text}: {:?}", c.errors);
        let newer = settle(&mut c, root, &|| false);
        if newer.wrong.is_empty() {
            for (_, board) in compiler::board_targets(&c, root) {
                if let Err(e) = compiler::lower_graph(&c, board) {
                    panic!("{text}: {e}");
                }
            }
        }
        Settled { c, root, newer }
    }

    fn told(src: &str, shape: &str, path: &str) -> Option<String> {
        let Settled { c, root, newer } = settled(src);
        newer.text(&c, root, shapes(&c, root)[shape], path)
    }

    #[test]
    fn decimal_widths_are_kept_beside_a_whole_number() {
        let w = "style.stroke-width";
        assert_eq!(told("a.style.stroke-width: 1.5", "a", w).unwrap(), "1.5");
        let classes = "classes: { x.style.stroke-width: 1.5; z.style.stroke-width: 3 }\n";
        for (rest, want) in [
            ("a.class: x", "1.5"),
            ("a.class: [z; x]", "1.5"),
            ("a.class: [x; z]", "3"),
            ("a: {class: x; style.stroke-width: 4}", "4"),
            ("*.style.stroke-width: 0.25\na", "0.25"),
            ("vars: {w: 2.5}\na.style.stroke-width: ${w}", "2.5"),
            ("a.b.c\na.style.stroke-width: 2.0", "2.0"),
        ] {
            let got = told(&format!("{classes}{rest}"), "a", w);
            assert_eq!(got.as_deref(), Some(want), "{rest}");
        }
        assert_eq!(told("a", "a", w), None);
    }

    #[test]
    fn a_fitted_side_and_a_number_style_are_kept_beside_the_library() {
        assert_eq!(
            told("x: {grid-rows: 1; a.width: fit}", "x.a", "width").unwrap(),
            "fit"
        );
        let src = "classes.f.height: fit\nx: {grid-rows: 1; a.class: f}";
        assert_eq!(told(src, "x.a", "height").unwrap(), "fit");
        let src = "x: {shape: sequence-diagram {numbered: tinted}; a -> b}";
        assert_eq!(told(src, "x", NUMBERED).unwrap(), "tinted");
        let src = "shape: sequence-diagram\na; b\ng: {shape: edge-group {branched: true; numbered: true}; p: {a -> b}}";
        assert_eq!(told(src, "g", NUMBERED).unwrap(), "true");
    }

    #[test]
    fn a_message_may_start_before_the_last_one_arrives() {
        let src = "shape: sequence-diagram\na -> b: {height: 40; vertical-gap: -30}\nb -> a";
        let Settled {
            c, root, newer: n, ..
        } = settled(src);
        let (edge, _) = compiler::graph_edge_origins(&c, root)[0];
        let get = |p: &str| n.text(&c, root, edge, p);
        assert_eq!(get(AFTER).as_deref(), Some("-30"));
        assert_eq!(get("height").as_deref(), Some("40"));
    }

    #[test]
    fn quoted_names_are_found_under_the_name_the_library_uses() {
        let src = "a.\"create\".style.stroke-width: 1.5\n\"b c\".create\n'x.y'.z";
        let Settled { c, root, .. } = settled(src);
        let all = shapes(&c, root);
        let g = compiler::lower_graph(&c, root).unwrap();
        let plain = |p: &str| plain_name(&c, all[p]);
        for (_, n) in g.nodes() {
            assert!(
                all.contains_key(&n.external_id),
                "{}: {:?}",
                n.external_id,
                all.keys()
            );
        }
        assert_eq!(plain("a.create"), None);
        assert_eq!(plain("b c.create").as_deref(), Some("create"));
    }

    #[test]
    fn a_pattern_colour_is_taken_out() {
        for src in [
            "a.style.fill-pattern: dots { color: red }",
            "a.style: { fill-pattern: dots; fill-pattern-color: red }",
        ] {
            let got = told(src, "a", COLOUR);
            assert_eq!(got.as_deref(), Some("red"), "{src}");
        }
    }
}
