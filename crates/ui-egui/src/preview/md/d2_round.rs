use d2_rs_scene::{Node, PathCommand, Primitive};
use d2_rs_target::{Diagram, Shape};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::f64::consts::FRAC_PI_2;

const ARC_STEPS: usize = 8;

pub fn hold(shape: &mut Value, moving: bool) {
    if !shape["icon"].is_null() {
        return;
    }
    let held = moving && shape["type"] == "rectangle";
    shape["iconBorderRadius"] = match held {
        true => std::mem::replace(&mut shape["borderRadius"], json!(0)),
        false => json!(0),
    };
}

fn drawing(s: &Shape) -> Option<f64> {
    s.outline_progress.filter(|p| *p < 1.0)
}

pub fn give_back(board: &mut Diagram) {
    for s in board.shapes.iter_mut().flatten() {
        if s.icon.is_none() && s.border_radius == 0 && drawing(s).is_none() {
            s.border_radius = std::mem::take(&mut s.icon_border_radius);
        }
    }
}

pub fn trace(root: &mut Node, board: &Diagram) {
    let round = |s: &&Shape| s.icon.is_none() && s.icon_border_radius > 0;
    let drawn = board.shapes().iter().filter(round);
    let drawn: BTreeMap<&str, (&Shape, f64)> = drawn
        .filter_map(|s| Some((s.id.as_str(), (s, drawing(s)?))))
        .collect();
    if !drawn.is_empty() {
        walk(root, &drawn);
    }
}

fn walk(n: &mut Node, drawn: &BTreeMap<&str, (&Shape, f64)>) {
    for child in n.children.iter_mut().flatten() {
        match drawn.get(child.id.as_str()) {
            Some((s, progress)) => round(child, s, *progress),
            None => walk(child, drawn),
        }
    }
}

fn round(n: &mut Node, s: &Shape, progress: f64) {
    let size = [s.width as f64, s.height as f64];
    let radius = (s.icon_border_radius as f64).min(size[0].min(size[1]) / 2.0);
    match &mut n.primitive {
        Some(Primitive::Rect(r)) if [r.r#box.width, r.r#box.height] == size => {
            (r.radius_x, r.radius_y) = (radius, radius);
        }
        Some(Primitive::Path(p)) if p.fill.is_none() && p.stroke.is_some() => {
            let top = [s.pos.x as f64 + size[0] / 2.0, s.pos.y as f64];
            p.commands = pen(top, size, radius, progress);
        }
        _ => {}
    }
    for child in n.children.iter_mut().flatten() {
        round(child, s, progress);
    }
}

fn pen(top: [f64; 2], [w, h]: [f64; 2], radius: f64, progress: f64) -> Vec<PathCommand> {
    let corner = |y: f64, from: f64| {
        (0..=ARC_STEPS).map(move |i| {
            let (sin, cos) = (from + FRAC_PI_2 * i as f64 / ARC_STEPS as f64).sin_cos();
            [w / 2.0 - radius + radius * sin, y - radius * cos]
        })
    };
    let mut side = vec![[0.0, 0.0]];
    side.extend(corner(radius, 0.0));
    side.extend(corner(h - radius, FRAC_PI_2));
    side.push([0.0, h]);
    let long = |w: &[[f64; 2]]| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
    let mut left = progress * side.windows(2).map(long).sum::<f64>();
    let mut drawn = vec![side[0]];
    for w in side.windows(2) {
        let part = (left / long(w).max(f64::MIN_POSITIVE)).min(1.0);
        drawn.push([0, 1].map(|i| w[0][i] + (w[1][i] - w[0][i]) * part));
        left -= long(w);
        if left <= 0.0 {
            break;
        }
    }
    let at = |[x, y]: [f64; 2]| (top[0] + x, top[1] + y);
    let before = drawn.iter().skip(1).rev().map(|[x, y]| at([-x, *y]));
    let line = before.chain(drawn.iter().map(|p| at(*p)));
    line.enumerate()
        .map(|(i, (x, y))| match i {
            0 => PathCommand::move_to(x, y),
            _ => PathCommand::line_to(x, y),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn drawn(progress: f64) -> Vec<[f64; 2]> {
        let line = pen([50.0, 0.0], [100.0, 60.0], 10.0, progress);
        line.iter().map(|c| [c.p1.x, c.p1.y]).collect()
    }

    fn long(line: &[[f64; 2]]) -> f64 {
        line.windows(2)
            .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
            .sum()
    }

    #[test]
    fn two_pens_draw_the_round_corners_from_the_top_to_the_bottom() {
        let around = 2.0 * (100.0 + 60.0) - 80.0 + 20.0 * PI;
        for progress in [0.1, 0.25, 0.5, 0.75, 1.0] {
            let line = drawn(progress);
            assert!((long(&line) - progress * around).abs() < 0.3, "{progress}");
            let (first, last) = (line[0], line[line.len() - 1]);
            assert!((first[0] + last[0] - 100.0).abs() < 1e-9 && first[1] == last[1]);
            for [x, y] in line {
                let (dx, dy) = ((x - 50.0).abs() - 40.0, (y - 30.0).abs() - 20.0);
                let far = dx.max(0.0).hypot(dy.max(0.0));
                assert!(far < 10.0 + 1e-9, "{x} {y}");
            }
        }
        let all = drawn(1.0);
        for [x, y] in [all[0], all[all.len() - 1]] {
            assert!((x - 50.0).abs() < 1e-9 && y == 60.0);
        }
        assert_eq!(drawn(0.0).len(), 3);
    }

    #[test]
    fn a_corner_radius_waits_until_its_outline_is_drawn() {
        let shape = |kind: &str| json!({"type": kind, "borderRadius": 10, "icon": null});
        let mut held = shape("rectangle");
        hold(&mut held, true);
        assert_eq!([&held["borderRadius"], &held["iconBorderRadius"]], [0, 10]);
        for (kind, moving) in [("rectangle", false), ("sql_table", true)] {
            let mut own = shape(kind);
            hold(&mut own, moving);
            assert_eq!([&own["borderRadius"], &own["iconBorderRadius"]], [10, 0]);
        }
        let read = |progress: Option<f64>| {
            let mut v = held.clone();
            v["id"] = json!("a");
            v["outlineProgress"] = json!(progress);
            let mut board = Diagram {
                shapes: Some(vec![serde_json::from_value(v).unwrap()]),
                ..Default::default()
            };
            give_back(&mut board);
            board.shapes()[0].border_radius
        };
        assert_eq!([None, Some(0.4), Some(1.0)].map(read), [10, 0, 10]);
    }
}
