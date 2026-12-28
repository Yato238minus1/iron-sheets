use super::d2_picture::{route, runs};
use super::diagram::{on_path, path_at};
use super::play::eased;
use d2_rs_scene::{
    AnimationProperty, AnimationValue, AnimationValueKind, Keyframe, Matrix, Node, Nrgba,
    Primitive, Track,
};
use d2_rs_target::Diagram;
use egui::{Pos2, Rect, Vec2, lerp};
use std::collections::BTreeMap;

const STEPS: usize = 32;
const ENDS: [&str; 2] = [":src-label", ":dst-label"];

pub type Labels = BTreeMap<(String, usize), Label>;

#[derive(Clone)]
pub struct Label {
    text: String,
    rect: Rect,
    fill: Option<Nrgba>,
}

pub struct Slide {
    label: (String, usize),
    path: Vec<Pos2>,
    fill: Option<[Nrgba; 2]>,
}

pub fn end_labels(root: &Node) -> Labels {
    let mut found = Vec::new();
    runs(root, (Matrix::identity(), ""), &mut found);
    let mut out = Labels::new();
    for r in found {
        let end = (ENDS.iter().enumerate()).find_map(|(n, e)| Some((r.owner.rsplit_once(e)?.0, n)));
        if let Some((edge, n)) = end {
            let label = out.entry((edge.to_owned(), n)).or_insert(Label {
                text: String::new(),
                rect: Rect::NOTHING,
                fill: r.fill,
            });
            label.text.push_str(&r.text);
            label.text.push('\n');
            label.rect = label.rect.union(r.rect);
        }
    }
    out
}

pub fn slides(before: &Labels, shift: Vec2, after: &Labels, board: &Diagram) -> Vec<Slide> {
    let same = |key: &(String, usize), text: &str| before.get(key).filter(|l| l.text == text);
    let moved = after.iter().filter_map(|(key, to)| {
        let from = same(&(key.0.clone(), 1 - key.1), &to.text)?;
        if same(key, &to.text).is_some() {
            return None;
        }
        let c = board.connections().iter().find(|c| c.id == key.0)?;
        let route = route(c);
        Some(Slide {
            label: key.clone(),
            path: glide(&route, from.rect.center() + shift, to.rect.center())?,
            fill: from.fill.zip(to.fill).map(|(a, b)| [a, b]),
        })
    });
    moved.collect()
}

fn glide(route: &[Pos2], from: Pos2, to: Pos2) -> Option<Vec<Pos2>> {
    let (a, b) = (on_path(route, from)?, on_path(route, to)?);
    let (beside_a, beside_b) = (from - a.1, to - b.1);
    let at = |i| {
        let t = eased(i as f64 / STEPS as f64) as f32;
        Some(path_at(route, lerp(a.0..=b.0, t))? + beside_a + (beside_b - beside_a) * t)
    };
    (0..=STEPS).map(at).collect()
}

impl Slide {
    pub fn play(&self, root: &mut Node, duration: i64) {
        let labels = end_labels(root);
        let Some(now) = labels.get(&self.label).map(|l| l.rect.center()) else {
            return;
        };
        let at = |p: &Pos2| AnimationValue {
            kind: AnimationValueKind::TRANSFORM,
            transform: Matrix::translate(f64::from(p.x - now.x), f64::from(p.y - now.y)),
            ..Default::default()
        };
        let path = self.path.iter().map(at).collect();
        let fill = self.fill.map(|fill| {
            let values = fill.map(|color| AnimationValue {
                kind: AnimationValueKind::COLOR,
                color,
                ..Default::default()
            });
            track(AnimationProperty::FILL_COLOR, duration, values.to_vec())
        });
        let id = format!("{}{}", self.label.0, ENDS[self.label.1]);
        let path = track(AnimationProperty::TRANSFORM, duration, path);
        wrap(root, &id, &path, fill.as_ref());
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

fn tint(node: &mut Node, fill: &Track) {
    if matches!(node.primitive, Some(Primitive::TextRun(_))) {
        let tracks = node.animations.get_or_insert_default();
        tracks.retain(|t| t.property != fill.property);
        tracks.push(fill.clone());
    }
    for c in node.children.iter_mut().flatten() {
        tint(c, fill);
    }
}

fn wrap(node: &mut Node, id: &str, path: &Track, fill: Option<&Track>) {
    for c in node.children.iter_mut().flatten() {
        let rest = c.id.strip_prefix(id);
        if rest.is_some_and(|r| r.is_empty() || r.starts_with(':')) {
            if let Some(fill) = fill {
                tint(c, fill);
            }
            let mut moving = Node::new(None);
            moving.animations = Some(vec![path.clone()]);
            moving.children = Some(vec![std::mem::take(c)]);
            *c = moving;
        } else {
            wrap(c, id, path, fill);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::markdown::diagram::near_path;
    use egui::pos2;

    #[test]
    fn a_label_that_changes_ends_follows_the_line() {
        let route = [pos2(0.0, 0.0), pos2(100.0, 0.0), pos2(100.0, 100.0)];
        let (from, to) = (pos2(10.0, -8.0), pos2(108.0, 90.0));
        let path = glide(&route, from, to).unwrap();
        assert!(path[0].distance(from) < 0.01 && path[STEPS].distance(to) < 0.01);
        assert!(
            path.iter().all(|p| near_path(&route, *p) < 12.0),
            "{path:?}"
        );
        assert!(path[STEPS / 2].distance(pos2(104.0, -4.0)) < 0.01);
        assert!(path[STEPS / 4].distance(from) < 14.0, "it starts slowly");
        let back = glide(&route, to, from).unwrap();
        assert!(back[STEPS / 2].distance(path[STEPS / 2]) < 0.01);
        assert!(glide(&[], from, to).is_none());
    }
}
