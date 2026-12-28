use super::filters::{Filters, Ref, endpoint, refs};
use super::globs::APART;
use super::layouts::LAYOUT;
use super::newer::{classes, plain, remove, scalar};
use super::tree::Span;
use d2_rs_core::ast::{self, Child, Node as _, ScalarBox, Shared, SharedSlice, raw_string_box};
use d2_rs_core::ir::{Array, Field, FieldOrder, Node, NodeId, Scalar};
use d2_rs_language::compiler::Compiler;
use std::collections::HashSet;

pub(super) const NULL: &str = "d2-null-\u{2063}";

enum Win {
    Stays,
    Default,
    Direct(Child, FieldOrder),
}

pub(super) struct Given {
    pub glob: bool,
    pub value: Child,
    pub order: FieldOrder,
    from: Ref,
}

pub(super) fn carried(key: &ast::Key) -> Option<Child> {
    let value = match key.value.unbox() {
        None | Some(Child::Map(_) | Child::Import(_) | Child::Substitution(_)) => {
            key.primary.unbox()
        }
        value => value,
    };
    value.filter(|v| !matches!(v, Child::Suspension(_)))
}

fn created_by_a_dotted_glob(r: &Ref) -> bool {
    let starred = |s: &Child| matches!(s, Child::Unquoted(s) if s.read().pattern.is_some());
    r.place()
        .is_some_and(|(path, at)| !starred(&path[at]) && path[..at].iter().any(starred))
}

pub(super) fn history(c: &Compiler, id: NodeId) -> Vec<Given> {
    let given = |r: Ref| {
        let (value, order) = {
            let context = r.context.read();
            (
                carried(&context.key.as_ref()?.read())?,
                context.order.clone(),
            )
        };
        Some(Given {
            glob: r.glob,
            value,
            order,
            from: r,
        })
    };
    let all = refs(c, id).into_iter().filter(Ref::ends_its_key);
    all.filter_map(given).collect()
}

pub(super) fn value_names(c: &Compiler, at: NodeId, value: &Child) -> Vec<String> {
    let text = |v: &Child| Some(resolved(c, at, v)?.scalar_string());
    match value {
        Child::Array(a) => {
            let items = a.read().nodes.clone();
            let items = items.iter().flat_map(SharedSlice::iter);
            items.filter_map(|n| text(&n.read().unbox()?)).collect()
        }
        one => text(one).into_iter().collect(),
    }
}

fn winner(all: &[Given], frame: bool) -> Win {
    let Some(last) = all.iter().rposition(|g| !g.glob) else {
        return if all.is_empty() {
            Win::Stays
        } else {
            Win::Default
        };
    };
    let covered = last + 1 < all.len();
    let glides = frame && matches!(winner(&all[..last], false), Win::Direct(..));
    if covered || glides {
        Win::Direct(all[last].value.clone(), all[last].order.clone())
    } else {
        Win::Stays
    }
}

fn variable(c: &Compiler, at: NodeId, path: &ast::Substitution) -> Option<ScalarBox> {
    let names: Vec<ast::StringBox> = path
        .path
        .iter()
        .flat_map(SharedSlice::iter)
        .filter_map(|s| Some(s.read().as_ref()?.read().clone()))
        .collect();
    let mut map = c.arena.parent_map(at);
    while let Some(m) = map {
        let vars = c.arena.get_field_unquoted(m, &["vars"]);
        let found = vars
            .and_then(|v| c.arena.get_field(c.arena.map(v)?, &names))
            .and_then(|f| match c.arena.node(c.arena.primary(f)?) {
                Node::Scalar(s) => Some(s.value.clone()),
                _ => None,
            });
        if found.is_some() {
            return found;
        }
        map = c.arena.parent_map(m);
    }
    None
}

pub(super) fn resolved(c: &Compiler, at: NodeId, value: &Child) -> Option<ScalarBox> {
    let parts = match value {
        Child::Unquoted(s) => s.read().value.clone(),
        Child::DoubleQuoted(s) => s.read().value.clone(),
        _ => None,
    };
    let parts: Vec<Shared<ast::InterpolationBox>> =
        parts.iter().flat_map(SharedSlice::iter).collect();
    if parts.iter().all(|p| p.read().substitution.is_none()) {
        return Some(ScalarBox::from_child(Some(value.clone())));
    }
    let whole = parts.len() == 1 && matches!(value, Child::Unquoted(_));
    let mut text = String::new();
    for p in parts {
        let p = p.read();
        if let Some(t) = &p.string {
            text.push_str(&t.read().to_text());
        } else if let Some(s) = &p.substitution {
            let found = variable(c, at, &s.read())?;
            if whole {
                return Some(found);
            }
            text.push_str(&found.scalar_string());
        }
    }
    Some(ScalarBox::from_child(raw_string_box(text, false).unbox()))
}

fn put(c: &mut Compiler, field: NodeId, value: &Child, order: &FieldOrder) {
    let add = |c: &mut Compiler, parent: NodeId, value: &Child| {
        let value = resolved(c, field, value)?;
        let node = Scalar {
            value,
            order: order.clone(),
            ..Default::default()
        };
        Some(c.arena.insert(Some(parent), Node::Scalar(node)))
    };
    if let Child::Array(a) = value {
        let list = c.arena.insert(Some(field), Node::Array(Array::default()));
        let items = a.read().nodes.clone();
        let items: Vec<Child> = items
            .iter()
            .flat_map(SharedSlice::iter)
            .filter_map(|n| n.read().unbox())
            .collect();
        let ids: Vec<NodeId> = items.iter().filter_map(|v| add(c, list, v)).collect();
        if let Node::Array(a) = c.arena.node_mut(list) {
            a.values = Some(ids);
        }
        c.arena.set_composite(field, Some(list));
        if let Node::Field(f) = c.arena.node_mut(field) {
            f.primary = None;
        }
        return;
    }
    let Some(new) = add(c, field, value) else {
        return;
    };
    let array = match c.arena.node(field) {
        Node::Field(f) => f
            .composite
            .is_some_and(|x| matches!(c.arena.node(x), Node::Array(_))),
        _ => false,
    };
    if array {
        c.arena.set_composite(field, None);
    }
    match c.arena.node_mut(field) {
        Node::Field(f) => f.primary = Some(new),
        Node::Edge(e) => e.primary = Some(new),
        _ => {}
    }
}

fn clear(c: &mut Compiler, id: NodeId) {
    match c.arena.node_mut(id) {
        Node::Edge(e) => e.primary = None,
        Node::Field(f) if !reserved(f) => f.primary = None,
        _ => remove(c, id),
    }
}

fn settle_value(
    c: &mut Compiler,
    filters: &mut Filters,
    (board, frame): (NodeId, bool),
    id: NodeId,
) -> bool {
    let mut all = history(c, id);
    let given = all.len();
    all.retain(|g| filters.in_force(c, board, id, &g.from));
    if all.len() < given {
        let direct = all.iter().rfind(|g| !g.glob);
        let Some(last) = direct.or(all.last()) else {
            clear(c, id);
            return false;
        };
        put(c, id, &last.value, &last.order);
        return direct.is_none();
    }
    let mut win = winner(&all, frame);
    let named = matches!(c.arena.node(id), Node::Field(f) if !reserved(f));
    if named
        && matches!(win, Win::Stays)
        && let Some(p) = c.arena.primary(id)
        && let Node::Scalar(now) = c.arena.node(p)
        && let (Some(now), order) = (now.value.unbox(), now.order.clone())
    {
        let mut in_force = |v: &Child, o: &FieldOrder| filters.label_in_force(c, board, id, (v, o));
        win = match all.last() {
            Some(g) if g.value.range() == now.range() => Win::Stays,
            None if !in_force(&now, &order) => {
                clear(c, id);
                return false;
            }
            Some(g) => Win::Direct(g.value.clone(), g.order.clone()),
            None => Win::Default,
        };
    }
    match win {
        Win::Direct(value, order) => put(c, id, &value, &order),
        Win::Default => return true,
        Win::Stays => {}
    }
    false
}

pub(super) fn word(f: &Field) -> String {
    f.name.scalar_string().to_ascii_lowercase()
}

pub(super) fn reserved(f: &Field) -> bool {
    f.name.unquoted_string.is_some() && ast::keywords::is_reserved_keyword(&word(f))
}

pub(super) fn properties(c: &Compiler, map: NodeId, prefix: &str) -> Vec<(String, NodeId)> {
    let Node::Map(m) = c.arena.node(map) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for &id in m.fields.iter().flatten() {
        let Node::Field(f) = c.arena.node(id) else {
            continue;
        };
        let word = word(f);
        let shape = prefix.is_empty() && !reserved(f);
        if shape || APART.contains(&word.as_str()) {
            continue;
        }
        let path = match prefix {
            "" => word,
            p => format!("{p}.{word}"),
        };
        if let Some(inner) = c.arena.map(id) {
            out.extend(properties(c, inner, &path));
        }
        out.push((path, id));
    }
    out
}

fn has_value(c: &Compiler, field: NodeId) -> bool {
    match c.arena.node(field) {
        Node::Field(f) => {
            f.composite
                .is_some_and(|x| matches!(c.arena.node(x), Node::Array(_)))
                || scalar(c, field).is_some_and(|t| !t.ends_with(NULL))
        }
        _ => false,
    }
}

fn never_made(c: &Compiler, filters: &mut Filters, board: NodeId, id: NodeId) -> bool {
    let named = match c.arena.node(id) {
        Node::Field(f) => !reserved(f),
        _ => true,
    };
    let all = refs(c, id);
    let globbed = all.iter().all(|r| r.glob) && matches!(c.arena.node(id), Node::Edge(_));
    let mut ends = [true, false].into_iter().filter(|_| globbed);
    if ends.any(|from| endpoint(c, id, from).is_none_or(|f| never_made(c, filters, board, f))) {
        return true;
    }
    named
        && !all.is_empty()
        && all
            .iter()
            .all(|r| r.glob && (created_by_a_dotted_glob(r) || !filters.in_force(c, board, id, r)))
}

fn unmake(c: &mut Compiler, id: NodeId) {
    let Some(map) = c.arena.parent_map(id) else {
        return;
    };
    let edge = match c.arena.node(map) {
        Node::Map(m) => m.edges.iter().flatten().position(|e| *e == id),
        _ => None,
    };
    match edge {
        Some(i) => drop(c.arena.remove_edge(map, i)),
        None => remove(c, id),
    }
}

fn label_as_a_field(c: &mut Compiler, map: NodeId, id: NodeId) {
    let Some(p) = c.arena.primary(id) else { return };
    let Node::Scalar(label) = c.arena.node(p) else {
        return;
    };
    let label = Scalar {
        value: label.value.clone(),
        order: label.order.clone(),
        ..Default::default()
    };
    let field = Field {
        name: raw_string_box("label", true),
        ..Default::default()
    };
    let field = c.arena.insert(Some(map), Node::Field(field));
    c.arena.append_field(map, field);
    let label = c.arena.insert(Some(field), Node::Scalar(label));
    if let Node::Field(f) = c.arena.node_mut(field) {
        f.primary = Some(label);
    }
}

pub(super) fn settle(
    c: &mut Compiler,
    filters: &mut Filters,
    at: (NodeId, bool),
    id: NodeId,
) -> bool {
    let board = at.0;
    if never_made(c, filters, board, id) {
        unmake(c, id);
        return false;
    }
    let label_is_default = settle_value(c, filters, at, id);
    let Some(map) = c.arena.map(id) else {
        return true;
    };
    let mut defaults = Vec::new();
    for (path, field) in properties(c, map, "") {
        if settle_value(c, filters, at, field) {
            defaults.push((path, field));
        }
    }
    let labelled = !label_is_default && scalar(c, id).is_some();
    defaults.retain(|(path, field)| {
        let second = path == "label" && labelled;
        if second {
            remove(c, *field);
        }
        !second
    });
    let mut own_label = label_is_default;
    for class_map in classes(c, board, map) {
        for (path, theirs) in properties(c, class_map, "") {
            if path == "class" || !has_value(c, theirs) {
                continue;
            }
            if path == "label" && own_label {
                own_label = false;
                clear(c, id);
            }
            defaults.retain(|(own, field)| {
                let beaten = *own == path;
                if beaten {
                    remove(c, *field);
                }
                !beaten
            });
            if path == "label" && labelled && plain(c, map, "label").is_none() {
                label_as_a_field(c, map, id);
            }
        }
    }
    for (path, field) in properties(c, map, "") {
        let null = scalar(c, field).is_some_and(|t| t.ends_with(NULL));
        if null && !path.starts_with(LAYOUT) {
            remove(c, field);
        }
    }
    true
}

pub(super) fn unseen_classes(c: &Compiler, board: NodeId, asked: &[(Span, String)]) -> Vec<Span> {
    let all = c.arena.get_field_unquoted(board, &["classes"]);
    let mut declared = HashSet::new();
    if let Some(all) = all.and_then(|f| c.arena.map(f))
        && let Node::Map(m) = c.arena.node(all)
    {
        for &f in m.fields.iter().flatten() {
            let class = c.arena.map(f).map(|m| properties(c, m, ""));
            declared.extend(class.unwrap_or_default().into_iter().map(|p| p.0));
        }
    }
    let hit = asked.iter().filter(|(_, n)| declared.contains(n));
    hit.map(|(span, _)| span.clone()).collect()
}

#[cfg(test)]
mod tests {
    use crate::d2::newer::tests::{Settled, settled};
    use crate::d2::newer::{Newer, settle, shapes};
    use crate::d2::{Opener, check};
    use d2_rs_core::ast::Shared;
    use d2_rs_core::ir::{Node, NodeId};
    use d2_rs_language::compiler::{self, CompileLimits, CompileOptions, Compiler};
    use std::sync::Arc;

    fn compiled(src: &str) -> (Compiler, NodeId, Newer) {
        let Settled { c, root, newer } = settled(src);
        (c, root, newer)
    }

    fn look(src: &str, what: &str) -> String {
        let (c, root, n) = compiled(src);
        let (board, what) = match what.split_once(':') {
            Some((b, rest)) => {
                let path: Vec<&str> = b.split('.').collect();
                (c.arena.get_field_unquoted(root, &path).unwrap(), rest)
            }
            None => (root, what),
        };
        let map = c.arena.map(board).unwrap();
        let get = |id: NodeId, path: &str| match path {
            "" => {
                let own = c.arena.primary(id).map(|p| match c.arena.node(p) {
                    Node::Scalar(s) => s.value.scalar_string(),
                    _ => String::new(),
                });
                n.text(&c, board, id, "label").or(own)
            }
            path => n.text(&c, board, id, path),
        };
        let all = shapes(&c, board);
        let found = if let Some(rest) = what.strip_prefix("edge") {
            let (i, path) = rest.split_once(' ').unwrap_or((rest, ""));
            let Node::Map(m) = c.arena.node(map) else {
                panic!("{src}")
            };
            get(m.edges.as_ref().unwrap()[i.parse::<usize>().unwrap()], path)
        } else {
            let (shape, path) = what.split_once(' ').unwrap_or((what, ""));
            match all.get(shape) {
                Some(id) => get(*id, path),
                None => return "missing".into(),
            }
        };
        found.unwrap_or_else(|| "none".into())
    }

    fn table(cases: &[(&str, &str, &str)]) {
        let mut wrong = Vec::new();
        for (src, what, want) in cases {
            let got = look(src, what);
            if got != *want {
                wrong.push(format!("{src}\n    {what} is {got}, not {want}"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    const FILL: &str = "a style.fill";
    const XYZ: &str =
        "classes: {x.style.fill: red; y.style.fill: green; z.style.fill: blue; n.label: named}\n";
    const VARS: &str = "vars: {p: {style.fill: blue}; q: {style.fill: null}; c: red}\n";

    fn with(head: &'static str, rest: &str) -> &'static str {
        Box::leak(format!("{head}{rest}").into_boxed_str())
    }

    #[test]
    fn a_direct_value_beats_a_glob_in_either_order() {
        table(&[
            ("a.style.fill: red\n*.style.fill: blue", FILL, "red"),
            ("*.style.fill: blue\na.style.fill: red", FILL, "red"),
            (
                "a: {style.fill: red}\n*: {style: {fill: blue}}",
                FILL,
                "red",
            ),
            (
                "a.style: {fill: red}\nb\n*.style.fill: blue",
                "b style.fill",
                "blue",
            ),
            (
                "x: {a.style.fill: red; *.style.fill: blue}",
                "x.a style.fill",
                "red",
            ),
            (
                "x.a.style.fill: red\n**.style.fill: blue",
                "x.a style.fill",
                "red",
            ),
            ("a.shape: circle\n*.shape: square", "a shape", "circle"),
            ("a.width: 90\n*.width: 40", "a width", "90"),
            (
                "a.style.fill: red\n*.style.fill: blue\na.style.fill: green",
                FILL,
                "green",
            ),
            (
                with(VARS, "a.style.fill: ${c}\n*.style.fill: blue"),
                FILL,
                "red",
            ),
            (with(VARS, "a: \"big ${c}\"\n*: late"), "a", "big red"),
        ]);
    }

    #[test]
    fn a_class_beats_a_glob_and_a_direct_value_beats_both() {
        table(&[
            (with(XYZ, "a.class: [x; y]\n*.class: z"), FILL, "green"),
            (with(XYZ, "*.class: z\na.class: [x; y]"), FILL, "green"),
            (with(XYZ, "a.class: x\n*.class: z"), FILL, "red"),
            (with(XYZ, "a.class: z\n*.class: [x; y]"), FILL, "blue"),
            (with(XYZ, "*.class: [x; y]\na.class: z"), FILL, "blue"),
            (with(XYZ, "a.class: x\n*.style.fill: blue"), FILL, "red"),
            (with(XYZ, "*.style.fill: blue\na.class: x"), FILL, "red"),
            (
                with(XYZ, "a.class: x\n*.style.stroke: blue"),
                "a style.stroke",
                "blue",
            ),
            (
                with(XYZ, "a: {class: x; style.fill: green}\n*.style.fill: blue"),
                FILL,
                "green",
            ),
            (with(XYZ, "a.class: n\n*: fallback"), "a", "named"),
            (with(XYZ, "*: {class: x; style.fill: blue}\na"), FILL, "red"),
            (with(XYZ, "*.class: x\n*.style.fill: blue\na"), FILL, "red"),
            (
                with(XYZ, "a -> b: {class: x}\n(* -> *)[*].style.fill: blue"),
                "edge0 style.fill",
                "red",
            ),
        ]);
    }

    #[test]
    fn imports_and_spreads_count_as_direct() {
        let b = "b style.fill";
        table(&[
            ("b: @palette\nb*.style.fill: green", b, "blue"),
            ("b*.style.fill: green\nb: @palette", b, "blue"),
            ("...@lib\na*.style.fill: green", FILL, "blue"),
            ("a.style.fill: red\n...@globs", FILL, "red"),
            (with(VARS, "b: {...${p}}\nb*.style.fill: green"), b, "blue"),
            (with(VARS, "b*.style.fill: green\nb: {...${p}}"), b, "blue"),
            (with(VARS, "b.style.fill: red\nb: {...${p}}"), b, "blue"),
            (with(VARS, "b: {...${p}}\nb.style.fill: red"), b, "red"),
            ("b: @palette\nb.style.fill: red", b, "red"),
        ]);
    }

    #[test]
    fn null_counts_like_a_value() {
        let b = "b style.fill";
        table(&[
            ("a.style.fill: null\n*.style.fill: blue", FILL, "none"),
            ("*.style.fill: blue\na.style.fill: null", FILL, "none"),
            ("a.style.fill: red\n*.style.fill: null", FILL, "red"),
            ("*.style.fill: null\na.style.fill: red", FILL, "red"),
            ("*.style.fill: blue\na*.style.fill: null\na", FILL, "none"),
            ("b: @nulls\nb*.style.fill: green", b, "none"),
            ("b*.style.fill: green\nb: @nulls", b, "none"),
            (with(VARS, "b: {...${q}}\nb*.style.fill: green"), b, "none"),
            (with(VARS, "b*.style.fill: green\nb: {...${q}}"), b, "none"),
            (with(VARS, "b: {...${p}}\nb*.style.fill: null"), b, "blue"),
            (with(VARS, "b*.style.fill: null\nb: {...${p}}"), b, "blue"),
            (with(XYZ, "a: {class: x; style.fill: null}"), FILL, "red"),
            (
                "a: {shape: circle; icon: null; link: null; near: null; tooltip: null}\na.shape: null",
                "a shape",
                "none",
            ),
            (
                "a: {width: 90; height: 80; class: q}\na: {width: null; height: null; class: null}",
                "a width",
                "none",
            ),
            ("a: hello\na.label: null", "a", "hello"),
            ("a\nb: null\n*.style.fill: blue", FILL, "blue"),
            (
                "a -> b: {style.stroke: red}\n(a -> b)[0].style.stroke: null",
                "edge0 style.stroke",
                "none",
            ),
        ]);
        assert_eq!(look("a -> b\n(a -> b)[0]: null\nb: null", "b"), "missing");
    }

    #[test]
    fn labels_and_connections_follow_the_same_rules() {
        table(&[
            ("a: direct\n*: fallback {style.fill: red}", "a", "direct"),
            ("a: direct\n*: fallback {style.fill: red}", FILL, "red"),
            ("*: fallback {style.fill: red}\na: direct", "a", "direct"),
            ("a: direct\n*.label: fallback", "a", "direct"),
            ("a.label: direct\n*: fallback", "a", "direct"),
            ("a\n*: fallback", "a", "fallback"),
            (
                "a -> b: direct\n(* -> *)[*]: fallback {style.stroke: red}",
                "edge0",
                "direct",
            ),
            (
                "a -> b: direct\n(* -> *)[*]: fallback {style.stroke: red}",
                "edge0 style.stroke",
                "red",
            ),
            (
                "a -> b: {style.stroke: green}\n(* -> *)[*].style.stroke: red",
                "edge0 style.stroke",
                "green",
            ),
            (
                "(* -> *)[*].style.stroke: red\na -> b: {style.stroke: green}",
                "edge0 style.stroke",
                "green",
            ),
            (
                "a -> b\n(a -> b)[0].style.stroke: green\n(* -> *)[*].style.stroke: red",
                "edge0 style.stroke",
                "green",
            ),
            ("a -> b -> c: both\n(* -> *)[*]: late", "edge1", "both"),
            (
                "a; b; c\na -> *: hi\n(a -> b)[0]: direct\n(* -> *)[*]: late",
                "edge0",
                "direct",
            ),
        ]);
    }

    #[test]
    fn globs_among_themselves_keep_their_order() {
        table(&[
            (
                "*.style.fill: blue\n*: {&shape: circle; style.fill: green}\na.shape: circle",
                FILL,
                "green",
            ),
            ("*.style.fill: blue\n*.style.fill: green\na", FILL, "green"),
            ("a\n*.style.fill: blue\nb", FILL, "blue"),
            ("a\n*.style.fill: blue\nb", "b style.fill", "blue"),
            (
                "a\nb.class: hidden\nclasses.hidden.style.opacity: 0.5\n**: null {&class: hidden}",
                "b",
                "missing",
            ),
            (
                "classes.hidden.style.opacity: 0.5\n**: null {&class: hidden}\na\nb.class: hidden",
                "b",
                "missing",
            ),
        ]);
    }

    #[test]
    fn boards_follow_the_same_rules() {
        let steps =
            "a.style.fill: red\n*.style.fill: blue\nsteps: {w: {c}; v: {a.style.fill: green}}";
        let order = |src: &str, board: &str| {
            let (c, root, _) = compiled(src);
            let path: Vec<&str> = board.split('.').collect();
            let map = c
                .arena
                .map(c.arena.get_field_unquoted(root, &path).unwrap());
            let Node::Map(m) = c.arena.node(map.unwrap()) else {
                panic!("{src}")
            };
            let names = m.fields.iter().flatten().map(|f| match c.arena.node(*f) {
                Node::Field(f) => f.name.scalar_string(),
                _ => String::new(),
            });
            names.collect::<Vec<_>>().join(" ")
        };
        table(&[
            (steps, FILL, "red"),
            (steps, "steps.w:a style.fill", "red"),
            (steps, "steps.w:c style.fill", "blue"),
            (steps, "steps.v:a style.fill", "green"),
            (
                "a.style.fill: red\nb\nsteps: {w: {*.style.fill: blue}}",
                "steps.w:a style.fill",
                "red",
            ),
            (
                "a.style.fill: red\nb\nsteps: {w: {*.style.fill: blue}}",
                "steps.w:b style.fill",
                "blue",
            ),
        ]);
        for (src, board, want) in [
            ("steps: {w: {b}; v: {c}; *: {a}}", "steps.w", "b a"),
            ("steps: {w: {b}; v: {c}; *: {a}}", "steps.v", "b c a"),
            ("steps: {*: {a}; w: {b}; v: {c}}", "steps.w", "a b"),
            ("steps: {*: {a}; w: {b}; v: {c}}", "steps.v", "a b c"),
            ("scenarios: {w: {b}; v: {c}; *: {a}}", "scenarios.w", "b a"),
            ("scenarios: {w: {b}; v: {c}; *: {a}}", "scenarios.v", "c a"),
        ] {
            assert_eq!(order(src, board), want, "{src} {board}");
        }
    }

    #[test]
    fn filters_see_later_values_and_values_of_classes() {
        let round = "classes: {round.shape: circle}\n";
        let on = with(
            round,
            "a.class: round\nb\n*: {&shape: circle; style.fill: green}",
        );
        let off = with(
            round,
            "*: {!&shape: circle; style.fill: green}\na.class: round\nb\nc: {class: round; shape: square}",
        );
        let b = "b style.fill";
        table(&[
            (
                "*: {&shape: circle; style.fill: green}\na\na.shape: circle",
                FILL,
                "green",
            ),
            (
                "*: {style.fill: green; &shape: circle}\na.shape: circle\nb",
                FILL,
                "green",
            ),
            (
                "*: {style.fill: green; &shape: circle}\na.shape: circle\nb",
                b,
                "none",
            ),
            (
                "*: {!&shape: circle; style.fill: green}\na.shape: circle\nb",
                FILL,
                "none",
            ),
            (
                "*: {!&shape: circle; style.fill: green}\na.shape: circle\nb",
                b,
                "green",
            ),
            (
                "x: {\n  *: {!&shape: circle; style.fill: green}\n  a: {shape: circle} # c\n}",
                "x.a style.fill",
                "none",
            ),
            (on, FILL, "green"),
            (on, b, "none"),
            (off, FILL, "none"),
            (off, b, "green"),
            (off, "c style.fill", "green"),
            (
                with(
                    round,
                    "a: {class: round; shape: square}\n*: {&shape: circle; style.fill: green}",
                ),
                FILL,
                "none",
            ),
            (
                with(
                    "classes: {store: {style.fill: red}}\n",
                    "a: {class: store; style.fill: blue}\n*: {&class: store; style.stroke: green}",
                ),
                "a style.stroke",
                "green",
            ),
            (
                with(
                    round,
                    "a.class: round\na -> b\n(* -> *)[*]: {&src.shape: circle; style.stroke: green}",
                ),
                "edge0 style.stroke",
                "green",
            ),
        ]);
    }

    #[test]
    fn a_label_from_a_variable_keeps_its_format() {
        for rest in ["", "\n*: fallback"] {
            let (c, root, _) = compiled(&format!("vars: {{t: |md # Hi |}}\na: ${{t}}{rest}"));
            let label = c.arena.primary(shapes(&c, root)["a"]).unwrap();
            let Node::Scalar(s) = c.arena.node(label) else {
                panic!("{rest}")
            };
            assert!(s.value.block_string.is_some(), "{rest}");
        }
    }

    #[test]
    fn what_is_shown_again_keeps_its_label() {
        table(&[
            (
                "client: Client\n**: suspend\nclient: unsuspend",
                "client",
                "Client",
            ),
            (
                "a -> b: hi\n(a -> b)[0]: suspend\n(a -> b)[0]: unsuspend\n(* -> *)[*]: x",
                "edge0",
                "hi",
            ),
        ]);
    }

    #[test]
    fn a_written_label_beats_the_label_of_a_class() {
        let n = "classes.n.label: named\n";
        table(&[
            (with(n, "x: Own {class: n}"), "x", "Own"),
            (with(n, "x.class: n\nx: Own"), "x", "Own"),
            (with(n, "x.class: n"), "x", "named"),
            (with(n, "x: {label: Zed; class: n}"), "x", "Zed"),
            (with(n, "a -> b: Own {class: n}"), "edge0", "Own"),
        ]);
    }

    #[test]
    fn a_shape_filter_counts_at_the_end_of_each_board() {
        let no = "*: {!&shape: circle; style.fill: red}\n";
        let steps = with(
            no,
            "a\nsteps: {1: {d: {shape: circle}}; 2: {d.shape: square}; 3: {d.shape: circle}}",
        );
        let hot = with(
            no,
            "a\nscenarios: {s: {d: {shape: circle}; e; a.shape: circle}}",
        );
        let boxed = "x: {*: {!&shape: circle; style.fill: red}; a; b}\nx.a.shape: circle";
        let child = "*: {!&shape: circle; child}\na\na.shape: circle\nb";
        let used = with(child, "\na.child.style.fill: green");
        let edge = "*: {!&shape: circle; x -> y}\na\na.shape: circle\nb";
        let source = "(* -> *)[*]: {!&src.shape: circle; style.stroke: red}\na -> b\nb -> a\na.shape: circle";
        table(&[
            (steps, "steps.1:a style.fill", "red"),
            (steps, "steps.1:d style.fill", "none"),
            (steps, "steps.2:d style.fill", "red"),
            (steps, "steps.3:d style.fill", "red"),
            (hot, "scenarios.s:a style.fill", "red"),
            (hot, "scenarios.s:d style.fill", "none"),
            (hot, "scenarios.s:e style.fill", "red"),
            (boxed, "x.a style.fill", "none"),
            (boxed, "x.b style.fill", "red"),
            (child, "a.child", "missing"),
            (child, "b.child", "none"),
            (used, "a.child style.fill", "green"),
            (edge, "a.x", "missing"),
            (edge, "b.x", "none"),
            (source, "edge0 style.stroke", "none"),
            (source, "edge1 style.stroke", "red"),
            (
                "*: hi {!&shape: circle}\na: {shape: circle}\nb",
                "a",
                "none",
            ),
            (
                "*: {!&shape: circle; style: {fill: red}}\na: {shape: circle}",
                FILL,
                "none",
            ),
            (
                "*: {&shape: circle; style.fill: red}\na.shape: circle\na.shape: square",
                FILL,
                "none",
            ),
            (with(no, "*.style.fill: blue\na"), FILL, "blue"),
            (with(no, "*.shape: circle\na"), FILL, "red"),
            (
                with(
                    "*.style.fill: blue\n",
                    "*: {!&shape: circle; style.fill: red}\nb.shape: circle",
                ),
                "b style.fill",
                "blue",
            ),
        ]);
    }

    #[test]
    fn other_filters_count_when_the_shape_is_made_unless_a_class_has_the_value() {
        let dim = "classes.dim.style.opacity: 0.5\n";
        let no = "*: {!&style.opacity: 0.5; style.fill: red}\n";
        let yes = "*: {&style.opacity: 0.5; style.fill: red}\n";
        let a = |glob: &str, rest: &str| with(dim, &format!("{glob}{rest}"));
        let leaf = "**: {&leaf: true; style.fill: red}\na -> b\nscenarios: {hot: {a.c; d}}";
        let later =
            "**: {&leaf: true; style.fill: red}\na -> b\n* -> c\n(a -> c)[0].style.stroke: red";
        table(&[
            (leaf, "scenarios.hot:a style.fill", "red"),
            (leaf, "scenarios.hot:d style.fill", "red"),
            (later, "edge1 style.stroke", "red"),
            (with(no, "a: {style.opacity: 0.5}"), FILL, "red"),
            (a(no, "a: {style.opacity: 0.5}"), FILL, "red"),
            (a(no, "a: {class: dim}"), FILL, "none"),
            (a(no, "a\na.class: dim"), FILL, "none"),
            (a(no, "a: {class: dim; style.opacity: 0.9}"), FILL, "red"),
            (a(no, "*.class: dim\na"), FILL, "red"),
            (a("*.class: dim\n", &format!("{no}a")), FILL, "none"),
            (a(yes, "a: {class: dim}"), FILL, "red"),
            (a(yes, "*.class: dim\na"), FILL, "red"),
            (a(yes, "a: {class: dim; style.opacity: 0.9}"), FILL, "none"),
            (
                a(
                    "(* -> *)[*]: {!&src.style.opacity: 0.5; style.stroke: red}\n",
                    "a: {class: dim}\na -> b\nb -> a",
                ),
                "edge0 style.stroke",
                "none",
            ),
            (
                "*: {&style.stroke-width: 2; style.fill: red}\na",
                FILL,
                "none",
            ),
            (
                "*: {&style.stroke-width: 1.5; style.fill: red}\na",
                FILL,
                "red",
            ),
        ]);
    }

    #[test]
    fn a_value_of_a_step_before_beats_the_glob_of_a_step() {
        let src = "a; b; c\nsteps: {1: {a.style.opacity: 1; b.style.opacity: 0.5}; 2: {*.style.opacity: 0.2; b.style.opacity: 1}}";
        table(&[
            (src, "steps.2:a style.opacity", "1"),
            (src, "steps.2:b style.opacity", "1"),
            (src, "steps.2:c style.opacity", "0.2"),
        ]);
    }

    #[test]
    fn a_dotted_glob_styles_only_what_is_there() {
        table(&[
            ("a.api\nb\n*.api.style.fill: red", "a.api style.fill", "red"),
            ("a.api\nb\n*.api.style.fill: red", "b.api", "missing"),
            (
                "a.api\nb\n*: {api.style.fill: red}",
                "b.api style.fill",
                "red",
            ),
            ("x.a\ny\n*.api: hello", "y.api", "missing"),
            ("x.a\ny\n*.a: hello", "x.a", "hello"),
            ("a: {a: {b}}\nq\n*.a.b.style.fill: red", "q.a", "missing"),
            (
                "a: {a: {b}}\nq\n*.a.b.style.fill: red",
                "a.a.b style.fill",
                "red",
            ),
            (
                "db\ndev-db\nx: {db; my-db}\n**.db.style.fill: red",
                "db style.fill",
                "red",
            ),
            (
                "db\ndev-db\nx: {db; my-db}\n**.db.style.fill: red",
                "dev-db style.fill",
                "none",
            ),
            (
                "db\ndev-db\nx: {db; my-db}\n**.db.style.fill: red",
                "x.db style.fill",
                "red",
            ),
            (
                "db\ndev-db\nx: {db; my-db}\n**.db.style.fill: red",
                "x.my-db style.fill",
                "none",
            ),
            ("d\nx.d\n**.d.style.fill: red", "d style.fill", "red"),
            (
                "**.db: {style.fill: red; c}\ndb\ndev-db\nx.db",
                "dev-db.c",
                "missing",
            ),
            (
                "**.db: {style.fill: red; c}\ndb\ndev-db\nx.db",
                "db.c",
                "none",
            ),
            ("Q1\nx.Q2\n**.Q*.style.fill: red", "Q1 style.fill", "red"),
            ("Q1\nx.Q2\n**.Q*.style.fill: red", "x.Q2 style.fill", "red"),
            (
                "Q1\nx.Q2\nx.y.Q3\n*.**.Q*.style.fill: red",
                "Q1 style.fill",
                "none",
            ),
            (
                "Q1\nx.Q2\nx.y.Q3\n*.**.Q*.style.fill: red",
                "x.Q2 style.fill",
                "red",
            ),
            (
                "Q1\nx.Q2\nx.y.Q3\n*.**.Q*.style.fill: red",
                "x.y.Q3 style.fill",
                "red",
            ),
            (
                "api\nx.api\nw.q\n**.api.style.fill: red",
                "api style.fill",
                "red",
            ),
            (
                "api\nx.api\nw.q\n**.api.style.fill: red",
                "x.api style.fill",
                "red",
            ),
            (
                "api\nx.api\nw.q\n**.api.style.fill: red",
                "w.api",
                "missing",
            ),
            (
                "api\nx.api\nw.q\n**.api.style.fill: red",
                "api.api",
                "missing",
            ),
            (
                "api.style.fill: blue\n**.api.style.fill: red",
                "api style.fill",
                "blue",
            ),
        ]);
    }

    #[test]
    fn two_stars_inside_a_name_match_on_one_level() {
        let web = "web1; web2; other; x: {web3}\nweb**.style.fill: red";
        let ends = "xay; q: {xby}\nx**y.style.fill: red";
        let more = "apple; box: {ant; b: {apple}}\na***.style.fill: red";
        table(&[
            (web, "web1 style.fill", "red"),
            (web, "web2 style.fill", "red"),
            (web, "other style.fill", "none"),
            (web, "x.web3 style.fill", "none"),
            ("web1\nweb**: {style.fill: red}", "web1 style.fill", "red"),
            ("web1\nweb**: hi", "web1", "hi"),
            (ends, "xay style.fill", "red"),
            (ends, "q.xby style.fill", "none"),
            (more, "apple style.fill", "red"),
            (more, "box.b.apple style.fill", "none"),
            (
                "app\nx.app\na: {b**.style.fill: red; bc}",
                "a.bc style.fill",
                "red",
            ),
        ]);
    }

    #[test]
    fn a_connection_from_a_dotted_glob_joins_only_what_is_there() {
        let one = "a: {x}; b; z\n*.x -> z";
        let later = "*.x -> z\na; b; z\na.x";
        let to = "a: {x}; b; z\nz -> *.x";
        let both = "a: {x}; b: {y}; c: {x; y}\n*.x -> *.y";
        let none = "a; b\n*.x -> z";
        let deep = "a: {x: {y}}; b: {x}\n*.x.y -> z";
        let inner = "s: {a: {x}; b; *.x -> z}";
        table(&[
            (one, "a.x style.fill", "none"),
            (one, "b.x", "missing"),
            (one, "z.x", "missing"),
            (later, "b.x", "missing"),
            (to, "b.x", "missing"),
            (both, "a.y", "missing"),
            (both, "b.x", "missing"),
            (none, "a.x", "missing"),
            (none, "z style.fill", "none"),
            (deep, "b.x.y", "missing"),
            (deep, "b.x style.fill", "none"),
            (inner, "s.b.x", "missing"),
            ("a; b\nb -> a.x\n*.x -> z", "a.x style.fill", "none"),
        ]);
        for (src, count) in [
            (one, 1),
            (later, 1),
            (to, 1),
            (both, 4),
            (none, 0),
            (deep, 1),
            ("a: {x}; b: {y}; z\n*.x -> z -> *.y", 2),
        ] {
            let Settled { c, root, .. } = settled(src);
            let g = compiler::lower_graph(&c, root).unwrap();
            assert_eq!(g.edges().count(), count, "{src}");
        }
    }

    #[test]
    fn what_cannot_be_translated_is_named() {
        let open: Opener = Arc::new(|p: &str| match p {
            "classes.d2" => Ok(b"round.shape: circle\n".to_vec()),
            "lib.d2" => Ok(b"\n**: null {!&shape: circle}\n".to_vec()),
            _ => Err("none".into()),
        });
        let named = |src: &str| {
            let all = check(src, open.clone());
            let all = all.into_iter().map(|p| p.message);
            all.filter(|m| m.contains("0.12"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let glob = "*: {!&shape: circle; style.fill: red}\n";
        for (src, what) in [
            ("**: null {!&shape: circle}\na.shape: circle", "**"),
            (
                &format!("{glob}classes: @classes\na.class: round"),
                "!&shape: circle",
            ),
        ] {
            let got = named(src);
            assert!(got.starts_with(&format!("{what}: D2 0.12")), "{src}: {got}");
        }
        let src = "a.shape: circle\n...@lib";
        let all = check(src, open.clone());
        let of_lib = all.iter().find(|p| p.message.contains("0.12")).unwrap();
        assert!(
            of_lib.message.starts_with("lib.d2:2:1: **: D2 0.12"),
            "{all:?}"
        );
        assert!(src[of_lib.span.clone()].contains("@lib"), "{all:?}");
        for src in [
            "a\n**.a.style.fill: red\nx.a",
            &format!("{glob}a\nsteps: {{s: {{c.shape: circle}}}}"),
            "*: {&width: 9; style.fill: red}\nclasses: @classes\na.class: round",
        ] {
            assert_eq!(named(src), "", "{src}");
        }
    }

    #[test]
    fn frames_between_boards_start_from_the_right_value() {
        let src = "a.style.fill: red\n*.style.fill: blue\nsteps: {v: {a.style.fill: green}; w: {*.style.fill: blue}}";
        let p = d2_rs_language::parse("", src.as_bytes(), None);
        let animation = compiler::SourceAnimation {
            enabled: Some(true),
            duration_ms: Some(200),
        };
        let (mut c, root) = compiler::compile_ir_with_animation_sampling(
            Shared::new(p.map),
            CompileOptions::default(),
            CompileLimits::default(),
            None,
            None,
            Some(animation),
            compiler::TweenSampling::Display,
        )
        .unwrap();
        let n = settle(&mut c, root, &|| false);
        let mut seen = 0;
        for (_, board) in compiler::board_targets(&c, root) {
            let frames = c.step_tween(board).map_or(&[][..], |t| &t.frames);
            for f in frames {
                let a = shapes(&c, *f)["a"];
                assert_eq!(n.text(&c, *f, a, "style.fill").unwrap(), "green");
                seen += 1;
            }
        }
        assert!(seen > 0);
    }
}
