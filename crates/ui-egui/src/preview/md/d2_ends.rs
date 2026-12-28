use super::d2_arrange::{depth, insert, parent};
use super::d2_newer::{Pill, Source};
use super::d2_render::{Measurer, Origin};
use super::d2_route::{WAYS, Way, along, back, boxed, shifted};
use super::d2_sizes::arrow_size;
use super::d2_tags::{At, Tag, carry, line_width};
use d2_rs_core::ir::NodeId as Ir;
use d2_rs_core::shape_geometry::trace_shape_border;
use d2_rs_core::{
    CancellationToken, Direction, EdgeId, Graph, LayoutResult, NodeId, Point, Rect, ShapeKind, Size,
};
use iron_sheets_app_core::d2::ends::{Anchor, MARK, SIDE};
use iron_sheets_app_core::d2::newer;
use serde_json::{Value, json};
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};

const MARKER: f64 = 10.0;
const MARKER_RADIUS: i64 = 2;
const TAB_PAD: [f64; 2] = [24.0, 10.0];
const TAB_RADIUS: i64 = 6;
const PORT_FONT: u32 = 15;
const PORT_STROKE: f64 = 1.5;
const NAME_GAP: f64 = 5.0;
const NAME_ASIDE: f64 = 10.0;
const LEAST_GAP: f64 = 46.0;
const MOST_GAP: [f64; 2] = [160.0, 84.0];
const ROOM: f64 = 20.0;
const APART: f64 = 28.0;
const BESIDE: [f64; 2] = [76.0, 96.0];
const WORD_GAP: f64 = 4.0;
const LEAST_WIDTH: f64 = 144.0;
const LEAST_HEIGHT: f64 = 100.0;
const TITLE_BAND: f64 = 16.0;
const TITLE_SIDES: f64 = 47.0;
const TITLE_CORNER: f64 = 24.0;
const ICON: f64 = 96.0;
const BAND: f64 = 17.0;
const LAST: f64 = 12.0;
pub const DOT: [f64; 2] = [3.5, 1.65];
const FAR: f64 = 1000.0;
const DRAWN: [(&str, &str); 6] = [
    ("style.shadow", "shadow"),
    ("style.3d", "3d"),
    ("style.multiple", "multiple"),
    ("style.double-border", "double-border"),
    ("style.animated", "animated"),
    ("style.stroke-dash", "strokeDash"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tie {
    Port(usize),
    Line(EdgeId),
}

pub struct Port {
    pub id: String,
    pub owner: NodeId,
    pub way: Way,
    place: [usize; 2],
    pub shift: f64,
    pub size: [f64; 2],
    bare: bool,
    tab: bool,
    partner: f64,
    inner: bool,
    look: Pill,
    extra: Vec<(&'static str, Value)>,
    origin: Option<Origin>,
}

#[derive(Default)]
pub struct Ends {
    pub ports: Vec<Port>,
    pub tied: BTreeMap<EdgeId, [Option<Tie>; 2]>,
    pub cancel: CancellationToken,
    pub zones: HashMap<NodeId, Vec<Rect>>,
    words: bool,
}

pub fn holds(g: &Graph, outer: NodeId, id: NodeId) -> bool {
    std::iter::successors(parent(g, id), |p| parent(g, *p)).any(|p| p == outer)
}

fn filled(g: &Graph, id: NodeId) -> bool {
    g.nodes().any(|(_, n)| n.parent == Some(id))
}

pub fn node(g: &Graph, e: EdgeId, end: usize) -> Option<NodeId> {
    g.edge(e).map(|e| [e.source, e.target][end])
}

fn side(way: Way) -> usize {
    usize::from(way[0] != 0)
}

impl Port {
    fn new(s: &Source<'_>, g: &Graph, (owner, ir): (NodeId, Ir), fonts: (&Measurer, bool)) -> Self {
        let (key, name) = newer::names(s.compiler, ir).unwrap_or_default();
        let id = format!("{}.{key}", g.node(owner).map_or("", |n| &n.external_id));
        let given = s
            .text(ir, "label")
            .or_else(|| newer::scalar(s.compiler, ir));
        let mut label = given.unwrap_or(name).trim().to_owned();
        if s.caps && s.text(ir, "style.text-transform").is_none() {
            label = label.to_uppercase();
        }
        let look = Pill::read(s, ir, "", label, PORT_FONT, fonts);
        let mark = s.text(ir, MARK).unwrap_or_default().to_ascii_lowercase();
        let bare = mark == "none";
        let size = match mark.as_str() {
            _ if bare || look.text.is_empty() => [0.0; 2],
            "tab" => [look.size.width + TAB_PAD[0], look.size.height + TAB_PAD[1]],
            _ => [MARKER; 2],
        };
        let mut extra: Vec<(&str, Value)> = ["tooltip", "link"]
            .into_iter()
            .filter_map(|k| Some((k, s.text(ir, k)?.into())))
            .collect();
        for (from, to) in DRAWN {
            let value = s.text(ir, from);
            extra.extend(value.and_then(|t| Some((to, serde_json::from_str(&t).ok()?))));
        }
        let pattern = s.text(ir, "style.fill-pattern");
        extra.extend(pattern.map(|p| ("fillPattern", p.into())));
        Self {
            id,
            owner,
            way: match s.text(ir, SIDE).as_deref() {
                Some("left") => [-1, 0],
                Some("right") => [1, 0],
                Some("top") => [0, -1],
                Some("bottom") => [0, 1],
                _ => [0; 2],
            },
            place: [0, 1],
            shift: 0.0,
            size,
            bare,
            tab: mark == "tab",
            partner: 0.0,
            inner: false,
            look,
            extra,
            origin: s.origin(ir),
        }
    }

    pub fn depth(&self) -> f64 {
        self.size[1 - side(self.way)] / 2.0
    }

    fn gap(&self) -> f64 {
        let a = side(self.way);
        let name = [self.look.size.width, self.look.size.height][a];
        let partner = match self.partner {
            0.0 => 0.0,
            long => (long + APART).min(MOST_GAP[a]),
        };
        let through = match a {
            _ if !self.inner => 0.0,
            0 => 2.0 * (name + NAME_ASIDE),
            _ => 2.0 * (name + ROOM),
        };
        let own = self.size[a].max(name) + ROOM;
        own.max(partner).max(through).max(LEAST_GAP)
    }

    fn inset(&self) -> f64 {
        NAME_GAP + if self.bare { 0.0 } else { MARKER / 2.0 }
    }

    fn deep(&self) -> f64 {
        let name = [self.look.size.width, self.look.size.height][1 - side(self.way)];
        match self.tab {
            true => self.depth(),
            false if name == 0.0 => 0.0,
            false => self.inset() + name,
        }
    }

    fn named(&self) -> bool {
        !self.look.text.is_empty()
    }

    fn caption(&self) -> [f64; 2] {
        let a = side(self.way);
        let size = [self.look.size.width, self.look.size.height];
        let deep = self.inset() + size[1 - a] / 2.0;
        let mut by = self.way.map(|w| -f64::from(w) * deep);
        if self.inner {
            by[a] = (size[a] / 2.0 + NAME_ASIDE) * if a == 0 { 1.0 } else { -1.0 };
        }
        by
    }
}

fn titled(kind: ShapeKind) -> bool {
    !matches!(kind, ShapeKind::Code | ShapeKind::Text)
}

fn spread(wanted: &[f64], gap: f64) -> Vec<f64> {
    let mut pools: Vec<(f64, usize)> = Vec::new();
    for (i, at) in wanted.iter().enumerate() {
        let mut last = (at - gap * i as f64, 1);
        while let Some((at, n)) = pools.pop_if(|p| p.0 > last.0) {
            let all = n + last.1;
            last = ((at * n as f64 + last.0 * last.1 as f64) / all as f64, all);
        }
        pools.push(last);
    }
    let all = pools
        .iter()
        .flat_map(|(at, n)| std::iter::repeat_n(*at, *n));
    all.enumerate().map(|(i, at)| at + gap * i as f64).collect()
}

type Beside = (usize, usize, EdgeId, NodeId);

impl Ends {
    pub fn new(
        s: &Source<'_>,
        g: &mut Graph,
        fields: &HashMap<String, Ir>,
        origins: &HashMap<EdgeId, Ir>,
        fonts: (&Measurer, bool),
    ) -> Self {
        let mut out = Self {
            cancel: s.cancel.clone(),
            ..Default::default()
        };
        let mut known = HashMap::new();
        for (owner, n) in g.nodes() {
            let field = fields.get(&n.external_id);
            for &ir in field.map_or(&[][..], |f| s.newer.ends.ports(s.compiler, *f)) {
                known.insert((owner, ir), out.ports.len());
                let port = Port::new(s, g, (owner, ir), fonts);
                out.ports.push(port);
            }
        }
        for (&e, &ir) in origins {
            let ends = s.newer.ends.tied(ir);
            if ends == [None; 2] {
                continue;
            }
            let own = [0, 1].map(|k| node(g, e, k));
            let tie = |k: usize| match ends[k]? {
                Anchor::Port(p) => {
                    let mut up = std::iter::successors(own[k], |n| parent(g, *n));
                    let port = up.find_map(|n| known.get(&(n, p)).copied());
                    port.map(Tie::Port)
                }
                Anchor::Line(l) => {
                    let near = |e: &EdgeId| (0..2).any(|n| node(g, *e, n) == own[k]);
                    let all = || origins.iter().filter(|o| *o.1 == l).map(|o| *o.0);
                    all().find(near).or_else(|| all().next()).map(Tie::Line)
                }
            };
            out.tied.insert(e, [tie(0), tie(1)]);
        }
        out.turn(s, g);
        out.meet(g);
        if s.nested {
            out.flow(g);
        }
        out.make_room(g);
        out
    }

    pub fn list(&mut self, g: &mut Graph, labels: &mut BTreeMap<NodeId, String>) {
        self.words = true;
        let mut lists: BTreeMap<NodeId, (Vec<String>, f64)> = BTreeMap::new();
        for p in &mut self.ports {
            (p.size, p.tab) = ([0.0; 2], false);
            let (names, wide) = lists.entry(p.owner).or_default();
            names.extend(Some(std::mem::take(&mut p.look.text)).filter(|n| !n.is_empty()));
            *wide += p.look.size.width + WORD_GAP;
        }
        for (owner, (names, wide)) in lists {
            if names.is_empty() {
                continue;
            }
            let label = labels.entry(owner).or_default();
            *label = format!("{label} [{}]", names.join(", ")).trim().to_owned();
            let n = &mut g.nodes[owner.0 as usize];
            n.size.width += wide;
            if let Some(size) = &mut n.label_size {
                size.width += wide;
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.ports.is_empty() && self.tied.is_empty()
    }

    pub fn host(&self, e: EdgeId, end: usize) -> Option<EdgeId> {
        match self.end(e, end)? {
            Tie::Line(host) => Some(host),
            Tie::Port(_) => None,
        }
    }

    pub fn end(&self, e: EdgeId, end: usize) -> Option<Tie> {
        self.tied.get(&e)?[end]
    }

    pub fn on(&self, g: &Graph, e: EdgeId, end: usize) -> Option<NodeId> {
        match self.end(e, end) {
            Some(Tie::Port(i)) => Some(self.ports[i].owner),
            _ => node(g, e, end),
        }
    }

    pub fn inward(&self, g: &Graph, e: EdgeId, end: usize) -> bool {
        let (Some(own), Some(other)) = (self.on(g, e, end), self.on(g, e, 1 - end)) else {
            return false;
        };
        let ports = || (0..2).all(|k| matches!(self.end(e, k), Some(Tie::Port(_))));
        holds(g, own, other) || (own == other && ports() && filled(g, own))
    }

    fn turn(&mut self, s: &Source<'_>, g: &Graph) {
        let mut lean = vec![0; self.ports.len()];
        for (&e, ends) in &self.tied {
            let arrows = g.edge_arrows(e);
            let forward = arrows.target || !arrows.source;
            for (k, tie) in ends.iter().enumerate() {
                if let Some(Tie::Port(i)) = tie {
                    let inner = self.inward(g, e, k);
                    self.ports[*i].inner |= inner;
                    let arrives = forward ^ (k == 0) ^ inner;
                    lean[*i] += if arrives { 1 } else { -1 };
                }
            }
        }
        let mut count: HashMap<(NodeId, Way), usize> = HashMap::new();
        for (p, lean) in self.ports.iter_mut().zip(lean) {
            if p.way == [0; 2] {
                let up = std::iter::successors(Some(p.owner), |p| parent(g, *p));
                let own = |id: NodeId| g.node(id).and_then(|n| n.direction);
                let near = up.filter(|_| s.nested).find_map(own);
                let flow = match near.unwrap_or(g.direction) {
                    Direction::Right => [1, 0],
                    Direction::Left => [-1, 0],
                    Direction::Down => [0, 1],
                    Direction::Up => [0, -1],
                };
                p.way = if lean > 0 { back(flow) } else { flow };
            }
            let n = count.entry((p.owner, p.way)).or_default();
            p.place = [*n, 1];
            *n += 1;
        }
        for p in &mut self.ports {
            p.place[1] = count[&(p.owner, p.way)];
        }
    }

    fn flow(&self, g: &mut Graph) {
        for id in self.ports.iter().map(|p| p.owner) {
            let across = self.at_side(id, WAYS[0]).chain(self.at_side(id, WAYS[2]));
            let way = match across.count() {
                0 => Direction::Right,
                _ => Direction::Down,
            };
            if filled(g, id)
                && let Some(n) = g.node_mut(id)
            {
                n.direction.get_or_insert(way);
            }
        }
    }

    fn meet(&mut self, g: &Graph) {
        for (&e, ends) in &self.tied {
            for k in 0..2 {
                let (Some(Tie::Port(i)), None) = (ends[k], ends[1 - k]) else {
                    continue;
                };
                let Some(other) = node(g, e, 1 - k).filter(|_| !self.inward(g, e, k)) else {
                    continue;
                };
                let a = side(self.ports[i].way);
                let long = match g.node(other) {
                    Some(n) if !filled(g, other) => [n.size.width, n.size.height][a],
                    _ => FAR,
                };
                let p = &mut self.ports[i];
                p.partner = p.partner.max(long);
            }
        }
    }

    fn at_side(&self, owner: NodeId, way: Way) -> impl Iterator<Item = &Port> {
        let own = self.ports.iter();
        own.filter(move |p| p.owner == owner && p.way == way)
    }

    fn deepest(&self, owner: NodeId, way: Way) -> Option<f64> {
        self.at_side(owner, way).map(Port::deep).reduce(f64::max)
    }

    fn need(&self, owner: NodeId, ways: [Way; 2]) -> f64 {
        let need = ways.map(|way| {
            let all = self.at_side(owner, way);
            let (n, gap) = all.fold((0.0, 0.0_f64), |m, p| (m.0 + 1.0, m.1.max(p.gap())));
            n * gap
        });
        need[0].max(need[1])
    }

    fn make_room(&self, g: &mut Graph) {
        let owners: HashSet<NodeId> = self.ports.iter().map(|p| p.owner).collect();
        for id in owners {
            if filled(g, id) {
                continue;
            }
            let [right, bottom, left, top] = WAYS.map(|way| self.deepest(id, way));
            let sides = self.need(id, [WAYS[0], WAYS[2]]);
            let across = self.need(id, [WAYS[1], WAYS[3]]);
            let Some(n) = g.node_mut(id) else { continue };
            let label = n.label_size.filter(|l| l.width > 0.0).unwrap_or_default();
            let title = if titled(n.shape) { label.height } else { 0.0 };
            let first = if title > 0.0 { title + TITLE_BAND } else { 0.0 };
            let band = |p: Option<f64>| p.map_or(10.0, |d| d + 7.0);
            let mut high: f64 = if top.or(bottom).is_some() {
                let most = top.unwrap_or(0.0).max(bottom.unwrap_or(0.0));
                label.height + (44.0 + band(top) + band(bottom)).max(2.0 * (most + BAND))
            } else {
                first + sides + LAST
            };
            if sides > 0.0 && top.or(bottom).is_some() {
                let one = if top.is_some() && bottom.is_some() {
                    0.0
                } else {
                    ROOM
                };
                let from = top.map_or(first, |d| d + BAND);
                high = high.max(from + sides + bottom.map_or(0.0, |d| d + BAND) + one);
            }
            let mut wide = across.max(label.width + TITLE_SIDES);
            if sides > 0.0 {
                wide = wide.max(60.0 + band(left) + band(right));
            }
            if n.shape != ShapeKind::Diamond {
                wide = wide.max(LEAST_WIDTH);
            }
            if title == 0.0 && titled(n.shape) {
                high = high.max(LEAST_HEIGHT);
            }
            if n.has_icon {
                high += ICON;
            }
            let keep = |given: bool| given || !titled(n.shape) || n.shape == ShapeKind::Diamond;
            if keep(n.fixed_width) {
                wide = wide.max(n.size.width);
            }
            if keep(n.fixed_height) {
                high = high.max(n.size.height);
            }
            let mut size = Size {
                width: wide.ceil(),
                height: high.ceil(),
            };
            if n.shape == ShapeKind::RealSquare {
                let most = size.width.max(size.height);
                (size.width, size.height) = (most, most);
            }
            n.size = size;
            n.declared_size = n.declared_size.map(|_| size);
        }
    }

    pub fn widen(&self, g: &Graph, r: &mut LayoutResult) {
        let owners = self.ports.iter().map(|p| p.owner);
        let mut owners: Vec<NodeId> = owners.filter(|o| filled(g, *o)).collect();
        owners.sort_by_key(|id| (Reverse(depth(g, *id)), *id));
        owners.dedup();
        for id in owners {
            let (Some(n), Some(b)) = (g.node(id), r.boxes.get(&id).copied()) else {
                continue;
            };
            let title = n.label_size.filter(|l| l.width > 0.0).unwrap_or_default();
            let named = title.width > 0.0;
            let [right, bottom, left, top] = WAYS.map(|way| self.deepest(id, way));
            let beside = |p: Option<f64>| p.map_or(40.0, |d| (d + 69.0).max(100.0));
            let corner = match top {
                Some(_) if named => title.width + TITLE_CORNER,
                _ => 0.0,
            };
            let above = match (top.is_some(), named) {
                (true, true) => title.height + 96.0,
                (true, false) => 80.0,
                (false, true) => title.height + 36.0,
                (false, false) => 20.0,
            };
            let below = if bottom.is_some() { 80.0 } else { 20.0 };
            let pads = [beside(right), below, corner + beside(left), above];
            let edge = |b: &Rect, way: Way| {
                let half = [b.size.width, b.size.height][1 - side(way)] / 2.0;
                shifted(b.center(), way, half)
            };
            let within = g.nodes().filter(|(_, n)| n.parent == Some(id));
            let within: Vec<Rect> = within
                .filter_map(|(id, _)| r.boxes.get(&id).copied())
                .collect();
            let free = WAYS.map(|way| {
                let free = within
                    .iter()
                    .map(|c| along(way, edge(c, way), edge(&b, way)));
                free.fold(f64::INFINITY, f64::min)
            });
            if free.contains(&f64::INFINITY) {
                continue;
            }
            let first = if named {
                title.height + TITLE_BAND
            } else {
                0.0
            };
            let need = |way: Way| self.need(id, [way, way]);
            let least = [
                (title.width + TITLE_SIDES)
                    .max(corner + need(WAYS[3]))
                    .max(need(WAYS[1])),
                first + self.need(id, [WAYS[0], WAYS[2]]) + LAST,
            ];
            let mut add: [f64; 4] = std::array::from_fn(|k| (pads[k] - free[k]).max(0.0));
            for (a, long) in [b.size.width, b.size.height].into_iter().enumerate() {
                let short = (least[a] - long - add[a] - add[a + 2]).max(0.0);
                add[a] += short / 2.0;
                add[a + 2] += short / 2.0;
            }
            for (way, add) in WAYS.into_iter().zip(add) {
                if add > 0.0 {
                    insert(g, r, id, way, add.ceil());
                }
            }
        }
    }

    fn row(&self, g: &Graph, r: &LayoutResult, owner: NodeId, way: Way) -> Option<[f64; 2]> {
        let (n, b) = (g.node(owner)?, r.boxes.get(&owner)?);
        let a = side(way);
        let long = [b.size.width, b.size.height][a];
        let label = n.label_size.filter(|l| l.width > 0.0);
        let title = label.filter(|_| titled(n.shape));
        let band = |way: Way| self.deepest(owner, way).map(|d| d + BAND);
        let below = title.map_or(0.0, |l| l.height + TITLE_BAND);
        Some(match (a, filled(g, owner)) {
            (0, true) if way[1] < 0 => {
                let corner = title.map_or(0.0, |l| l.width + TITLE_CORNER);
                [corner, long]
            }
            (0, _) => [0.0, long],
            (_, true) => [below, long],
            (_, false) => {
                let last = band(WAYS[1]).unwrap_or(0.0);
                [band(WAYS[3]).unwrap_or(below), long - last]
            }
        })
    }

    pub fn spot(&self, g: &Graph, r: &LayoutResult, p: &Port) -> Option<Point> {
        let b = r.boxes.get(&p.owner)?;
        let [from, to] = self.row(g, r, p.owner, p.way)?;
        let part = (p.place[0] as f64 + 0.5) / p.place[1] as f64;
        let on = from + (to - from) * part + p.shift;
        let at = |way: i8, start: f64, long: f64| match way {
            0 => (start + on).round(),
            w => (start + long * f64::from(w).max(0.0)).round(),
        };
        let on = Point {
            x: at(p.way[0], b.origin.x, b.size.width),
            y: at(p.way[1], b.origin.y, b.size.height),
        };
        let kind = g.node(p.owner)?.shape;
        let on = trace_shape_border(kind, *b, on, shifted(on, p.way, FAR));
        Some(Point {
            x: on.x.round(),
            y: on.y.round(),
        })
    }

    pub fn align(&mut self, g: &Graph, r: &LayoutResult) {
        self.ports.iter_mut().for_each(|p| p.shift = 0.0);
        let mut rows: Vec<(NodeId, Way)> = self.ports.iter().map(|p| (p.owner, p.way)).collect();
        rows.retain(|(o, _)| filled(g, *o));
        rows.sort_by_key(|(o, way)| (Reverse(depth(g, *o)), *o, *way));
        rows.dedup();
        for (owner, way) in rows {
            let a = side(way);
            let on = |p: Point| [p.x, p.y][a];
            let own: Vec<usize> = (0..self.ports.len())
                .filter(|i| self.ports[*i].owner == owner && self.ports[*i].way == way)
                .collect();
            let base: Vec<Option<f64>> = own
                .iter()
                .map(|i| self.spot(g, r, &self.ports[*i]).map(on))
                .collect();
            let aim = |i: usize| {
                let ends = self.tied.iter().flat_map(|(e, t)| [(*e, 0, t), (*e, 1, t)]);
                let own = ends.filter(|(_, k, t)| t[*k] == Some(Tie::Port(i)));
                let aims = own.filter(|(e, k, _)| self.inward(g, *e, *k));
                let aims = aims.filter_map(|(e, k, t)| match t[1 - k] {
                    Some(Tie::Port(j)) if self.ports[j].owner == owner => None,
                    Some(Tie::Port(j)) => self.spot(g, r, &self.ports[j]).map(on),
                    Some(Tie::Line(_)) => None,
                    None => Some(on(r.boxes.get(&node(g, e, 1 - k)?)?.center())),
                });
                let (n, sum) = aims.fold((0, 0.0), |m, at| (m.0 + 1, m.1 + at));
                (n > 0).then(|| sum / f64::from(n))
            };
            let aims: Vec<Option<f64>> = own.iter().map(|i| aim(*i)).collect();
            let (Some(room), Some(b)) = (self.row(g, r, owner, way), r.boxes.get(&owner)) else {
                continue;
            };
            if aims.iter().all(Option::is_none) || base.contains(&None) {
                continue;
            }
            let wanted: Vec<f64> = aims
                .iter()
                .zip(&base)
                .map(|(a, b)| a.or(*b).unwrap_or(0.0))
                .collect();
            let most = (room[1] - room[0]) / own.len() as f64;
            let gap = own.iter().map(|i| self.ports[*i].gap()).fold(0.0, f64::max);
            let start = on(b.origin);
            let half = MARKER;
            let places = spread(&wanted, gap.min(most));
            for ((i, to), base) in own.iter().zip(places).zip(base) {
                let (low, high) = (start + room[0] + half, start + room[1] - half);
                self.ports[*i].shift = to.min(high).max(low) - base.unwrap_or(to);
            }
        }
    }

    pub fn stand_beside(&self, g: &Graph, r: &mut LayoutResult) -> HashSet<EdgeId> {
        let mut out = HashSet::new();
        if g.root_grid_rows.or(g.root_grid_columns).is_some() || g.root_sequence_diagram {
            return out;
        }
        let mut lines: HashMap<NodeId, usize> = HashMap::new();
        for (_, e) in g.edges() {
            *lines.entry(e.source).or_default() += 1;
            *lines.entry(e.target).or_default() += 1;
        }
        let alone = |id: NodeId| {
            let own = g.node(id).filter(|n| {
                let own = n.d2_authored_geometry.as_ref();
                let placed = own.is_some_and(|a| a.left.is_some() || a.top.is_some());
                let near = n.near.is_some() || n.d2_near_key.is_some();
                n.parent.is_none() && !near && !placed && lines[&id] == 1
            });
            own.is_some() && !filled(g, id) && self.ports.iter().all(|p| p.owner != id)
        };
        let mut found: BTreeMap<(NodeId, Way), Vec<Beside>> = BTreeMap::new();
        for (&e, ends) in &self.tied {
            for k in 0..2 {
                let (Some(Tie::Port(i)), None) = (ends[k], ends[1 - k]) else {
                    continue;
                };
                let p = &self.ports[i];
                let other = node(g, e, 1 - k).filter(|o| alone(*o));
                if let Some(other) = other.filter(|_| parent(g, p.owner).is_none()) {
                    let row = found.entry((p.owner, p.way)).or_default();
                    row.push((p.place[0], i, e, other));
                }
            }
        }
        for ((_, way), mut row) in found {
            let row_ids: HashSet<NodeId> = row.iter().map(|t| t.3).collect();
            let mut places = Vec::new();
            row.sort_by_key(|(place, _, e, _)| (*place, *e));
            let a = side(way);
            let mut free = f64::NEG_INFINITY;
            for group in row.chunk_by(|a, b| a.1 == b.1) {
                let p = &self.ports[group[0].1];
                let Some(at) = self.spot(g, r, p) else {
                    continue;
                };
                let size = |t: &(usize, usize, EdgeId, NodeId)| {
                    r.boxes.get(&t.3).map(|b| b.size).unwrap_or_default()
                };
                let sizes: Vec<Size> = group.iter().map(size).collect();
                let long = |s: &Size| [s.width, s.height][a];
                let all: f64 = sizes.iter().map(|s| long(s) + APART).sum();
                let mut from = ([at.x, at.y][a] - (all - APART) / 2.0).max(free);
                for ((_, _, e, id), size) in group.iter().zip(&sizes) {
                    let deep = [size.width, size.height][1 - a];
                    let far = p.depth() + BESIDE[a] + deep / 2.0;
                    let mut middle = shifted(at, way, far);
                    let on = from + long(size) / 2.0;
                    match a {
                        0 => middle.x = on,
                        _ => middle.y = on,
                    }
                    let mut to = boxed(middle, [size.width, size.height]);
                    to.origin = Point {
                        x: to.origin.x.round(),
                        y: to.origin.y.round(),
                    };
                    from += long(size) + APART;
                    free = from;
                    places.push((*id, *e, to));
                }
            }
            let mut others = r.boxes.iter().filter(|(o, _)| !row_ids.contains(o));
            if !others.any(|(_, b)| places.iter().any(|p| b.overlaps(p.2))) {
                for (id, e, to) in places {
                    r.boxes.insert(id, to);
                    out.insert(e);
                }
            }
        }
        out
    }

    pub fn marks(&self, g: &Graph, r: &LayoutResult) -> Vec<Option<Rect>> {
        let mark = |p: &Port| Some(boxed(self.spot(g, r, p)?, p.size));
        self.ports.iter().map(mark).collect()
    }

    fn seen(&self, g: &Graph, r: &LayoutResult) -> Vec<Option<Rect>> {
        let mut out = self.marks(g, r);
        for (&e, ends) in &self.tied {
            for (k, tie) in ends.iter().enumerate() {
                let (Some(Tie::Port(i)), Some(route)) = (tie, r.routes.get(&e)) else {
                    continue;
                };
                let p = &self.ports[*i];
                let at = if k == 0 { route.first() } else { route.last() };
                let (way, gap) = self.gate(g, (e, k), p);
                out[*i] = at.map(|at| boxed(shifted(*at, back(way), gap), p.size));
            }
        }
        out
    }

    pub fn origins(&self) -> impl Iterator<Item = (String, Origin)> + '_ {
        let all = self.ports.iter();
        all.filter_map(|p| Some((p.id.clone(), p.origin.clone()?)))
    }

    pub fn junctions(&self, e: EdgeId, c: &mut Value) {
        for (k, end) in ["src", "dst"].into_iter().enumerate() {
            let Some(Tie::Line(_)) = self.end(e, k).filter(|_| !self.words) else {
                continue;
            };
            let head = c[format!("{end}Arrow")].as_str().unwrap_or_default();
            let line = line_width(c);
            let (radius, open) = match head {
                "none" => ((line * DOT[1]).max(DOT[0]), false),
                "circle" | "filled-circle" => {
                    let long = arrow_size(head, line)[0];
                    (long / 2.0 - line, head == "circle")
                }
                _ => continue,
            };
            let ink = c["stroke"].as_str().unwrap_or_default().to_owned();
            c[format!("{end}Arrow")] = json!("none");
            let size = (radius * 2.0).round();
            let tag = Tag {
                id: format!("{}:{end}-dot", c["id"].as_str().unwrap_or_default()),
                size: [size; 2],
                radius: size as i64,
                fill: if open { "N7".into() } else { ink.clone() },
                stroke: ink,
                width: if open { line } else { 0.0 },
                opacity: 1.0,
                ..Tag::new(c)
            };
            let shape = tag.shape();
            carry(c, At::End(k), shape);
        }
    }

    pub fn markers<'a>(
        &self,
        v: &Value,
        g: &'a Graph,
        r: &LayoutResult,
    ) -> Vec<(&'a str, At, Value)> {
        let mut out = Vec::new();
        if self.ports.is_empty() {
            return out;
        }
        let all = |k: &str| v[k].as_array().into_iter().flatten();
        let layer = all("connections").filter_map(|c| c["zIndex"].as_i64());
        let layer = layer.fold(0, i64::max);
        let shapes: HashMap<&str, &Value> = all("shapes")
            .filter_map(|s| Some((s["id"].as_str()?, s)))
            .collect();
        for (p, mark) in self.ports.iter().zip(self.seen(g, r)) {
            let name = g.node(p.owner).map(|n| n.external_id.as_str());
            let (Some(mark), Some(name)) = (mark, name) else {
                continue;
            };
            let Some(own) = shapes.get(name) else {
                continue;
            };
            let number = |v: &Value| v.as_f64().unwrap_or(0.0);
            let share =
                |from: &Value, long: &Value, at: f64| (at - number(from)) / number(long).max(1.0);
            let middle = mark.center();
            let share = [
                share(&own["pos"]["x"], &own["width"], middle.x),
                share(&own["pos"]["y"], &own["height"], middle.y),
            ];
            let look = |tab: bool, own: &Option<String>, usual: &str| match own {
                Some(own) => own.clone(),
                None => if tab { "B5" } else { usual }.into(),
            };
            let base = || Tag {
                opacity: p.look.opacity,
                layer: own["zIndex"].as_i64().unwrap_or(0).max(layer) + 1,
                ..Default::default()
            };
            if p.size[0] > 0.0 {
                let most = (p.size[0].min(p.size[1]) / 2.0) as i64;
                let radius = if p.tab { TAB_RADIUS } else { MARKER_RADIUS };
                let words = if p.tab { p.look.tag(base()) } else { base() };
                let mut shape = Tag {
                    id: p.id.clone(),
                    size: p.size,
                    radius: p.look.radius.unwrap_or(radius).clamp(0, most),
                    fill: look(p.tab, &p.look.fill, "N7"),
                    stroke: look(false, &p.look.stroke, "B1"),
                    width: p.look.width.unwrap_or(PORT_STROKE),
                    ..words
                }
                .shape();
                for (key, value) in &p.extra {
                    shape[*key] = value.clone();
                }
                let by = [0.0; 2];
                out.push((name, At::Side { share, by }, shape));
            }
            if p.tab || !p.named() {
                continue;
            }
            let text = Tag {
                id: format!("{}:label", p.id),
                size: [p.look.size.width, p.look.size.height],
                fill: "transparent".into(),
                stroke: "transparent".into(),
                ..p.look.tag(base())
            };
            let by = p.caption();
            out.push((name, At::Side { share, by }, text.shape()));
        }
        out
    }
}
