use super::d2_newer::{ARROW_ROOM, PILL_GAP, add_class, stroke};
use super::d2_sizes::arrow_size;
use d2_rs_core::route_label::top_left;
use d2_rs_core::{LabelPosition, Point, Rect, Size};
use d2_rs_render::target::TargetDiagram;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const MARK: &str = "d2-tag:";
const LABELS: [&str; 2] = ["srcLabel", "dstLabel"];
const TIPS: [&str; 2] = ["source", "destination"];
const SIDES: [&str; 2] = ["width", "height"];

#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum At {
    Label(usize),
    End(usize),
    Caption([f64; 2]),
    Side { share: [f64; 2], by: [f64; 2] },
}

#[derive(Serialize, Deserialize)]
struct Mark {
    at: At,
    shape: Value,
}

pub fn points(c: &Value) -> Vec<Point> {
    let route = c["route"].as_array().into_iter().flatten();
    route
        .filter_map(|p| {
            Some(Point {
                x: p["x"].as_f64()?,
                y: p["y"].as_f64()?,
            })
        })
        .collect()
}

#[derive(Default)]
pub struct Tag<'a> {
    pub id: String,
    pub size: [f64; 2],
    pub radius: i64,
    pub fill: String,
    pub stroke: String,
    pub width: f64,
    pub opacity: f64,
    pub text: &'a str,
    pub text_size: Size,
    pub font: u32,
    pub mono: bool,
    pub color: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub layer: i64,
}

impl Tag<'_> {
    pub fn new(c: &Value) -> Self {
        Self {
            layer: c["zIndex"].as_i64().unwrap_or(0) + 1,
            ..Default::default()
        }
    }

    pub fn shape(self) -> Value {
        let mut v = json!({
            "id": self.id,
            "type": "rectangle",
            "pos": {"x": 0, "y": 0},
            "width": self.size[0].round() as i64,
            "height": self.size[1].round() as i64,
            "opacity": self.opacity,
            "strokeDash": 0,
            "strokeWidth": 0,
            "borderRadius": self.radius,
            "fill": self.fill,
            "stroke": self.stroke,
            "label": self.text,
            "fontSize": self.font,
            "fontFamily": if self.mono { "mono" } else { "DEFAULT" },
            "language": "",
            "color": self.color,
            "italic": self.italic,
            "bold": self.bold,
            "underline": self.underline,
            "labelWidth": self.text_size.width.round() as i64,
            "labelHeight": self.text_size.height.round() as i64,
            "labelPosition": "INSIDE_MIDDLE_CENTER",
            "tooltip": "",
            "link": "",
            "icon": null,
            "iconPosition": "",
            "zIndex": self.layer,
            "level": 1,
        });
        stroke(&mut v, self.width);
        v
    }
}

pub fn line_width(c: &Value) -> f64 {
    let number = |k: &str| c[k].as_f64().unwrap_or(0.0);
    number("strokeWidth") + number("strokeWidthOffset")
}

pub fn caption(c: &Value, route: &[Point], line: f64) -> Option<Rect> {
    let number = |k: &str| c[k].as_f64().unwrap_or(0.0);
    let position = LabelPosition::from_d2_name(c["labelPosition"].as_str()?);
    let size = Size {
        width: number("labelWidth"),
        height: number("labelHeight"),
    };
    let placed = &c["motionLabel"];
    let origin = match (placed["x"].as_f64(), placed["y"].as_f64()) {
        (Some(x), Some(y)) => Point { x, y },
        _ => top_left(route, position, line, number("labelPercentage"), size)?,
    };
    (size.width > 0.0).then_some(Rect { origin, size })
}

fn beside(c: &Value, last: bool, size: [f64; 2]) -> Option<Point> {
    let route = points(c);
    let i = if last { route.len().checked_sub(2)? } else { 0 };
    let (a, b) = (*route.get(i)?, *route.get(i + 1)?);
    let long = (b.x - a.x).hypot(b.y - a.y);
    let [nx, ny] = [(b.y - a.y) / long, (a.x - b.x) / long];
    let along = ny.abs() * (size[0] / 2.0 + PILL_GAP) + nx.abs() * (size[1] / 2.0 + PILL_GAP);
    let line = line_width(c);
    let heads = ["srcArrow", "dstArrow"]
        .map(|end| arrow_size(c[end].as_str().unwrap_or_default(), line)[1]);
    let away = (line / 2.0 + PILL_GAP).max(heads[0].max(heads[1]) / 2.0 + ARROW_ROOM);
    let flat = ny.abs() > 1.0 - 1e-6;
    let side = if flat { ny.signum() } else { 1.0 };
    let taken = caption(c, &route, line).is_some_and(|r| {
        let p = r.center();
        let off = (p.x - a.x) * nx + (p.y - a.y) * ny;
        off * side > 1.0
    });
    let side = if taken { -side } else { side };
    let (from, sign) = if last { (b, -1.0) } else { (a, 1.0) };
    let across = side * (away + (nx.abs() * size[0] + ny.abs() * size[1]) / 2.0);
    let on = |from: f64, by: f64, normal: f64| from + sign * by / long * along + normal * across;
    Some(Point {
        x: on(from.x, b.x - a.x, nx),
        y: on(from.y, b.y - a.y, ny),
    })
    .filter(|p| p.x.is_finite() && p.y.is_finite())
}

pub fn carry(owner: &mut Value, at: At, shape: Value) {
    if let Ok(mark) = serde_json::to_string(&Mark { at, shape }) {
        add_class(owner, format!("{MARK}{mark}"));
    }
}

pub fn take(owner: &mut Value) -> Vec<String> {
    let mut out = Vec::new();
    let Some(classes) = owner.get_mut("classes").and_then(Value::as_array_mut) else {
        return out;
    };
    classes.retain(|c| {
        let mark = c.as_str().and_then(|c| c.strip_prefix(MARK));
        out.extend(mark.map(str::to_owned));
        mark.is_none()
    });
    if classes.is_empty()
        && let Some(owner) = owner.as_object_mut()
    {
        owner.remove("classes");
    }
    out
}

fn number(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

fn spot(v: &Value) -> Point {
    Point {
        x: number(&v["x"]),
        y: number(&v["y"]),
    }
}

fn middle(owner: &Value, at: At, size: [f64; 2]) -> Option<Point> {
    match at {
        At::Label(end) => {
            owner.get(LABELS[end])?;
            beside(owner, end == 1, size)
        }
        At::End(end) => {
            let route = points(owner);
            let on = if end == 0 {
                route.first()
            } else {
                route.last()
            };
            on.copied().filter(|_| owner["motionTip"] != TIPS[end])
        }
        At::Caption([x, y]) => {
            let still = || Some(caption(owner, &points(owner), line_width(owner))?.origin);
            let on = owner.get("motionLabel").map(spot).or_else(still)?;
            (owner["label"] != "").then_some(Point {
                x: on.x + x,
                y: on.y + y,
            })
        }
        At::Side { share, by } => {
            let (pos, own) = (spot(&owner["pos"]), SIDES.map(|s| number(&owner[s])));
            Some(Point {
                x: pos.x + own[0] * share[0] + by[0],
                y: pos.y + own[1] * share[1] + by[1],
            })
        }
    }
}

fn shown(owner: &mut Value, mark: &str, moving: bool) -> Option<Value> {
    let Mark { at, mut shape } = serde_json::from_str(mark).ok()?;
    let size = SIDES.map(|s| number(&shape[s]));
    let on = middle(owner, at, size)?;
    let mut opacity = number(&shape["opacity"]) * number(&owner["opacity"]);
    if let (At::Caption(_), Some(label)) = (at, owner.get("motionLabel")) {
        opacity *= number(&label["opacity"]);
    }
    shape["opacity"] = json!(opacity);
    let by = owner
        .get("motionOffset")
        .filter(|_| matches!(at, At::Side { .. }));
    let own = by.map(spot).unwrap_or_default();
    let corner = [on.x - size[0] / 2.0 + own.x, on.y - size[1] / 2.0 + own.y];
    let [x, y] = corner.map(f64::round);
    shape["pos"] = json!({"x": x as i64, "y": y as i64});
    if moving || by.is_some() {
        shape["motionOffset"] = json!({"x": corner[0] - x, "y": corner[1] - y});
    }
    if let (At::Label(end), Some(owner)) = (at, owner.as_object_mut()) {
        owner.remove(LABELS[end]);
    }
    Some(shape)
}

fn list<'a>(board: &'a mut Value, key: &str) -> impl Iterator<Item = &'a mut Value> {
    let all = board.get_mut(key).and_then(Value::as_array_mut);
    all.into_iter().flatten()
}

pub fn hang(board: &mut Value, moving: bool) {
    let mut out = Vec::new();
    for key in ["connections", "shapes"] {
        for owner in list(board, key) {
            for mark in take(owner) {
                out.extend(shown(owner, &mark, moving));
            }
        }
    }
    if let Some(shapes) = board.get_mut("shapes").and_then(Value::as_array_mut) {
        shapes.append(&mut out);
    }
    for key in ["tweenFrames", "layers", "scenarios", "steps"] {
        list(board, key).for_each(|b| hang(b, key == "tweenFrames"));
    }
}

pub fn hung(json: &[u8]) -> Result<Option<Vec<u8>>, String> {
    if !json.windows(MARK.len()).any(|w| w == MARK.as_bytes()) {
        return Ok(None);
    }
    let mut v = serde_json::from_slice(json).map_err(|e| e.to_string())?;
    hang(&mut v, false);
    serde_json::to_vec(&v).map(Some).map_err(|e| e.to_string())
}

pub fn hang_tree(tree: &TargetDiagram) -> Result<TargetDiagram, String> {
    let json = serde_json::to_vec(tree).map_err(|e| e.to_string())?;
    let json = hung(&json)?.unwrap_or(json);
    let tree = TargetDiagram::decode_json(&json).map_err(|e| e.to_string())?;
    tree.ok_or_else(|| "no board".to_owned())
}
