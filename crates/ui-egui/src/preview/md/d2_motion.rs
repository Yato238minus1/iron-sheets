use super::d2_picture::flattened;
use super::d2_values::{Value, transform};
use super::diagram::{path_at, path_length};
use super::mermaid_render::usvg_options;
use egui::epaint::CubicBezierShape;
use egui::{Color32, Pos2, Stroke, pos2};
use resvg::usvg::roxmltree::Node;
use resvg::usvg::tiny_skia_path::{PathSegment, Point};
use resvg::usvg::{Node as Drawn, Tree};

const MAX_PATH: usize = 64 << 10;
const FINE: u32 = 64;
const SIZES: [&str; 15] = [
    "d", "cx", "cy", "height", "points", "r", "rx", "ry", "width", "x", "x1", "x2", "y", "y1", "y2",
];

type Pieces = (Vec<(f32, Vec<Pos2>)>, Vec<f32>);

fn drawn(shape: &str) -> Option<Tree> {
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='1' height='1'><{shape} stroke='red'/></svg>"
    );
    Tree::from_str(&svg, &usvg_options(Default::default())).ok()
}

fn at(p: Point) -> Pos2 {
    pos2(p.x, p.y)
}

fn pieces(shape: &str) -> Option<Pieces> {
    let tree = drawn(shape)?;
    let Some(Drawn::Path(path)) = tree.root().children().first() else {
        return None;
    };
    let mut pieces: Vec<(f32, Vec<Pos2>)> = Vec::new();
    let (mut stops, mut long): (_, f32) = (vec![0.0], 0.0);
    for s in path.data().segments() {
        if let PathSegment::MoveTo(p) = s {
            pieces.push((long, vec![at(p)]));
            continue;
        }
        let line = &mut pieces.last_mut()?.1;
        let (from, before) = (*line.last()?, line.len());
        match s {
            PathSegment::MoveTo(_) => {}
            PathSegment::LineTo(p) => line.push(at(p)),
            PathSegment::QuadTo(c, p) => {
                let (c, p) = (at(c), at(p));
                let ends = [from, from.lerp(c, 2.0 / 3.0), p.lerp(c, 2.0 / 3.0), p];
                line.extend(&flattened(ends.into(), true)[1..]);
            }
            PathSegment::CubicTo(a, b, p) => {
                line.extend(&flattened(vec![from, at(a), at(b), at(p)], true)[1..]);
            }
            PathSegment::Close => line.push(line[0]),
        }
        long += path_length(&line[before - 1..]);
        stops.push(long);
    }
    Some((pieces, stops))
}

pub fn measured(n: Node<'_, '_>) -> Option<f64> {
    let mut shape = n.tag_name().name().to_owned();
    for a in n.attributes().filter(|a| SIZES.contains(&a.name())) {
        (a.value().len() <= MAX_PATH && !a.value().contains(['<', '&', '\''])).then_some(())?;
        shape.push_str(&format!(" {}='{}'", a.name(), a.value()));
    }
    let tree = drawn(&shape)?;
    let Some(Drawn::Path(path)) = tree.root().children().first() else {
        return None;
    };
    let curve = |points: [Pos2; 4]| {
        let shape =
            CubicBezierShape::from_points_stroke(points, false, Color32::TRANSPARENT, Stroke::NONE);
        let points = (0..=FINE).map(|i| shape.sample(i as f32 / FINE as f32));
        path_length(&points.collect::<Vec<_>>())
    };
    let (mut start, mut last, mut long) = (Pos2::ZERO, Pos2::ZERO, 0.0);
    for s in path.data().segments() {
        let (to, by) = match s {
            PathSegment::MoveTo(p) => {
                start = at(p);
                (start, 0.0)
            }
            PathSegment::LineTo(p) => (at(p), last.distance(at(p))),
            PathSegment::QuadTo(c, p) => {
                let (c, p) = (at(c), at(p));
                let ends = [last, last.lerp(c, 2.0 / 3.0), p.lerp(c, 2.0 / 3.0), p];
                (p, curve(ends))
            }
            PathSegment::CubicTo(a, b, p) => (at(p), curve([last, at(a), at(b), at(p)])),
            PathSegment::Close => (start, last.distance(start)),
        };
        (last, long) = (to, long + f64::from(by));
    }
    (long > 0.0 && long.is_finite()).then_some(long)
}

pub struct Motion {
    pieces: Vec<(f32, Vec<Pos2>)>,
    pub long: f32,
    turn: f32,
    ahead: bool,
    from: [f64; 2],
}

impl Motion {
    pub fn new(
        n: Node<'_, '_>,
        path: Option<Option<Node<'_, '_>>>,
    ) -> Option<Option<(Self, Vec<f32>)>> {
        let own = |k: &str| n.attribute(k).map(str::trim);
        let listed = own("values").map(|v| v.split(';').collect::<Vec<_>>().join("L"));
        let d = match (path, own("path"), listed) {
            (Some(p), ..) => p?.attribute("d")?.to_owned(),
            (_, Some(d), _) => d.to_owned(),
            (_, _, Some(all)) => format!("M{}", all.trim_end_matches('L')),
            _ => {
                let from = own("from").unwrap_or("0 0");
                match own("to") {
                    Some(to) => format!("M{from}L{to}"),
                    None => format!("M{from}l{}", own("by")?),
                }
            }
        };
        if d.len() > MAX_PATH {
            return Some(None);
        }
        Self::along(&d, own("rotate").unwrap_or("0")).map(Some)
    }

    pub fn along(d: &str, rotate: &str) -> Option<(Self, Vec<f32>)> {
        let plain = |c: char| !c.is_control() && !"<>&'\"".contains(c) || c.is_ascii_whitespace();
        (d.len() <= MAX_PATH && d.chars().all(plain)).then_some(())?;
        let (pieces, stops) = pieces(&format!("path d='{d}'"))?;
        let long = *stops.last()?;
        (long > 0.0 && long.is_finite()).then_some(())?;
        let (mut turn, mut ahead) = (0.0, false);
        for word in rotate.split_whitespace() {
            turn += match word {
                "auto" => 0.0,
                "auto-reverse" | "reverse" => 180.0,
                r => Value::new(&transform(&format!("rotate({r})"), None)?).first()? as f32,
            };
            ahead |= word.contains("auto") || word == "reverse";
        }
        let stops = stops.iter().map(|s| s / long).collect();
        let motion = Self {
            pieces,
            long,
            turn,
            ahead,
            from: [0.0; 2],
        };
        Some((motion, stops))
    }

    pub fn from(self, at: [f64; 2]) -> Self {
        Self { from: at, ..self }
    }

    pub fn weight(&self) -> usize {
        let points = self.pieces.iter().map(|p| p.1.len());
        points.sum::<usize>() * size_of::<Pos2>()
    }

    pub fn at(&self, part: &Value) -> Option<Value> {
        let gone = part.first()? as f32 * self.long;
        let next = self.pieces.partition_point(|p| p.0 <= gone);
        let (start, line) = self.pieces.get(next.saturating_sub(1))?;
        let near = |off: f32| path_at(line, (gone - start + off).clamp(0.0, path_length(line)));
        let (p, off) = (near(0.0)?, self.long * 1e-3);
        let ahead = (near(off)? - near(-off)?).angle().to_degrees();
        let turn = self.turn + if self.ahead { ahead } else { 0.0 };
        Some(Value::new(&format!(
            "translate({} {}) rotate({turn} 0 0) translate({} {})",
            p.x, p.y, -self.from[0], -self.from[1]
        )))
    }
}
