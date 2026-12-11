mod common;
use common::formula::{Pen, SPECS, symbol_hits};
use common::*;
use iron_sheets_symrec::expr::{Engine, Formula, Input};
use std::sync::OnceLock;

fn engine() -> &'static Engine {
    static E: OnceLock<Engine> = OnceLock::new();
    E.get_or_init(|| Engine::build(&[math_font()]))
}

#[test]
fn clean_glyph_strokes_round_trip_typical_formulas() {
    let e = engine();
    let mut pen = Pen::new(&pen_fonts(), 1, false);
    let mut fails = Vec::new();
    for spec in [
        "x^2 + y^2 = z^2",
        "frac(a, b)",
        "a_i",
        "sqrt(x)",
        "e^(x + 1)",
        "a - b",
        "2 x + 3 = 7",
        "sum_(i = 1)^3 i",
        "x <= 1",
    ] {
        let got = e.recognize(&pen.input(spec, 40.0));
        if got.typst() != spec {
            fails.push(format!("{spec:?} -> {:?}", got.typst()));
        }
    }
    assert!(fails.is_empty(), "{fails:#?}");
}

#[test]
fn accuracy_on_the_simulated_fixture_set() {
    let e = engine();
    let (mut exact, mut hit, mut total, mut n) = (0, 0, 0, 0);
    for seed in 0..3u64 {
        for (k, spec) in SPECS.iter().enumerate() {
            let mut pen = Pen::new(&pen_fonts(), seed * 1000 + k as u64, true);
            let got = e.recognize(&pen.input(spec, 40.0));
            n += 1;
            exact += usize::from(got.typst() == *spec);
            let (h, t) = symbol_hits(spec, &got);
            hit += h;
            total += t;
        }
    }
    let (er, sr) = (100.0 * exact as f32 / n as f32, 100.0 * hit as f32 / total as f32);
    eprintln!("expression rate {er:.1} % ({exact}/{n}), symbol rate {sr:.1} %");
    assert!(er >= 35.0 && sr >= 72.0, "measured 42.5 % / 80.1 % when written");
}

#[test]
fn nothing_drawn_gives_an_empty_formula_and_typed_text_joins() {
    let e = engine();
    assert!(e.recognize(&Input::default()).is_empty());
    let f: Formula = e.recognize(&Input {
        strokes: vec![vec![[0.0, 0.0]], Vec::new()],
        texts: vec![("x".into(), [0.0, 0.0, 10.0, 10.0]), ("  ".into(), [0.0; 4])],
    });
    assert!(!f.is_empty());
}
