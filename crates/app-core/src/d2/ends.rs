use super::filters::refs;
use super::layouts::Spot;
use super::newer::{Newer, SHOWN, complain, range, remove};
use super::rank::reserved;
use crate::i18n::tr;
use d2_rs_core::ast::{Child, Error, Node as _, Range, ScalarBox, Shared};
use d2_rs_core::ir::{self, EdgeId, Node, NodeId};
use d2_rs_language::compiler::{Compiler, GraphCompileError};
use std::collections::{HashMap, HashSet};

pub(super) const TIED: &str = "cannot reference a connection that itself has a connection endpoint";
pub(super) const LINE: &str = "d2-line-\u{2063}";
pub const PORT: &str = "port";
pub const SIDE: &str = "shape.side";
pub const MARK: &str = "shape.icon";
pub(super) const SIDES: [&str; 5] = ["auto", "left", "right", "top", "bottom"];
pub(super) const MARKS: [&str; 3] = ["square", "tab", "none"];
const HOSTS: [&str; 6] = ["", "rectangle", "square", "diamond", "code", "hierarchy"];
const GRID: [&str; 2] = ["grid-rows", "grid-columns"];
const SEQUENCE: &str = "sequence-diagram";
const MAX_PARTS: usize = 1 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    Port(NodeId),
    Line(NodeId),
}

enum Special {
    Port,
    Line(String),
}

type Path = Vec<Option<Child>>;
type Anchors = [Option<Anchor>; 2];
type Lines = HashMap<(NodeId, [Vec<String>; 2]), Vec<NodeId>>;

#[derive(Default)]
pub struct Ends {
    special: HashMap<NodeId, Special>,
    ports: HashMap<NodeId, Vec<NodeId>>,
    tied: HashMap<NodeId, Anchors>,
}

impl Ends {
    pub fn ports(&self, c: &Compiler, owner: NodeId) -> &[NodeId] {
        let map = c.arena.map(owner);
        let all = map.and_then(|m| self.ports.get(&m));
        all.map_or(&[], Vec::as_slice)
    }

    pub fn tied(&self, connection: NodeId) -> Anchors {
        self.tied.get(&connection).copied().unwrap_or_default()
    }

    pub(super) fn note(&mut self, c: &Compiler, id: NodeId, port: bool) {
        let Node::Field(f) = c.arena.node(id) else {
            return;
        };
        let line = f.name.with_scalar_bytes(|b| b.starts_with(LINE.as_bytes()));
        let word = |p| matches!(c.arena.node(p), Node::Field(f) if reserved(f));
        let shape = || !word(id) && !c.arena.parent_field(id).is_some_and(word);
        let there = |m| match c.arena.node(m) {
            Node::Map(m) => m.fields.iter().flatten().any(|f| *f == id),
            _ => false,
        };
        if (line || port) && shape() && c.arena.parent_map(id).is_some_and(there) {
            let special = match line {
                true => Special::Line(f.name.scalar_string()[LINE.len()..].to_owned()),
                false => Special::Port,
            };
            self.special.insert(id, special);
        }
    }
}

fn fields(c: &Compiler, map: NodeId) -> Vec<NodeId> {
    let shape = |f: &NodeId| matches!(c.arena.node(*f), Node::Field(f) if !reserved(f));
    match c.arena.node(map) {
        Node::Map(m) => m.fields.iter().flatten().copied().filter(shape).collect(),
        _ => Vec::new(),
    }
}

fn edges(c: &Compiler, map: NodeId) -> &[NodeId] {
    match c.arena.node(map) {
        Node::Map(m) => m.edges.as_deref().unwrap_or_default(),
        _ => &[],
    }
}

struct Scope {
    map: NodeId,
    path: Path,
    above: Option<usize>,
}

fn scopes(
    c: &Compiler,
    special: &HashMap<NodeId, Special>,
    board: NodeId,
    left: &mut usize,
) -> Option<Vec<Scope>> {
    let mut out = Vec::new();
    out.extend(c.arena.map(board).map(|map| Scope {
        map,
        path: Path::new(),
        above: None,
    }));
    let mut i = 0;
    while let Some(s) = out.get(i) {
        let (map, path) = (s.map, s.path.clone());
        for id in fields(c, map) {
            if let Node::Field(f) = c.arena.node(id)
                && let Some(map) = c.arena.map(id)
                && !special.contains_key(&id)
            {
                *left = left.checked_sub(path.len() + 1)?;
                out.push(Scope {
                    map,
                    path: [&path[..], &[f.name.unbox()]].concat(),
                    above: Some(i),
                });
            }
        }
        i += 1;
    }
    Some(out)
}

fn ends(id: &EdgeId) -> [Vec<String>; 2] {
    let mut ends = [&id.src_path, &id.dst_path].map(|p| names_of(p.as_deref().unwrap_or_default()));
    ends.sort();
    ends
}

fn lines(c: &Compiler, all: impl Iterator<Item = (NodeId, NodeId)>) -> Lines {
    let mut out = Lines::new();
    for (map, edge) in all {
        if let Node::Edge(e) = c.arena.node(edge)
            && let Some(id) = &e.id
        {
            out.entry((map, ends(&id.read()))).or_default().push(edge);
        }
    }
    out
}

fn names_of(path: &[Option<Child>]) -> Vec<String> {
    path.iter().map(name).collect()
}

fn name(part: &Option<Child>) -> String {
    let text = ScalarBox::from_child(part.clone()).scalar_string();
    text.to_lowercase()
}

fn shared(a: &[Option<Child>], b: &[Option<Child>]) -> usize {
    let same = |(a, b): &(&Option<Child>, &Option<Child>)| name(a) == name(b);
    a.iter().zip(b).take_while(same).count()
}

fn within(path: &[Option<Child>], above: &[Option<Child>]) -> bool {
    path.len() > above.len() && shared(path, above) == above.len()
}

fn single(text: &str) -> Option<EdgeId> {
    let key = d2_rs_language::parse_map_key(text.as_bytes()).ok()?;
    let mut ids = ir::new_edge_ids(&key)?;
    let id = ids.pop()?;
    (ids.is_empty() && !id.glob).then_some(id)
}

fn shown(text: &str) -> String {
    text.replace(LINE, "").replace('\'', "")
}

enum Fail {
    Gone,
    Wrong(String),
}

struct View<'a> {
    c: &'a Compiler,
    out: &'a Newer,
    board: (usize, NodeId),
    special: &'a HashMap<NodeId, Special>,
    scopes: &'a [Scope],
    names: HashMap<(NodeId, String), NodeId>,
    at: HashMap<Vec<String>, usize>,
    sequence: Vec<bool>,
    lines: Lines,
    holders: HashMap<NodeId, Vec<usize>>,
}

struct Change {
    board: usize,
    at: usize,
    home: usize,
    edge: NodeId,
    paths: [Path; 2],
    ends: Anchors,
}

impl<'a> View<'a> {
    fn new(
        (c, out): (&'a Compiler, &'a Newer),
        board: (usize, NodeId),
        special: &'a HashMap<NodeId, Special>,
        scopes: &'a [Scope],
    ) -> Self {
        let (mut names, mut at) = (HashMap::new(), HashMap::new());
        let mut holders: HashMap<NodeId, Vec<usize>> = HashMap::new();
        let mut sequence: Vec<bool> = Vec::new();
        for (i, s) in scopes.iter().enumerate() {
            at.entry(names_of(&s.path)).or_insert(i);
            let shape = out.text(c, board.1, s.map, "shape");
            let own = shape.is_some_and(|t| t.to_lowercase().replace('_', "-") == SEQUENCE);
            sequence.push(own || s.above.is_some_and(|a| sequence[a]));
            for id in fields(c, s.map) {
                if let Node::Field(f) = c.arena.node(id) {
                    names.entry((s.map, name(&f.name.unbox()))).or_insert(id);
                }
            }
            for e in edges(c, s.map) {
                holders.entry(*e).or_default().push(i);
            }
        }
        let own = |s: &'a Scope| edges(c, s.map).iter().map(|e| (s.map, *e));
        Self {
            c,
            out,
            board,
            special,
            scopes,
            names,
            at,
            sequence,
            lines: lines(c, scopes.iter().flat_map(own)),
            holders,
        }
    }

    fn closed(&self, path: &[Option<Child>]) -> bool {
        let given = |s: &Scope, k: &str| self.out.text(self.c, self.board.1, s.map, k).is_some();
        self.at.get(&names_of(path)).is_some_and(|i| {
            let s = &self.scopes[*i];
            let above = s.above.map(|i| &self.scopes[i]);
            let around = [Some(s), above].into_iter().flatten();
            given(s, "near") || around.into_iter().any(|s| GRID.iter().any(|k| given(s, k)))
        })
    }

    fn in_sequence(&self, path: &[Option<Child>]) -> bool {
        let names = names_of(path);
        let mut up = (0..=names.len()).rev();
        let nearest = up.find_map(|n| self.at.get(&names[..n]));
        nearest.is_some_and(|i| self.sequence[*i])
    }

    fn chain(&self, mut map: NodeId, path: &[Option<Child>]) -> Vec<NodeId> {
        let mut out = Vec::new();
        for part in path {
            let Some(&f) = self.names.get(&(map, name(part))) else {
                break;
            };
            out.push(f);
            match self.c.arena.map(f) {
                Some(m) => map = m,
                None => break,
            }
        }
        out
    }

    fn written(&self, edge: NodeId, last: bool) -> bool {
        let Node::Edge(e) = self.c.arena.node(edge) else {
            return false;
        };
        e.references.iter().flatten().any(|r| {
            let r = r.read();
            let context = r.context.as_ref().map(|c| c.read());
            let edge = context.as_ref().and_then(|c| c.edge.as_ref());
            let own = edge.and_then(|e| {
                let e = e.read();
                let path = if last { &e.dst } else { &e.src };
                Some(path.as_ref()?.read().children())
            });
            let line = |p: &Child| name(&Some(p.clone())).starts_with(LINE);
            own.is_some_and(|p| p.last().is_some_and(line))
        })
    }

    fn meant(&self, map: NodeId, id: &EdgeId) -> Vec<NodeId> {
        let a = &self.c.arena;
        let Ok(r) = id.resolve(a, map) else {
            return Vec::new();
        };
        let common = r.common.as_deref().unwrap_or_default();
        let on = self.chain(r.map, common);
        let whole = on.len() == common.len();
        let map = on.last().map_or(Some(r.map), |f| a.map(*f));
        let found = map
            .filter(|_| whole)
            .and_then(|m| self.lines.get(&(m, ends(&r.id))));
        let same = |n: &NodeId| match a.node(*n) {
            Node::Edge(e) => e.id.as_ref().is_some_and(|e| e.read().matches(&r.id)),
            _ => false,
        };
        found.into_iter().flatten().copied().filter(same).collect()
    }

    fn host(&self, map: NodeId, path: &[Option<Child>], id: &EdgeId) -> Option<(usize, NodeId)> {
        let host = *self.meant(map, id).first()?;
        let near = self.holders.get(&host)?.iter();
        let at = near.max_by_key(|i| shared(&self.scopes[**i].path, path))?;
        Some((*at, host))
    }

    fn tied(&self, edge: NodeId) -> bool {
        let Node::Edge(e) = self.c.arena.node(edge) else {
            return false;
        };
        let line = |p: &Option<Vec<Option<Child>>>| {
            let last = p.iter().flatten().last();
            last.is_some_and(|p| name(p).starts_with(LINE))
        };
        e.id.as_ref().is_some_and(|id| {
            let id = id.read();
            line(&id.src_path) || line(&id.dst_path)
        })
    }

    fn end(
        &self,
        (at, edge): (usize, NodeId),
        last: bool,
    ) -> Result<(Vec<Path>, Option<Anchor>), Fail> {
        let wrong = |why: &str| Err(Fail::Wrong(why.to_owned()));
        let s = &self.scopes[at];
        let way = match self.c.arena.node(edge) {
            Node::Edge(e) => e.id.as_ref().and_then(|id| {
                let id = id.read();
                if last {
                    id.dst_path.clone()
                } else {
                    id.src_path.clone()
                }
            }),
            _ => None,
        };
        let way = way.unwrap_or_default();
        let on = self.chain(s.map, &way);
        let full = [&s.path[..], &way].concat();
        let special = |f: &NodeId| self.special.contains_key(f);
        let Some(k) = on.iter().position(special) else {
            return Ok((vec![full], None));
        };
        let above = &full[..s.path.len() + k];
        let deeper = k + 1 < way.len();
        match &self.special[&on[k]] {
            Special::Port if deeper || above.is_empty() => Err(Fail::Gone),
            Special::Port if self.in_sequence(above) => {
                wrong("sequence diagram messages can only connect actors or spans")
            }
            Special::Port => Ok((vec![above.to_vec()], Some(Anchor::Port(on[k])))),
            Special::Line(_) if !self.written(edge, last) => Err(Fail::Gone),
            Special::Line(text) => {
                let map = k.checked_sub(1).and_then(|k| self.c.arena.map(on[k]));
                let map = map.unwrap_or(s.map);
                let id = single(text);
                let found = id.as_ref().and_then(|id| self.host(map, above, id));
                if self.in_sequence(above) {
                    return wrong("connection endpoints are not supported in sequence diagrams");
                }
                let Some((host_at, host)) = found.filter(|_| !deeper) else {
                    return wrong(&format!(
                        "connection endpoint {} does not exist on this board",
                        shown(text)
                    ));
                };
                if self.tied(host) {
                    return wrong(TIED);
                }
                let mut ends = self.end((host_at, host), last)?.0;
                ends.extend(self.end((host_at, host), !last)?.0);
                Ok((ends, Some(Anchor::Line(host))))
            }
        }
    }

    fn tie(&self, at: usize, edge: NodeId) -> Result<Option<Change>, Fail> {
        let (from, a) = self.end((at, edge), false)?;
        let (to, b) = self.end((at, edge), true)?;
        if a.is_none() && b.is_none() {
            return Ok(None);
        }
        if let (Some(Anchor::Line(a)), Some(Anchor::Line(b))) = (a, b)
            && a == b
        {
            let why = "a branch must reference two different connections";
            return Err(Fail::Wrong(why.to_owned()));
        }
        let all: Vec<[&Path; 2]> = from
            .iter()
            .flat_map(|s| to.iter().map(move |d| [s, d]))
            .collect();
        let apart = |[s, d]: &&[&Path; 2]| shared(s, d) < s.len().min(d.len());
        let best = all.iter().find(apart).or(all.first());
        let Some(mut paths) = best.map(|p| p.map(Clone::clone)) else {
            return Err(Fail::Gone);
        };
        for (k, end) in [a, b].into_iter().enumerate() {
            if end.is_some() && within(&paths[1 - k], &paths[k]) && self.closed(&paths[k]) {
                paths[k] = paths[1 - k].clone();
            }
        }
        let mut home = at;
        while !paths.iter().all(|p| within(p, &self.scopes[home].path)) {
            home = self.scopes[home].above.ok_or(Fail::Gone)?;
        }
        Ok(Some(Change {
            board: self.board.0,
            at,
            home,
            edge,
            paths,
            ends: [a, b],
        }))
    }
}

fn formatted(c: &Compiler, port: NodeId) -> bool {
    let label = c.arena.map(port);
    let label = label.and_then(|m| c.arena.get_field_unquoted(m, &["label"]));
    let value = label.or(Some(port)).and_then(|f| c.arena.primary(f));
    matches!(value.map(|v| c.arena.node(v)), Some(Node::Scalar(s)) if s.value.block_string.is_some())
}

fn check(view: &View<'_>, scope: &Scope, port: NodeId) -> Vec<(Range, String)> {
    let (c, out, board) = (view.c, view.out, view.board.1);
    let field = |path: &[&str]| c.arena.get_field_unquoted(c.arena.map(port)?, path);
    let own = |path: &[&str]| {
        let f = field(path)?;
        let direct = refs(c, f).iter().any(|r| !r.glob);
        direct.then(|| Spot::last(c, f))
    };
    let at = own(&["shape"]).map(|s| s.key);
    let at = at.or_else(|| range(c, port)).unwrap_or_default();
    let mut found = Vec::new();
    let mut wrong = |at: Range, why: &str| found.push((at, why.to_owned()));
    if scope.above.is_none() {
        wrong(at, "a port must be declared inside a shape");
        return found;
    }
    if view.in_sequence(&scope.path) {
        wrong(at, "ports are not supported inside sequence diagrams");
        return found;
    }
    let given = |path| out.text(c, board, scope.map, path);
    let shape = given(SHOWN).or_else(|| given("shape")).unwrap_or_default();
    let shape = shape.to_lowercase();
    if !HOSTS.contains(&shape.as_str()) {
        let why = format!("shape \"{shape}\" cannot have ports");
        wrong(at.clone(), &why);
    }
    let children = c.arena.map(port).map(|m| fields(c, m));
    if children.is_some_and(|f| !f.is_empty()) {
        wrong(at, "ports cannot have children");
    }
    if let Some(s) = own(&["near"]) {
        let why = "a port cannot use near. Use shape.side to select its side";
        wrong(s.value, why);
    }
    for (path, why) in [
        (
            &["icon"][..],
            "a port cannot use icon directly. Use shape.icon to choose square, tab or none",
        ),
        (&["label", "near"], "a port cannot use label.near"),
        (&["grid-rows"], "a port cannot be a grid"),
        (&["grid-columns"], "a port cannot be a grid"),
        (&["width"], "a port cannot use width"),
        (&["height"], "a port cannot use height"),
        (
            &["style", "3d"],
            "key \"3d\" can only be applied to squares, rectangles, and hexagons",
        ),
        (
            &["style", "double-border"],
            "key \"double-border\" can only be applied to squares, rectangles, circles, ovals",
        ),
    ] {
        if let Some(s) = own(path) {
            wrong(s.key, why);
        }
    }
    found
}

pub(super) fn settle(
    c: &mut Compiler,
    out: &mut Newer,
    root: NodeId,
    boards: &[NodeId],
    stop: &dyn Fn() -> bool,
) {
    let special = std::mem::take(&mut out.ends.special);
    if special.is_empty() {
        return;
    }
    let used = c.variable_expansion_usage().1;
    let others = match c.validate_graph_materialization(root) {
        Err(GraphCompileError::InvalidAttributes(e)) => e,
        Err(e) => vec![Error {
            message: e.to_string(),
            ..Default::default()
        }],
        Ok(()) => Vec::new(),
    };
    c.restore_variable_expansion_used(used);
    let mut left = MAX_PARTS;
    let all = boards.iter().map(|b| scopes(c, &special, *b, &mut left));
    let Some(all) = all.collect::<Option<Vec<_>>>() else {
        let message = tr("the diagram is nested too deeply").to_owned();
        out.wrong.push(Error {
            message,
            ..Default::default()
        });
        return;
    };
    let (mut changes, mut gone) = (Vec::new(), Vec::new());
    let (mut wrong, mut idle) = (Vec::new(), Vec::new());
    let mut sitting = HashMap::new();
    for (b, scopes) in all.iter().enumerate() {
        if stop() {
            return;
        }
        let (c, out) = (&*c, &*out);
        let view = View::new((c, out), (b, boards[b]), &special, scopes);
        for (at, s) in scopes.iter().enumerate() {
            if stop() {
                return;
            }
            let is_port = |f: &NodeId| matches!(special.get(f), Some(Special::Port));
            let ports: Vec<NodeId> = fields(c, s.map).into_iter().filter(is_port).collect();
            for &p in &ports {
                wrong.extend(check(&view, s, p));
                if formatted(c, p) {
                    idle.push(p);
                }
            }
            if !ports.is_empty() {
                sitting.insert(s.map, ports);
            }
            for &e in edges(c, s.map) {
                match view.tie(at, e) {
                    Ok(change) => changes.extend(change),
                    Err(Fail::Gone) => gone.push((s.map, e)),
                    Err(Fail::Wrong(why)) => {
                        wrong.push((range(c, e).unwrap_or_default(), why));
                    }
                }
            }
        }
    }
    out.ends.ports = sitting;
    if wrong.is_empty() {
        out.wrong.extend(others);
    }
    let mut told = HashSet::new();
    for (range, why) in wrong {
        let message = format!("{range}: {why}");
        if told.insert(message.clone()) {
            out.wrong.push(Error { range, message });
        }
    }
    let why = tr("a port shows its label as plain text");
    out.idle.extend(idle.iter().map(|p| complain(c, *p, why)));
    let mut moved: HashMap<NodeId, NodeId> = HashMap::new();
    let mut front: HashMap<NodeId, usize> = HashMap::new();
    for x in changes {
        let (from, to) = (&all[x.board][x.at], &all[x.board][x.home]);
        if x.at == x.home && out.ends.tied.contains_key(&x.edge) {
            continue;
        }
        let Node::Edge(e) = c.arena.node(x.edge) else {
            continue;
        };
        let Some(mut id) = e.id.as_ref().map(|id| id.read().clone()) else {
            continue;
        };
        let [src, dst] = x.paths.map(|p| Some(p[to.path.len()..].to_vec()));
        (id.src_path, id.dst_path) = (src, dst);
        let (new, place) = if x.at == x.home {
            (x.edge, take(c, from.map, x.edge).unwrap_or(0))
        } else {
            let at = front.entry(to.map).or_default();
            *at += 1;
            gone.push((from.map, x.edge));
            (c.arena.copy(x.edge, Some(to.map)), *at - 1)
        };
        if let Node::Edge(e) = c.arena.node_mut(new) {
            e.id = Some(Shared::new(id));
        }
        if let Node::Map(m) = c.arena.node_mut(to.map) {
            let edges = m.edges.get_or_insert_default();
            edges.insert(place.min(edges.len()), new);
        }
        moved.insert(x.edge, new);
        out.ends.tied.insert(new, x.ends);
    }
    for end in out.ends.tied.values_mut().flatten().flatten() {
        if let Anchor::Line(host) = end
            && let Some(new) = moved.get(host)
        {
            *host = *new;
        }
    }
    for (map, edge) in gone {
        take(c, map, edge);
    }
    for id in special.into_keys() {
        remove(c, id);
    }
}

fn take(c: &mut Compiler, map: NodeId, edge: NodeId) -> Option<usize> {
    let at = edges(c, map).iter().position(|e| *e == edge)?;
    c.arena.remove_edge(map, at);
    Some(at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::d2::newer::tests::{Settled, settled};
    use crate::d2::newer::{scalar, shapes};
    use crate::d2::{format, prepare};
    use d2_rs_core::ast::Scalar as _;
    use d2_rs_language::compiler;

    impl Settled {
        fn wrong(&self) -> Vec<&str> {
            let all = self.newer.wrong.iter().map(|e| e.message.as_str());
            all.collect()
        }

        fn drawn(&self, board: NodeId) -> (Vec<String>, Vec<String>) {
            assert_eq!(self.wrong(), [""; 0]);
            let g = compiler::lower_graph(&self.c, board).unwrap();
            let nodes = g.nodes().map(|(_, n)| n.external_id.clone()).collect();
            let origins = compiler::graph_edge_origins(&self.c, board);
            let edges = g.edges().zip(origins).map(|((id, _), (ir, _))| {
                let end = |a: Option<Anchor>| match a {
                    None => String::new(),
                    Some(Anchor::Port(p)) => match self.c.arena.node(p) {
                        Node::Field(f) => format!("@{}", f.name.scalar_string()),
                        _ => "?".into(),
                    },
                    Some(Anchor::Line(l)) => {
                        let id = d2_rs_language::ir::edge_id_string(&self.c.arena, l);
                        format!("@{}", String::from_utf8_lossy(&id.scalar_bytes()))
                    }
                };
                let [a, b] = self.newer.ends.tied(ir).map(end);
                format!("{} {a}{b}", d2_rs_core::edge_abs_id(&g, id).unwrap())
            });
            (nodes, edges.collect())
        }

        fn ports(&self, shape: &str) -> Vec<(String, Option<String>)> {
            let owner = shapes(&self.c, self.root)[shape];
            let all = self.newer.ends.ports(&self.c, owner).iter();
            all.map(|p| {
                let Node::Field(f) = self.c.arena.node(*p) else {
                    panic!()
                };
                let side = self.newer.text(&self.c, self.root, *p, SIDE);
                (f.name.scalar_string(), side)
            })
            .collect()
        }
    }

    #[test]
    fn a_port_leaves_the_drawing_and_its_lines_go_to_the_shape() {
        let s = settled(
            "Store -> Orders.place: buy\nOrders: {\n  place: {shape: port; shape.side: left}\n  done: {shape: port {side: right}}\n  Check -> Save -> done\n  place -> Check\n}",
        );
        let (nodes, edges) = s.drawn(s.root);
        assert_eq!(nodes, ["Store", "Orders", "Orders.Check", "Orders.Save"]);
        assert_eq!(
            edges,
            [
                "(Store -> Orders)[0] @place",
                "Orders.(Check -> Save)[0] ",
                "(Orders.Save -> Orders)[0] @done",
                "(Orders -> Orders.Check)[0] @place",
            ]
        );
        let side = |n: &str, s: &str| (n.to_owned(), Some(s.to_owned()));
        assert_eq!(
            s.ports("Orders"),
            [side("place", "left"), side("done", "right")]
        );
    }

    #[test]
    fn a_line_from_a_port_into_its_own_grid_cell_stays_on_the_inner_shape() {
        for src in [
            "grid-rows: 1\nx: {p: {shape: port}; a; p -> a}",
            "x: {grid-columns: 1; p: {shape: port}; a; p -> a}",
            "classes: {g: {grid-rows: 1}}\nx: {class: g; p: {shape: port}; a; p -> a}",
            "x: {near: top-center; p: {shape: port}; a; p -> a}",
        ] {
            let s = settled(src);
            assert_eq!(s.drawn(s.root).1, ["x.(a -> a)[0] @p"], "{src}");
        }
        let s =
            settled("grid-rows: 1\nx: {p.shape: port; a.q.shape: port; a.b; a.b -> p}\ny -> x.p");
        assert_eq!(s.drawn(s.root).1, ["x.a.(b -> b)[0] @p", "(y -> x)[0] @p"]);
    }

    #[test]
    fn a_port_may_come_from_a_class_a_glob_or_a_variable() {
        for src in [
            "classes: {p: {shape: port; shape.side: top}}\nx.a.class: p",
            "x.a: {shape: Port; shape.side: top}",
            "x.a\nx.*: {shape: port; shape.side: top}",
            "vars: {p: {shape: port; shape.side: top}}\nx.a: ${p}",
            "vars: {t: {a: {shape: port; shape.side: top}}}\nx: ${t}\ny: ${t}\ny.a -> x.a",
        ] {
            let s = settled(src);
            assert!(!s.drawn(s.root).0.contains(&"x.a".to_owned()), "{src}");
            assert_eq!(s.ports("x"), [("a".into(), Some("top".into()))], "{src}");
        }
        let s = settled("vars: {t: {a: {shape: port}; b; a -> b}}\nx: ${t}\ny: ${t}");
        assert_eq!(s.drawn(s.root).1, ["(x -> x.b)[0] @a", "(y -> y.b)[0] @a"]);
    }

    #[test]
    fn wrong_ports_are_named_at_their_place() {
        for (src, want) in [
            (
                "a\np.shape: port",
                "2:1: a port must be declared inside a shape",
            ),
            ("x.p: {shape: port; q}", "1:7: ports cannot have children"),
            (
                "x.p: {shape: port}\ny -> x.p.q",
                "1:7: ports cannot have children",
            ),
            (
                "x.p: {shape: port; shape.side: up}",
                "1:26: port shape.side must be auto, left, right, top or bottom",
            ),
            (
                "classes: {c: {shape: port; shape.icon: star}}\nx.p",
                "1:34: port shape.icon must be square, tab or none",
            ),
            (
                "x.p: {shape: port; shape.icon: dot}",
                "1:26: port shape.icon must be square, tab or none",
            ),
            (
                "x: {shape: Circle; p.shape: port}",
                "1:20: shape \"circle\" cannot have ports",
            ),
            (
                "classes: {c: {shape: circle}}\nx: {class: c; p.shape: port}",
                "2:15: shape \"circle\" cannot have ports",
            ),
            (
                "x: {shape: cloud; p.shape: port; layout: hierarchical; a}",
                "1:19: shape \"cloud\" cannot have ports",
            ),
            (
                "x.p: {shape: port; near: top-center}",
                "1:26: a port cannot use near. Use shape.side to select its side",
            ),
            (
                "x.p: {shape: port; icon: ./a.svg}",
                "1:20: a port cannot use icon directly. Use shape.icon to choose square, tab or none",
            ),
            (
                "x.p: hi {shape: port; label.near: top-left}",
                "1:23: a port cannot use label.near",
            ),
            (
                "x.p: {shape: port; grid-rows: 1}",
                "1:20: a port cannot be a grid",
            ),
            (
                "x.p: {shape: port; layout: grid}",
                "1:20: layout cannot be set on shape \"port\"",
            ),
            (
                "x.p: {shape: port; width: 5}",
                "1:20: a port cannot use width",
            ),
            (
                "x: {shape: sequence_diagram; a.p.shape: port}",
                "1:30: ports are not supported inside sequence diagrams",
            ),
            (
                "layout: sequence\na.p.shape: port\na.p -> b",
                "3:1: sequence diagram messages can only connect actors or spans",
            ),
            (
                "layout: sequence\na -> b\n(a -> b)[0] -> c",
                "3:1: connection endpoints are not supported in sequence diagrams",
            ),
            (
                "x: {layout: sequence; a -> b}\nc -> x.(a -> b)[0]",
                "2:1: connection endpoints are not supported in sequence diagrams",
            ),
        ] {
            let s = settled(src);
            assert!(s.wrong().contains(&want), "{src}: {:?}", s.wrong());
        }
        assert!(
            !settled("x.p: {shape: port; style.opacity: 7}")
                .wrong()
                .is_empty()
        );
        for fine in [
            "x: {shape: Rectangle; p: {shape: Port; shape.side: LEFT; shape.icon: Tab}}",
            "x.p: {shape: port; direction: down}",
            "x: |go x := 1 | {p.shape: port}",
            "x: {layout: grid; p.shape: port; a}",
        ] {
            assert_eq!(settled(fine).wrong(), [""; 0], "{fine}");
        }
        for src in [
            "x.p: |md hi | {shape: port}",
            "x.p: {shape: port; label: |latex a |}",
        ] {
            let s = settled(src);
            assert_eq!(s.wrong(), [""; 0], "{src}");
            assert!(s.newer.idle[0].message.contains("plain text"), "{src}");
        }
        assert!(settled("x.p: hi {shape: port}").newer.idle.is_empty());
    }

    #[test]
    fn a_connection_may_end_on_a_connection() {
        for (src, want) in [
            (
                "a -> b\nc -> d\n(a -> b)[0] -> (c -> d)[0]: x",
                "(a -> d)[0] @(a -> b)[0]@(c -> d)[0]",
            ),
            ("a -> b\n(a->b)[0] -> c", "(a -> c)[0] @(a -> b)[0]"),
            ("a -> b\nc -- (a -> b)[0]", "(c -- b)[0] @(a -> b)[0]"),
            ("a -> b\n(a -> b)[0] -> b", "(a -> b)[1] @(a -> b)[0]"),
            (
                "x: {a -> b}\nx.(a -> b)[0] -> c",
                "(x.a -> c)[0] @(a -> b)[0]",
            ),
            (
                "x.a -> x.b\n(x.a -> x.b)[0] -> c",
                "(x.a -> c)[0] @(a -> b)[0]",
            ),
            (
                "a -> b\nx: {c -> _.(a -> b)[0]}",
                "(x.c -> b)[0] @(a -> b)[0]",
            ),
            (
                "a -> b\na -> b\n(a -> b)[1] -> c",
                "(a -> c)[0] @(a -> b)[1]",
            ),
            (
                "\"q (\" -> 'it''s'\n(\"q (\" -> 'it''s')[0] -> c",
                "(\"q (\" -> c)[0] @(\"q (\" -> \"it's\")[0]",
            ),
            (
                "x.p.shape: port\na -> x.p\n(a -> x.p)[0] -> c",
                "(a -> c)[0] @(a -> x)[0]",
            ),
            ("a -> b\n(a -> b)[0] -> [c; d]", "(a -> d)[0] @(a -> b)[0]"),
        ] {
            let s = settled(src);
            let (nodes, edges) = s.drawn(s.root);
            assert_eq!(edges.last().map(String::as_str), Some(want), "{src}");
            assert!(!nodes.concat().contains("d2-line"), "{src}: {nodes:?}");
        }
    }

    #[test]
    fn an_end_on_a_connection_needs_one_that_is_there() {
        let gone = "connection endpoint (a -> b)[0] does not exist on this board";
        for (src, want) in [
            ("a -> b\nc -> x.(a -> b)[0]", format!("2:1: {gone}")),
            ("a -- b\n(a -> b)[0] -> c", format!("2:1: {gone}")),
            (
                "a -> b\n(a -> b)[0] -> c\n(a -> b)[0]: null",
                format!("2:1: {gone}"),
            ),
            (
                "a -> b\n(a -> b)[0] -> c\n(a -> b)[0]: suspend",
                format!("2:1: {gone}"),
            ),
            ("a -> b\n(a -> b)[0] -> c\na: null", format!("2:1: {gone}")),
            (
                "a -> b\n(a -> b)[0] -> c\nsteps: {1: {(a -> b)[0]: null}}",
                format!("2:1: {gone}"),
            ),
            (
                "a -> b\n(a -> b)[1] -> c",
                format!("2:1: {}", gone.replace("[0]", "[1]")),
            ),
            (
                "a -> b\n(a -> b)[0] -> (a -> b)[0]",
                "2:1: a branch must reference two different connections".into(),
            ),
        ] {
            assert_eq!(settled(src).wrong(), [want.as_str()], "{src}");
        }
        for (src, want) in [
            (
                "a -> b\n(a -> b)[*] -> c",
                "2:1: a connection endpoint requires a numeric index, e.g. (a -> b)[0]".to_owned(),
            ),
            (
                "a -> b\n(a -> b)[0] -> c\n((a -> b)[0] -> c)[0] -> d",
                format!("3:1: {TIED}"),
            ),
            (
                "a -> b\nc\n(a -> b)[0] -> *",
                "3:16: connection endpoints require explicit paths".into(),
            ),
        ] {
            assert_eq!(prepare(src).unwrap_err(), want, "{src}");
        }
        let src = "a -> b\n(a -> b)[0] -> c\n((a -> b)[0] -> c)[0].style.opacity: 0.4";
        let s = settled(src);
        let g = compiler::lower_graph(&s.c, s.root).unwrap();
        let (id, _) = g.edges().nth(1).unwrap();
        assert_eq!(g.edge_style(id).opacity.as_deref(), Some("0.4"));
        let s = settled("a -> b\n(a -> b)[0] -> c\n* -> z");
        let (_, edges) = s.drawn(s.root);
        assert_eq!(edges.iter().filter(|e| e.contains("-> z")).count(), 3);
    }

    #[test]
    fn a_line_stays_on_its_host_when_an_earlier_one_goes() {
        let src = "a -> b: one\na -> b: two\na -> b: three\n(a -> b)[1] -> c\n";
        let host = |s: &Settled, board: NodeId| {
            let all = s.newer.ends.tied.values().flatten().flatten();
            let on: Vec<NodeId> = all
                .filter_map(|a| match a {
                    Anchor::Line(l) => Some(*l),
                    Anchor::Port(_) => None,
                })
                .collect();
            let own = edges(&s.c, s.c.arena.map(board).unwrap());
            let on = own.iter().find(|e| on.contains(e)).copied();
            on.and_then(|e| scalar(&s.c, e))
        };
        let s = settled(&format!(
            "{src}steps: {{1: {{(a -> b)[0]: null}}; 2: {{(a -> b)[1] -> d}}}}"
        ));
        assert_eq!(s.wrong(), [""; 0]);
        let boards = compiler::board_targets(&s.c, s.root);
        assert_eq!(host(&s, s.root).as_deref(), Some("two"));
        assert_eq!(host(&s, boards[0].1).as_deref(), Some("two"));
        assert_eq!(s.drawn(boards[1].1).1.len(), 4);
        let s = settled(&format!("{src}(a -> b)[0]: null"));
        assert_eq!(
            (s.wrong().len(), host(&s, s.root).as_deref()),
            (0, Some("two"))
        );
        let s = settled(&format!(
            "{src}steps: {{1: {{(a -> b)[0]: null}}; 2: {{(a -> b)[0] -> d}}}}"
        ));
        assert_eq!(
            s.wrong(),
            ["5:37: connection endpoint (a -> b)[0] does not exist on this board"]
        );
        let s = settled(&format!("(a -> b)[0]: null\n{src}"));
        assert_eq!(host(&s, s.root).as_deref(), Some("two"));
    }

    #[test]
    fn a_line_goes_with_its_host_on_the_same_board() {
        let src = "k: {\n  a -> b: one\n  a -> b: two\n}\nk.(a -> b)[1] -> c\n";
        let drawn = |more: &str| {
            let s = settled(&format!("{src}{more}"));
            assert_eq!(s.wrong(), [""; 0], "{more}");
            s.drawn(s.root).1.len()
        };
        let gone = "5:1: connection endpoint (a -> b)[1] does not exist on this board";
        assert_eq!(drawn(""), 3);
        for more in ["k.(a -> b)[1]: null", "k.b: null", "k.(a -> b)[1]: suspend"] {
            assert_eq!(settled(&format!("{src}{more}")).wrong(), [gone], "{more}");
        }
        assert_eq!(drawn("(k.(a -> b)[1] -> c)[0]: suspend"), 2);
        let back = "k.(a -> b)[1]: suspend\nk.(a -> b)[1]: unsuspend";
        assert_eq!(drawn(back), 3);
        let s = settled(&format!("{src}k.(a -> b)[2] -> c"));
        assert_eq!(
            s.wrong(),
            ["6:1: connection endpoint (a -> b)[2] does not exist on this board"]
        );
    }

    #[test]
    fn what_only_looks_like_a_connection_end_stays() {
        for src in [
            "a: foo (b -> c)[0] -> d",
            "(a -> b)[0].style.opacity: 0.4\na -> b",
            "# (a -> b)[0] -> c\na",
            "x: |md\n  (a -> b)[0] -> c\n|\na -> b",
            "\"(a -> b)[0]\" -> c",
        ] {
            assert_eq!(prepare(src).unwrap().text, src);
        }
        assert_eq!(
            format("a->b\nx.(a->b)[0]->(c->d)[1]:hi").unwrap(),
            "a -> b\nx.(a->b)[0] -> (c->d)[1]: hi\n"
        );
    }
}
