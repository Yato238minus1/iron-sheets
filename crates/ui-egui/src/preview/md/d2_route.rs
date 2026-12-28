use d2_rs_core::{Point, Rect, Size};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::ops::Range;

const LEVELS: [[f64; 3]; 3] = [
    [12.0, f64::INFINITY, 0.0],
    [4.0, f64::INFINITY, 30.0],
    [1.0, 6.0, 200.0],
];
pub const LEAD: f64 = 20.0;
const TURN: f64 = 36.0;
const EARLY: f32 = 1.0;
const LEAN: f64 = 0.03;
const WORDS: f64 = 2.0;
const COVERED: f32 = 250.0;
const CROSSED: f32 = 25.0;
const NEAR: f64 = 240.0;
const MOST: usize = 200;
const MANY: usize = 150;
const JOG: f64 = 12.0;
const EDGE: f64 = 0.5;
const SAME: f64 = 1e-6;

pub type Way = [i8; 2];
pub const WAYS: [Way; 4] = [[1, 0], [0, 1], [-1, 0], [0, -1]];
pub type Line = [Point; 2];

#[derive(Clone, Copy, Debug)]
pub struct Gate {
    pub at: Point,
    pub way: Way,
    pub lead: f64,
    pub cost: f64,
}

pub fn anywhere(at: Point) -> [Gate; 4] {
    WAYS.map(|way| Gate {
        at,
        way,
        lead: 0.0,
        cost: 0.0,
    })
}

pub fn shifted(p: Point, way: Way, by: f64) -> Point {
    Point {
        x: p.x + f64::from(way[0]) * by,
        y: p.y + f64::from(way[1]) * by,
    }
}

pub fn boxed(middle: Point, [width, height]: [f64; 2]) -> Rect {
    Rect {
        origin: Point {
            x: middle.x - width / 2.0,
            y: middle.y - height / 2.0,
        },
        size: Size { width, height },
    }
}

pub fn grown(r: Rect, by: f64) -> Rect {
    boxed(
        r.center(),
        [r.size.width + 2.0 * by, r.size.height + 2.0 * by],
    )
}

pub fn spanned(w: &[Point]) -> Rect {
    let (a, b) = (w[0], w[w.len() - 1]);
    let middle = Point {
        x: (a.x + b.x) / 2.0,
        y: (a.y + b.y) / 2.0,
    };
    boxed(middle, [(a.x - b.x).abs(), (a.y - b.y).abs()])
}

pub fn along(way: Way, from: Point, to: Point) -> f64 {
    f64::from(way[0]) * (to.x - from.x) + f64::from(way[1]) * (to.y - from.y)
}

pub fn back(way: Way) -> Way {
    way.map(|w| -w)
}

fn sides(r: &Rect, by: f64) -> [f64; 4] {
    [
        r.origin.x - by,
        r.origin.y - by,
        r.origin.x + r.size.width + by,
        r.origin.y + r.size.height + by,
    ]
}

pub fn hits(a: Point, b: Point, r: &Rect) -> bool {
    let [left, top, right, bottom] = sides(r, -EDGE);
    let (mut low, mut high) = (0.0_f64, 1.0_f64);
    for (from, by, min, max) in [(a.x, b.x - a.x, left, right), (a.y, b.y - a.y, top, bottom)] {
        if by.abs() < 1e-9 {
            if from <= min || from >= max {
                return false;
            }
            continue;
        }
        let (s, t) = ((min - from) / by, (max - from) / by);
        low = low.max(s.min(t));
        high = high.min(s.max(t));
    }
    low < high
}

pub fn free(route: &[Point], obstacles: &[Rect]) -> bool {
    route
        .windows(2)
        .all(|w| obstacles.iter().all(|r| !hits(w[0], w[1], r)))
}

fn bends((p, v): (Point, Way), (q, w): (Point, Way)) -> f64 {
    let ahead = along(v, p, q) > -SAME;
    if v == back(w) {
        let off = along([v[1], v[0]], p, q).abs();
        match ahead {
            true if off < SAME => 0.0,
            true => 2.0,
            false => 4.0,
        }
    } else if v == w {
        2.0
    } else if ahead && along(w, q, p) > -SAME {
        1.0
    } else {
        3.0
    }
}

struct Wall {
    sides: [f64; 4],
    tolls: [f32; 2],
    line: bool,
}

#[derive(Clone, Copy, Default)]
pub struct Room<'a> {
    pub shapes: &'a [Rect],
    pub words: &'a [Rect],
    pub lines: &'a [Line],
}

pub fn around(from: &[Gate], to: &[Gate], room: Room<'_>) -> Option<Vec<Point>> {
    if to.len() > from.len() {
        let mut route = around(to, from, room)?;
        route.reverse();
        return Some(route);
    }
    let axis = |k: usize| {
        let all = from.iter().chain(to).map(|g| [g.at.x, g.at.y][k]);
        let (low, high) = all.fold((f64::MAX, f64::MIN), |m, v| (m.0.min(v), m.1.max(v)));
        [low - NEAR, high + NEAR]
    };
    let [xs, ys] = [axis(0), axis(1)];
    let near = |s: &[f64; 4]| s[0] < xs[1] && s[2] > xs[0] && s[1] < ys[1] && s[3] > ys[0];
    let level = |l: &&Line| (l[0].x - l[1].x).abs() < SAME || (l[0].y - l[1].y).abs() < SAME;
    let span = |l: &Line| {
        let (a, b) = (l[0], l[1]);
        [a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y)]
    };
    let all: Vec<[f64; 4]> = room.shapes.iter().map(|r| sides(r, 0.0)).collect();
    let close: Vec<[f64; 4]> = all.iter().copied().filter(near).take(MOST).collect();
    let lines = room.lines.iter().filter(level).map(span).filter(near);
    let lines: Vec<[f64; 4]> = lines.take(MOST).collect();
    let words = room.words.iter().map(|r| sides(r, WORDS)).filter(near);
    let words: Vec<[f64; 4]> = words.take(MOST).collect();
    let far = |(a, b): (&Gate, &Gate)| {
        let away = (a.at.x - b.at.x).abs() + (a.at.y - b.at.y).abs();
        away + a.cost + b.cost + TURN * bends((a.at, a.way), (b.at, b.way))
    };
    let pairs = from.iter().flat_map(|a| to.iter().map(move |b| (a, b)));
    let least = pairs.map(far).fold(f64::INFINITY, f64::min);
    let find = |shapes: &[[f64; 4]]| {
        let mut best: Option<(f64, Vec<Point>)> = None;
        for [by, lead, extra] in LEVELS {
            let large = shapes.len() + words.len() + lines.len() > MANY;
            if (best.as_ref()).is_some_and(|b| large || b.0 <= least + extra) {
                break;
            }
            let wide = |s: &[f64; 4]| [s[0] - by, s[1] - by, s[2] + by, s[3] + by];
            let shut = |s| Wall {
                sides: wide(s),
                tolls: [f32::INFINITY; 2],
                line: false,
            };
            let word = |s: &[f64; 4]| Wall {
                sides: *s,
                tolls: [COVERED; 2],
                line: false,
            };
            let line = |s: &[f64; 4]| Wall {
                sides: wide(s),
                tolls: match s[3] - s[1] < SAME {
                    true => [COVERED, CROSSED],
                    false => [CROSSED, COVERED],
                },
                line: true,
            };
            let walls = shapes.iter().map(shut).chain(words.iter().map(word));
            let walls: Vec<Wall> = walls.chain(lines.iter().map(line)).collect();
            if let Some((cost, route)) = search(from, to, lead, &walls)
                && best.as_ref().is_none_or(|b| cost + extra < b.0)
            {
                best = Some((cost + extra, route));
            }
        }
        best.map(|b| b.1)
    };
    let route = find(&close)?;
    if close.len() == all.len() || all.len() > MOST || free(&route, room.shapes) {
        return Some(smooth(route, room));
    }
    Some(smooth(find(&all)?, room))
}

fn smooth(mut route: Vec<Point>, room: Room<'_>) -> Vec<Point> {
    let lines = room.lines.iter().map(|l| grown(spanned(l), WORDS));
    let walls: Vec<Rect> = [room.shapes, room.words].concat();
    let walls: Vec<Rect> = walls.into_iter().chain(lines).collect();
    let price = |route: &[Point]| {
        let hit = |w: &[Point]| walls.iter().filter(|r| hits(w[0], w[1], r)).count();
        route.windows(2).map(hit).sum::<usize>()
    };
    let mut i = 1;
    while i + 2 < route.len() {
        let (a, b) = (route[i], route[i + 1]);
        let by = [b.x - a.x, b.y - a.y];
        let last = route.len() - 1;
        let mut better = None;
        if by[0].abs() + by[1].abs() < JOG {
            for (from, sign) in [(i - 1, 1.0), (i + 1, -1.0)] {
                if from == 0 || from + 1 == last {
                    continue;
                }
                let mut to = route.clone();
                for p in &mut to[from..from + 2] {
                    p.x += sign * by[0];
                    p.y += sign * by[1];
                }
                if price(&to) <= price(&route) {
                    better = Some(straightened(to));
                    break;
                }
            }
        }
        match better {
            Some(to) => (route, i) = (to, 1),
            None => i += 1,
        }
    }
    route
}

fn sorted(mut all: Vec<f64>) -> Vec<f64> {
    all.sort_by(f64::total_cmp);
    all.dedup_by(|a, b| (*a - *b).abs() < SAME);
    all
}

fn tolls(walls: &[Wall], xs: &[f64], ys: &[f64]) -> Vec<[f32; 2]> {
    let wide = xs.len();
    let mut out = vec![[0.0_f32; 2]; wide * ys.len()];
    let inside = |all: &[f64], low: f64, high: f64| {
        let from = all.partition_point(|v| *v <= low + SAME);
        from..all.partition_point(|v| *v < high - SAME).max(from)
    };
    let steps = |r: &Range<usize>| r.start.saturating_sub(1)..r.end;
    let over = |all: &[f64], at: f64| {
        let i = all.partition_point(|v| *v <= at + SAME);
        i.saturating_sub(1)..i
    };
    for w in walls {
        let [left, top, right, bottom] = w.sides;
        let (columns, rows) = (inside(xs, left, right), inside(ys, top, bottom));
        let (mut across, mut down) = (steps(&columns), steps(&rows));
        if w.line && w.tolls[0] == CROSSED {
            across = over(xs, (left + right) / 2.0);
        }
        if w.line && w.tolls[1] == CROSSED {
            down = over(ys, (top + bottom) / 2.0);
        }
        for j in rows {
            for i in across.clone() {
                out[j * wide + i][0] += w.tolls[0];
            }
        }
        for j in down {
            for i in columns.clone() {
                out[j * wide + i][1] += w.tolls[1];
            }
        }
    }
    out
}

struct Seen {
    best: Vec<f32>,
    before: Vec<u32>,
    heap: BinaryHeap<Reverse<(u32, u32, usize)>>,
}

impl Seen {
    fn new(states: usize) -> Self {
        Self {
            best: vec![0.0; states],
            before: vec![0; states],
            heap: BinaryHeap::new(),
        }
    }

    fn push(&mut self, cost: f32, to: usize, before: usize, left: impl Fn() -> f64) {
        let best = self.best[to];
        if best == 0.0 || cost + 1e-3 < best {
            self.best[to] = cost;
            self.before[to] = before as u32;
            let whole = cost + left() as f32;
            self.heap
                .push(Reverse((whole.to_bits(), cost.to_bits(), to)));
        }
    }
}

fn search(from: &[Gate], to: &[Gate], lead: f64, walls: &[Wall]) -> Option<(f64, Vec<Point>)> {
    let door = |g: &Gate| {
        let lead = g.lead.min(lead);
        (shifted(g.at, g.way, lead), g.cost + lead)
    };
    let starts: Vec<(Point, f64)> = from.iter().map(door).collect();
    let goals: Vec<(Point, f64)> = to.iter().map(door).collect();
    let axis = |k: usize| {
        let on = |d: &(Point, f64)| [d.0.x, d.0.y][k];
        let facing = |gates: &[Gate], doors: &[(Point, f64)]| {
            let all = gates.iter().zip(doors).filter(|(g, _)| g.way[k] != 0);
            sorted(all.map(|(_, d)| on(d)).collect())
        };
        let mut all: Vec<f64> = starts.iter().chain(&goals).map(on).collect();
        let other = facing(to, &goals);
        for a in facing(from, &starts) {
            all.extend(other.iter().map(|b| (a + b) / 2.0));
        }
        all.extend(walls.iter().flat_map(|w| [w.sides[k], w.sides[k + 2]]));
        sorted(all)
    };
    let (xs, ys) = (axis(0), axis(1));
    let (wide, high) = (xs.len(), ys.len());
    let tolls = tolls(walls, &xs, &ys);
    let find = |all: &[f64], v: f64| all.partition_point(|a| *a < v - SAME);
    let node = |p: Point| find(&ys, p.y) * wide + find(&xs, p.x);
    let mut ends: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, (p, _)) in goals.iter().enumerate() {
        ends.entry(node(*p)).or_default().push(i);
    }
    let left = |s: usize| {
        let (x, y) = (xs[s / 4 % wide], ys[s / 4 / wide]);
        let far = |((p, cost), g): (&(Point, f64), &Gate)| {
            let turns = bends((Point { x, y }, WAYS[s % 4]), (*p, g.way));
            (x - p.x).abs() + (y - p.y).abs() + TURN * turns + cost
        };
        goals.iter().zip(to).map(far).fold(f64::INFINITY, f64::min)
    };
    let end = wide * high * 4;
    let state = |n: usize, way: Way| n * 4 + WAYS.iter().position(|w| *w == way).unwrap_or(0);
    let mut seen = Seen::new(end + goals.len());
    for (g, (p, cost)) in from.iter().zip(&starts) {
        let s = state(node(*p), g.way);
        seen.push(1.0 + *cost as f32, s, 0, || left(s));
    }
    let middle = |k: usize| {
        let mean = |all: &[(Point, f64)]| {
            let sum: f64 = all.iter().map(|d| [d.0.x, d.0.y][k]).sum();
            sum / all.len().max(1) as f64
        };
        let (a, b) = (mean(&starts), mean(&goals));
        ((a + b) / 2.0, (a - b).abs() / 2.0 + 1.0)
    };
    let middles = [middle(0), middle(1)];
    let turn = TURN as f32;
    let last = loop {
        let Reverse((_, cost, s)) = seen.heap.pop()?;
        if s >= end {
            break s;
        }
        let cost = f32::from_bits(cost);
        if cost > seen.best[s] {
            continue;
        }
        let (n, d) = (s / 4, s % 4);
        let early = if seen.before[s] == 0 { EARLY } else { 0.0 };
        for &i in ends.get(&n).into_iter().flatten() {
            if to[i].way != WAYS[d] {
                let straight = to[i].way == back(WAYS[d]);
                let bend = if straight { 0.0 } else { turn + EARLY };
                seen.push(cost + bend + goals[i].1 as f32, end + i, s + 1, || 0.0);
            }
        }
        let at = [n % wide, n / wide];
        for (k, way) in WAYS.iter().enumerate() {
            let next = [0, 1].map(|a| at[a].wrapping_add_signed(way[a].into()));
            if (k + 2) % 4 == d || next[0] >= wide || next[1] >= high {
                continue;
            }
            let low = at[1].min(next[1]) * wide + at[0].min(next[0]);
            let toll = tolls[low][usize::from(way[0] == 0)];
            if toll == f32::INFINITY {
                continue;
            }
            let long = (xs[next[0]] - xs[at[0]]).abs() + (ys[next[1]] - ys[at[1]]).abs();
            let (on, (middle, half)) = match way[0] == 0 {
                true => (xs[at[0]], middles[0]),
                false => (ys[at[1]], middles[1]),
            };
            let long = long * (1.0 + LEAN * ((on - middle).abs() / half).min(1.0));
            let bend = if k == d { 0.0 } else { turn + early };
            let to = (next[1] * wide + next[0]) * 4 + k;
            seen.push(cost + long as f32 + toll + bend, to, s + 1, || left(to));
        }
    };
    let mut route = vec![to[last - end].at];
    let mut s = seen.before[last] as usize;
    let mut first = 0;
    while s > 0 {
        first = s - 1;
        let n = first / 4;
        route.push(Point {
            x: xs[n % wide],
            y: ys[n / wide],
        });
        s = seen.before[first] as usize;
    }
    let own = from.iter().zip(&starts);
    let own = own.filter(|(g, (p, _))| state(node(*p), g.way) == first);
    let own = own.min_by(|a, b| a.1.1.total_cmp(&b.1.1))?;
    route.push(own.0.at);
    route.reverse();
    Some((f64::from(seen.best[last]) - 1.0, straightened(route)))
}

pub fn straightened(route: Vec<Point>) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::with_capacity(route.len());
    for p in route {
        let same = |a: f64, b: f64| (a - b).abs() < 1e-6;
        if out.last().is_some_and(|q| same(q.x, p.x) && same(q.y, p.y)) {
            continue;
        }
        if let [.., a, b] = out[..]
            && ((same(a.x, b.x) && same(b.x, p.x)) || (same(a.y, b.y) && same(b.y, p.y)))
        {
            out.pop();
        }
        out.push(p);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect {
            origin: Point { x, y },
            size: Size { width, height },
        }
    }

    fn end(x: f64, y: f64, way: Option<Way>) -> Vec<Gate> {
        let mut all = anywhere(Point { x, y }).to_vec();
        all.retain(|g| way.is_none_or(|w| g.way == w));
        all
    }

    fn shapes(shapes: &[Rect]) -> Room<'_> {
        Room {
            shapes,
            ..Default::default()
        }
    }

    fn lines(lines: &[Line]) -> Room<'_> {
        Room {
            lines,
            ..Default::default()
        }
    }

    #[test]
    fn a_line_goes_round_what_stands_in_its_way() {
        let wall = [rect(40.0, -30.0, 20.0, 60.0)];
        let (a, b) = (end(0.0, 0.0, None), end(100.0, 0.0, None));
        assert!(!free(&[a[0].at, b[0].at], &wall));
        let r = around(&a, &b, shapes(&wall)).unwrap();
        assert!(free(&r, &wall), "{r:?}");
        assert_eq!(r.len(), 4, "{r:?}");
        assert_eq!(r[1].y.abs(), 42.0);
        assert_eq!(around(&a, &b, Room::default()).unwrap(), [a[0].at, b[0].at]);
        assert!(free(&[a[0].at, b[0].at], &[rect(40.0, 0.5, 20.0, 9.0)]));
    }

    #[test]
    fn a_turn_at_either_end_counts() {
        let a = end(0.0, 0.0, Some([0, 1]));
        let b = end(100.0, 40.0, Some([0, -1]));
        let r = around(&a, &b, Room::default()).unwrap();
        assert_eq!(r.len(), 4, "{r:?}");
        assert_eq!((r[1].x, r[1].y), (0.0, 20.0), "{r:?}");
        let r = around(&a, &end(100.0, 40.0, Some([-1, 0])), Room::default()).unwrap();
        assert_eq!(r.len(), 3, "{r:?}");
        assert_eq!((r[1].x, r[1].y), (0.0, 40.0), "{r:?}");
    }

    #[test]
    fn other_lines_are_crossed_but_not_covered() {
        let line = |a: [f64; 2], b: [f64; 2]| [a, b].map(|[x, y]| Point { x, y });
        let (a, b) = (end(0.0, 0.0, None), end(100.0, 40.0, None));
        let taken = [line([50.0, -100.0], [50.0, 100.0])];
        let r = around(&a, &b, lines(&taken)).unwrap();
        let up = r.windows(2).find(|w| w[0].x == w[1].x).unwrap();
        assert!((up[0].x - 50.0).abs() >= 12.0, "{r:?}");
        let r = around(&a, &end(100.0, 0.0, None), lines(&taken)).unwrap();
        assert_eq!(r.len(), 2, "{r:?}");
        let on = [line([20.0, 0.0], [80.0, 0.0])];
        let r = around(&a, &end(100.0, 0.0, None), lines(&on)).unwrap();
        assert_eq!(r[1].y.abs(), 12.0, "{r:?}");
    }

    #[test]
    fn narrow_gaps_are_used_and_closed_rooms_give_up() {
        let (a, b) = (end(0.0, 0.0, None), end(100.0, 0.0, None));
        let room = [
            rect(-30.0, -30.0, 60.0, 5.0),
            rect(-30.0, 25.0, 60.0, 5.0),
            rect(-30.0, -30.0, 5.0, 60.0),
            rect(25.0, -30.0, 5.0, 60.0),
        ];
        let door = [rect(25.0, -30.0, 5.0, 20.0), rect(25.0, 0.0, 5.0, 30.0)];
        let open = [&room[..3], &door].concat();
        let r = around(&a, &b, shapes(&open)).unwrap();
        assert!(free(&r, &open) && r[1].y == -4.0, "{r:?}");
        assert!(around(&a, &b, shapes(&room)).is_none());
    }
    #[test]
    fn a_label_in_the_way_costs_a_detour_but_never_the_line() {
        let words = [rect(40.0, -8.0, 20.0, 16.0)];
        let a = end(0.0, 0.0, Some([1, 0]));
        let b = end(100.0, 0.0, Some([-1, 0]));
        let over = |shapes| Room {
            shapes,
            words: &words,
            ..Default::default()
        };
        let r = around(&a, &b, over(&[])).unwrap();
        assert!(free(&r, &words) && r.len() > 2, "{r:?}");
        let tight = [
            rect(-30.0, -40.0, 160.0, 30.0),
            rect(-30.0, 10.0, 160.0, 30.0),
            rect(-30.0, -40.0, 5.0, 80.0),
            rect(125.0, -40.0, 5.0, 80.0),
        ];
        let r = around(&a, &b, over(&tight)).unwrap();
        assert_eq!(r, [a[0].at, b[0].at], "no other way");
    }

    #[test]
    fn the_cheapest_of_many_ends_is_taken_with_its_lead() {
        let gate = |x: f64, y: f64, way: Way, cost: f64| Gate {
            at: Point { x, y },
            way,
            lead: 20.0,
            cost,
        };
        let from = [gate(0.0, 0.0, [0, 1], 0.0)];
        let near = gate(60.0, 40.0, [-1, 0], 0.0);
        let to = [near, gate(80.0, 60.0, [0, -1], 0.0)];
        let r = around(&from, &to, Room::default()).unwrap();
        assert_eq!(r.last(), Some(&near.at), "one turn less: {r:?}");
        let mut dear = to;
        dear[0].cost = 100.0;
        let r = around(&from, &dear, Room::default()).unwrap();
        assert_eq!(r.last(), Some(&to[1].at), "{r:?}");
        assert!(r[1].y >= 20.0 && r[r.len() - 2].y <= 40.0, "{r:?}");
        let back = around(&dear, &from, Room::default()).unwrap();
        assert!(back.iter().rev().eq(&r), "{back:?}");
    }

    #[test]
    fn a_short_jog_is_drawn_out_unless_that_hits_something() {
        let p = |x: f64, y: f64| Point { x, y };
        let jog = vec![
            p(0.0, 0.0),
            p(0.0, 50.0),
            p(100.0, 50.0),
            p(100.0, 56.0),
            p(200.0, 56.0),
            p(200.0, 90.0),
        ];
        let r = smooth(jog.clone(), Room::default());
        assert_eq!(r.len(), 4, "{r:?}");
        assert_eq!((r[0], r[3]), (jog[0], jog[5]), "the ends stay");
        let walls = [rect(40.0, 52.0, 20.0, 20.0), rect(140.0, 30.0, 20.0, 24.0)];
        assert_eq!(smooth(jog.clone(), shapes(&walls)), jog);
    }

    #[test]
    fn a_crowded_picture_still_finds_its_way_soon() {
        let grid: Vec<Rect> = (0..400)
            .map(|i| {
                rect(
                    f64::from(i % 20) * 100.0,
                    f64::from(i / 20) * 80.0,
                    60.0,
                    40.0,
                )
            })
            .collect();
        let (a, b) = (
            end(-20.0, 20.0, Some([1, 0])),
            end(1980.0, 1580.0, Some([-1, 0])),
        );
        let start = std::time::Instant::now();
        let r = around(&a, &b, shapes(&grid)).unwrap();
        assert_eq!((r[0], r[r.len() - 1]), (a[0].at, b[0].at));
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    }
}
