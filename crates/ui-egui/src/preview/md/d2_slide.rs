use super::d2_picture::route;
use super::diagram::path_length;
use super::play::eased;
use d2_rs_scene::{
    AnimationProperty, AnimationValue, AnimationValueKind, Keyframe, Matrix, Node, Point,
    Primitive, Track, primitive_bounds,
};
use d2_rs_target::Diagram;
use egui::{Pos2, Rect, Vec2, lerp, pos2, vec2};
use std::collections::BTreeMap;

const STEPS: usize = 32;
const ENDS: [&str; 2] = [":src-label", ":dst-label"];

pub type Labels = BTreeMap<(String, usize), Label>;

#[derive(Clone)]
pub struct Label {
    text: String,
    rect: Rect,
    look: Node,
}

pub struct Slide {
    label: String,
    look: Node,
    path: Vec<Pos2>,
}

impl Label {
    fn of(node: &Node, m: Matrix) -> Self {
        let mut label = Self {
            text: String::new(),
            rect: Rect::NOTHING,
            look: node.clone(),
        };
        label.read(node, m);
        label
    }

    fn read(&mut self, node: &Node, m: Matrix) {
        let m = m.mul(node.transform);
        if let Some(p) = &node.primitive {
            if let Primitive::TextRun(t) = p {
                self.text.push_str(&t.text);
                self.text.push('\n');
            }
            if let Ok(b) = primitive_bounds(Some(p), m)
                && b.valid
            {
                let at = |p: Point| pos2(p.x as f32, p.y as f32);
                self.rect = self.rect.union(Rect::from_min_max(at(b.min), at(b.max)));
            }
        }
        for c in node.children() {
            self.read(c, m);
        }
    }
}

pub fn end_labels(root: &Node) -> Labels {
    let mut out = Labels::new();
    find(root, Matrix::identity(), &mut out);
    out
}

fn find(node: &Node, m: Matrix, out: &mut Labels) {
    let mut ends = ENDS.iter().enumerate();
    if let Some((edge, n)) = ends.find_map(|(n, e)| Some((node.id.strip_suffix(e)?, n))) {
        let label = Label::of(node, m);
        if label.rect.is_positive() {
            out.insert((edge.to_owned(), n), label);
        }
        return;
    }
    let m = m.mul(node.transform);
    for c in node.children() {
        find(c, m, out);
    }
}

pub fn slides(before: &Labels, shift: Vec2, after: &Labels, board: &Diagram) -> Vec<Slide> {
    let same = |key: &(String, usize), text: &str| before.get(key).filter(|l| l.text == text);
    let from = |key: &(String, usize), to: &Label| {
        let from = same(&(key.0.clone(), 1 - key.1), &to.text)?;
        same(key, &to.text).is_none().then_some(from)
    };
    let moved = after.iter().filter_map(|(key, to)| {
        let old = from(key, to)?;
        let other = (key.0.clone(), 1 - key.1);
        let both = after.get(&other).and_then(|l| from(&other, l)).is_some();
        let c = board.connections().iter().find(|c| c.id == key.0)?;
        let ends = [old.rect.center() + shift, to.rect.center()];
        Some(Slide {
            label: format!("{}{}", key.0, ENDS[key.1]),
            look: to.look.clone(),
            path: glide(&route(c), ends, to.rect.size(), key.1 == 0, both)?,
        })
    });
    moved.collect()
}

fn walk(route: &[Pos2], mut left: f32) -> Option<(Pos2, Vec2)> {
    let steps = route.windows(2).filter(|w| w[0] != w[1]);
    let mut last = None;
    for w in steps {
        let long = w[0].distance(w[1]);
        let way = (w[1] - w[0]) / long;
        let across = vec2(-way.y, way.x);
        if left <= long {
            return Some((w[0] + way * left, across));
        }
        left -= long;
        last = Some((w[1], across));
    }
    last
}

fn glide(route: &[Pos2], rest: [Pos2; 2], size: Vec2, back: bool, both: bool) -> Option<Vec<Pos2>> {
    let long = path_length(route);
    let mut ends = [walk(route, 0.0)?, walk(route, long)?];
    if back {
        ends.reverse();
    }
    let far = [0, 1].map(|k| rest[k].distance(ends[k].0));
    let from = far[0].min(long / 2.0);
    let to = (long - far[1]).max(long / 2.0);
    let side = if back && both { -1.0 } else { 1.0 };
    let off = [0, 1].map(|k| (rest[k] - ends[k].0).dot(ends[k].1) * side);
    let travel = |e: f32| {
        let gone = lerp(from..=to, e);
        let (at, across) = walk(route, if back { long - gone } else { gone })?;
        Some(at + across * lerp(off[0]..=off[1], e))
    };
    let window = (size.max_elem() / 2.0 / long).min(0.25);
    let ease = |t: f32| eased(f64::from(t)) as f32;
    let at = |i: usize| {
        let e = ease(i as f32 / STEPS as f32);
        let near = usize::from(e >= 0.5);
        let pull = 1.0 - ease((e.min(1.0 - e) / window).min(1.0));
        Some(travel(e)? + (rest[near] - travel(near as f32)?) * pull)
    };
    (0..=STEPS).map(at).collect()
}

impl Slide {
    pub fn play(&self, root: &mut Node, duration: i64) {
        self.search(root, Matrix::identity(), duration);
    }

    fn search(&self, node: &mut Node, m: Matrix, duration: i64) {
        let m = m.mul(node.transform);
        for c in node.children.iter_mut().flatten() {
            if c.id == self.label {
                self.wrap(c, m, duration);
            } else {
                self.search(c, m, duration);
            }
        }
    }

    fn wrap(&self, label: &mut Node, m: Matrix, duration: i64) {
        let now = Label::of(&self.look, m).rect.center();
        let path = self.path.iter().map(|p| {
            let by = *p - now;
            AnimationValue {
                kind: AnimationValueKind::TRANSFORM,
                transform: Matrix::translate(f64::from(by.x), f64::from(by.y)),
                ..Default::default()
            }
        });
        let track = track(AnimationProperty::TRANSFORM, duration, path.collect());
        *label = Node {
            animations: Some(vec![track]),
            children: Some(vec![self.look.clone()]),
            ..Default::default()
        };
    }
}

fn track(property: AnimationProperty, duration: i64, values: Vec<AnimationValue>) -> Track {
    let last = (values.len().max(2) - 1) as f64;
    let keyframes = values.into_iter().enumerate().map(|(i, value)| Keyframe {
        offset: i as f64 / last,
        value,
        ..Default::default()
    });
    Track {
        property,
        duration,
        keyframes: Some(keyframes.collect::<Vec<_>>().into()),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::markdown::diagram::near_path;

    #[test]
    fn a_label_that_changes_ends_follows_the_line() {
        let route = [pos2(0.0, 0.0), pos2(100.0, 0.0), pos2(100.0, 100.0)];
        let (from, to) = (pos2(10.0, -8.0), pos2(108.0, 90.0));
        let size = vec2(20.0, 16.0);
        let path = glide(&route, [from, to], size, false, false).unwrap();
        assert!(path[0].distance(from) < 0.01 && path[STEPS].distance(to) < 0.01);
        assert!(
            path.iter().all(|p| near_path(&route, *p) < 13.0),
            "{path:?}"
        );
        assert!(path[STEPS / 4].distance(from) < 30.0, "it starts slowly");
        let back = glide(&route, [to, from], size, true, false).unwrap();
        assert!(back[STEPS / 2].distance(path[STEPS / 2]) < 0.01);
        let both = glide(&route, [to, from], size, true, true).unwrap();
        assert!(both[0].distance(to) < 0.01 && both[STEPS].distance(from) < 0.01);
        let apart = both[STEPS / 2].distance(path[STEPS / 2]);
        assert!(apart > 12.0, "each on its own side: {apart}");
        assert!(glide(&[], [from, to], size, false, false).is_none());
    }
}
