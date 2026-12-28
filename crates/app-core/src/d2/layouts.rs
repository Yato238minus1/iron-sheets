use super::arrange::{self, Fault, MARK, Shape};
use super::filters::refs;
use super::newer::{NUMBERED, NUMBERS, Newer, SHOWN, range};
use super::newer::{bare_shape, classes, plain_name, remove};
use super::rank::{NULL, carried, reserved, resolved, word};
use crate::i18n::tr;
use d2_rs_core::ast::{Child, Error, Key, Node as _, Position, Range, ScalarBox, raw_string_box};
use d2_rs_core::ir::{Field, FieldOrder, Map, Node, NodeId, Scalar};
use d2_rs_language::compiler::Compiler;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

pub(super) const LAYOUTS: [&str; 6] = [
    "auto",
    "orthogonal",
    "hierarchical",
    "sequence",
    "grid",
    "cycle",
];
pub(super) const GRID: [&str; 10] = [
    "rows",
    "columns",
    "flow",
    "gap",
    "horizontal-gap",
    "vertical-gap",
    "padding",
    "map",
    "widths",
    "heights",
];
pub(super) const SEQUENCE: [&str; 5] = [
    "gap",
    "horizontal-gap",
    "vertical-gap",
    "numbered",
    "mirrored",
];
pub(super) const CYCLE: [&str; 2] = ["center", "start"];
const HIERARCHY: [&str; 1] = ["orthogonal"];
const OLD: [(&str, &str); 5] = [
    ("grid-rows", "rows"),
    ("grid-columns", "columns"),
    ("grid-gap", "gap"),
    ("horizontal-gap", "horizontal-gap"),
    ("vertical-gap", "vertical-gap"),
];
pub(super) const LAYOUT: &str = "shape.layout";
const KIND: &str = "";
const MAX_LETTERS: usize = super::MAX_BYTES;
const MAX_CREATED: usize = 10_000;
pub(super) const OLD_MAP: &str = "grid-map";
const NO_KIND: &str = "specify a layout mode before using layout options (auto, hierarchical, orthogonal, grid, cycle or sequence)";
const CONFLICT: &str = "conflicts with an existing grid or hierarchy declaration";

#[derive(Clone, Debug, Default)]
pub(super) struct Spot {
    pub key: Range,
    pub value: Range,
}

impl Spot {
    fn new(key: &Key) -> Self {
        Self {
            key: key.range.clone(),
            value: carried(key).map_or_else(|| key.range.clone(), |v| v.range()),
        }
    }

    pub(super) fn last(c: &Compiler, field: NodeId) -> Self {
        let all = refs(c, field);
        let last = all.iter().rev().find(|r| r.ends_its_key());
        let last = last.or(all.last()).and_then(|r| {
            let context = r.context.read();
            let key = context.key.as_ref()?.read();
            Some(Self::new(&key))
        });
        last.unwrap_or_default()
    }
}

#[derive(Clone)]
struct Said {
    name: String,
    value: Option<String>,
    order: FieldOrder,
    spot: Spot,
    word: Range,
    at: NodeId,
    old: bool,
}

impl Said {
    fn new(c: &Compiler, at: NodeId, name: &str, old: bool) -> Self {
        let (value, order) = match c.arena.primary(at).map(|p| c.arena.node(p)) {
            Some(Node::Scalar(s)) => (Some(s.value.scalar_string()), s.order.clone()),
            _ => (None, FieldOrder::default()),
        };
        Self {
            name: name.to_owned(),
            value,
            order,
            spot: Spot::last(c, at),
            word: Range::default(),
            at,
            old,
        }
    }

    fn under(mut self, c: &Compiler, layout: NodeId) -> Self {
        let last = refs(c, layout).into_iter().rev().find_map(|r| r.segment());
        self.word = last.unwrap_or_default();
        self
    }

    fn null(&self) -> bool {
        self.value.as_ref().is_some_and(|v| v.ends_with(NULL))
    }
}

#[derive(Default)]
pub struct Layouts {
    said: HashMap<NodeId, Vec<Said>>,
    marks: HashMap<String, usize>,
    letters: usize,
    created: usize,
}

fn written(c: &Compiler, map: NodeId) -> Vec<Said> {
    let Some(shape) = c.arena.get_field_unquoted(map, &["shape"]) else {
        return Vec::new();
    };
    let text = |p: &Child| ScalarBox::from_child(Some(p.clone())).scalar_string();
    let mut all: Vec<(bool, Said)> = Vec::new();
    for r in refs(c, shape) {
        let Some((path, at)) = r.place() else {
            continue;
        };
        let after: Vec<String> = path[at + 1..].iter().map(text).collect();
        let name = match &after[..] {
            [l] if l == "layout" => KIND,
            [l, option] if l == "layout" => option,
            _ => continue,
        };
        let context = r.context.read();
        let Some(key) = context.key.as_ref().map(|k| k.read()) else {
            continue;
        };
        let mut say = |name: &str, key: &Key| {
            let Some(value) = carried(key).and_then(|v| resolved(c, map, &v)) else {
                return;
            };
            let said = Said {
                name: name.to_owned(),
                value: Some(value.scalar_string()),
                order: context.order.clone(),
                spot: Spot::new(key),
                word: path[at + 1].range(),
                at: shape,
                old: name == OLD_MAP,
            };
            all.push((r.glob, said));
        };
        say(name, &key);
        let inner = key.value.map.as_ref().filter(|_| name == KIND);
        for child in inner.iter().flat_map(|m| m.read().children()) {
            if let Child::Key(k) = child
                && let k = k.read()
                && let Some([option]) = k.key.as_ref().map(|p| p.read().children()).as_deref()
            {
                say(&text(option), &k);
            }
        }
    }
    let direct: HashSet<String> = all
        .iter()
        .filter(|s| !s.0)
        .map(|s| s.1.name.clone())
        .collect();
    all.retain(|(glob, s)| !glob || !direct.contains(&s.name));
    all.into_iter().map(|s| s.1).collect()
}

impl Layouts {
    pub(super) fn take(&mut self, c: &mut Compiler, map: NodeId) {
        let old = written(c, map);
        let mut all: Vec<Said> = Vec::new();
        for path in [&["shape", "layout"][..], &["layout"]] {
            let Some(f) = c.arena.get_field_unquoted(map, path) else {
                continue;
            };
            if path.len() == 1 && plain_name(c, f).is_none() {
                continue;
            }
            if c.arena.primary(f).is_some() {
                all.push(Said::new(c, f, KIND, false).under(c, f));
            }
            if let Some(Node::Map(m)) = c.arena.map(f).map(|m| c.arena.node(m)) {
                for &o in m.fields.iter().flatten() {
                    if let Node::Field(n) = c.arena.node(o) {
                        let name = word(n);
                        all.push(Said::new(c, o, &name, name == OLD_MAP).under(c, f));
                    }
                }
            }
            remove(c, f);
        }
        let there = |s: &Said| s.name != KIND && all.iter().any(|a| a.name == s.name);
        let old = old.into_iter().filter(|s| !there(s));
        let all: Vec<Said> = old.chain(all.iter().cloned()).collect();
        if !all.is_empty() {
            bare_shape(c, map);
            self.said.insert(map, all);
        }
    }

    fn of(&self, c: &Compiler, board: NodeId, map: NodeId) -> Vec<Said> {
        if self.said.is_empty() {
            return Vec::new();
        }
        let mut maps = classes(c, board, map);
        maps.push(map);
        let mut all = Vec::new();
        for m in maps {
            let old = OLD.iter().filter_map(|(old, new)| {
                let f = c.arena.get_field_unquoted(m, &[old])?;
                Some(Said::new(c, f, new, true))
            });
            let new = self.said.get(&m).into_iter().flatten().cloned();
            let mut own: Vec<Said> = old.chain(new).collect();
            own.sort_by(
                |a, b| match (a.order.before(&b.order), b.order.before(&a.order)) {
                    (true, _) => Ordering::Less,
                    (_, true) => Ordering::Greater,
                    _ => Ordering::Equal,
                },
            );
            all.extend(own);
        }
        let mut kept: Vec<Said> = Vec::with_capacity(all.len());
        let mut kind: Option<String> = None;
        for s in all {
            if s.name == KIND && s.null() {
                kept.clear();
                kind = None;
                continue;
            }
            if s.name == KIND {
                let new = s.value.as_ref().map(|v| v.to_lowercase());
                if kind.is_some() && kind != new {
                    kept.retain(|k| k.old);
                }
                kind = new;
            }
            kept.push(s);
        }
        let mut all = kept;
        let mut seen = HashSet::new();
        let last = all.iter().rev().map(|s| seen.insert(s.name.clone()));
        let last: Vec<bool> = last.collect();
        let mut keep = last.into_iter().rev();
        all.retain(|s| keep.next() == Some(true) && !s.null());
        if all.iter().all(|s| s.old && s.name != OLD_MAP) {
            all.clear();
        }
        all
    }
}

fn wrong(out: &mut Newer, range: &Range, why: impl std::fmt::Display) {
    out.wrong.push(Error {
        message: format!("{range}: {why}"),
        range: range.clone(),
    });
}

fn write(c: &mut Compiler, map: NodeId, path: &[&str], text: &str, like: NodeId) {
    let [name, rest @ ..] = path else { return };
    let field = c.arena.get_field_unquoted(map, &[name]);
    let field = field.unwrap_or_else(|| {
        let references = match c.arena.node(like) {
            Node::Field(f) => f.references.clone(),
            _ => None,
        };
        let new = Field {
            name: raw_string_box(*name, true),
            references,
            ..Default::default()
        };
        let new = c.arena.insert(Some(map), Node::Field(new));
        c.arena.append_field(map, new);
        new
    });
    if !rest.is_empty() {
        let inner = c.arena.map(field).unwrap_or_else(|| {
            let m = c.arena.insert(Some(field), Node::Map(Map::default()));
            c.arena.set_composite(field, Some(m));
            m
        });
        return write(c, inner, rest, text, like);
    }
    let value = ScalarBox::from_child(raw_string_box(text, false).unbox());
    let value = Scalar {
        value,
        ..Default::default()
    };
    let value = c.arena.insert(Some(field), Node::Scalar(value));
    if let Node::Field(f) = c.arena.node_mut(field) {
        f.primary = Some(value);
    }
}

struct Given<'a> {
    name: &'static str,
    value: &'a str,
    spot: &'a Spot,
    at: NodeId,
}

fn flowing(given: &[Given<'_>]) -> bool {
    let known = |n: &str| matches!(n, "rows" | "columns" | "flow") || n.ends_with("gap");
    let get = |name: &str| given.iter().find(|g| g.name == name).map(|g| g.value);
    let flow = get("flow").unwrap_or("row");
    given.iter().all(|g| known(g.name))
        && match (get("rows"), get("columns")) {
            (Some(_), None) => flow == "row",
            (None, Some(_)) => flow == "column",
            _ => false,
        }
}

fn inner(c: &Compiler, map: NodeId) -> Vec<NodeId> {
    let Node::Map(m) = c.arena.node(map) else {
        return Vec::new();
    };
    let shape = |f: &NodeId| matches!(c.arena.node(*f), Node::Field(f) if !reserved(f));
    m.fields.iter().flatten().copied().filter(shape).collect()
}

fn name_of(c: &Compiler, field: NodeId) -> String {
    match c.arena.node(field) {
        Node::Field(f) => f.name.scalar_string(),
        _ => String::new(),
    }
}

fn shape_missing(c: &mut Compiler, map: NodeId, name: &str, like: NodeId) {
    let references = match c.arena.node(like) {
        Node::Field(f) => f.references.clone(),
        _ => None,
    };
    let new = Field {
        name: raw_string_box(name, true),
        references,
        ..Default::default()
    };
    let new = c.arena.insert(Some(map), Node::Field(new));
    c.arena.append_field(map, new);
}

fn fill_map(
    c: &mut Compiler,
    out: &mut Newer,
    (board, map): (NodeId, NodeId),
    cells: &[Vec<Option<String>>],
    given: &Given<'_>,
) -> bool {
    let children = inner(c, map).into_iter().filter(|f| {
        let near = c.arena.map(*f);
        let near = near.and_then(|m| c.arena.get_field_unquoted(m, &["near"]));
        near.is_none() && !out.is_port(c, board, *f)
    });
    let mut names: HashMap<String, NodeId> = children
        .map(|f| (name_of(c, f).to_lowercase(), f))
        .collect();
    let globbed = refs(c, given.at).iter().all(|r| r.glob);
    let mut seen = HashSet::new();
    for name in cells.iter().flatten().flatten() {
        let low = name.to_lowercase();
        if seen.insert(low.clone()) && names.remove(&low).is_none() {
            out.layouts.created += usize::from(globbed);
            if out.layouts.created > MAX_CREATED {
                let why = format!("glob expansion exceeds limit of {MAX_CREATED} created fields");
                wrong(out, &given.spot.value, why);
                return false;
            }
            shape_missing(c, map, name, given.at);
        }
    }
    let left = names.into_values().map(|f| {
        let range = range(c, f).unwrap_or_default();
        (range.start.byte, range, name_of(c, f))
    });
    let Some((_, range, name)) = left.min_by_key(|l| l.0) else {
        return true;
    };
    wrong(
        out,
        &range,
        format!(
            "grid-map has no position for {name}. Add it to the map or move it outside this grid."
        ),
    );
    false
}

fn children_of_a_cycle(
    c: &Compiler,
    out: &mut Newer,
    (board, map): (NodeId, NodeId),
    center: Option<&Given<'_>>,
) -> bool {
    let children = inner(c, map);
    if let Some(g) = center {
        let named = |f: &NodeId| {
            name_of(c, *f).to_lowercase() == g.value.to_lowercase() && !out.is_port(c, board, *f)
        };
        if !children.iter().any(named) {
            let why = format!(
                "cycle layout.center \"{}\" must name a direct child other than a port",
                g.value
            );
            wrong(out, &g.spot.key, why);
            return false;
        }
    }
    for f in children {
        let own = c.arena.map(f);
        if let Some(near) = own.and_then(|m| c.arena.get_field_unquoted(m, &["near"])) {
            let why = "near cannot be used on a direct child of a cycle layout";
            wrong(out, &Spot::last(c, near).value, why);
            return false;
        }
    }
    true
}

type Place = (usize, FieldOrder, Position);

fn sooner(a: &Place, b: &Place) -> Ordering {
    let order = match (a.1.before(&b.1), b.1.before(&a.1)) {
        (true, _) => Ordering::Less,
        (_, true) => Ordering::Greater,
        _ => (a.2.line, a.2.column).cmp(&(b.2.line, b.2.column)),
    };
    a.0.cmp(&b.0).then(order)
}

fn members_in_order(c: &Compiler, map: NodeId) -> Vec<String> {
    let place = |f: &NodeId| {
        let all = refs(c, *f);
        let places = all.iter().filter(|r| !r.glob).filter_map(|r| {
            let context = r.context.read();
            let inside = r.place().is_some_and(|p| p.1 == 0);
            let group = match (&context.edge, inside) {
                (None, _) if r.ends_its_key() => 0,
                (Some(_), true) => 1,
                (Some(_), false) => 2,
                _ => return None,
            };
            let order = r.field.as_ref()?.read().order.clone();
            Some((group, order, r.segment()?.start))
        });
        let last = || (3, FieldOrder::default(), Position::default());
        places.min_by(sooner).unwrap_or_else(last)
    };
    let mut all: Vec<_> = inner(c, map).into_iter().map(|f| (place(&f), f)).collect();
    all.sort_by(|a, b| sooner(&a.0, &b.0));
    all.iter().map(|m| name_of(c, m.1).to_lowercase()).collect()
}

pub(super) fn is_grid(c: &Compiler, board: NodeId, map: NodeId) -> bool {
    let mut maps = classes(c, board, map);
    maps.push(map);
    maps.iter().any(|m| {
        let has = |name| c.arena.get_field_unquoted(*m, &[name]).is_some();
        has("grid-rows") || has("grid-columns")
    })
}

pub(super) fn no_map_in_a_class(c: &Compiler, out: &mut Newer, class: NodeId) {
    let all = c.arena.map(class).and_then(|m| out.layouts.said.get(&m));
    let map = all.into_iter().flatten();
    let mut map = map.filter(|s| matches!(s.name.as_str(), "map" | OLD_MAP) && !s.null());
    if let Some(at) = map
        .next()
        .map(|s| if s.old { &s.spot.key } else { &s.word })
    {
        let why = "grid-map declares children and cannot appear in a class. Set it on the container instead.";
        let at = at.clone();
        wrong(out, &at, why);
    }
}

pub(super) fn settle(c: &mut Compiler, out: &mut Newer, board: NodeId, id: NodeId) {
    let Some(map) = c.arena.map(id) else { return };
    let all = out.layouts.of(c, board, map);
    let Some(first) = all.iter().find(|s| !s.old || s.name == OLD_MAP) else {
        return;
    };
    let kind = all.iter().position(|s| s.name == KIND);
    let old_map = all.iter().find(|s| s.name == OLD_MAP);
    let new = all.iter().find(|s| !s.old && s.name != KIND);
    let (name, key) = match (kind, new, old_map) {
        (Some(i), ..) => {
            let said = all[i].value.as_deref().unwrap_or_default();
            let Some(name) = LAYOUTS.iter().find(|l| l.eq_ignore_ascii_case(said)) else {
                let why = format!(
                    "unknown layout \"{said}\" (expected auto, hierarchical, orthogonal, grid, cycle or sequence). Quote \"layout\" to use it as an object name"
                );
                return wrong(out, &all[i].spot.value, why);
            };
            (*name, &all[i].spot.key)
        }
        (None, Some(s), _) => return wrong(out, &s.word, NO_KIND),
        (None, None, Some(s)) => ("grid", &s.spot.key),
        _ => return,
    };
    let shape = out.text(c, board, id, "shape").unwrap_or_default();
    match shape.to_lowercase().as_str() {
        "sequence-diagram" | "sequence_diagram" if kind.is_some() => {
            let why = format!(
                "layout cannot be set alongside shape \"{shape}\". Use layout: sequence on its own"
            );
            return wrong(out, key, why);
        }
        "sql-table" | "sql_table" | "class" | "image" | "port" => {
            return wrong(
                out,
                key,
                format!(
                    "layout cannot be set on shape \"{}\"",
                    shape.replace('_', "-")
                ),
            );
        }
        _ => {}
    }
    let sized = |s: &&Said| s.old && matches!(s.name.as_str(), "rows" | "columns");
    let sized = all.iter().find(sized);
    if (name != "grid" && (sized.is_some() || old_map.is_some()))
        || (name != "hierarchical" && shape.eq_ignore_ascii_case("hierarchy"))
    {
        return wrong(out, key, format!("layout \"{name}\" {CONFLICT}"));
    }
    let options: &[&'static str] = match name {
        "grid" => &GRID,
        "sequence" => &SEQUENCE,
        "cycle" => &CYCLE,
        "hierarchical" => &HIERARCHY,
        _ => &[],
    };
    let mut given: Vec<Given<'_>> = Vec::new();
    for s in all.iter().filter(|s| s.name != KIND) {
        let known = match s.name.as_str() {
            OLD_MAP => Some(&"map"),
            own => options.iter().find(|o| **o == own),
        };
        match known {
            Some(name) => given.push(Given {
                name,
                value: s.value.as_deref().unwrap_or_default(),
                spot: &s.spot,
                at: s.at,
            }),
            None if s.old => {}
            None => {
                let why = format!("unknown {name} layout option \"{}\"", s.name);
                return wrong(out, &s.spot.key, why);
            }
        }
    }
    if let Some(o) = old_map {
        if let Some(s) = sized {
            let why = "grid-map cannot be combined with grid-rows or grid-columns. The map determines both dimensions.";
            return wrong(out, &s.spot.key, why);
        }
        if let Some(s) = all.iter().find(|s| s.name == "map" && s.at != o.at) {
            let why = "layout.map cannot be combined with rows, columns or grid-map";
            return wrong(out, &s.spot.key, why);
        }
    }
    let first = first.at;
    if matches!(name, "hierarchical" | "orthogonal" | "cycle") {
        out.needs_tala.get_or_insert(name);
    }
    let kept = !matches!(
        shape.to_lowercase().as_str(),
        "" | "rectangle" | "hierarchy"
    );
    if matches!(name, "hierarchical" | "sequence") && kept {
        out.tell(map, SHOWN, shape.to_lowercase());
    }
    match name {
        "hierarchical" => {
            for g in given {
                match g.value {
                    "true" => {}
                    "false" => out.left_out(c, g.at, "layout.orthogonal"),
                    _ => {
                        let why = "layout.orthogonal must be true or false";
                        return wrong(out, &g.spot.value, why);
                    }
                }
            }
            write(c, map, &["shape"], "hierarchy", first);
        }
        "sequence" => {
            for g in &given {
                let truth = matches!(g.value, "true" | "false");
                let why = match g.name {
                    "numbered" if truth || NUMBERS.contains(&g.value) => continue,
                    "numbered" => {
                        "layout.numbered must be paired or inline or filled or tinted or true or false"
                            .to_owned()
                    }
                    "mirrored" if truth => continue,
                    "mirrored" => "layout.mirrored must be true or false".to_owned(),
                    gap => match arrange::space(gap, g.value) {
                        Ok(_) => continue,
                        Err(why) => why,
                    },
                };
                return wrong(out, &g.spot.value, why);
            }
            write(c, map, &["shape"], "sequence-diagram", first);
            out.sequences.insert(map);
            for g in given {
                match g.name {
                    "numbered" if NUMBERS.contains(&g.value) => {
                        write(c, map, &["shape", g.name], "true", g.at);
                        out.tell(map, NUMBERED, g.value.to_owned());
                    }
                    "numbered" | "mirrored" => write(c, map, &["shape", g.name], g.value, g.at),
                    "gap" => write(c, map, &["grid-gap"], g.value, g.at),
                    _ => write(c, map, &[g.name], g.value, g.at),
                }
            }
        }
        "grid" | "cycle" => {
            let padding = given.iter().find(|g| g.name == "padding");
            if let Some(g) = padding.filter(|_| id == board) {
                let why = "layout.padding requires a named grid. Use --pad for space around the entire diagram";
                return wrong(out, &g.spot.value, why);
            }
            let list: Vec<_> = given.iter().map(|g| (g.name, g.value)).collect();
            out.layouts.letters += list.iter().map(|l| l.1.len()).sum::<usize>();
            if out.layouts.letters > MAX_LETTERS {
                let why = tr("the maps of all layouts together are too large");
                return wrong(out, key, why);
            }
            let mut arranged = match arrange::read(name == "cycle", &list) {
                Err(Fault::Key(i, why)) => return wrong(out, &given[i].spot.key, why),
                Err(Fault::Value(i, why)) => return wrong(out, &given[i].spot.value, why),
                Ok(a) => a,
            };
            let center = given.iter().find(|g| g.name == "center");
            let fits = match &arranged.shape {
                Shape::Cycle { .. } => children_of_a_cycle(c, out, (board, map), center),
                Shape::Grid { map: cells, .. } if !cells.is_empty() => {
                    let given = given.iter().find(|g| g.name == "map");
                    given.is_none_or(|g| fill_map(c, out, (board, map), cells, g))
                }
                Shape::Grid { .. } => true,
            };
            if !fits {
                return;
            }
            if name == "grid" && flowing(&given) {
                if !given.iter().any(|g| g.name == "gap") {
                    write(c, map, &["grid-gap"], &arrange::GAP.to_string(), first);
                }
                for g in given {
                    if let Some((old, _)) = OLD.iter().find(|o| o.1 == g.name) {
                        write(c, map, &[old], g.value, g.at);
                    }
                }
                return;
            }
            let mut text = format!("{name}{list:?}");
            if let Shape::Cycle { order, .. } = &mut arranged.shape {
                *order = members_in_order(c, map);
                out.layouts.letters += order.iter().map(String::len).sum::<usize>();
                text += &format!("{order:?}");
            }
            let i = match out.layouts.marks.get(&text) {
                Some(i) => *i,
                None => {
                    out.layouts.marks.insert(text, out.arranged.len());
                    out.arranged.push(arranged);
                    out.arranged.len() - 1
                }
            };
            write(c, map, &["grid-rows"], "1", first);
            write(c, map, &["grid-gap"], &(MARK + i).to_string(), first);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::d2::arrange::{Arrange, Shape, Track};
    use crate::d2::newer::tests::{Settled, settled};
    use crate::d2::newer::{SHOWN, shapes};
    use crate::d2::rank::properties;
    use crate::d2::{Opener, check};
    use d2_rs_language::compiler;
    use std::sync::Arc;

    impl Settled {
        fn on(&self, board: &str, shape: &str) -> (String, Option<&Arrange>) {
            let boards = compiler::board_targets(&self.c, self.root);
            let board = boards.iter().find(|b| b.0 == board);
            let board = board.map_or(self.root, |b| b.1);
            let id = match shape {
                "" => board,
                s => shapes(&self.c, board)[s],
            };
            let own = |p: &str| p.contains("gap") || p.contains("grid") || p.contains("shape");
            let map = self.c.arena.map(id).unwrap();
            let mut all: Vec<String> = properties(&self.c, map, "")
                .into_iter()
                .filter(|(p, _)| own(p))
                .filter_map(|(p, f)| {
                    Some(format!("{p}={}", super::super::newer::scalar(&self.c, f)?))
                })
                .collect();
            all.sort();
            let mark = all.iter().find_map(|p| {
                let gap: usize = p.strip_prefix("grid-gap=")?.parse().ok()?;
                self.newer.arranged.get(gap.checked_sub(MARK)?)
            });
            (all.join(" "), mark)
        }
    }

    fn own(src: &str, shape: &str) -> String {
        let s = settled(src);
        let wrong: Vec<_> = s.newer.wrong.iter().map(|e| &e.message).collect();
        assert!(wrong.is_empty(), "{src}: {wrong:?}");
        s.on("", shape).0
    }

    #[test]
    fn a_large_gap_is_not_taken_for_the_layout_of_another_grid() {
        let s = settled("a: {layout: grid {map: | b c |}; b; c}\nd: {grid-gap: 1000000; e; f}");
        assert!(s.on("", "a").1.is_some());
        assert_eq!(s.on("", "d").1, None);
    }

    #[test]
    fn layouts_become_what_the_library_knows() {
        for (src, shape, want) in [
            ("layout: hierarchical\na -> b", "", "shape=hierarchy"),
            ("layout: auto\na", "", ""),
            ("layout: orthogonal\na", "", ""),
            (
                "x: {layout: sequence {numbered: true; mirrored: false; gap: 60}; a -> b}",
                "x",
                "grid-gap=60 shape.mirrored=false shape.numbered=true shape=sequence-diagram",
            ),
            (
                "x: {layout: SEQUENCE; layout.numbered: filled; a -> b}",
                "x",
                "shape.numbered=true shape=sequence-diagram",
            ),
            (
                "x: {layout: grid; layout.rows: 2; layout.gap: 4; a}",
                "x",
                "grid-gap=4 grid-rows=2",
            ),
            (
                "x.layout: grid {columns: 3; vertical-gap: 1; flow: column}\nx.a",
                "x",
                "grid-columns=3 grid-gap=40 vertical-gap=1",
            ),
            (
                "x: {shape: page; layout: grid {rows: 1}; a}",
                "x",
                "grid-gap=40 grid-rows=1 shape=page",
            ),
            (
                "**.layout: grid {rows: 1}\nx: {y: {a}}",
                "x.y",
                "grid-gap=40 grid-rows=1",
            ),
            (
                "*.y.layout: grid {rows: 1}\nx: {y: {a}}\nz: {b}",
                "x.y",
                "grid-gap=40 grid-rows=1",
            ),
        ] {
            assert_eq!(own(src, shape), want, "{src}");
        }
        for (kind, shape) in [
            ("hierarchical", "hierarchy"),
            ("sequence", "sequence-diagram"),
        ] {
            let s = settled(&format!("x: {{shape: Cloud; layout: {kind}; a -> b}}"));
            assert_eq!(s.on("", "x").0, format!("shape={shape}"));
            let x = shapes(&s.c, s.root)["x"];
            let shown = s.newer.text(&s.c, s.root, x, SHOWN);
            assert_eq!(shown.as_deref(), Some("cloud"));
        }
        let s = settled("*.y.layout: grid {rows: 1}\nx: {y: {a}}\nz: {b}");
        assert!(!shapes(&s.c, s.root).contains_key("z.y"));
        let s = settled("a\nlayers: {l: {layout: sequence; a -> b}}");
        assert_eq!(s.on("layers.l", "").0, "shape=sequence-diagram");
        assert_eq!(s.on("", "").0, "");
        for (kind, tala) in [
            ("orthogonal", true),
            ("Cycle", true),
            ("hierarchical", true),
            ("grid", false),
            ("auto", false),
        ] {
            let s = settled(&format!("x: {{layout: {kind}; a}}"));
            assert_eq!(s.newer.needs_tala.is_some(), tala, "{kind}");
            assert_eq!(s.newer.engine_missing(None), None);
            assert_eq!(s.newer.engine_missing(Some("tala")), None);
            assert_eq!(s.newer.engine_missing(Some("elk")).is_some(), tala);
        }
        for (value, notes) in [("true", 0), ("false", 1)] {
            let s = settled(&format!("shape: hierarchy {{orthogonal: {value}}}\na -> b"));
            assert_eq!(s.on("", "").0, "shape=hierarchy");
            assert_eq!(s.newer.idle.len(), notes, "{value}");
        }
    }

    #[test]
    fn options_from_every_place_come_together() {
        let grid = |rows: Option<usize>, columns: Option<usize>, gap: f64, padding: f64| Arrange {
            shape: Shape::Grid {
                map: Vec::new(),
                rows,
                columns,
                by_row: true,
                widths: vec![Track::Auto],
                heights: vec![Track::Auto],
            },
            gap: [gap; 2],
            padding: [padding; 2],
        };
        for (src, want) in [
            (
                "k: {layout: grid {rows: 1; padding: 3}; a; b}\nk.layout.gap: 5",
                grid(Some(1), None, 5.0, 3.0),
            ),
            (
                "classes.g.layout: grid {columns: 1}\nk: {class: g; layout.gap: 5; a}",
                grid(None, Some(1), 5.0, 5.0),
            ),
            (
                "*: {layout: grid {rows: 1; padding: 0}}\nk: {layout.gap: 4; a}",
                grid(Some(1), None, 4.0, 0.0),
            ),
            (
                "k: {layout: grid {padding: 2}; grid-rows: 3; a}",
                grid(Some(3), None, 40.0, 2.0),
            ),
            (
                "k: {grid-gap: 7; layout: grid {padding: 2; gap: 8}; a}",
                grid(None, None, 8.0, 2.0),
            ),
            (
                "k: {layout: grid {padding: 2; gap: 8}; grid-gap: 7; a}",
                grid(None, None, 7.0, 2.0),
            ),
            (
                "vars: {l: grid; n: 2}\nk.layout: ${l} {padding: ${n}}\nk.a",
                grid(None, None, 40.0, 2.0),
            ),
            (
                "vars: {t: {layout: grid {padding: 6}}}\nk: {...${t}; a}",
                grid(None, None, 40.0, 6.0),
            ),
            (
                "vars: {t: {layout: {gap: 6}}}\nk: {layout: grid {padding: 2}; ...${t}; a}",
                grid(None, None, 6.0, 2.0),
            ),
            (
                "k: {...@grid; layout.gap: 5}",
                grid(Some(1), None, 5.0, 3.0),
            ),
            ("k: @grid\nk.layout.rows: 2", grid(Some(2), None, 40.0, 3.0)),
            (
                "k: {layout: cycle {start: left}; a}\nk.layout: grid {padding: 9}",
                grid(None, None, 40.0, 9.0),
            ),
            (
                "k: {layout: grid {padding: 9; rows: 2; rows: null}; a}",
                grid(None, None, 40.0, 9.0),
            ),
        ] {
            let s = settled(src);
            assert_eq!(s.on("", "k").1, Some(&want), "{src}");
            assert!(!shapes(&s.c, s.root).contains_key("k.layout"), "{src}");
        }
        let gone = "k: {layout: grid {padding: 9}; a}\nk.layout: null";
        assert_eq!(own(gone, "k"), "");
        assert_eq!(
            own("*.layout: grid {rows: 1}\nk: {layout: null; a}", "k"),
            ""
        );
        assert_eq!(own("\"layout\": Page\n\"layout\" -> a\nk: {b}", "k"), "");
    }

    #[test]
    fn a_new_shape_keeps_the_layout_and_a_new_layout_drops_the_old_options() {
        let s = settled(
            "x: {shape: page; layout: grid {columns: 2}; a; b}\nsteps: {1: {x.shape: cloud}; 2: {x.layout: sequence}}",
        );
        for (board, shape) in [("", "shape=page"), ("steps.1", "shape=cloud")] {
            let (own, grid) = s.on(board, "x");
            assert!(own.ends_with(shape), "{own}");
            assert!(matches!(
                &grid.unwrap().shape,
                Shape::Grid {
                    columns: Some(2),
                    ..
                }
            ));
        }
        for (src, want) in [
            (
                "x: {shape: page; layout: grid {columns: 2}; a}\n*.shape: oval",
                "grid-gap=7130000000000 grid-rows=1 shape=page",
            ),
            (
                "x: {layout: sequence {gap: 10}; a}\nx.layout: grid {rows: 1}",
                "grid-gap=40 grid-rows=1",
            ),
            (
                "x: {layout: grid {gap: 10}; a}\nx.layout: grid {rows: 1}",
                "grid-gap=10 grid-rows=1",
            ),
            (
                "vars: {l: grid}\nx: {layout: ${l}; layout.rows: 1; a}",
                "grid-gap=40 grid-rows=1",
            ),
        ] {
            assert_eq!(own(src, "x"), want, "{src}");
        }
    }

    #[test]
    fn the_members_of_a_cycle_stand_in_the_order_of_d2() {
        let ring = "a -> b -> c -> d -> a";
        for (src, want) in [
            (format!("x -> s.b\ns: {{layout: cycle; {ring}}}"), "abcd"),
            (
                format!("x -> s.a\ns.c -> y\ns: {{layout: cycle; {ring}}}"),
                "abcd",
            ),
            (format!("s: {{layout: cycle; b; a; c; d; {ring}}}"), "bacd"),
            (
                format!("x -> s.c\ns: {{layout: cycle; {ring}; b: B}}"),
                "bacd",
            ),
            (
                format!("s.c.style.fill: red\ns: {{layout: cycle; {ring}}}"),
                "abcd",
            ),
            (
                format!("s: {{layout: cycle; {ring}; c.style.fill: red}}"),
                "abcd",
            ),
            ("x -> s.b\ns: {layout: cycle; a; b; c; d}".into(), "abcd"),
            (
                "x -> s.c\ns.b\ns: {layout: cycle; a; b; c; d}".into(),
                "bacd",
            ),
            ("s.d -> s.b\ns: {layout: cycle; a; b; c; d}".into(), "abcd"),
            (
                "s: {layout: cycle; a -> c; b; c -> d; d -> b}".into(),
                "bacd",
            ),
            ("s: {layout: cycle; a -> c; b -> a; c -> d}".into(), "acbd"),
            ("s: {layout: cycle; a -> b; c; b -> d}".into(), "cabd"),
            ("s: {layout: cycle; a.k -> b.k; c -> d}".into(), "abcd"),
            ("x -> s.b.k\ns: {layout: cycle; a; b; c; d}".into(), "abcd"),
            (
                "x -> s.d\nx -> s.b\ns: {layout: cycle; a -> c}".into(),
                "acdb",
            ),
            (
                "s: {layout: cycle; a -> c}\nx -> s.d\nx -> s.b".into(),
                "acdb",
            ),
            (format!("s.(d -> b)\ns: {{layout: cycle; {ring}}}"), "dbac"),
            ("x -> s.b\ns: @ring".into(), "abcd"),
            ("x -> s.b\ns: {...@ring}".into(), "abcd"),
            (
                format!(
                    "x -> s.b\ns: {{layout: cycle; {ring}}}\nscenarios: {{q: {{s.a.style.fill: red}}}}"
                ),
                "abcd",
            ),
            (
                format!(
                    "x -> s.b\ns: {{layout: cycle; {ring}}}\nsteps: {{q: {{s.a.style.fill: red}}}}"
                ),
                "abcd",
            ),
        ] {
            let s = settled(&src);
            for (board, _) in compiler::board_targets(&s.c, s.root) {
                let order = match s.on(&board, "s").1.map(|a| &a.shape) {
                    Some(Shape::Cycle { order, .. }) => order.concat(),
                    other => panic!("{other:?}"),
                };
                assert_eq!(order, want, "{board}: {src}");
            }
        }
    }

    #[test]
    fn a_step_changes_only_what_it_names() {
        let s = settled(
            "layout: grid {map: | a b |; gap: 5}\na; b\nsteps: {\n 1: {layout.map: | b a |}\n 2: {layout: cycle}\n 3: {layout: null}\n 4: {layout: grid {map: | a b |}}\n}\n",
        );
        let map = |a: &str| match s.on(a, "").1.map(|a| (&a.shape, a.gap)) {
            Some((Shape::Grid { map, .. }, gap)) => {
                let names = map[0].iter().map(|n| n.clone().unwrap());
                (names.collect::<String>(), gap[0])
            }
            Some((Shape::Cycle { .. }, _)) => ("cycle".into(), 0.0),
            None => ("none".into(), 0.0),
        };
        assert_eq!(map(""), ("ab".into(), 5.0));
        assert_eq!(map("steps.1"), ("ba".into(), 5.0));
        assert_eq!(map("steps.2"), ("cycle".into(), 0.0));
        assert_eq!(map("steps.3"), ("none".into(), 0.0));
        assert_eq!(map("steps.4"), ("ab".into(), 40.0));
        assert_eq!(s.newer.arranged.len(), 4, "equal ones share a mark");
    }

    fn problems(src: &str) -> Vec<(String, String)> {
        let open: Opener = Arc::new(|p: &str| Err(format!("cannot open {p}")));
        let all = check(src, open).into_iter().filter(|p| !p.warning);
        all.map(|p| (p.message, src[p.span].to_owned())).collect()
    }

    #[test]
    fn what_a_layout_cannot_take_is_refused_like_in_the_original() {
        for (src, why, at) in [
            (
                "layout: gird { rows: 2 }\na",
                "unknown layout \"gird\" (expected auto, hierarchical, orthogonal, grid, cycle or sequence). Quote \"layout\" to use it as an object name",
                "gird",
            ),
            ("layout.gap: 2\na", NO_KIND, "layout"),
            ("*.layout.columns: 1\nx: {a; b}", NO_KIND, "layout"),
            (
                "x: { layout: cycle { start: 999 }; a }",
                "layout.start must be auto or top or right or bottom or left",
                "999",
            ),
            (
                "layout: cycle { hub: a }\na",
                "unknown cycle layout option \"hub\"",
                "hub: a",
            ),
            (
                "layout: grid { center: true }\na",
                "unknown grid layout option \"center\"",
                "center: true",
            ),
            (
                "vars: {t: {layout: grid {colums: 2}}}\nk: {...${t}; a}",
                "unknown grid layout option \"colums\"",
                "colums: 2",
            ),
            (
                "layout: hierarchical { orthogonal: maybe }\na",
                "layout.orthogonal must be true or false",
                "maybe",
            ),
            (
                "layout: cycle\ngrid-rows: 2\na",
                "layout \"cycle\" conflicts with an existing grid or hierarchy declaration",
                "layout: cycle",
            ),
            (
                "x: {shape: hierarchy; layout: grid; a}",
                "layout \"grid\" conflicts with an existing grid or hierarchy declaration",
                "layout: grid",
            ),
            (
                "x: {shape: sequence_diagram; layout: grid; a}",
                "layout cannot be set alongside shape \"sequence_diagram\". Use layout: sequence on its own",
                "layout: grid",
            ),
            (
                "x: {shape: class; layout: grid; a}",
                "layout cannot be set on shape \"class\"",
                "layout: grid",
            ),
            (
                "layout: sequence { gap: 2.5 }\na",
                "non-integer gap \"2.5\": strconv.Atoi: parsing \"2.5\": invalid syntax",
                "2.5",
            ),
            (
                "layout: sequence { vertical-gap: -3 }\na",
                "vertical-gap must be a non-negative integer: \"-3\"",
                "-3",
            ),
            (
                "layout: sequence { numbered: x }\na",
                "layout.numbered must be paired or inline or filled or tinted or true or false",
                "x",
            ),
            (
                "layout: grid { rows: 2 }\na\nsteps: {1: {layout.rows: many}}",
                "non-integer rows \"many\": strconv.Atoi: parsing \"many\": invalid syntax",
                "many",
            ),
            (
                "layout: grid { padding: 2 }\na",
                "layout.padding requires a named grid. Use --pad for space around the entire diagram",
                "2",
            ),
            (
                "layout: cycle {center: nope}\na",
                "cycle layout.center \"nope\" must name a direct child other than a port",
                "center: nope",
            ),
            (
                "layout: cycle\na\nt: {near: top-center}",
                "near cannot be used on a direct child of a cycle layout",
                "top-center",
            ),
            (
                "grid-map: |\n a b\n|\ngrid-rows: 2\na; b",
                "grid-map cannot be combined with grid-rows or grid-columns. The map determines both dimensions.",
                "grid-rows: 2",
            ),
            (
                "grid-map: |\n a b\n|\nlayout: grid {map: |\n b a\n|}\na; b",
                "layout.map cannot be combined with rows, columns or grid-map",
                "map: |\n b a\n|",
            ),
            (
                "layout: grid {map: |\n a b\n|}\na; b\nb -> c",
                "grid-map has no position for c. Add it to the map or move it outside this grid.",
                "b -> c",
            ),
            (
                "x: {layout: cycle; a: {width: fit}; b}",
                "width: fit can only be used on a grid cell",
                "width: fit",
            ),
        ] {
            assert_eq!(problems(src), [(why.to_owned(), at.to_owned())], "{src}");
        }
        let class = "grid-map declares children and cannot appear in a class. Set it on the container instead.";
        for src in [
            "classes.g: {layout: grid {map: | u v |}}\na",
            "classes.g: {layout: grid {map: | u v |}}\ns: {class: g; u; v}",
            "classes.g: {grid-map: | u v |}\ns: {class: g; u; v}",
            "classes: {g.layout.map: | u v |}\ns: {class: g; u; v; layout: grid}",
        ] {
            let all = problems(src);
            assert_eq!(all.len(), 1, "{src}: {all:?}");
            assert_eq!(all[0].0, class, "{src}");
            assert!(
                ["layout", "grid-map: | u v |"].contains(&all[0].1.as_str()),
                "{all:?}"
            );
        }
        for fine in [
            "x: {layout: grid {columns: 1}; a; b}\nx.*.width: fit\n*.height: fit",
            "x: {grid-rows: 2; a: {width: fit}; b}",
            "x: {grid-gap: 4; layout: cycle; a -> b}",
            "classes: {g: {layout.columns: 1}}\nx: {a; b}",
            "classes: {g: {layout: grid}}\nx: {class: g; layout.columns: 1; a; b}",
            "layout: grid\ngrid-rows: 2\na; b",
            "layout: grid {map: |\n a b\n|}\na; b; c\nc: null",
        ] {
            assert_eq!(problems(fine), [], "{fine}");
        }
    }

    #[test]
    fn a_map_for_many_shapes_has_a_limit() {
        let names = |n: usize| (0..n).map(|i| format!("a{i} ")).collect::<String>();
        let shapes = |n: usize| (0..n).map(|i| format!("s{i}\n")).collect::<String>();
        let glob = |n: usize| format!("*.layout: grid {{map: | {}|}}\n{}", names(100), shapes(n));
        let all = problems(&glob(101));
        assert_eq!(
            all[0].0,
            "glob expansion exceeds limit of 10000 created fields"
        );
        assert!(all[0].1.starts_with("| a0 a1"), "{}", all[0].1);
        assert_eq!(problems(&glob(100)), []);
        let own = |i| format!("s{i}.layout: grid {{map: | {}|}}\n", names(100));
        assert_eq!(problems(&(0..101).map(own).collect::<String>()), []);
        let own = |i| format!("s{i}: {{class: g; layout.gap: {i}; a}}\n");
        let used = (0..80).map(own).collect::<String>();
        let class = format!("classes.g.layout: grid {{widths: {}}}\n", "1 ".repeat(9000));
        let all = problems(&(class + &used));
        assert!(all[0].0.contains("too large"), "{all:?}");
    }

    #[test]
    fn a_map_creates_the_shapes_it_names() {
        for src in [
            "layout: grid {map: |\n A b\n a _\n|}\na",
            "grid-map: |\n A b\n a _\n|\nb",
        ] {
            let s = settled(src);
            assert!(s.newer.wrong.is_empty(), "{src}");
            let mut all: Vec<_> = shapes(&s.c, s.root).into_keys().collect();
            all.sort_by_key(|n| n.to_lowercase());
            assert_eq!(all.concat().to_lowercase(), "ab", "{src}");
        }
    }
}
