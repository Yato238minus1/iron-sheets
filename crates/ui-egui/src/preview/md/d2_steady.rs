use super::d2_picture::flattened;
use super::d2_render::{Laid, in_sequence};
use super::d2_tie::stroke;
use super::diagram::{on_path, path_at, path_length};
use super::play::eased;
use d2_rs_core::connection_icon::{endpoint_insets, label_top_left};
use d2_rs_core::{EdgeId, Graph, LayoutResult, NodeId, Point, Rect as Frame, ShapeKind, Size};
use egui::emath::normalized_angle;
use egui::{Pos2, Rect, Vec2, lerp, pos2, vec2};
use std::collections::{BTreeMap, BTreeSet};

const SLACK: f32 = 2.0;
const FASTER: f32 = 1.5;

type Mark = (NodeId, String, usize);
type Marks = BTreeMap<Mark, Vec<Pos2>>;

struct Places {
    boxes: BTreeMap<NodeId, Rect>,
    lines: BTreeMap<EdgeId, Vec<Pos2>>,
    marks: Marks,
}

impl Places {
    fn of(laid: &Laid) -> Self {
        let at = |p: &Point| pos2(p.x as f32, p.y as f32);
        let r = &laid.result;
        let lines = r.routes.iter().map(|(id, route)| {
            let points = route.iter().map(at).collect();
            (*id, flattened(points, r.route_is_curve(&laid.graph, *id)))
        });
        Self {
            lines: lines.collect(),
            boxes: (r.boxes.iter())
                .map(|(id, r)| (*id, Rect::from_min_size(at(&r.origin), size(&r.size))))
                .collect(),
            marks: if r.sequence_lifelines.is_empty() && r.sequence_v2.is_empty() {
                Marks::new()
            } else {
                marks(&mut r.clone(), None)
            },
        }
    }

    fn line(&self, id: EdgeId) -> Option<&[Pos2]> {
        self.lines.get(&id).map(Vec::as_slice)
    }
}

fn size(s: &Size) -> Vec2 {
    vec2(s.width as f32, s.height as f32)
}

fn marks(r: &mut LayoutResult, to: Option<&Marks>) -> Marks {
    let mut out = Marks::new();
    let mut mark = |key: Mark, from: Point, points: &mut [Point]| {
        let wanted = to.and_then(|t| t.get(&key));
        for (p, to) in points.iter_mut().zip(wanted.into_iter().flatten()) {
            let to = point(*to);
            (p.x, p.y) = (to.x - from.x, to.y - from.y);
        }
        let at = |p: &Point| pos2((p.x + from.x) as f32, (p.y + from.y) as f32);
        out.insert(key, points.iter().map(at).collect());
    };
    for l in &mut r.sequence_lifelines {
        let key = (l.actor, l.target_id.clone(), 0);
        mark(key, Point { x: 0.0, y: 0.0 }, &mut l.route);
    }
    for shown in r.sequence_v2.values_mut() {
        for p in &mut shown.repeats {
            if let Some(b) = r.boxes.get(&p.actor) {
                let far = Point {
                    x: p.rect.right(),
                    y: p.rect.bottom(),
                };
                let mut ends = [p.rect.origin, far];
                mark((p.actor, p.id.clone(), 0), b.origin, &mut ends);
                if to.is_some() {
                    let off = r.node_motion_offsets.get(&p.actor).copied();
                    let off = off.unwrap_or_default();
                    ends = ends.map(|e| Point {
                        x: (e.x - off.x).round(),
                        y: (e.y - off.y).round(),
                    });
                }
                p.rect.origin = ends[0];
                p.rect.size.width = ends[1].x - ends[0].x;
                p.rect.size.height = ends[1].y - ends[0].y;
            }
        }
        for l in shown.lines.iter_mut().filter(|l| l.target.is_none()) {
            if let Some(b) = r.boxes.get(&l.source) {
                let key = (l.source, l.lifeline_id.clone(), l.index);
                mark(key, b.origin, &mut l.route);
            }
        }
    }
    out
}

pub fn steady(samples: &mut [Laid], end: &Laid) {
    let Some((start, rest)) = samples.split_first_mut() else {
        return;
    };
    if rest.iter().chain([&*start]).any(|s| !comparable(s, end)) {
        return;
    }
    let poses: Vec<Places> = ([&*start].into_iter().chain(&*rest).chain([end]))
        .map(Places::of)
        .collect();
    let (first, last) = (&poses[0], &poses[poses.len() - 1]);
    let same = |p: &Places| {
        let mut pairs = p.marks.iter().zip(&last.marks);
        p.marks.len() == last.marks.len()
            && pairs.all(|(a, b)| a.0 == b.0 && a.1.len() == b.1.len())
    };
    if !poses.iter().all(same) {
        return;
    }
    let g = &end.graph;
    let inner: BTreeSet<NodeId> = g.nodes().filter_map(|(_, n)| n.parent).collect();
    let timed = g.nodes().map(|n| n.0).filter(|id| in_sequence(g, *id, *id));
    let timed: BTreeSet<NodeId> = timed.collect();
    let whole = |id: &NodeId| inner.contains(id) || timed.contains(id);
    let boxes = inner.difference(&timed).copied().collect();
    let curve = progress(start, rest, end, &boxes);
    let jumps = |far: &dyn Fn(&Places, &Places) -> f32| {
        let way = far(first, last);
        let mut steps = poses.windows(2).zip(curve.windows(2));
        steps.any(|(w, p)| far(&w[0], &w[1]) > FASTER * way * (p[1] - p[0]) + SLACK)
    };
    let shapes = (last.boxes.keys())
        .any(|id| jumps(&|a, b| boxes_apart(a, b, *id, whole(id)).unwrap_or(0.0)));
    let ends = |id: EdgeId| g.edge(id).map(|e| [e.source, e.target]);
    let bent = |id: EdgeId| jumps(&|a, b| lines_apart(a, b, id, ends(id)).unwrap_or(0.0));
    let shapes = shapes
        || (last.marks.keys()).any(|m| jumps(&|a, b| marks_apart(&a.marks[m], &b.marks[m])))
        || (!timed.is_empty() && last.lines.keys().any(|id| bent(*id)));
    let mut all: Vec<EdgeId> = last.lines.keys().copied().collect();
    all.sort_by_key(|id| end.rank(*id));
    let mut lines: Vec<EdgeId> = Vec::new();
    for id in all {
        if shapes || (0..2).any(|k| end.host(id, k).is_some_and(|h| lines.contains(&h))) || bent(id)
        {
            lines.push(id);
        }
    }
    let labels = last.lines.keys().filter_map(|id| {
        let ends = [center(start, *id)?, center(end, *id)?];
        let moved = ends[0] != ends[1] || first.lines.get(id) != last.lines.get(id);
        (moved || lines.contains(id)).then_some((*id, ends))
    });
    let labels: Vec<(EdgeId, [Pos2; 2])> = labels.collect();
    for (sample, &p) in rest.iter_mut().zip(&curve[1..]) {
        let near = &(if p < 0.5 { &*start } else { end }).result;
        for (id, title) in &mut sample.result.node_labels {
            if let Some(rest) = near.node_labels.get(id) {
                (title.position, title.icon_position) = (rest.position, rest.icon_position);
            }
        }
    }
    if !shapes && lines.is_empty() && labels.is_empty() {
        return;
    }
    for (sample, &p) in rest.iter_mut().zip(&curve[1..]) {
        if shapes {
            for (id, to) in &last.boxes {
                let r = &mut sample.result;
                if let Some(from) = first.boxes.get(id)
                    && let Some(now) = r.boxes.get_mut(id)
                {
                    let own = (!whole(id)).then_some(now.size);
                    let (frame, rest) = moved(*from, *to, own, p);
                    *now = frame;
                    r.node_motion_offsets.insert(*id, point(rest.to_pos2()));
                }
            }
            let way = first.marks.iter().zip(last.marks.values());
            let way = way.map(|((m, a), b)| (m.clone(), lerped(a, b, p)));
            marks(&mut sample.result, Some(&way.collect()));
        }
        let mut now = Places::of(sample);
        for id in &lines {
            let Some(route) = line(first, last, &now, end, *id, p) else {
                continue;
            };
            let r = &mut sample.result;
            r.route_curves.insert(*id, false);
            let mut points: Vec<Point> = route.iter().copied().map(point).collect();
            if let Some([a, b]) = ends(*id).filter(|[a, b]| in_sequence(g, *a, *b)) {
                let [a, b] = [a, b].map(|n| r.node_motion_offsets.get(&n).copied());
                let (a, b) = (a.unwrap_or_default(), b.unwrap_or_default());
                let last = (points.len() - 1) as f64;
                for (i, q) in points.iter_mut().enumerate() {
                    let u = i as f64 / last;
                    q.x -= lerp(a.x..=b.x, u);
                    q.y -= lerp(a.y..=b.y, u);
                }
            }
            r.routes.insert(*id, points);
            now.lines.insert(*id, route);
        }
        for (id, ends) in &labels {
            if let (Some(a), Some(b), Some(now)) = (first.line(*id), last.line(*id), now.line(*id))
                && let Some(label) = sample.result.edge_labels.get_mut(id)
                && let Some(from) = start.result.edge_labels.get(id)
                && let Some(to) = end.result.edge_labels.get(id)
                && let Some(center) = beside([a, b, now], *ends, p)
            {
                label.position = if p < 0.5 { from } else { to }.position;
                label.percentage = lerp(from.percentage..=to.percentage, f64::from(p));
                let at = center - size(&label.size) / 2.0;
                sample.captions.insert(*id, point(at));
            }
        }
    }
}

fn center(laid: &Laid, id: EdgeId) -> Option<Pos2> {
    let (g, r) = (&laid.graph, &laid.result);
    let l = r.edge_labels.get(&id)?;
    let line = stroke(g, id);
    let route = r.routes.get(&id)?;
    let icon = g.connection_icon(id).moving_footprint();
    let round = g.edge_style(id).border_radius.and_then(|b| b.parse().ok());
    let curve = r.route_is_curve(g, id);
    let insets = if route.len() > 2 {
        let (a, b) = g.endpoint_stroke_widths(id);
        let arrows = g.edge_arrows(id);
        endpoint_insets(line, a, b, arrows.source, arrows.target)
    } else {
        [0.0; 2]
    };
    let (place, share) = (l.position, l.percentage);
    let round = round.unwrap_or(10.0);
    let at = label_top_left(
        route, place, line, share, l.size, icon, round, curve, insets,
    )?;
    let center = pos2(at.x as f32, at.y as f32) + size(&l.size) / 2.0;
    center.is_finite().then_some(center)
}

fn comparable(a: &Laid, b: &Laid) -> bool {
    let (a, b) = (&a.graph, &b.graph);
    let names = |g| Graph::nodes(g).map(|(_, n)| &n.external_id);
    let ends = |g| Graph::edges(g).map(|(_, e)| (e.source, e.target));
    names(a).eq(names(b)) && ends(a).eq(ends(b))
}

fn progress(start: &Laid, rest: &[Laid], end: &Laid, inner: &BTreeSet<NodeId>) -> Vec<f32> {
    let grown = |l: &Laid| {
        let boxes = (l.result.boxes.iter())
            .filter(|(id, _)| !inner.contains(id))
            .filter_map(|(id, r)| Some((r.size, start.result.boxes.get(id)?.size)));
        let labels = (l.result.edge_labels.iter())
            .filter_map(|(id, r)| Some((r.size, start.result.edge_labels.get(id)?.size)));
        let by = boxes
            .chain(labels)
            .map(|(a, b)| (size(&a) - size(&b)).abs());
        by.map(|d| d.x + d.y).sum::<f32>()
    };
    let all = grown(end);
    let time = |i: usize| i as f64 / (rest.len() + 1) as f64;
    let off = |curve: &dyn Fn(f64) -> f64| {
        let off = rest.iter().enumerate();
        off.map(|(i, s)| (grown(s) / all - curve(time(i + 1)) as f32).abs())
            .sum::<f32>()
    };
    let even = all > 1.0 && off(&|t| t) < off(&eased);
    (0..=rest.len() + 1)
        .map(|i| if even { time(i) } else { eased(time(i)) } as f32)
        .collect()
}

fn boxes_apart(a: &Places, b: &Places, id: NodeId, corners: bool) -> Option<f32> {
    let (a, b) = (a.boxes.get(&id)?, b.boxes.get(&id)?);
    Some(if corners {
        a.min.distance(b.min).max(a.max.distance(b.max))
    } else {
        a.center().distance(b.center())
    })
}

fn lines_apart(a: &Places, b: &Places, id: EdgeId, ends: Option<[NodeId; 2]>) -> Option<f32> {
    let seen = |places: &Places, u: f32| {
        let line = places.lines.get(&id)?;
        let [s, t] = ends?.map(|e| places.boxes.get(&e).map(Rect::center));
        Some(path_at(line, path_length(line) * u)? - s?.lerp(t?, u))
    };
    let at = (0..=16).map(|i| i as f32 / 16.0);
    at.map(|u| Some((seen(a, u)? - seen(b, u)?).length()))
        .try_fold(0.0, |far: f32, d| Some(far.max(d?)))
}

fn marks_apart(a: &[Pos2], b: &[Pos2]) -> f32 {
    let apart = a.iter().zip(b).map(|(a, b)| a.distance(*b));
    apart.fold(0.0, f32::max)
}

fn lerped(a: &[Pos2], b: &[Pos2], p: f32) -> Vec<Pos2> {
    a.iter().zip(b).map(|(a, b)| a.lerp(*b, p)).collect()
}

fn point(p: Pos2) -> Point {
    Point {
        x: f64::from(p.x),
        y: f64::from(p.y),
    }
}

fn moved(from: Rect, to: Rect, own: Option<Size>, p: f32) -> (Frame, Vec2) {
    let now = match own {
        Some(s) => Rect::from_center_size(from.center().lerp(to.center(), p), size(&s)),
        None => Rect::from_min_max(from.min.lerp(to.min, p), from.max.lerp(to.max, p)),
    };
    let origin = now.min.round();
    let grown = (now.max.round() - origin).max(Vec2::splat(1.0));
    let frame = Frame {
        origin: point(origin),
        size: own.unwrap_or(Size {
            width: f64::from(grown.x),
            height: f64::from(grown.y),
        }),
    };
    (frame, now.min - origin)
}

fn line(
    first: &Places,
    last: &Places,
    now: &Places,
    board: &Laid,
    id: EdgeId,
    p: f32,
) -> Option<Vec<Pos2>> {
    let (a, b) = (first.lines.get(&id)?, last.lines.get(&id)?);
    let edge = board.graph.edge(id)?;
    let end = |k: usize, node: NodeId, a: Option<&Pos2>, b: Option<&Pos2>| {
        if let Some(host) = board.host(id, k) {
            let line = |places| Places::line(places, host);
            return beside([line(first)?, line(last)?, line(now)?], [*a?, *b?], p);
        }
        if in_sequence(&board.graph, edge.source, edge.target) {
            return Some(a?.lerp(*b?, p));
        }
        let shape = board.graph.node(node)?.shape;
        let (from, to) = (first.boxes.get(&node)?, last.boxes.get(&node)?);
        let now = now.boxes.get(&node)?;
        Some(around(shape, (*from, *a?), (*to, *b?), *now, p))
    };
    let ends = [
        end(0, edge.source, a.first(), b.first())?,
        end(1, edge.target, a.last(), b.last())?,
    ];
    let mut out: Vec<Pos2> = Vec::new();
    for q in between(a, b, ends, p) {
        if out.last().is_none_or(|l| l.distance(q) > 0.5) {
            out.push(q);
        }
    }
    (out.len() > 1).then_some(out)
}

fn beside([a, b, now]: [&[Pos2]; 3], [from, to]: [Pos2; 2], p: f32) -> Option<Pos2> {
    let part = |line: &[Pos2], end| {
        let (at, on) = on_path(line, end)?;
        Some((at / path_length(line).max(1e-3), end - on))
    };
    let (from, to) = (part(a, from)?, part(b, to)?);
    let at = lerp(from.0..=to.0, p) * path_length(now);
    Some(path_at(now, at)? + from.1 + (to.1 - from.1) * p)
}

fn between(a: &[Pos2], b: &[Pos2], ends: [Pos2; 2], p: f32) -> Vec<Pos2> {
    let corners = |points: &[Pos2]| {
        let long = path_length(points).max(1e-3);
        let mut gone = 0.0;
        let next = points.windows(2).map(|w| {
            gone += w[0].distance(w[1]) / long;
            gone
        });
        std::iter::once(0.0).chain(next).collect::<Vec<f32>>()
    };
    let (at_a, at_b) = (corners(a), corners(b));
    let plain: Vec<(f32, Pos2)> = if a.len() == b.len() {
        let pairs = at_a.iter().zip(&at_b).zip(a.iter().zip(b));
        pairs
            .map(|((u, v), (a, b))| (lerp(*u..=*v, p), a.lerp(*b, p)))
            .collect()
    } else {
        let mut all: Vec<f32> = at_a.iter().chain(&at_b).copied().collect();
        all.sort_by(f32::total_cmp);
        let at = |u: f32| {
            let [a, b] = [a, b].map(|l| path_at(l, u * path_length(l)));
            Some((u, a?.lerp(b?, p)))
        };
        all.into_iter().filter_map(at).collect()
    };
    let (Some(s), Some(t)) = (plain.first(), plain.last()) else {
        return Vec::new();
    };
    let (s, t) = (ends[0] - s.1, ends[1] - t.1);
    (plain.iter())
        .map(|(u, q)| *q + s * (1.0 - u) + t * *u)
        .collect()
}

fn around(shape: ShapeKind, from: (Rect, Pos2), to: (Rect, Pos2), now: Rect, p: f32) -> Pos2 {
    let half = |r: Rect| (r.size() * 0.5).max(Vec2::splat(1.0));
    let [a, b] = [from, to].map(|(r, end)| (end - r.center()) / half(r));
    let edge = |v: Vec2| match shape {
        ShapeKind::Circle | ShapeKind::Oval => v.length(),
        ShapeKind::Diamond => v.x.abs() + v.y.abs(),
        _ => v.x.abs().max(v.y.abs()),
    };
    let way = Vec2::angled(a.angle() + normalized_angle(b.angle() - a.angle()) * p);
    now.center() + way / edge(way) * lerp(edge(a)..=edge(b), p) * half(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_turns_into_another_one_without_a_jump() {
        let a = [pos2(0.0, 0.0), pos2(100.0, 0.0)];
        let b = [pos2(0.0, 0.0), pos2(100.0, 0.0), pos2(100.0, 100.0)];
        let at = |p| between(&a, &b, [a[0], a[1].lerp(b[2], p)], p);
        let has = |line: Vec<Pos2>, corners: [Pos2; 3]| {
            let near = |c: &Pos2| line.iter().any(|q| q.distance(*c) < 0.01);
            assert!(corners.iter().all(near), "{line:?}");
        };
        has(at(0.0), [a[0], pos2(50.0, 0.0), a[1]]);
        has(at(0.5), [a[0], pos2(75.0, 0.0), pos2(100.0, 50.0)]);
        has(at(1.0), b);
        assert!(between(&[], &b, [a[0], a[1]], 0.5).is_empty());
        let c = [b[0], pos2(0.0, 100.0), b[2]];
        let half = between(&b, &c, [b[0], b[2]], 0.5);
        assert_eq!(half, [b[0], pos2(50.0, 50.0), b[2]]);
    }

    #[test]
    fn an_end_stays_on_the_edge_of_its_shape() {
        let small = Rect::from_center_size(pos2(0.0, 0.0), vec2(40.0, 20.0));
        let large = Rect::from_center_size(pos2(100.0, 0.0), vec2(80.0, 40.0));
        let now = Rect::from_center_size(pos2(50.0, 0.0), vec2(60.0, 30.0));
        let (right, below) = (small.right_center(), large.center_bottom());
        let at = |shape, p| around(shape, (small, right), (large, below), now, p);
        let box_corner = at(ShapeKind::Rectangle, 0.5);
        assert!(box_corner.distance(now.right_bottom()) < 0.01);
        let round = (at(ShapeKind::Oval, 0.5) - now.center()) / (now.size() * 0.5);
        assert!((round.length() - 1.0).abs() < 0.01);
        let rhomb = (at(ShapeKind::Diamond, 0.5) - now.center()) / (now.size() * 0.5);
        assert!((rhomb.x + rhomb.y - 1.0).abs() < 0.01);
        for shape in [ShapeKind::Rectangle, ShapeKind::Oval, ShapeKind::Diamond] {
            assert!(at(shape, 0.0).distance(now.right_center()) < 0.01);
            assert!(at(shape, 1.0).distance(now.center_bottom()) < 0.01);
        }
    }
}
