use super::d2_picture::flattened;
use super::d2_values::Value;
use super::diagram::{path_at, path_length};
use super::mermaid_render::usvg_options;
use egui::{Pos2, pos2};
use resvg::usvg::roxmltree::Node;
use resvg::usvg::tiny_skia_path::{PathSegment, Point};
use resvg::usvg::{Node as Drawn, Tree};

const MAX_PATH: usize = 64 << 10;

pub struct Motion {
    line: Vec<Pos2>,
    long: f32,
    turn: f32,
    ahead: bool,
}

impl Motion {
    pub fn new(n: Node<'_, '_>, path: Option<Option<Node<'_, '_>>>) -> Option<(Self, Vec<f32>)> {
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
        let plain = |c: char| !c.is_control() && !"<>&'\"".contains(c) || c.is_ascii_whitespace();
        (d.len() <= MAX_PATH && d.chars().all(plain)).then_some(())?;
        let svg = format!(
            "<svg xmlns='http://www.w3.org/2000/svg' width='1' height='1'><path stroke='red' d='{d}'/></svg>"
        );
        let tree = Tree::from_str(&svg, &usvg_options(Default::default())).ok()?;
        let Some(Drawn::Path(path)) = tree.root().children().first() else {
            return None;
        };
        let at = |p: Point| pos2(p.x, p.y);
        let (mut line, mut stops, mut long): (Vec<Pos2>, _, f32) = (Vec::new(), vec![0.0], 0.0);
        for s in path.data().segments() {
            let (from, before) = (line.last().copied(), line.len());
            match s {
                PathSegment::MoveTo(_) if from.is_some() => return None,
                PathSegment::MoveTo(p) => {
                    line.push(at(p));
                    continue;
                }
                PathSegment::LineTo(p) => line.push(at(p)),
                PathSegment::QuadTo(c, p) => {
                    let (from, c, p) = (from?, at(c), at(p));
                    let ends = [from, from.lerp(c, 2.0 / 3.0), p.lerp(c, 2.0 / 3.0), p];
                    line.extend(&flattened(ends.into(), true)[1..]);
                }
                PathSegment::CubicTo(a, b, p) => {
                    line.extend(&flattened(vec![from?, at(a), at(b), at(p)], true)[1..]);
                }
                PathSegment::Close => line.push(*line.first()?),
            }
            long += path_length(&line[before - 1..]);
            stops.push(long);
        }
        (long > 0.0 && long.is_finite()).then_some(())?;
        let (turn, ahead) = match own("rotate").unwrap_or("0") {
            "auto" => (0.0, true),
            "auto-reverse" => (180.0, true),
            r => (r.parse().ok()?, false),
        };
        let stops = stops.iter().map(|s| s / long).collect();
        let motion = Self {
            line,
            long,
            turn,
            ahead,
        };
        Some((motion, stops))
    }

    pub fn turns(&self) -> bool {
        self.ahead || self.turn != 0.0
    }

    pub fn weight(&self) -> usize {
        self.line.len() * size_of::<Pos2>()
    }

    pub fn at(&self, part: &Value) -> Option<Value> {
        let gone = part.first()? as f32 * self.long;
        let near = |off: f32| path_at(&self.line, (gone + off).clamp(0.0, self.long));
        let (p, off) = (near(0.0)?, self.long * 1e-3);
        let ahead = (near(off)? - near(-off)?).angle().to_degrees();
        let turn = self.turn + if self.ahead { ahead } else { 0.0 };
        Some(Value::new(&format!(
            "translate({} {}) rotate({turn} 0 0)",
            p.x, p.y
        )))
    }
}
