#![doc = "SPDX-License-Identifier: MPL-2.0"]
#![doc = "Sizes of shapes and arrowheads ported from d2-rs 0.1.14, fit_source_shape in d2-rs-language/src/compiler/graph.rs and Arrowhead.Dimensions of d2target."]

use d2_rs_core::{ShapeKind, Size};
use std::f64::consts::SQRT_2;

const LEAST_ARROW_STROKE: f64 = 2.0;
const LABEL_INSET: f64 = 5.0;
const LINK_LANE: f64 = 64.0;
const PAGE_CORNER: [f64; 2] = [20.8164, 20.348];
const FLATTEST_OVAL: f64 = 3.0;

pub fn arrow_size(name: &str, stroke: f64) -> [f64; 2] {
    let (base, by) = match name {
        "arrow" => ([4.0, 4.0], [4.0, 4.0]),
        "triangle" => ([4.0, 4.0], [3.0, 4.0]),
        "unfilled-triangle" => ([7.0, 7.0], [3.0, 4.0]),
        "line" => ([0.0, 0.0], [5.0, 8.0]),
        "filled-diamond" => ([11.0, 7.0], [5.5, 3.5]),
        "diamond" => ([11.0, 9.0], [5.5, 4.5]),
        "cross" => ([7.0, 7.0], [5.0, 5.0]),
        "filled-circle" | "circle" => ([8.0, 8.0], [5.0, 5.0]),
        "filled-box" | "box" => ([6.0, 6.0], [5.0, 5.0]),
        n if n.starts_with("cf-") => ([9.0, 9.0], [4.5, 4.5]),
        _ => ([0.0; 2], [0.0; 2]),
    };
    let stroke = stroke.max(LEAST_ARROW_STROKE);
    [base[0] + stroke * by[0], base[1] + stroke * by[1]]
}

fn padding(kind: ShapeKind) -> Option<[f64; 2]> {
    Some(match kind {
        ShapeKind::Rectangle | ShapeKind::Square => [26.0, 18.0],
        ShapeKind::RealSquare => [24.0, 24.0],
        ShapeKind::Circle => [20.0, 20.0],
        ShapeKind::Oval => [28.0, 28.0],
        ShapeKind::Diamond => [10.0, 14.0],
        ShapeKind::Hexagon => [16.0, 14.0],
        ShapeKind::Parallelogram => [22.0, 18.0],
        ShapeKind::Page => [26.0, PAGE_CORNER[1] + 18.0],
        ShapeKind::Document | ShapeKind::Package => [26.0, 18.0],
        ShapeKind::Callout => [26.0, 16.0],
        ShapeKind::Cloud => [26.0, 14.0],
        ShapeKind::Step => [10.0, 53.0],
        ShapeKind::StoredData => [20.0, 18.0],
        _ => return None,
    })
}

pub fn fitted(
    kind: ShapeKind,
    label: Size,
    given: [Option<f64>; 2],
    [icon, link]: [bool; 2],
) -> Option<Size> {
    let pad = padding(kind)?;
    if given.iter().all(Option::is_some) || given.contains(&Some(0.0)) {
        return None;
    }
    let inset = if given == [None; 2] { LABEL_INSET } else { 0.0 };
    let icon = if icon {
        label.height + LABEL_INSET
    } else {
        0.0
    };
    let lane = if link { LINK_LANE } else { 0.0 };
    let room = [pad[0] + icon + lane, pad[1] + icon];
    let content = [label.width + inset, label.height + inset];
    let room = [0, 1].map(|i| if given[i].is_none() { room[i] } else { 0.0 });
    let [w, h] = [0, 1].map(|i| content[i] + room[i]);
    let size = match kind {
        ShapeKind::Circle => [SQRT_2 * w.max(h); 2],
        ShapeKind::RealSquare => [w.max(h); 2],
        ShapeKind::Oval => {
            let flat = content[1].atan2(content[0]);
            [
                SQRT_2 * (content[0] + room[0] * flat.cos()),
                SQRT_2 * (content[1] + room[1] * flat.sin()),
            ]
        }
        ShapeKind::Diamond => [2.0 * w, 2.0 * h],
        ShapeKind::Hexagon => [1.5 * w, 1.5 * h],
        ShapeKind::Parallelogram => [w + 52.0, h],
        ShapeKind::Document => [w, h * 18.925 / 14.0],
        ShapeKind::Page => {
            let low = h < 3.0 * PAGE_CORNER[1];
            let w = if low { w + PAGE_CORNER[0] } else { w };
            [w.max(2.0 * PAGE_CORNER[0]), h]
        }
        ShapeKind::Package => [w, h + (h / 4.0).min(55.0)],
        ShapeKind::Step => [w + 70.0, h],
        ShapeKind::Callout => [w, h + h.min(45.0)],
        ShapeKind::StoredData => [w + 30.0, h],
        ShapeKind::Cloud => {
            let share = match w / h {
                a if a > (1.0 + 0.819 / 0.548) / 2.0 => [0.819, 0.548],
                a if a < (1.0 + 0.549 / 0.820) / 2.0 => [0.549, 0.820],
                _ => [0.663; 2],
            };
            [w / share[0], h / share[1]]
        }
        _ => [w, h],
    };
    let size = size.map(f64::ceil);
    if matches!(kind, ShapeKind::Circle | ShapeKind::RealSquare) {
        let side = given.into_iter().flatten().fold(size[0], f64::max);
        return Some(Size {
            width: side,
            height: side,
        });
    }
    let [mut width, mut height] = [0, 1].map(|i| given[i].unwrap_or(size[i]));
    if kind == ShapeKind::Oval {
        if width > FLATTEST_OVAL * height {
            height = (width / FLATTEST_OVAL).round();
        } else if height > FLATTEST_OVAL * width {
            width = (height / FLATTEST_OVAL).round();
        }
    }
    Some(Size { width, height })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_have_the_sizes_of_the_original() {
        let size = |kind, width: f64, given, extra| {
            let label = Size {
                width,
                height: 21.0,
            };
            fitted(kind, label, given, extra).map(|s| [s.width, s.height])
        };
        let (free, wide, high) = ([None; 2], [Some(200.0), None], [None, Some(100.0)]);
        for (kind, want) in [
            (ShapeKind::Rectangle, [[110, 44], [200, 39], [105, 100]]),
            (ShapeKind::RealSquare, [[108, 108], [200, 200], [103, 103]]),
            (ShapeKind::Circle, [[148, 148], [200, 200], [141, 141]]),
            (ShapeKind::Oval, [[157, 52], [200, 67], [150, 100]]),
            (ShapeKind::Diamond, [[188, 80], [200, 70], [178, 100]]),
            (ShapeKind::Hexagon, [[150, 60], [200, 53], [143, 100]]),
            (ShapeKind::Parallelogram, [[158, 44], [200, 39], [153, 100]]),
            (ShapeKind::Document, [[110, 60], [200, 53], [105, 100]]),
            (ShapeKind::Page, [[110, 65], [200, 60], [126, 100]]),
            (ShapeKind::Package, [[110, 55], [200, 49], [105, 100]]),
            (ShapeKind::Callout, [[110, 84], [200, 74], [105, 100]]),
            (ShapeKind::Step, [[164, 79], [200, 74], [159, 100]]),
            (ShapeKind::StoredData, [[134, 44], [200, 39], [129, 100]]),
            (ShapeKind::Cloud, [[135, 73], [200, 64], [129, 100]]),
        ] {
            let got = [free, wide, high].map(|given| size(kind, 79.0, given, [false; 2]));
            assert_eq!(got, want.map(|w| Some(w.map(f64::from))), "{kind:?}");
        }
        let both = [Some(200.0), Some(60.0)];
        assert_eq!(size(ShapeKind::Rectangle, 79.0, both, [false; 2]), None);
        assert_eq!(size(ShapeKind::Cylinder, 79.0, free, [false; 2]), None);
        let extra = |extra| size(ShapeKind::Rectangle, 28.0, free, extra);
        assert_eq!(extra([true, false]), Some([85.0, 70.0]));
        assert_eq!(extra([false, true]), Some([123.0, 44.0]));
    }
}
