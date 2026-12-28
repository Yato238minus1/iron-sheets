use super::d2_arrange::{parent, set};
use super::d2_ends::{DOT, Ends, Port, Tie, node};
use super::d2_newer::title;
use super::d2_route::{
    Gate, LEAD, Line, Room, WAYS, Way, along, around, back, boxed, free, grown, hits, shifted,
    spanned,
};
use super::d2_sizes::arrow_size;
use d2_rs_core::route_label::{interpolate, length, top_left};
use d2_rs_core::shape_geometry::trace_shape_border;
use d2_rs_core::{
    EdgeId, Graph, LabelPosition, LayoutResult, NodeId, Point, Rect, ShapeKind, Size,
};
use iron_sheets_app_core::i18n::tr;
use std::collections::{BTreeMap, HashMap, HashSet};

const INSET: f64 = 8.0;
const APART: f64 = 16.0;
const PARTS: usize = 24;
const LINE_GAP: f64 = 5.0;
const CLEAR: f64 = 11.5;
const CURVE: usize = 16;
const PLACES: [(f64, f64); 5] = [
    (0.5, 0.0),
    (0.2, 20.0),
    (0.8, 20.0),
    (0.0, 60.0),
    (1.0, 60.0),
];
const CAPTIONS: [f64; 5] = [0.5, 0.33, 0.67, 0.15, 0.85];
const CROSSING: f64 = 0.8;
const SPOILED: f64 = 200.0;
const ASIDE: f64 = 10.0;
const TAIL: f64 = 8.0;
const SHORT: f64 = 0.6;
const SHORTER: f64 = 30.0;
const OTHER_SIDE: f64 = 18.0;
const BEND: f64 = 24.0;
const SEEN: f64 = 24.0;
const SHORT_PART: f64 = 0.5;

type Spot = (Point, Way);

#[derive(Default)]
struct Stop {
    points: Vec<(Spot, f64)>,
    runs: Vec<(Line, Way)>,
    avoid: Vec<Rect>,
    shape: Option<(ShapeKind, Rect)>,
    reach: f64,
}

fn within(r: &Rect, p: Point) -> bool {
    p.x > r.origin.x && p.x < r.right() && p.y > r.origin.y && p.y < r.bottom()
}

fn aligned(p: Point, ([a, b], way): &(Line, Way)) -> Option<Point> {
    let along_x = way[0] == 0;
    let on = |p: &Point| if along_x { p.x } else { p.y };
    let at = on(&p);
    let fits = at >= on(a).min(on(b)) && at <= on(a).max(on(b));
    (fits && along(*way, *a, p) > 0.0).then_some(match along_x {
        true => Point { x: at, y: a.y },
        false => Point { x: a.x, y: at },
    })
}

impl Stop {
    fn price(&self, p: Point) -> f64 {
        let spoiled = self.avoid.iter().any(|r| within(r, p));
        if spoiled { SPOILED } else { 0.0 }
    }

    fn traced(&self, (p, w): Spot) -> Spot {
        match self.shape {
            Some((kind, b)) => (trace_shape_border(kind, b, p, shifted(p, w, LEAD)), w),
            None => (p, w),
        }
    }

    fn gates(&self, other: &Self, shapes: &[Rect]) -> Vec<Gate> {
        let mut spots = self.points.clone();
        let extra = if self.shape.is_some() { ASIDE } else { 0.0 };
        for run in &self.runs {
            let facing = other.points.iter().filter(|p| p.0.1 == back(run.1));
            let on = facing.filter_map(|p| aligned(p.0.0, run));
            spots.extend(on.map(|p| (self.traced((p, run.1)), extra)));
        }
        let lines = other.runs.iter().filter(|_| other.shape.is_none());
        let lines = lines.map(|(run, _)| grown(spanned(run), 1.0));
        let walls: Vec<Rect> = shapes.iter().copied().chain(lines).collect();
        let gate = |(spot, cost): (Spot, f64)| {
            let lead = ahead(spot, &walls, self.reach);
            let cost = cost + self.price(spot.0) + self.reach - lead;
            let gate = move |(lead, cost)| Gate {
                at: spot.0,
                way: spot.1,
                lead,
                cost,
            };
            let short = self.reach * SHORT;
            let short = (lead > short).then_some((short, cost + SHORTER));
            [(lead, cost)].into_iter().chain(short).map(gate)
        };
        spots.into_iter().flat_map(gate).collect()
    }
}

fn ahead((p, v): Spot, walls: &[Rect], most: f64) -> f64 {
    let half = |r: &Rect| {
        let side = Point {
            x: if v[0] > 0 { r.origin.x } else { r.right() },
            y: if v[1] > 0 { r.origin.y } else { r.bottom() },
        };
        let far = along(v, p, side);
        let end = shifted(p, v, far + 1.0);
        (far > 0.0 && hits(p, end, r)).then_some(far / 2.0)
    };
    walls.iter().filter_map(half).fold(most, f64::min)
}

fn pieces(route: &[Point], curve: bool) -> Vec<[Point; 4]> {
    if curve {
        let all = route.windows(4).step_by(3);
        return all.map(|w| [w[0], w[1], w[2], w[3]]).collect();
    }
    let third = |w: &[Point]| {
        let at = |t| interpolate(w[0], w[1], t);
        [w[0], at(1.0 / 3.0), at(2.0 / 3.0), w[1]]
    };
    route.windows(2).map(third).collect()
}

fn on_piece(c: &[Point; 4], t: f64) -> (Point, [f64; 2]) {
    let s = 1.0 - t;
    let sum = |k: [f64; 4]| {
        let axis = |f: fn(&Point) -> f64| c.iter().zip(k).map(|(p, k)| f(p) * k).sum::<f64>();
        [axis(|p| p.x), axis(|p| p.y)]
    };
    let [x, y] = sum([s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t]);
    let [dx, dy] = sum([-s * s, s * s - 2.0 * s * t, 2.0 * s * t - t * t, t * t]);
    let long = dx.hypot(dy).max(1e-9);
    (Point { x, y }, [dx / long, dy / long])
}

pub fn stroke(g: &Graph, e: EdgeId) -> f64 {
    let width = g.edge_style(e).stroke_width;
    width.and_then(|w| w.parse().ok()).unwrap_or(2.0)
}

fn arrow(g: &Graph, e: EdgeId, end: usize) -> (bool, Option<String>) {
    let (arrows, heads) = (g.edge_arrows(e), g.edge_arrowheads(e));
    if end == 0 {
        (arrows.source, heads.source)
    } else {
        (arrows.target, heads.target)
    }
}

fn pointed(g: &Graph, e: EdgeId, end: usize) -> bool {
    let (arrow, head) = arrow(g, e, end);
    arrow && !matches!(head.as_deref(), Some("circle" | "filled-circle"))
}

pub fn label_at(g: &Graph, r: &LayoutResult, e: EdgeId) -> Option<Rect> {
    let label = r.edge_labels.get(&e).or_else(|| g.edge_label(e))?;
    let route = r.routes.get(&e).filter(|_| !label.text.is_empty())?;
    let on = top_left(
        route,
        label.position,
        stroke(g, e),
        label.percentage,
        label.size,
    );
    on.map(|origin| Rect {
        origin,
        size: label.size,
    })
}

fn drawn<'a>(g: &'a Graph, r: &'a LayoutResult) -> impl Iterator<Item = EdgeId> + 'a {
    let all = g.edges().map(|e| e.0);
    all.filter(|e| !r.removed_edges.contains(e))
}

pub fn pieces_of<'a>(r: &LayoutResult, edges: impl Iterator<Item = &'a EdgeId>) -> Vec<Line> {
    let routes = edges.filter_map(|e| r.routes.get(e));
    routes
        .flat_map(|p| p.windows(2).map(|w| [w[0], w[1]]))
        .collect()
}

fn titles<'a>(g: &'a Graph, r: &'a LayoutResult) -> impl Iterator<Item = Rect> + 'a {
    let filled: HashSet<NodeId> = g.nodes().filter_map(|(_, n)| n.parent).collect();
    let own = move |(id, n): (NodeId, &d2_rs_core::Node)| {
        let placed = r.node_labels.get(&id).filter(|_| filled.contains(&id))?;
        let size = placed.size.or(n.label_size)?;
        Some(title(*r.boxes.get(&id)?, placed.position.d2_name(), size))
    };
    g.nodes().filter_map(own)
}

impl Ends {
    fn move_titles(&self, g: &Graph, r: &mut LayoutResult) {
        let owners: HashSet<NodeId> = self.ports.iter().map(|p| p.owner).collect();
        for id in owners {
            let Some(n) = g.node(id) else { continue };
            let fixed = n.label_position != LabelPosition::Unset || n.has_icon;
            if fixed || matches!(n.shape, ShapeKind::Code | ShapeKind::Text) {
                continue;
            }
            let at = |way: Way| self.ports.iter().any(|p| p.owner == id && p.way == way);
            let filled = g.nodes().any(|(_, n)| n.parent == Some(id));
            let to = match (filled, at([0, -1]), at([0, 1])) {
                (true, true, _) => "INSIDE_TOP_LEFT",
                (true, false, _) => continue,
                (false, true, _) => continue,
                (false, false, true) if !at([1, 0]) && !at([-1, 0]) => continue,
                _ => "INSIDE_TOP_CENTER",
            };
            if let Some(l) = r.node_labels.get_mut(&id) {
                l.position = LabelPosition::from_d2_name(to);
            }
        }
    }

    pub fn tie(&mut self, g: &mut Graph, r: &mut LayoutResult) -> Result<(), String> {
        self.align(g, r);
        self.move_titles(g, r);
        let beside = self.stand_beside(g, r);
        self.zones = self.port_zones(g, r);
        let mut ranks: BTreeMap<usize, Vec<(f64, EdgeId)>> = BTreeMap::new();
        for (e, _) in g.edges() {
            self.stopped()?;
            if self.tied.contains_key(&e) || (0..2).any(|k| self.on_port(g, r, e, k)) {
                let far = r.routes.get(&e).and_then(|p| {
                    let (a, b) = (p.first()?, p.last()?);
                    Some((a.x - b.x).abs() + (a.y - b.y).abs())
                });
                let rank = ranks.entry(self.rank(e)).or_default();
                rank.push((far.unwrap_or(0.0), e));
            }
        }
        let mut left: HashSet<EdgeId> = ranks.values().flatten().map(|t| t.1).collect();
        let mut taken: Vec<(EdgeId, Point)> = Vec::new();
        for mut todo in ranks.into_values() {
            todo.sort_by(|a, b| a.0.total_cmp(&b.0));
            let bare: HashSet<EdgeId> = left.clone();
            for &(_, e) in &todo {
                self.stopped()?;
                let others: Vec<EdgeId> = drawn(g, r).filter(|o| !left.contains(o)).collect();
                let stops = [0, 1].map(|k| self.stop(g, r, (e, k), &others, &taken));
                let [Some(a), Some(b)] = stops else {
                    let what = d2_rs_core::edge_abs_id(g, e).unwrap_or_default();
                    let why = tr("{what}: this layout draws no line here");
                    return Err(why.replace("{what}", &what));
                };
                let shapes = self.walls(g, r, e);
                let words = others.iter().filter(|o| !bare.contains(o));
                let words = words.filter_map(|o| label_at(g, r, *o));
                let words: Vec<Rect> = words.chain(titles(g, r)).collect();
                let lines = others.iter().filter(|o| !self.same_port(e, **o));
                let mut lines = pieces_of(r, lines);
                lines.extend(others.iter().flat_map(|o| self.tails(r, e, *o)));
                let room = Room {
                    shapes: &shapes,
                    words: &words,
                    lines: &lines,
                };
                left.remove(&e);
                let (from, to) = (a.gates(&b, &shapes), b.gates(&a, &shapes));
                let straight = || Some(vec![from.first()?.at, to.first()?.at]);
                let direct = beside.contains(&e).then(|| self.direct(g, r, e)).flatten();
                let direct = direct.filter(|p| free(p, &shapes));
                let found = direct.or_else(|| around(&from, &to, room));
                let Some(mut route) = found.or_else(straight) else {
                    continue;
                };
                let last = route.len() - 1;
                for (k, at) in [(0, 0), (1, last)] {
                    if let Some(p) = self.door(g, r, (e, k)) {
                        route[at] = p.0;
                    }
                }
                for (k, at) in [route.first(), route.last()].into_iter().enumerate() {
                    if let (Some(Tie::Line(host)), Some(at)) = (self.end(e, k), at) {
                        taken.push((host, *at));
                    }
                }
                set(g, r, e, route, false);
            }
            let mut words: Vec<Rect> = drawn(g, r)
                .filter(|o| !bare.contains(o))
                .filter_map(|o| label_at(g, r, o))
                .chain(titles(g, r))
                .collect();
            for (_, e) in todo {
                self.stopped()?;
                let others: Vec<EdgeId> = drawn(g, r)
                    .filter(|o| *o != e && !left.contains(o))
                    .collect();
                let room = Room {
                    shapes: &self.walls(g, r, e),
                    words: &words,
                    lines: &pieces_of(r, others.iter()),
                };
                place_label(r, (e, stroke(g, e)), room);
                words.extend(label_at(g, r, e));
            }
        }
        Ok(())
    }

    fn door(&self, g: &Graph, r: &LayoutResult, (e, end): (EdgeId, usize)) -> Option<Spot> {
        let Some(Tie::Port(i)) = self.end(e, end) else {
            return None;
        };
        let p = &self.ports[i];
        let (way, gap) = self.gate(g, (e, end), p);
        Some((shifted(self.spot(g, r, p)?, way, gap), way))
    }

    fn outside(&self, g: &Graph, r: &LayoutResult, owner: NodeId, (at, way): Spot) -> f64 {
        let Some(own) = r.boxes.get(&owner).copied() else {
            return 0.0;
        };
        let marks = self.ports.iter().filter(|p| p.owner == owner);
        let marks = marks.filter_map(|p| Some(boxed(self.spot(g, r, p)?, p.size)));
        let whole = marks.fold(own, joined);
        let half = f64::from(way[0].abs()) * whole.size.width
            + f64::from(way[1].abs()) * whole.size.height;
        along(way, at, shifted(whole.center(), way, half / 2.0)).max(0.0)
    }

    fn direct(&self, g: &Graph, r: &LayoutResult, e: EdgeId) -> Option<Vec<Point>> {
        let end = usize::from(self.end(e, 0).is_none());
        let (from, way) = self.door(g, r, (e, end))?;
        let b = r.boxes.get(&node(g, e, 1 - end)?)?;
        let half = [b.size.height, b.size.width][usize::from(way[0] != 0)] / 2.0;
        let to = shifted(b.center(), back(way), half);
        let kind = g.node(node(g, e, 1 - end)?)?.shape;
        let to = trace_shape_border(kind, *b, to, from);
        let across = way[0] != 0;
        let off = if across { to.y - from.y } else { to.x - from.x };
        let mut route = if off.abs() < 1.0 {
            let to = match across {
                true => Point { y: from.y, ..to },
                false => Point { x: from.x, ..to },
            };
            vec![from, to]
        } else if across {
            let x = ((from.x + to.x) / 2.0).round();
            vec![from, Point { x, ..from }, Point { x, ..to }, to]
        } else {
            let y = ((from.y + to.y) / 2.0).round();
            vec![from, Point { y, ..from }, Point { y, ..to }, to]
        };
        if end == 1 {
            route.reverse();
        }
        Some(route)
    }

    pub fn rank(&self, e: EdgeId) -> usize {
        let ends = self.tied.get(&e).into_iter().flatten().flatten();
        let host = |t: &Tie| match t {
            Tie::Line(host) => 1 + self.rank(*host),
            Tie::Port(_) => 0,
        };
        ends.map(host).max().unwrap_or(0)
    }

    fn shares(&self, a: EdgeId, b: EdgeId, end: usize) -> bool {
        let port = self.end(b, end).filter(|t| matches!(t, Tie::Port(_)));
        port.is_some() && (0..2).any(|k| self.end(a, k) == port)
    }

    fn same_port(&self, a: EdgeId, b: EdgeId) -> bool {
        (0..2).any(|k| self.shares(a, b, k))
    }

    fn tails(&self, r: &LayoutResult, e: EdgeId, other: EdgeId) -> impl Iterator<Item = Line> {
        let route = r.routes.get(&other).filter(|_| self.same_port(e, other));
        let route = route.map_or(&[][..], Vec::as_slice);
        let tail = |on: &[Point], from: usize, to: usize| {
            let long = length(on);
            let near = interpolate(on[from], on[to], (LEAD / long.max(LEAD)).min(1.0));
            [on[from], near]
        };
        let ends = [route.first_chunk::<2>(), route.last_chunk::<2>()];
        let ends = [0, 1].map(|k| {
            let on = ends[k].filter(|_| !self.shares(e, other, k))?;
            Some(tail(on, k, 1 - k))
        });
        ends.into_iter().flatten()
    }

    fn normal(&self, g: &Graph, r: &LayoutResult, e: EdgeId, end: usize) -> Option<(Rect, Spot)> {
        let own = node(g, e, end)?;
        let b = *r.boxes.get(&own)?;
        let route = r.routes.get(&e)?;
        let at = *if end == 0 {
            route.first()
        } else {
            route.last()
        }?;
        let c = b.center();
        let far = |w: &Way| {
            let half = f64::from(w[0].abs()) * b.size.width + f64::from(w[1].abs()) * b.size.height;
            along(*w, c, at) / (half / 2.0).max(1.0)
        };
        let way = WAYS.into_iter().max_by(|v, w| far(v).total_cmp(&far(w)))?;
        Some((b, (at, way)))
    }

    fn sides(&self, b: Rect, inner: bool) -> Vec<(Line, Way)> {
        let c = b.center();
        let side = |w: Way| {
            let half = [b.size.width / 2.0, b.size.height / 2.0];
            let on = Point {
                x: c.x + f64::from(w[0]) * half[0],
                y: c.y + f64::from(w[1]) * half[1],
            };
            let turned: Way = [w[1].abs(), w[0].abs()];
            let long = half[usize::from(w[0] != 0)];
            let long = long - INSET.min(long / 2.0);
            let run = [shifted(on, turned, -long), shifted(on, turned, long)];
            (run, if inner { back(w) } else { w })
        };
        WAYS.into_iter().map(side).collect()
    }

    fn stopped(&self) -> Result<(), String> {
        self.cancel
            .error()
            .map_or(Ok(()), |why| Err(why.to_string()))
    }

    fn port_zones(&self, g: &Graph, r: &LayoutResult) -> HashMap<NodeId, Vec<Rect>> {
        let mut out: HashMap<NodeId, Vec<Rect>> = HashMap::new();
        for p in &self.ports {
            let size = p.size.map(|s| s + 2.0 * INSET);
            let zone = self.spot(g, r, p).map(|at| boxed(at, size));
            out.entry(p.owner).or_default().extend(zone);
        }
        out
    }

    fn on_port(&self, g: &Graph, r: &LayoutResult, e: EdgeId, end: usize) -> bool {
        let own = node(g, e, end).filter(|_| self.end(e, end).is_none());
        let Some(zones) = own.and_then(|own| self.zones.get(&own)) else {
            return false;
        };
        let at = self.normal(g, r, e, end).map(|n| n.1.0);
        at.is_some_and(|at| zones.iter().any(|z| within(z, at)))
    }

    pub fn gate(&self, g: &Graph, (e, end): (EdgeId, usize), p: &Port) -> (Way, f64) {
        let inner = self.inward(g, e, end);
        (if inner { back(p.way) } else { p.way }, p.depth())
    }

    fn stop(
        &self,
        g: &Graph,
        r: &LayoutResult,
        (e, end): (EdgeId, usize),
        others: &[EdgeId],
        taken: &[(EdgeId, Point)],
    ) -> Option<Stop> {
        let (arrow, head) = arrow(g, e, end);
        let pointed = pointed(g, e, end);
        let long = arrow_size(head.as_deref().unwrap_or("triangle"), stroke(g, e))[0];
        let reach = if arrow { LEAD.max(long + TAIL) } else { LEAD };
        r.routes.get(&e)?;
        let inner = self.inward(g, e, end);
        if let Some(Tie::Port(i)) = self.end(e, end) {
            let (mut at, way) = self.door(g, r, (e, end))?;
            if !inner {
                let owner = self.ports[i].owner;
                at = shifted(at, way, self.outside(g, r, owner, (at, way)));
            }
            return Some(Stop {
                points: vec![((at, way), 0.0)],
                reach,
                ..Default::default()
            });
        }
        if let Some(Tie::Line(host)) = self.end(e, end) {
            let route = r.routes.get(&host)?;
            let gap = match pointed {
                true => LINE_GAP + (stroke(g, host) / 2.0).floor(),
                false => 0.0,
            };
            let clear = CLEAR + (stroke(g, e) * DOT[1]).max(DOT[0]);
            let ends = [0, 1].map(|k| {
                let (arrow, head) = self::arrow(g, host, k);
                let wide = stroke(g, host);
                let trim = (1.5 + wide) / 2.0 + if arrow { wide } else { 0.0 };
                let head = arrow_size(head.as_deref().unwrap_or("triangle"), wide)[0];
                (trim, clear + if arrow { head } else { 0.0 })
            });
            let mut out = on_line(route, r.route_is_curve(g, host), gap, ends);
            out.reach = reach;
            let near = |p: &Point| boxed(*p, [2.0 * APART; 2]);
            let taken = taken.iter().filter(|t| t.0 == host).map(|t| &t.1);
            out.avoid.extend(taken.map(near));
            out.avoid
                .extend(label_at(g, r, host).map(|l| grown(l, INSET)));
            let other = others.iter().filter(|o| **o != host);
            let other = other.filter_map(|o| r.routes.get(o));
            let other = other.flat_map(|p| p.windows(2)).filter(|w| level(w));
            out.avoid.extend(other.map(|w| grown(spanned(w), INSET)));
            return Some(out);
        }
        let own = node(g, e, end)?;
        let (b, (at, way)) = self.normal(g, r, e, end)?;
        let mut out = Stop {
            runs: self.sides(b, inner),
            avoid: self.zones.get(&own).cloned().unwrap_or_default(),
            shape: Some((g.node(own)?.shape, b)),
            reach,
            ..Default::default()
        };
        if within(&grown(b, 2.0 * INSET), at) {
            let way = if inner { back(way) } else { way };
            out.points.push(((at, way), 0.0));
        }
        for (s, w) in out.runs.clone() {
            for (t, extra) in PLACES {
                let on = out.traced((interpolate(s[0], s[1], t), w));
                out.points.push((on, OTHER_SIDE + extra));
            }
        }
        for o in others {
            let (Some(l), Some(route)) = (g.edge(*o), r.routes.get(o)) else {
                continue;
            };
            let ends = [(l.source, route.first()), (l.target, route.last())];
            let here = ends.into_iter().filter(|h| h.0 == own);
            let zone = |h: (NodeId, Option<&Point>)| Some(boxed(*h.1?, [2.0 * INSET; 2]));
            out.avoid.extend(here.filter_map(zone));
        }
        Some(out)
    }

    fn open(&self, g: &Graph, e: EdgeId, end: usize, out: &mut HashSet<NodeId>) {
        if let Some(Tie::Line(host)) = self.end(e, end) {
            (0..2).for_each(|k| self.open(g, host, k, out));
            return;
        }
        let own = self.on(g, e, end);
        let from = own.filter(|_| self.inward(g, e, end));
        let from = from.or_else(|| parent(g, own?));
        out.extend(std::iter::successors(from, |p| parent(g, *p)));
    }

    fn walls(&self, g: &Graph, r: &LayoutResult, e: EdgeId) -> Vec<Rect> {
        let mut open = HashSet::new();
        (0..2).for_each(|k| self.open(g, e, k, &mut open));
        let shut = |(id, n): &(NodeId, &d2_rs_core::Node)| {
            n.parent.is_none_or(|p| open.contains(&p)) && !open.contains(id)
        };
        let boxes = g.nodes().filter(shut);
        let mut boxes: BTreeMap<NodeId, Rect> = boxes
            .filter_map(|(id, _)| Some((id, *r.boxes.get(&id)?)))
            .collect();
        let mut out = Vec::new();
        let plain = [0, 1].map(|k| node(g, e, k).filter(|_| self.end(e, k).is_none()));
        for (i, (p, mark)) in self.ports.iter().zip(self.marks(g, r)).enumerate() {
            match (boxes.get_mut(&p.owner), mark) {
                (Some(_), Some(m)) if plain.contains(&Some(p.owner)) => out.push(m),
                (Some(b), Some(m)) => *b = joined(*b, m),
                (None, Some(m)) if (0..2).all(|k| self.end(e, k) != Some(Tie::Port(i))) => {
                    out.push(m);
                }
                _ => {}
            }
        }
        out.extend(boxes.into_values());
        out
    }
}

fn joined(a: Rect, b: Rect) -> Rect {
    let (left, top) = (a.origin.x.min(b.origin.x), a.origin.y.min(b.origin.y));
    let (right, bottom) = (a.right().max(b.right()), a.bottom().max(b.bottom()));
    Rect {
        origin: Point { x: left, y: top },
        size: Size {
            width: right - left,
            height: bottom - top,
        },
    }
}

fn place_label(r: &mut LayoutResult, (e, thick): (EdgeId, f64), room: Room<'_>) {
    let Some(size) = r.edge_labels.get(&e).map(|l| l.size) else {
        return;
    };
    let Some(route) = r.routes.get(&e) else {
        return;
    };
    let ends = route.first().into_iter().chain(route.last());
    let mut busy = [room.shapes, room.words].concat();
    busy.extend(ends.map(|p| boxed(*p, [LEAD; 2])));
    let mut best = (f64::INFINITY, 0.5);
    let (mut before, total) = (0.0, length(route));
    if total <= 0.0 {
        return;
    }
    let longest = route.windows(2).map(length).fold(0.0, f64::max);
    for w in route.windows(2) {
        let long = length(w);
        let flat = (w[0].y - w[1].y).abs() < (w[0].x - w[1].x).abs();
        let seen = long - if flat { size.width } else { size.height };
        for (i, t) in CAPTIONS.into_iter().enumerate() {
            let at = (before + long * t) / total;
            let Some(origin) = top_left(route, LabelPosition::UnlockedTop, thick, at, size) else {
                continue;
            };
            let own = Rect { origin, size };
            let shapes = busy.iter().filter(|b| b.overlaps(own)).count();
            let lines = room.lines.iter().filter(|l| hits(l[0], l[1], &own));
            let spoiled = SPOILED * (shapes + lines.count()) as f64;
            let short = (longest - long) * SHORT_PART;
            let price = spoiled + (SEEN - seen).max(0.0) + short + i as f64;
            if price < best.0 {
                best = (price, at);
            }
        }
        before += long;
    }
    if let Some(l) = r.edge_labels.get_mut(&e) {
        (l.position, l.percentage) = (LabelPosition::UnlockedTop, best.1);
        r.edge_label_percentage_commits.insert(e);
    }
}

fn level(w: &[Point]) -> bool {
    (w[0].x - w[1].x).abs() < 1e-6 || (w[0].y - w[1].y).abs() < 1e-6
}

fn on_line(route: &[Point], curve: bool, gap: f64, ends: [(f64, f64); 2]) -> Stop {
    let mut out = Stop::default();
    if !curve {
        let bend = |p: &Point| boxed(*p, [BEND; 2]);
        let bends = route.get(1..route.len() - 1).unwrap_or_default();
        out.avoid.extend(bends.iter().map(bend));
    }
    let steps = if curve { CURVE } else { 1 };
    let mut line: Vec<(Point, [f64; 2])> = Vec::new();
    for piece in pieces(route, curve) {
        line.extend((0..=steps).map(|i| on_piece(&piece, i as f64 / steps as f64)));
    }
    let far = |a: Point, b: Point| (a.x - b.x).hypot(a.y - b.y);
    let whole: f64 = line.windows(2).map(|w| far(w[0].0, w[1].0)).sum();
    let [(first, from), (last, to)] = ends;
    let drawn = whole - first - last;
    let fits = |at: &f64| *at >= from && *at <= whole - to;
    let all = (1..PARTS).map(|k| first + drawn * k as f64 / PARTS as f64);
    let mut places: Vec<f64> = all.filter(fits).collect();
    if places.is_empty() {
        places.push(whole / 2.0);
    }
    let mut walked = 0.0;
    let mut places = places.into_iter().peekable();
    for w in line.windows(2) {
        let long = far(w[0].0, w[1].0);
        while let Some(at) = places.next_if(|at| *at <= walked + long) {
            let at = interpolate(w[0].0, w[1].0, (at - walked) / long.max(1e-9));
            let [x, y] = w[0].1;
            for way in WAYS {
                let dot = f64::from(way[0]) * x + f64::from(way[1]) * y;
                if dot.abs() < CROSSING {
                    out.points.push(((shifted(at, way, gap), way), 0.0));
                }
            }
        }
        walked += long;
    }
    let mut walked = 0.0;
    for w in route.windows(2).filter(|_| !curve) {
        let (a, b, long) = (w[0], w[1], far(w[0], w[1]));
        let low = (from - walked).max(APART);
        let high = (whole - to - walked).min(long - APART);
        walked += long;
        if !level(w) || low >= high {
            continue;
        }
        let run = [low, high].map(|t| interpolate(a, b, t / long));
        for way in if (a.x - b.x).abs() < 1e-6 {
            [[1, 0], [-1, 0]]
        } else {
            [[0, 1], [0, -1]]
        } {
            out.runs.push((run.map(|p| shifted(p, way, gap)), way));
        }
    }
    out
}
