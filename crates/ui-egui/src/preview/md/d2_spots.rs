use super::d2_layers::{moves, pictures};
use super::d2_scene::Films;
use d2_rs_scene::{
    AnimationProperty, BlendMode, Bounds, Filter, Mask, Matrix, Node, Path, PathCommand,
    PathCommandKind, Point, Primitive, primitive_bounds,
};
use std::collections::HashMap;
use std::sync::Arc;

const MAX_SPOTS: usize = 4000;
const COPIES: usize = 4;
const FEW_HOLES: usize = 8;
const AROUND: f64 = 32.0;
const GLYPHS: f64 = 1.0;
const THREE_SIGMA: f64 = 3.0;

fn keys(n: &Node, of: AnimationProperty) -> impl Iterator<Item = &d2_rs_scene::Keyframe> + use<'_> {
    let tracks = n.animations.iter().flatten();
    let tracks = tracks.filter(move |t| t.property == of);
    tracks.flat_map(|t| t.keyframes.iter().flat_map(|k| k.iter()))
}

fn blurred(n: &Node) -> [f64; 2] {
    let own = n.filters.iter().flatten().map(|f| match f {
        Filter::GaussianBlur {
            sigma_x, sigma_y, ..
        } => [*sigma_x, *sigma_y],
        Filter::DropShadow(s) => shadow(s),
    });
    let later = keys(n, AnimationProperty::DROP_SHADOW).map(|k| shadow(&k.value.shadow));
    own.chain(later)
        .fold([0.0; 2], |a, b| [a[0] + b[0], a[1] + b[1]])
        .map(|v| v * THREE_SIGMA)
}

fn shadow(s: &d2_rs_scene::DropShadow) -> [f64; 2] {
    [
        s.sigma_x + s.offset_x.abs() / THREE_SIGMA,
        s.sigma_y + s.offset_y.abs() / THREE_SIGMA,
    ]
}

fn placed(n: &Node, m: Matrix, around: f64) -> Option<Bounds> {
    let mut own = primitive_bounds(n.primitive.as_ref(), m).ok()?;
    if let Some(Primitive::TextRun(t)) = &n.primitive {
        let more = t.font.size() * m.max_scale() * around;
        own = own.expand(more, more);
    }
    let all = n
        .children()
        .iter()
        .try_fold(own, |b, c| Some(b.union(reach(c, m, around)?)))?;
    let [x, y] = blurred(n).map(|v| v * m.max_scale());
    Some(all.expand(x, y))
}

fn stations(n: &Node, parent: Matrix) -> Option<Vec<Matrix>> {
    let straight = |k: &d2_rs_scene::Keyframe| {
        [k.easing.y1, k.easing.y2]
            .iter()
            .all(|y| (0.0..=1.0).contains(y))
    };
    let mut keys = keys(n, AnimationProperty::TRANSFORM).peekable();
    if keys.peek().is_none() {
        return Some(vec![parent.mul(n.transform)]);
    }
    keys.map(|k| straight(k).then(|| parent.mul(k.value.transform)))
        .collect()
}

pub fn reach(n: &Node, parent: Matrix, around: f64) -> Option<Bounds> {
    stations(n, parent)?
        .into_iter()
        .try_fold(Bounds::default(), |b, m| {
            Some(b.union(placed(n, m, around)?))
        })
}

fn line(p: &Path, m: Matrix, more: f64, out: &mut Vec<Bounds>) -> Option<()> {
    let (mut first, mut last) = (Point::default(), Point::default());
    for c in &p.commands {
        let points: &[Point] = match c.kind {
            PathCommandKind::MOVE => {
                (first, last) = (c.p1, c.p1);
                continue;
            }
            PathCommandKind::LINE => &[c.p1],
            PathCommandKind::QUADRATIC => &[c.p1, c.p2],
            PathCommandKind::CUBIC => &[c.p1, c.p2, c.p3],
            PathCommandKind::CLOSE => &[first],
            _ => return None,
        };
        let hull = points
            .iter()
            .fold(Bounds::from_points(&[last]), |b, p| b.include(*p));
        out.push(hull.transform(m).expand(more, more));
        last = points[points.len() - 1];
    }
    Some(())
}

fn trail(n: &Node, parent: Matrix, out: &mut Vec<Bounds>) -> Option<()> {
    let stations = stations(n, parent)?;
    if let ([m], Some(Primitive::Path(p))) = (&stations[..], &n.primitive)
        && p.fill.is_none()
        && n.children().is_empty()
        && n.filters.is_none()
    {
        let dot = Primitive::Path(Path {
            commands: vec![
                PathCommand::move_to(0.0, 0.0),
                PathCommand::line_to(0.0, 0.0),
            ],
            stroke: p.stroke.clone(),
            ..Path::default()
        });
        let more = primitive_bounds(Some(&dot), *m).ok()?.width() / 2.0;
        let from = out.len();
        if line(p, *m, more, out).is_some() {
            return Some(());
        }
        out.truncate(from);
    }
    let places = stations
        .into_iter()
        .map(|m| placed(n, m, GLYPHS))
        .collect::<Option<Vec<_>>>()?;
    match &places[..] {
        [one] => out.push(*one),
        many => out.extend(many.windows(2).map(|w| w[0].union(w[1]))),
    }
    Some(())
}

pub fn spots(n: &Node, parent: Matrix, films: &Films, out: &mut Vec<Bounds>) -> Option<()> {
    if !moves(n, films) {
        return Some(());
    }
    let mask = n.mask.as_ref().and_then(|m| m.root.as_deref());
    let whole = n.animations.as_ref().is_some_and(|a| !a.is_empty())
        || n.filters.is_some()
        || mask.is_some_and(|r| moves(r, films))
        || films.iter().any(|(id, _)| pictures(n, id));
    if whole {
        trail(n, parent, out)?;
    } else {
        let m = parent.mul(n.transform);
        for c in n.children() {
            spots(c, m, films, out)?;
        }
    }
    (out.len() <= MAX_SPOTS).then_some(())
}

fn is_group(n: &Node) -> bool {
    n.opacity == 1.0
        && n.blend == BlendMode::NORMAL
        && n.clip.is_none()
        && n.mask.is_none()
        && n.filters.is_none()
        && n.animations.is_none()
}

pub fn part(root: &Node, from: usize, at: &[Bounds]) -> Option<Node> {
    if !is_group(root) {
        return None;
    }
    let children = root.children().get(from..)?.iter();
    let children = children.filter_map(|c| touching(c, root.transform, at));
    Some(alone(root, children.collect()))
}

fn touching(n: &Node, parent: Matrix, at: &[Bounds]) -> Option<Node> {
    let near = |b: Bounds| at.iter().any(|s| s.intersect(b).valid);
    if !reach(n, parent, GLYPHS).is_none_or(near) {
        return None;
    }
    if !is_group(n) || n.children().is_empty() {
        return Some(n.clone());
    }
    let m = parent.mul(n.transform);
    let children = n.children().iter().filter_map(|c| touching(c, m, at));
    Some(alone(n, children.collect()))
}

fn alone(n: &Node, children: Vec<Node>) -> Node {
    Node {
        id: n.id.clone(),
        transform: n.transform,
        children: Some(children),
        ..Node::new(n.primitive.clone())
    }
}

#[cfg(test)]
thread_local! {
    pub static WHOLE_MASKS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub struct Holes {
    whole: Arc<Node>,
    reaches: Vec<Option<Bounds>>,
    room: usize,
}

pub type Masks = HashMap<usize, Holes>;

pub fn thin_masks(n: &mut Node, known: &mut Masks) {
    #[cfg(test)]
    if WHOLE_MASKS.get() {
        return;
    }
    for c in n.children.iter_mut().flatten() {
        thin_masks(c, known);
    }
    let wide = |m: &Mask| {
        let root = m.root.as_deref();
        m.transform == Matrix::identity()
            && root.is_some_and(|r| r.children().len() >= FEW_HOLES && is_group(r))
    };
    if !n.mask.as_ref().is_some_and(wide) {
        return;
    }
    let Some(seen) = placed(n, Matrix::identity(), GLYPHS).map(|b| b.expand(AROUND, AROUND)) else {
        return;
    };
    let Some(root) = n.mask.as_mut().and_then(|m| m.root.as_mut()) else {
        return;
    };
    let holes = known.entry(Arc::as_ptr(root) as usize).or_insert_with(|| {
        let of = |c| reach(c, root.transform, GLYPHS);
        Holes {
            whole: root.clone(),
            reaches: root.children().iter().map(of).collect(),
            room: COPIES * root.children().len(),
        }
    });
    let near = |b: &Option<Bounds>| b.is_none_or(|b| b.intersect(seen).valid);
    let count = holes.reaches.iter().filter(|b| near(b)).count();
    if count * 4 > holes.reaches.len() || count > holes.room {
        return;
    }
    holes.room -= count;
    let children = holes.whole.children().iter().zip(&holes.reaches);
    let children = children.filter(|(_, b)| near(b)).map(|(c, _)| c.clone());
    *root = Arc::new(alone(&holes.whole, children.collect()));
}
