use super::d2_ends::holds;
use super::d2_newer::PILL_PAD;
use super::d2_route::{Room, Way, along, anywhere, around, free, shifted};
use super::d2_sizes::arrow_size;
use super::d2_tie::{label_at, pieces_of, stroke};
use d2_rs_core::{
    CancellationToken, Edge, EdgeId, Graph, GridSpacing, LayoutResult, NodeId, Point, Rect, Size,
};
use iron_sheets_app_core::d2::arrange::{
    Arrange, CYCLE_PADDING, Child, Link, MARK, Pull, Ring, Shape, TOP, fitting, grid_lanes, lanes,
    loop_middle, loop_radius, nearly_square,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

const LANE: f64 = 24.0;
const STEPS: usize = 14;
const CURVE: usize = 32;
const TRACK: f64 = 32.0;
const NEXT_TRACK: f64 = 42.0;
const MOST_TRACKS: usize = 100;
const LOOP_HALF: f64 = 11.0;
const TITLE_BAND: f64 = 4.0;
const LEAST_RING: f64 = 144.0;

pub type Fits = HashMap<NodeId, [bool; 2]>;

struct Scope {
    id: Option<NodeId>,
    arrange: Arrange,
    children: Vec<NodeId>,
    placed: Vec<Child>,
    links: Vec<Link>,
    depth: usize,
    inset: [f64; 2],
}

pub fn parent(g: &Graph, id: NodeId) -> Option<NodeId> {
    g.node(id).and_then(|n| n.parent)
}

pub fn depth(g: &Graph, id: NodeId) -> usize {
    std::iter::successors(parent(g, id), |p| parent(g, *p)).count() + 1
}

fn in_grid(g: &Graph, id: NodeId) -> bool {
    let size = match parent(g, id).and_then(|p| g.node(p)) {
        Some(p) => p.grid_rows.or(p.grid_columns),
        None => g.root_grid_rows.or(g.root_grid_columns),
    };
    size.is_some()
}

fn own_name(g: &Graph, id: NodeId) -> String {
    let full = g.node(id).map_or("", |n| &n.external_id);
    let above = parent(g, id).and_then(|p| g.node(p));
    let own = above
        .and_then(|p| full.strip_prefix(&p.external_id)?.strip_prefix('.'))
        .unwrap_or(full);
    own.trim_matches(['"', '\'']).to_string()
}

fn links(g: &Graph, children: &[NodeId]) -> Vec<Link> {
    let at = |id: NodeId| {
        let mut up = std::iter::successors(Some(id), |p| parent(g, *p));
        up.find_map(|id| children.iter().position(|c| *c == id))
    };
    let link = |(id, e): (EdgeId, &Edge)| {
        let width = stroke(g, id);
        let ends = [at(e.source)?, at(e.target)?];
        let (heads, on) = (g.edge_arrowheads(id), g.edge_arrows(id));
        let arrow = |on: bool, head: &Option<String>| match on {
            true => arrow_size(head.as_deref().unwrap_or("triangle"), width)[0],
            false => 0.0,
        };
        let text = g.edge_label(id).filter(|l| !l.text.is_empty());
        let names = g.edge_arrowhead_labels(id);
        let wide = |l: &Option<d2_rs_core::ArrowheadLabel>| {
            let l = l.as_ref().filter(|l| l.size.width > 0.0);
            l.map_or(0.0, |l| l.size.width + 2.0 * PILL_PAD[0])
        };
        Some(Link {
            ends,
            arrows: arrow(on.source, &heads.source) + arrow(on.target, &heads.target),
            label: text.map_or([0.0; 2], |l| [l.size.width, l.size.height]),
            end_labels: [wide(&names.source), wide(&names.target)],
        })
    };
    g.edges().filter_map(link).collect()
}

fn scopes(g: &mut Graph, all: &[Arrange], fits: &Fits) -> Vec<Scope> {
    let find = |gap: Option<f64>| {
        let i = gap.filter(|g| *g >= MARK as f64)? as usize - MARK;
        all.get(i).cloned()
    };
    let mut ids: Vec<Option<NodeId>> = g.nodes().map(|(id, _)| Some(id)).collect();
    ids.push(None);
    let mut out = Vec::new();
    for id in ids {
        let gap = id.map_or(g.root_grid_gap, |id| g.grid_spacing(id).grid_gap);
        let Some(mut arrange) = find(gap) else {
            continue;
        };
        if let (Shape::Cycle { .. }, Some(n)) = (&arrange.shape, id.and_then(|id| g.node(id))) {
            let title = n.label_size.filter(|l| l.width > 0.0);
            arrange.padding[1] += title.map_or(0.0, |l| l.height + TITLE_BAND);
        }
        let [across, down] = arrange.padding;
        match id {
            Some(id) => g.set_grid_spacing(
                id,
                GridSpacing {
                    grid_gap: None,
                    horizontal_gap: Some(across),
                    vertical_gap: Some(down),
                },
            ),
            None => g.root_grid_gap = Some(across),
        }
        let mut children: Vec<NodeId> = g
            .nodes()
            .filter(|(_, n)| n.parent == id && n.near.is_none() && n.d2_near_key.is_none())
            .map(|(id, _)| id)
            .collect();
        if let Shape::Cycle { order, .. } = &arrange.shape {
            let at = order.iter().enumerate().map(|(i, n)| (n.as_str(), i));
            let at: HashMap<&str, usize> = at.collect();
            let place = |id: &NodeId| at.get(own_name(g, *id).to_lowercase().as_str()).copied();
            children.sort_by_cached_key(|id| place(id).unwrap_or(usize::MAX));
        }
        let [rows, columns] = nearly_square(children.len());
        match id.and_then(|id| g.node_mut(id)) {
            Some(n) => (n.grid_rows, n.grid_columns) = (Some(rows), Some(columns)),
            None => (g.root_grid_rows, g.root_grid_columns) = (Some(rows), Some(columns)),
        }
        out.push(Scope {
            placed: children
                .iter()
                .map(|c| Child {
                    name: own_name(g, *c),
                    size: [0.0; 2],
                    border: g.shape_stroke_width(*c),
                    fit: fits.get(c).copied().unwrap_or_default(),
                })
                .collect(),
            links: links(g, &children),
            depth: id.map_or(0, |id| depth(g, id)),
            inset: arrange.padding,
            id,
            arrange,
            children,
        });
    }
    out.retain(|s| !s.children.is_empty());
    out.sort_by_key(|s| s.depth);
    out
}

fn sized(g: &Graph, r: &LayoutResult, s: &Scope) -> Vec<Child> {
    let filled: HashSet<NodeId> = g.nodes().filter_map(|(_, n)| n.parent).collect();
    let size = |c: &NodeId| match g.node(*c) {
        Some(n) if !filled.contains(c) => n.size,
        _ => r.boxes.get(c).map(|b| b.size).unwrap_or_default(),
    };
    let all = s.children.iter().map(size).zip(&s.placed);
    all.map(|(size, child)| Child {
        size: [size.width, size.height],
        ..child.clone()
    })
    .collect()
}

fn is_cycle(s: &Scope) -> bool {
    matches!(s.arrange.shape, Shape::Cycle { .. })
}

fn pulls(g: &Graph, r: &LayoutResult, s: &Scope) -> Vec<Pull> {
    let Some(id) = s.id.filter(|_| is_cycle(s)) else {
        return Vec::new();
    };
    let up = |id: NodeId| std::iter::successors(Some(id), |p| parent(g, *p));
    let child = |id: NodeId| up(id).find_map(|id| s.children.iter().position(|c| *c == id));
    let side = |other: NodeId| {
        let (Some(a), Some(b)) = (r.boxes.get(&id), r.boxes.get(&other)) else {
            return TOP;
        };
        let (right, down) = (
            [a.origin.x + a.size.width, b.origin.x + b.size.width],
            [a.origin.y + a.size.height, b.origin.y + b.size.height],
        );
        let sides = [
            (a.origin.y - down[1], TOP),
            (b.origin.x - right[0], 0.0),
            (b.origin.y - down[0], FRAC_PI_2),
            (a.origin.x - right[1], PI),
        ];
        let widest = sides.into_iter().max_by(|a, b| a.0.total_cmp(&b.0));
        widest.map_or(TOP, |s| s.1)
    };
    let pull = |own: NodeId, other: NodeId| {
        let outside = !up(other).any(|p| p == id);
        Some((child(own).filter(|_| outside)?, side(other)))
    };
    let both = g
        .edges()
        .flat_map(|(_, e)| [(e.source, e.target), (e.target, e.source)]);
    both.filter_map(|(own, other)| pull(own, other)).collect()
}

fn inset(r: &LayoutResult, s: &Scope) -> Option<[f64; 2]> {
    if is_cycle(s) {
        return None;
    }
    let own = r.boxes.get(&s.id?)?;
    let first = s.children.iter().filter_map(|c| r.boxes.get(c));
    let (x, y) = first.fold((f64::MAX, f64::MAX), |m, b| {
        (m.0.min(b.origin.x), m.1.min(b.origin.y))
    });
    let [across, down] = s.arrange.padding;
    (x < f64::MAX).then(|| [(x - own.origin.x).max(across), (y - own.origin.y).max(down)])
}

fn fit_cells(g: &Graph, r: &mut LayoutResult, fits: &Fits) -> HashSet<Option<NodeId>> {
    let mut moved = HashSet::new();
    let filled: HashSet<NodeId> = g.nodes().filter_map(|(_, n)| n.parent).collect();
    for (id, fit) in fits {
        let Some(n) = g.node(*id).filter(|_| !filled.contains(id)) else {
            continue;
        };
        let Some(cell) = r.boxes.get(id).copied().filter(|_| in_grid(g, *id)) else {
            continue;
        };
        let mut to = cell;
        if fit[0] && n.size.width < cell.size.width {
            to.origin.x += ((cell.size.width - n.size.width) / 2.0).round();
            to.size.width = n.size.width;
        }
        if fit[1] && n.size.height < cell.size.height {
            to.origin.y += ((cell.size.height - n.size.height) / 2.0).round();
            to.size.height = n.size.height;
        }
        if to != cell {
            put(g, r, *id, to.origin, to.size);
            moved.insert(n.parent);
        }
    }
    moved
}

fn outer_lines(g: &Graph, cycles: &HashSet<NodeId>) -> Vec<(EdgeId, Edge)> {
    let lifted = |own: NodeId, other: NodeId| {
        let shut = |id: &NodeId| cycles.contains(id) && *id != other && !holds(g, *id, other);
        let up = std::iter::successors(Some(own), |p| parent(g, *p));
        up.filter(shut).last().unwrap_or(own)
    };
    let all = g.edges().filter_map(|(id, e)| {
        let mut to = e.clone();
        to.source = lifted(e.source, e.target);
        to.target = lifted(e.target, e.source);
        ((to.source, to.target) != (e.source, e.target)).then_some((id, to))
    });
    all.collect()
}

pub fn lay_out(
    g: &mut Graph,
    all: &[Arrange],
    fits: &Fits,
    cancel: &CancellationToken,
    run: impl Fn(&Graph) -> Result<LayoutResult, String>,
) -> Result<LayoutResult, String> {
    let mut scopes = if all.is_empty() {
        Vec::new()
    } else {
        scopes(g, all, fits)
    };
    let cycles = scopes.iter().filter(|s| is_cycle(s));
    let cycles: HashSet<NodeId> = cycles.filter_map(|s| s.id).collect();
    let run = |g: &Graph| {
        let lines = outer_lines(g, &cycles);
        if lines.is_empty() {
            return run(g);
        }
        let mut whole = g.clone();
        for (id, e) in lines {
            let new = whole.add_edge(e);
            whole.set_edge_label(new, g.edge_label(id).cloned());
            whole.set_edge_arrows(new, g.edge_arrows(id));
        }
        let mut r = run(&whole)?;
        r.routes.retain(|id, _| g.edge(*id).is_some());
        r.route_curves.retain(|id, _| g.edge(*id).is_some());
        r.edge_labels.retain(|id, _| g.edge(*id).is_some());
        Ok(r)
    };
    let mut r = run(g)?;
    if scopes.is_empty() {
        let moved = fit_cells(g, &mut r, fits);
        if !moved.is_empty() {
            reroute(g, &mut r, &moved, &HashMap::new(), cancel)?;
        }
        return Ok(r);
    }
    for s in &mut scopes {
        s.inset = inset(&r, s).unwrap_or(s.inset);
    }
    let levels = scopes.last().map_or(0, |s| s.depth);
    for level in (1..=levels).rev() {
        let mut changed = false;
        for s in scopes.iter().filter(|s| s.depth == level) {
            let Some(id) = s.id else { continue };
            let children = sized(g, &r, s);
            let least = match g.node(id).and_then(|n| n.label_size) {
                _ if !is_cycle(s) => 0.0,
                title => LEAST_RING.max(title.map_or(0.0, |l| l.width)) - 2.0 * CYCLE_PADDING[0],
            };
            let pulls = pulls(g, &r, s);
            let p = (s.arrange).place(&children, &s.links, &pulls, [least.max(0.0), 0.0])?;
            let [rows, columns] = fitting(&children, p.size);
            let pad = s.arrange.padding;
            let mut size = Size {
                width: p.size[0] + s.inset[0] + pad[0],
                height: p.size[1] + s.inset[1] + pad[1],
            };
            g.set_grid_spacing(
                id,
                GridSpacing {
                    grid_gap: Some(0.0),
                    ..Default::default()
                },
            );
            if let Some(n) = g.node_mut(id) {
                let given = n.declared_size.unwrap_or(n.size);
                if n.fixed_width {
                    size.width = size.width.max(given.width);
                }
                if n.fixed_height {
                    size.height = size.height.max(given.height);
                }
                n.size = size;
                n.declared_size = Some(size);
                (n.grid_rows, n.grid_columns) = (Some(rows), Some(columns));
                (n.fixed_width, n.fixed_height) = (true, true);
            }
            changed = true;
        }
        if changed {
            r = run(g)?;
        }
    }
    let mut rings = HashMap::new();
    let mut moved = fit_cells(g, &mut r, fits);
    for s in &scopes {
        let children = sized(g, &r, s);
        let (origin, least) = match s.id.and_then(|id| r.boxes.get(&id)) {
            Some(b) => {
                let pad = s.arrange.padding;
                let origin = [b.origin.x + s.inset[0], b.origin.y + s.inset[1]];
                let room = [
                    b.size.width - s.inset[0] - pad[0],
                    b.size.height - s.inset[1] - pad[1],
                ];
                (origin, room)
            }
            None => ([0.0; 2], [0.0; 2]),
        };
        let pulls = pulls(g, &r, s);
        let p = s.arrange.place(&children, &s.links, &pulls, least)?;
        for (child, [x, y, w, h]) in s.children.iter().zip(&p.rects) {
            let to = Point {
                x: origin[0] + x,
                y: origin[1] + y,
            };
            put(
                g,
                &mut r,
                *child,
                to,
                Size {
                    width: *w,
                    height: *h,
                },
            );
        }
        if let Some(mut ring) = p.ring {
            ring.center = [ring.center[0] + origin[0], ring.center[1] + origin[1]];
            rings.insert(s.id, (ring, &s.children));
        }
        moved.insert(s.id);
    }
    reroute(g, &mut r, &moved, &rings, cancel)?;
    Ok(r)
}

fn put(g: &Graph, r: &mut LayoutResult, root: NodeId, to: Point, size: Size) {
    let Some(b) = r.boxes.get_mut(&root) else {
        return;
    };
    let by = Point {
        x: to.x - b.origin.x,
        y: to.y - b.origin.y,
    };
    b.size = size;
    let inside = |id: NodeId| std::iter::successors(Some(id), |p| parent(g, *p)).any(|p| p == root);
    let add = |p: &mut Point| {
        p.x += by.x;
        p.y += by.y;
    };
    for (id, b) in &mut r.boxes {
        if inside(*id) {
            add(&mut b.origin);
        }
    }
    for line in &mut r.sequence_lifelines {
        if inside(line.actor) {
            line.route.iter_mut().for_each(add);
        }
    }
    for (id, e) in g.edges() {
        if inside(e.source)
            && inside(e.target)
            && let Some(route) = r.routes.get_mut(&id)
        {
            route.iter_mut().for_each(add);
        }
    }
}

pub fn insert(g: &Graph, r: &mut LayoutResult, id: NodeId, way: Way, by: f64) {
    let Some(b) = r.boxes.get(&id).copied() else {
        return;
    };
    let half = [b.size.width, b.size.height][usize::from(way[0] == 0)] / 2.0;
    let cut = shifted(b.center(), way, half - 1.0);
    let over = |p: Point| along(way, cut, p) > 0.0;
    let side = |b: &Rect, sign: f64| {
        let far = [b.size.width, b.size.height][usize::from(way[0] == 0)] / 2.0;
        over(shifted(b.center(), way, sign * far))
    };
    let up: Vec<NodeId> = std::iter::successors(Some(id), |p| parent(g, *p)).collect();
    let mut wider = up.clone();
    let mut moves: HashMap<NodeId, (NodeId, bool)> = HashMap::new();
    for (id, _) in g.nodes() {
        let own = std::iter::successors(Some(id), |p| parent(g, *p));
        let block = own.take_while(|n| !up.contains(n)).last();
        let Some((block, b)) = block.and_then(|b| Some((b, r.boxes.get(&b)?))) else {
            continue;
        };
        let stretched = in_grid(g, block) && side(b, 1.0) && !side(b, -1.0);
        if stretched && block == id {
            wider.push(id);
        }
        moves.insert(id, (block, !stretched && over(b.center())));
    }
    for (e, l) in g.edges() {
        let Some(route) = r.routes.get_mut(&e).filter(|p| p.len() > 1) else {
            continue;
        };
        let ends = [moves.get(&l.source), moves.get(&l.target)];
        let mut go: Vec<bool> = route.iter().map(|p| over(*p)).collect();
        let last = go.len() - 1;
        match ends {
            [Some(a), Some(b)] if a.0 == b.0 => go.fill(a.1),
            _ => {
                for (end, at, next) in [(ends[0], 0, 1), (ends[1], last, last - 1)] {
                    let Some((_, own)) = end else { continue };
                    if along(way, route[at], route[next]).abs() < 0.5 {
                        go[next] = *own;
                    }
                    go[at] = *own;
                }
            }
        }
        for (p, _) in route.iter_mut().zip(go).filter(|p| p.1) {
            *p = shifted(*p, way, by);
        }
    }
    let moved = |id: &NodeId| moves.get(id).is_some_and(|m| m.1);
    for line in r.sequence_lifelines.iter_mut().filter(|l| moved(&l.actor)) {
        line.route
            .iter_mut()
            .for_each(|p| *p = shifted(*p, way, by));
    }
    for (id, b) in &mut r.boxes {
        if wider.contains(id) {
            b.size.width += by * f64::from(way[0].abs());
            b.size.height += by * f64::from(way[1].abs());
            if way[0] + way[1] < 0 {
                b.origin = shifted(b.origin, way, by);
            }
        } else if moved(id) {
            b.origin = shifted(b.origin, way, by);
        }
    }
}

type Rings<'a> = HashMap<Option<NodeId>, (Ring, &'a Vec<NodeId>)>;

struct Track {
    side: usize,
    level: f64,
    span: [f64; 2],
}

struct Sweep<'a> {
    ring: &'a Ring,
    from: usize,
    back: bool,
    off: f64,
}

fn place_in<'a>(g: &Graph, rings: &'a Rings<'_>, id: NodeId) -> Option<(&'a Ring, Option<usize>)> {
    let (ring, children) = rings.get(&parent(g, id))?;
    let child = children.iter().position(|c| *c == id)?;
    Some((ring, ring.order.iter().position(|o| *o == child)))
}

fn sweep<'a>(g: &Graph, rings: &'a Rings<'_>, e: &Edge) -> Option<Sweep<'a>> {
    let (ring, i) = place_in(g, rings, e.source)?;
    let (_, j) = place_in(g, rings, e.target).filter(|_| same_scope(g, e))?;
    let (i, j, n) = (i?, j?, ring.order.len());
    let (from, back) = match () {
        () if (i + 1) % n == j => (i, false),
        () if (j + 1) % n == i => (j, true),
        () => return None,
    };
    Some(Sweep {
        ring,
        from,
        back,
        off: 0.0,
    })
}

fn same_scope(g: &Graph, e: &Edge) -> bool {
    parent(g, e.source) == parent(g, e.target)
}

fn reroute(
    g: &mut Graph,
    r: &mut LayoutResult,
    moved: &HashSet<Option<NodeId>>,
    rings: &Rings<'_>,
    cancel: &CancellationToken,
) -> Result<(), String> {
    let mut groups: BTreeMap<(NodeId, NodeId), Vec<EdgeId>> = BTreeMap::new();
    let mut loops: BTreeMap<NodeId, Vec<EdgeId>> = BTreeMap::new();
    for (id, e) in g.edges() {
        if e.source == e.target {
            if moved.contains(&parent(g, e.source)) {
                loops.entry(e.source).or_default().push(id);
            }
        } else if crosses(g, e, moved) {
            let pair = (e.source.min(e.target), e.source.max(e.target));
            groups.entry(pair).or_default().push(id);
        }
    }
    let stopped = || cancel.error().map_or(Ok(()), |why| Err(why.to_string()));
    for (node, ids) in loops {
        for (nth, id) in ids.into_iter().enumerate() {
            stopped()?;
            if let Some(route) = own_loop(g, r, rings, (node, id), nth) {
                set(g, r, id, route, false);
            }
        }
    }
    let mut tracks: Vec<Track> = Vec::new();
    let mut done: Vec<EdgeId> = Vec::new();
    for ids in groups.into_values() {
        let mut lines: Vec<EdgeId> = Vec::new();
        let mut arcs: BTreeMap<usize, Vec<(EdgeId, Edge, Sweep<'_>)>> = BTreeMap::new();
        for id in ids {
            stopped()?;
            let Some(e) = g.edge(id).cloned() else {
                continue;
            };
            match sweep(g, rings, &e) {
                Some(s) => arcs.entry(s.from).or_default().push((id, e, s)),
                None => lines.push(id),
            }
        }
        for all in arcs.into_values() {
            let count = all.len();
            let label = |id: &EdgeId| g.edge_label(*id).map_or(0.0, |l| l.size.height);
            let apart = lanes(all.iter().map(|a| label(&a.0)).fold(0.0, f64::max));
            for (i, (id, e, mut s)) in all.into_iter().enumerate() {
                stopped()?;
                s.off = (i as f64 - (count - 1) as f64 / 2.0) * apart;
                match arc(g, r, &s, id, &e) {
                    Some(route) => set(g, r, id, route, false),
                    None => lines.push(id),
                }
                done.push(id);
            }
        }
        let count = lines.len();
        let label = |id: &EdgeId| {
            g.edge_label(*id)
                .map_or([0.0; 2], |l| [l.size.width, l.size.height])
        };
        let widest = lines
            .iter()
            .map(label)
            .fold([0.0_f64; 2], |m, l| [0, 1].map(|k| m[k].max(l[k])));
        for (i, id) in lines.into_iter().enumerate() {
            stopped()?;
            let lane = Lane {
                at: i,
                count,
                label: widest,
            };
            if let Some(route) = straight(g, r, rings, id, &lane, (&mut tracks, &done)) {
                set(g, r, id, route, false);
                done.push(id);
            }
        }
    }
    Ok(())
}

struct Lane {
    at: usize,
    count: usize,
    label: [f64; 2],
}

impl Lane {
    fn off(&self, axis: usize, side: f64, ringed: bool) -> f64 {
        let apart = match ringed {
            true => lanes(self.label[1]).min(side / self.count as f64),
            false if axis == 0 => grid_lanes(self.count, self.label[0], side),
            false => grid_lanes(self.count, 0.0, side),
        };
        (self.at as f64 - (self.count - 1) as f64 / 2.0) * apart
    }
}

fn straight(
    g: &Graph,
    r: &LayoutResult,
    rings: &Rings<'_>,
    id: EdgeId,
    lane: &Lane,
    (tracks, done): (&mut Vec<Track>, &[EdgeId]),
) -> Option<Vec<Point>> {
    let e = g.edge(id)?;
    let (a, b) = (*r.boxes.get(&e.source)?, *r.boxes.get(&e.target)?);
    let ringed = same_scope(g, e) && rings.contains_key(&parent(g, e.source));
    let (mut p, mut q) = (a.center(), b.center());
    let shared = |from: [f64; 2], long: [f64; 2]| {
        let low = from[0].max(from[1]);
        let high = (from[0] + long[0]).min(from[1] + long[1]);
        (high > low && !ringed).then_some(((low + high) / 2.0, high - low))
    };
    let across = shared([a.origin.x, b.origin.x], [a.size.width, b.size.width]);
    let down = shared([a.origin.y, b.origin.y], [a.size.height, b.size.height]);
    if let Some((x, side)) = across {
        let x = x + lane.off(0, side, false);
        (p.x, q.x) = (x, x);
    } else if let Some((y, side)) = down {
        let y = y + lane.off(1, side, false);
        (p.y, q.y) = (y, y);
    } else if (p.x - q.x).abs() >= (p.y - q.y).abs() {
        let by = lane.off(1, a.size.height.min(b.size.height), ringed);
        p.y += by;
        q.y += by;
    } else {
        let by = lane.off(0, a.size.width.min(b.size.width), ringed);
        p.x += by;
        q.x += by;
    }
    let mut line = vec![p, q];
    let others = obstacles(g, r, e);
    let slanted = across.is_none() && down.is_none();
    let at_ring = [e.source, e.target].map(|n| rings.contains_key(&parent(g, n)));
    let at_ring = at_ring.contains(&true);
    if !ringed && (!free(&line, &others) || slanted && at_ring) {
        let track = match at_ring {
            true => None,
            false => beside(a, b, &others, tracks),
        };
        let bent = track.or_else(|| {
            let words: Vec<Rect> = done.iter().filter_map(|e| label_at(g, r, *e)).collect();
            let room = Room {
                shapes: &others,
                words: &words,
                lines: &pieces_of(r, done.iter()),
            };
            around(&anywhere(p), &anywhere(q), room)
        });
        line = bent.unwrap_or(line);
    }
    clipped(g, r, id, (a, b), line)
}

fn beside(a: Rect, b: Rect, others: &[Rect], tracks: &mut Vec<Track>) -> Option<Vec<Point>> {
    let all = || others.iter().chain([&a, &b]);
    let edge = |of: fn(&Rect) -> f64, pick: fn(f64, f64) -> f64| all().map(of).reduce(pick);
    let hull = [
        edge(|r| r.origin.y, f64::min)?,
        edge(|r| r.origin.y + r.size.height, f64::max)?,
        edge(|r| r.origin.x, f64::min)?,
        edge(|r| r.origin.x + r.size.width, f64::max)?,
    ];
    let (p, q) = (a.center(), b.center());
    let mut best: Option<(f64, Track, Vec<Point>)> = None;
    for (side, from) in hull.into_iter().enumerate() {
        let sign = if side % 2 == 0 { -1.0 } else { 1.0 };
        let level_line = side < 2;
        let (s, t) = if level_line { (p.x, q.x) } else { (p.y, q.y) };
        let span = [s.min(t), s.max(t)];
        let taken = |level: f64| {
            tracks.iter().any(|t| {
                t.side == side
                    && (t.level - level).abs() < NEXT_TRACK
                    && t.span[0] < span[1]
                    && t.span[1] > span[0]
            })
        };
        let levels = (0..MOST_TRACKS).map(|k| from + sign * (TRACK + k as f64 * NEXT_TRACK));
        let Some(level) = levels.into_iter().find(|l| !taken(*l)) else {
            continue;
        };
        let turn = |p: Point| match level_line {
            true => Point { x: p.x, y: level },
            false => Point { x: level, y: p.y },
        };
        let route = vec![p, turn(p), turn(q), q];
        let steps = route.windows(2);
        let long: f64 = steps
            .map(|w| (w[0].x - w[1].x).abs() + (w[0].y - w[1].y).abs())
            .sum();
        if best.as_ref().is_none_or(|b| long < b.0) && free(&route, others) {
            best = Some((long, Track { side, level, span }, route));
        }
    }
    let (_, track, route) = best?;
    tracks.push(track);
    Some(route)
}

fn own_loop(
    g: &Graph,
    r: &LayoutResult,
    rings: &Rings<'_>,
    (node, id): (NodeId, EdgeId),
    nth: usize,
) -> Option<Vec<Point>> {
    let b = *r.boxes.get(&node)?;
    let middle = b.center();
    if let Some((ring, on)) = place_in(g, rings, node) {
        let out = [middle.x - ring.center[0], middle.y - ring.center[1]];
        let long = out[0].hypot(out[1]);
        let way = match on.filter(|_| long > 1.0) {
            Some(_) => out.map(|v| v / long),
            None => [0.0, -1.0],
        };
        let size = g
            .edge_label(id)
            .map_or([0.0; 2], |l| [l.size.width, l.size.height]);
        return Some(circle(b, way, loop_radius(size, nth)));
    }
    let nth = nth as f64 + 1.0;
    let half = (LOOP_HALF * nth).min(b.size.height / 2.0 - 1.0).max(0.0);
    let far = b.origin.x + b.size.width + LANE * nth;
    let at = |x: f64, y: f64| Point { x, y };
    let (top, bottom) = (middle.y - half, middle.y + half);
    let line = vec![
        at(middle.x, top),
        at(far, top),
        at(far, bottom),
        at(middle.x, bottom),
    ];
    clipped(g, r, id, (b, b), line)
}

fn circle(b: Rect, way: [f64; 2], radius: f64) -> Vec<Point> {
    let off = loop_middle([b.size.width, b.size.height], way, radius);
    let (x, y) = (b.center().x + off[0], b.center().y + off[1]);
    let first = (-way[1]).atan2(-way[0]);
    let point = |t: f64| Point {
        x: x + radius * t.cos(),
        y: y + radius * t.sin(),
    };
    let outside = |t: &f64| {
        let p = point(first + t);
        let (dx, dy) = (p.x - b.center().x, p.y - b.center().y);
        dx.abs() > b.size.width / 2.0 || dy.abs() > b.size.height / 2.0
    };
    let steps = || (0..=360).map(|i| f64::from(i).to_radians());
    let from = steps().find(outside).unwrap_or(0.0);
    let to = steps().rev().find(outside).unwrap_or(TAU);
    turned(first + from, to - from, point)
}

fn turned(from: f64, by: f64, point: impl Fn(f64) -> Point) -> Vec<Point> {
    let part = |i: usize| point(from + by * i as f64 / CURVE as f64);
    (0..=CURVE).map(part).collect()
}

fn obstacles(g: &Graph, r: &LayoutResult, e: &Edge) -> Vec<Rect> {
    let up = |id: NodeId| std::iter::successors(Some(id), |p| parent(g, *p));
    let open: HashSet<NodeId> = up(e.source).chain(up(e.target)).collect();
    let shut = |(id, n): &(NodeId, &d2_rs_core::Node)| {
        let within = n.parent.is_none_or(|p| open.contains(&p));
        let own = n.parent == Some(e.source) || n.parent == Some(e.target);
        within && !own && !open.contains(id)
    };
    let all = g.nodes().filter(shut);
    all.filter_map(|(id, _)| r.boxes.get(&id).copied())
        .collect()
}

fn crosses(g: &Graph, e: &Edge, moved: &HashSet<Option<NodeId>>) -> bool {
    let up = |id: NodeId| -> Vec<NodeId> {
        std::iter::successors(Some(id), |p| parent(g, *p)).collect()
    };
    let (a, b) = (up(e.source), up(e.target));
    let shifted = |own: &[NodeId], other: &[NodeId]| {
        own.iter()
            .take_while(|n| !other.contains(n))
            .any(|n| moved.contains(&parent(g, *n)))
    };
    shifted(&a, &b) || shifted(&b, &a)
}

fn clipped(
    g: &Graph,
    r: &LayoutResult,
    id: EdgeId,
    (a, b): (Rect, Rect),
    points: Vec<Point>,
) -> Option<Vec<Point>> {
    let labels = Some(&r.node_labels);
    d2_rs_dagre::trace_placed_edge_polyline(g, id, a, b, labels, points)
}

pub fn set(g: &mut Graph, r: &mut LayoutResult, id: EdgeId, route: Vec<Point>, curve: bool) {
    r.routes.insert(id, route);
    r.route_curves.insert(id, curve);
    g.set_edge_is_curve(id, curve);
    if let Some(l) = g.edge_label(id).filter(|l| !l.text.is_empty()) {
        let mut l = r.edge_labels.get(&id).unwrap_or(l).clone();
        l.position = d2_rs_core::LabelPosition::InsideMiddleCenter;
        r.edge_labels.insert(id, l);
    }
}

fn arc(g: &Graph, r: &LayoutResult, s: &Sweep<'_>, id: EdgeId, e: &Edge) -> Option<Vec<Point>> {
    let both = (*r.boxes.get(&e.source)?, *r.boxes.get(&e.target)?);
    let (a, b) = if s.back { (both.1, both.0) } else { both };
    let [x, y] = s.ring.center;
    let radius = s.ring.radius + s.off;
    let angle = |p: Point| (p.y - y).atan2(p.x - x);
    let turn = |from: f64, to: f64| (to - from).rem_euclid(TAU);
    let point = |t: f64| Point {
        x: x + radius * t.cos(),
        y: y + radius * t.sin(),
    };
    let (from, to) = (angle(a.center()), angle(b.center()));
    let far = 4.0 * (radius + a.size.width + a.size.height + b.size.width + b.size.height);
    let outside = |t: f64, own: Rect, source: bool| {
        let (p, c) = (point(t), own.center());
        let away = (p.x - c.x).hypot(p.y - c.y);
        if away < 1e-6 {
            return Some(false);
        }
        let end = Point {
            x: c.x + (p.x - c.x) / away * far,
            y: c.y + (p.y - c.y) / away * far,
        };
        let line = if source { vec![c, end] } else { vec![end, c] };
        let cut = clipped(g, r, id, both, line)?;
        let edge = if source { cut.first() } else { cut.last() }?;
        Some(away > (edge.x - c.x).hypot(edge.y - c.y))
    };
    let half = turn(from, to) / 2.0;
    let leave = |start: f64, sign: f64, own: Rect, source: bool| {
        let (mut low, mut high) = (0.0, half);
        for _ in 0..STEPS {
            let mid = (low + high) / 2.0;
            if outside(start + sign * mid, own, source)? {
                high = mid;
            } else {
                low = mid;
            }
        }
        Some(start + sign * high)
    };
    let (from, to) = (leave(from, 1.0, a, !s.back)?, leave(to, -1.0, b, s.back)?);
    let mut route = turned(from, turn(from, to), point);
    if s.back {
        route.reverse();
    }
    Some(route)
}
