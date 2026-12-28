use super::globs::{ANY, EXACT, NOT};
use super::newer::{classes_named, plain};
use super::rank::{Given, carried, history, resolved, value_names};
use d2_rs_core::ast::{self, Child, Node as _, ScalarBox, Shared};
use d2_rs_core::ir::{FieldOrder, FieldReference, Node, NodeId, RefContext, match_pattern};
use d2_rs_language::compiler::Compiler;
use std::collections::{HashMap, HashSet};

#[derive(Clone)]
pub(super) struct Ref {
    id: usize,
    pub glob: bool,
    pub context: Shared<RefContext>,
    pub field: Option<Shared<FieldReference>>,
}

pub(super) fn refs(c: &Compiler, id: NodeId) -> Vec<Ref> {
    match c.arena.node(id) {
        Node::Field(f) => {
            let all = f.references.iter().flatten();
            all.filter_map(|shared| {
                let r = shared.read();
                Some(Ref {
                    id: shared.identity(),
                    glob: r.due_to_glob || r.due_to_lazy_glob,
                    context: r.context.clone()?,
                    field: Some(shared.clone()),
                })
            })
            .collect()
        }
        Node::Edge(e) => {
            let all = e.references.iter().flatten();
            all.filter_map(|shared| {
                let r = shared.read();
                Some(Ref {
                    id: shared.identity(),
                    glob: r.due_to_glob || r.due_to_lazy_glob,
                    context: r.context.clone()?,
                    field: None,
                })
            })
            .collect()
        }
        _ => Vec::new(),
    }
}

impl Ref {
    pub fn place(&self) -> Option<(Vec<Child>, usize)> {
        let r = self.field.as_ref()?.read();
        let path = r.key_path.as_ref()?.read().children();
        let own = r.string.as_ref()?.range();
        let at = path.iter().position(|p| p.range() == own)?;
        Some((path, at))
    }

    pub fn segment(&self) -> Option<ast::Range> {
        Some(self.field.as_ref()?.read().string.as_ref()?.range())
    }

    pub fn ends_its_key(&self) -> bool {
        let context = self.context.read();
        let Some(key) = &context.key else {
            return false;
        };
        let key = key.read();
        let Some(r) = &self.field else {
            return key.edge_key.is_none();
        };
        let own = r.read().key_path.as_ref().is_some_and(|path| {
            let all = [&key.key, &key.edge_key];
            all.into_iter().flatten().any(|p| p.ptr_eq(path))
        });
        own && self.place().is_some_and(|(path, at)| at + 1 == path.len())
    }
}

type Place = (NodeId, usize, String);
type Written = (String, i64, i64);

#[derive(Default)]
struct Nest {
    above: Option<(Shared<ast::Key>, usize)>,
    filters: Vec<Shared<ast::Key>>,
}

#[derive(Default)]
pub(super) struct Filters {
    base: HashMap<NodeId, (NodeId, bool)>,
    judged: HashMap<Place, bool>,
    nests: HashMap<usize, Nest>,
    labels: HashMap<Written, (Shared<ast::Key>, usize)>,
}

fn written(value: &Child) -> Written {
    let r = value.range();
    (r.path, r.start.byte, r.end.byte)
}

impl Filters {
    pub fn made_from(&mut self, board: NodeId, base: NodeId, frame: bool) {
        self.base.insert(board, (base, frame));
    }

    fn judge(&mut self, at: Place, holds: impl FnOnce(&Self) -> bool) -> bool {
        if let Some(known) = self.judged.get(&at) {
            return *known;
        }
        let base = self.base.get(&at.0);
        let before = base.and_then(|(b, frame)| {
            let judged = *self.judged.get(&(*b, at.1, at.2.clone()))?;
            (judged || *frame).then_some(judged)
        });
        let ok = before.unwrap_or_else(|| holds(self));
        self.judged.insert(at, ok);
        ok
    }

    fn read(&mut self, map: &Shared<ast::Map>) {
        let mut todo = vec![(map.clone(), None)];
        while let Some((map, above)) = todo.pop() {
            let id = map.identity();
            if self.nests.contains_key(&id) {
                continue;
            }
            let mut filters = Vec::new();
            for child in map.read().children() {
                let Child::Key(shared) = child else { continue };
                let key = shared.read();
                if key.ampersand || key.not_ampersand {
                    filters.push(shared.clone());
                } else if let Some(inner) = &key.value.map {
                    if let Some(label) = carried(&key) {
                        self.labels.insert(written(&label), (shared.clone(), id));
                    }
                    todo.push((inner.clone(), Some((shared.clone(), id))));
                }
            }
            self.nests.insert(id, Nest { above, filters });
        }
    }

    pub fn in_force(&mut self, c: &Compiler, board: NodeId, id: NodeId, r: &Ref) -> bool {
        if !r.glob {
            return true;
        }
        let context = r.context.read();
        for map in [&context.scope_ast, &context.scope].into_iter().flatten() {
            self.read(map);
        }
        let at = (board, r.id, String::new());
        self.judge(at, |all| {
            let Some(key) = &context.key else { return true };
            let scope = context.scope.as_ref().map(Shared::identity);
            let object = match r.place() {
                Some((path, at)) => {
                    if !named(c, id, &path[..=at]) {
                        return false;
                    }
                    let key = key.read();
                    let same = |p: &Shared<ast::KeyPath>| {
                        r.field.as_ref().is_some_and(|f| {
                            let f = f.read();
                            f.key_path.as_ref().is_some_and(|own| own.ptr_eq(p))
                        })
                    };
                    let owner = above(c, id, at + 1);
                    match owner.filter(|_| key.edge_key.as_ref().is_some_and(same)) {
                        Some(edge) => holders(c, edge, &key),
                        None => owner.into_iter().collect(),
                    }
                }
                None => holders(c, id, &key.read()),
            };
            let own = key.read().value.map.as_ref().map(Shared::identity);
            let own = own.filter(|_| r.ends_its_key());
            own.is_none_or(|map| all.hold(c, board, id, map, &context.order))
                && scope.is_none_or(|s| all.around(c, board, object, s, &context.order))
        })
    }

    pub fn label_in_force(
        &mut self,
        c: &Compiler,
        board: NodeId,
        id: NodeId,
        (value, order): (&Child, &FieldOrder),
    ) -> bool {
        for r in refs(c, id) {
            if let Some(map) = &r.context.read().scope_ast {
                self.read(map);
            }
        }
        let Some((key, scope)) = self.labels.get(&written(value)).cloned() else {
            return true;
        };
        let mut names = Vec::new();
        let mut o = Some(id).filter(|id| *id != board);
        while let Some(Node::Field(f)) = o.map(|o| c.arena.node(o)) {
            names.push(f.name.scalar_string());
            o = o
                .and_then(|o| c.arena.parent_field(o))
                .filter(|o| *o != board);
        }
        let at = (board, key.identity(), names.join("\u{2063}"));
        self.judge(at, |all| {
            let own = key.read().value.map.as_ref().map(Shared::identity);
            let path = key.read().key.as_ref().map(|p| p.read().children());
            named(c, id, &path.unwrap_or_default())
                && own.is_none_or(|map| all.hold(c, board, id, map, order))
                && all.around(c, board, holders(c, id, &key.read()), scope, order)
        })
    }

    fn hold(&self, c: &Compiler, board: NodeId, id: NodeId, map: usize, rule: &FieldOrder) -> bool {
        let filters = self.nests.get(&map).map(|n| &n.filters);
        let mut filters = filters.into_iter().flatten();
        filters.all(|f| holds(c, board, id, &f.read(), rule))
    }

    fn around(
        &self,
        c: &Compiler,
        board: NodeId,
        mut objects: Vec<NodeId>,
        mut scope: usize,
        rule: &FieldOrder,
    ) -> bool {
        while !objects.is_empty() {
            objects.retain(|o| self.hold(c, board, *o, scope, rule));
            let next = self.nests.get(&scope).and_then(|n| n.above.as_ref());
            let Some((key, outer)) = next else {
                return !objects.is_empty();
            };
            let key = key.read();
            let path = key.key.as_ref().map(|p| p.read().children());
            let path = path.filter(|_| {
                key.edges
                    .as_ref()
                    .is_none_or(d2_rs_core::ast::SharedSlice::is_empty)
            });
            let path = path.unwrap_or_default();
            objects.retain(|o| named(c, *o, &path));
            if objects.is_empty() {
                return false;
            }
            let all: HashSet<NodeId> = objects.iter().flat_map(|o| holders(c, *o, &key)).collect();
            objects = all.into_iter().collect();
            scope = *outer;
        }
        true
    }
}

fn above(c: &Compiler, id: NodeId, levels: usize) -> Option<NodeId> {
    let up = |o: NodeId, _| c.arena.parent(c.arena.parent(o)?);
    (0..levels).try_fold(id, up)
}

fn holders(c: &Compiler, id: NodeId, key: &ast::Key) -> Vec<NodeId> {
    let path = key.key.as_ref().map(|p| p.read().children());
    let path = path.unwrap_or_default();
    let deep = |p: &Child| {
        matches!(p, Child::Unquoted(_))
            && ScalarBox::from_child(Some(p.clone()))
                .scalar_string()
                .contains(ANY)
    };
    if path.iter().any(deep) {
        return std::iter::successors(above(c, id, 1), |o| above(c, *o, 1)).collect();
    }
    let edge = usize::from(matches!(c.arena.node(id), Node::Edge(_)));
    above(c, id, path.len() + edge).into_iter().collect()
}

fn named(c: &Compiler, id: NodeId, path: &[Child]) -> bool {
    let mut o = Some(id);
    for part in path.iter().rev() {
        let text = ScalarBox::from_child(Some(part.clone())).scalar_string();
        if let Child::Unquoted(_) = part
            && let Some((head, tail)) = text.split_once(EXACT)
            && !head.is_empty()
            && let Some(Node::Field(f)) = o.map(|o| c.arena.node(o))
            && f.name.scalar_string().to_lowercase() != format!("{head}{tail}").to_lowercase()
        {
            return false;
        }
        o = o.and_then(|o| c.arena.parent_field(o));
    }
    true
}

fn default(name: &str) -> Option<&'static str> {
    Some(match name.rsplit('.').next().unwrap_or(name) {
        "shape" => "rectangle",
        "border-radius" | "stroke-dash" => "0",
        "opacity" => "1",
        "stroke-width" => "1.5",
        "icon" | "tooltip" | "link" => "",
        "shadow" | "multiple" | "3d" | "animated" | "filled" => "false",
        _ => return None,
    })
}

pub(super) fn endpoint(c: &Compiler, edge: NodeId, source: bool) -> Option<NodeId> {
    let Node::Edge(e) = c.arena.node(edge) else {
        return None;
    };
    let id = e.id.as_ref()?.read();
    let path = if source { &id.src_path } else { &id.dst_path };
    let path: Vec<ast::StringBox> = path
        .iter()
        .flatten()
        .map(|s| ast::ValueBox::from_child(s.clone()).string_box())
        .collect();
    c.arena.get_field(c.arena.parent_map(edge)?, &path)
}

fn matches(shape: bool, value: &str, want: &ScalarBox) -> bool {
    let pattern = want.unquoted_string.as_ref();
    let pattern = pattern.and_then(|s| Some(s.read().pattern.as_ref()?.clone()));
    if let Some(pattern) = pattern {
        let parts: Vec<_> = pattern.iter().map(|p| p.read().clone()).collect();
        return match_pattern(value.as_bytes(), &parts);
    }
    let want = want.scalar_string();
    let plain = |t: &str| t.to_lowercase().replace('_', "-");
    value == want || (shape && plain(value) == plain(&want))
}

fn holds(c: &Compiler, board: NodeId, id: NodeId, f: &ast::Key, rule: &FieldOrder) -> bool {
    if !f.ampersand && !f.not_ampersand {
        return true;
    }
    let edge = f.edges.as_ref().and_then(|e| e.get(0));
    let ours = edge.and_then(|e| {
        let e = e.read().clone()?;
        let src = e.read().src.clone()?;
        let first = src.read().children().into_iter().next();
        Some(ScalarBox::from_child(first).scalar_string())
    });
    let not = ours.as_ref().map_or(f.not_ampersand, |w| w == NOT);
    let path = if ours.is_some() { &f.edge_key } else { &f.key };
    let Some(path) = path else { return true };
    let parts = path.read().children().into_iter();
    let parts = parts.map(|p| {
        ScalarBox::from_child(Some(p))
            .scalar_string()
            .to_lowercase()
    });
    let mut parts: Vec<String> = parts.collect();
    let mut target = id;
    if parts.len() > 1 && matches!(parts[0].as_str(), "src" | "dst") {
        let Some(end) = endpoint(c, id, parts.remove(0) == "src") else {
            return true;
        };
        target = end;
    }
    let name = parts.join(".");
    let shape = name == "shape";
    if ours.is_none() && !shape {
        return true;
    }
    let want = f.value.scalar_box().unbox();
    let Some(want) = want.and_then(|w| resolved(c, id, &w)) else {
        return true;
    };
    let fits = |value: Option<String>| value.is_some_and(|v| matches(shape, &v, &want)) != not;
    let map = c.arena.map(target);
    let field = |name: &str| {
        let path: Vec<&str> = name.split('.').collect();
        c.arena.get_field_unquoted(map?, &path)
    };
    let mut own = if name == "label" {
        history(c, target)
    } else {
        Vec::new()
    };
    own.extend(field(&name).map(|f| history(c, f)).unwrap_or_default());
    let text = |g: &Given| Some(resolved(c, target, &g.value)?.scalar_string());
    let unset = || match (name.as_str(), c.arena.node(target)) {
        _ if want.scalar_string() == "*" => None,
        ("label", Node::Field(f)) => Some(f.name.scalar_string()),
        _ => default(&name).map(str::to_owned),
    };
    let early = |g: &&Given| g.order.before(rule);
    if let Some(direct) = own.iter().rfind(|g| !g.glob) {
        return fits(text(direct))
            || (!shape && fits(own.iter().rfind(early).map_or_else(unset, text)));
    }
    let class = field("class").map(|f| history(c, f)).unwrap_or_default();
    [false, true].into_iter().any(|all| {
        let seen = |g: &&Given| all || early(g);
        let given = class.iter().rfind(|g| !g.glob);
        let given = given.or_else(|| class.iter().rfind(seen));
        let names = given.map(|g| value_names(c, target, &g.value));
        let maps = classes_named(c, board, names.unwrap_or_default());
        let value = maps.into_iter().rev().find_map(|m| plain(c, m, &name));
        let value = value.or_else(|| own.iter().rfind(seen).and_then(text));
        fits(value.or_else(unset))
    })
}
