use std::sync::Arc;

use iron_sheets_typst::MathImage;
use iron_sheets_typst::internals::{MathJob, Shared, render_batch, render_one};

fn job(src: &str, latex: bool, display: bool) -> MathJob {
    MathJob {
        source: src.into(),
        display,
        font_size_pt: 14.0,
        color: [0, 0, 0, 255],
        pixels_per_pt: 2.0,
        latex,
    }
}

fn texts(img: &MathImage) -> Vec<&str> {
    img.glyphs
        .iter()
        .map(|g| &img.glyph_text[g.range.clone()])
        .collect()
}

fn check_boxes(img: &MathImage) {
    let mut last_x = f32::MIN;
    for g in &img.glyphs {
        let [x0, y0, x1, y1] = g.rect;
        assert!(x0 < x1 && y0 < y1, "{:?}", g.rect);
        assert!(
            x0 >= -0.5 && y0 >= -0.5 && x1 <= img.size_pt[0] + 0.5 && y1 <= img.size_pt[1] + 0.5,
            "{:?} in {:?}",
            g.rect,
            img.size_pt
        );
        assert!(x0 > last_x, "left to right");
        last_x = x0;
    }
}

#[test]
fn typst_glyphs_map_to_their_source() {
    let shared = Arc::new(Shared::new());
    for display in [false, true] {
        let img = render_one(&shared, &job("A + B = C", false, display), 1).unwrap();
        assert_eq!(texts(&img), ["A", "+", "B", "=", "C"]);
        assert_eq!(img.glyph_text, "A + B = C");
        check_boxes(&img);
    }
    let img = render_one(&shared, &job("  alpha + 12", false, true), 1).unwrap();
    assert_eq!(texts(&img), ["alpha", "+", "1", "2"]);
}

#[test]
fn batch_maps_each_formula_to_its_own_source() {
    let shared = Arc::new(Shared::new());
    let r = render_batch(
        &shared,
        &[
            (job("x = y", false, false), 1),
            (job("A + B = C", false, true), 2),
        ],
    );
    assert_eq!(texts(r[0].as_ref().unwrap()), ["x", "=", "y"]);
    assert_eq!(texts(r[1].as_ref().unwrap()), ["A", "+", "B", "=", "C"]);
}

#[test]
fn latex_glyphs_give_their_characters() {
    let shared = Arc::new(Shared::new());
    let img = render_one(&shared, &job("A + \\alpha", true, true), 1).unwrap();
    assert_eq!(texts(&img), ["A", "+", "α"]);
    check_boxes(&img);
}

#[test]
fn huge_formula_fits_the_texture_cap() {
    let shared = Arc::new(Shared::new());
    let src = "x + ".repeat(400) + "x";
    let img = render_one(&shared, &job(&src, false, false), 7).expect("renders");
    assert!(
        img.width <= 4096 && img.height <= 4096,
        "{}x{}",
        img.width,
        img.height
    );
    assert!(
        img.size_pt[0] > 2048.0,
        "the formula keeps its size in points: {:?}",
        img.size_pt
    );
}
