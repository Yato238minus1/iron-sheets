#[path = "../tests/common/mod.rs"]
mod common;
use common::formula::{Pen, SPECS, symbol_hits};
use common::*;
use iron_sheets_symrec::expr::{Engine, Input};
use std::time::{Duration, Instant};

fn load_fixtures() -> Vec<(String, Input)> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for e in rd.flatten() {
        let Ok(text) = std::fs::read_to_string(e.path()) else {
            continue;
        };
        let mut want = String::new();
        let mut strokes = Vec::new();
        for line in text.lines() {
            if let Some(w) = line.strip_prefix("# expect: ") {
                want = w.trim().to_string();
            } else if !line.starts_with('#') && !line.trim().is_empty() {
                strokes.push(
                    line.split_whitespace()
                        .filter_map(|p| p.split_once(','))
                        .filter_map(|(x, y)| Some([x.parse().ok()?, y.parse().ok()?]))
                        .collect(),
                );
            }
        }
        out.push((want, Input { strokes, texts: Vec::new() }));
    }
    out
}

fn main() {
    let misses = std::env::args().any(|a| a == "misses");
    let seeds: u64 = std::env::args()
        .find_map(|a| a.strip_prefix("seeds=").and_then(|v| v.parse().ok()))
        .unwrap_or(3);
    let mut cfg = Engine::config();
    for a in std::env::args() {
        if let Some(v) = a.strip_prefix("rots=") {
            cfg.rots = v.split(',').filter_map(|x| x.parse().ok()).collect();
        } else if let Some(v) = a.strip_prefix("shortlist=") {
            cfg.shortlist = v.parse().unwrap_or(cfg.shortlist);
        } else if let Some(v) = a.strip_prefix("refine=") {
            cfg.c_refine = v.parse().unwrap_or(cfg.c_refine);
        }
    }
    let t = Instant::now();
    let e = Engine::build_with(&[math_font()], cfg);
    println!("engine build {:?}", t.elapsed());
    let mut fonts: Vec<Vec<u8>> = query_fonts().into_iter().map(|q| q.data).collect();
    fonts.insert(0, PEN_FONT.to_vec());
    let mut cases: Vec<(String, Input, usize)> = Vec::new();
    for (fi, f) in fonts.iter().enumerate() {
        for seed in 0..seeds {
            for (k, spec) in SPECS.iter().enumerate() {
                let mut pen = Pen::new(&[f, math_font()], seed * 1000 + k as u64, true);
                let inp = pen.input(spec, 40.0);
                cases.push((spec.to_string(), inp, fi));
            }
        }
    }
    let fixtures = load_fixtures();
    println!("recorded fixtures: {}", fixtures.len());
    cases.extend(fixtures.into_iter().map(|(w, i)| (w, i, usize::MAX)));
    let (mut exact, mut hit, mut total) = (0, 0, 0);
    let (mut sum, mut max, mut strokes) = (Duration::ZERO, Duration::ZERO, 0usize);
    for (spec, inp, fi) in &cases {
        let t = Instant::now();
        let got = e.recognize(inp);
        let dt = t.elapsed();
        sum += dt;
        max = max.max(dt);
        strokes += inp.strokes.len();
        let ok = got.typst() == *spec;
        exact += usize::from(ok);
        let (h, n) = symbol_hits(spec, &got);
        hit += h;
        total += n;
        if misses && !ok {
            println!("  [{fi}] {spec:?} -> {:?}", got.typst());
        }
    }
    let n = cases.len();
    println!(
        "{n} formulas ({} strokes avg): expression rate {:.1} %, symbol rate {:.1} %, recognise avg {:?} max {:?}",
        strokes / n.max(1),
        100.0 * exact as f32 / n as f32,
        100.0 * hit as f32 / total.max(1) as f32,
        sum / n.max(1) as u32,
        max
    );
}
