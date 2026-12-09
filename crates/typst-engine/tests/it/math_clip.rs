use std::sync::Arc;

use iron_sheets_typst::MathImage;
use iron_sheets_typst::internals::{MathJob, Shared, render_one};

const PPP: f32 = 2.0;

fn render(shared: &Arc<Shared>, src: &str, display: bool) -> MathImage {
    render_at(shared, src, display, 14.0)
}

fn render_at(shared: &Arc<Shared>, src: &str, display: bool, size: f32) -> MathImage {
    let job = MathJob {
        source: src.into(),
        display,
        font_size_pt: size,
        color: [0, 0, 0, 255],
        pixels_per_pt: PPP,
        latex: false,
    };
    match render_one(shared, &job, 1) {
        Ok(img) => img,
        Err(e) => panic!("{src}: {e}"),
    }
}

fn ink(img: &MathImage, x: usize, y: usize) -> bool {
    img.rgba[(y * img.width as usize + x) * 4 + 3] > 40
}

fn text_box(img: &MathImage) -> [f32; 4] {
    let a = &img.glyphs[0].rect;
    let b = &img.glyphs[1].rect;
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

fn line_rows(img: &MathImage, rows: std::ops::Range<f32>) -> usize {
    let [x0, _, x1, _] = text_box(img);
    let (cx0, cx1) = ((x0 * PPP) as usize + 2, (x1 * PPP) as usize - 2);
    let y0 = (rows.start * PPP).max(0.0) as usize;
    let y1 = ((rows.end * PPP) as usize).min(img.height as usize);
    (y0..y1)
        .filter(|&y| (cx0..cx1).all(|x| ink(img, x, y)))
        .count()
}

const TALL: [&str; 4] = ["", " + frac(1, 2)", " + sum_(i=0)^n", " + x_p"];

#[test]
fn underline_is_never_cut() {
    let shared = Arc::new(Shared::new());
    for tail in TALL {
        for display in [false, true] {
            for size in [9.0, 11.0, 14.0, 17.0, 24.0] {
                let src = format!("#underline[ab]{tail}");
                let img = render_at(&shared, &src, display, size);
                let below = text_box(&img)[3]..img.size_pt[1];
                assert!(
                    line_rows(&img, below) > 0,
                    "{src} display={display} size={size}: {img:?}"
                );
            }
        }
    }
}

#[test]
fn overline_and_strike_are_never_cut() {
    let shared = Arc::new(Shared::new());
    for tail in TALL {
        for display in [false, true] {
            let src = format!("#overline[ab]{tail}");
            let img = render(&shared, &src, display);
            let above = 0.0..text_box(&img)[1];
            assert!(line_rows(&img, above) > 0, "{src} display={display}: {img:?}");
            let src = format!("#strike[ab]{tail}");
            let img = render(&shared, &src, display);
            let [_, y0, _, y1] = text_box(&img);
            assert!(line_rows(&img, y0..y1) > 0, "{src} display={display}: {img:?}");
        }
    }
}

#[test]
fn highlight_box_is_never_cut() {
    let shared = Arc::new(Shared::new());
    for tail in TALL {
        for display in [false, true] {
            let src = format!("#highlight(fill: black)[ab]{tail}");
            let img = render(&shared, &src, display);
            let [_, y0, _, y1] = text_box(&img);
            let outside = line_rows(&img, 0.0..y0) + line_rows(&img, y1..img.size_pt[1]);
            assert!(outside > 0, "{src} display={display}: {img:?}");
        }
    }
}

#[test]
fn accents_limits_and_descenders_stay_inside() {
    let shared = Arc::new(Shared::new());
    for src in [
        "hat(x) + tilde(A)",
        "sum_(i=0)^n x_i",
        "integral_0^oo y_p dif p",
        "lim_(x -> 0) g(x)",
        "overbrace(a + b, n) + underbrace(c, m)",
    ] {
        for display in [false, true] {
            let img = render(&shared, src, display);
            for g in &img.glyphs {
                let [x0, y0, x1, y1] = g.rect;
                assert!(
                    x0 >= -0.5 && y0 >= -0.5 && x1 <= img.size_pt[0] + 0.5 && y1 <= img.size_pt[1] + 0.5,
                    "{src} display={display}: {:?} outside {:?}",
                    g.rect,
                    img.size_pt
                );
            }
        }
    }
}

