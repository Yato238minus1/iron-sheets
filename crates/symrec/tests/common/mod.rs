#![allow(dead_code)]
use iron_sheets_symrec::sim::{self, Distortion, Rng};
use iron_sheets_symrec::{Config, Recognizer, Stroke, handwriting_aliases};
use std::collections::{HashMap, HashSet};

pub const MATH_FONT: &[u8] =
    include_bytes!("../../../typst-engine/assets/fonts/NewCMMath-Book.otf");

pub fn math_font() -> &'static [u8] {
    MATH_FONT
}

pub const PEN_FONT: &[u8] = include_bytes!("../../../ui-egui/assets/fonts/Lilex-Regular.otf");

pub fn pen_fonts() -> Vec<&'static [u8]> {
    vec![PEN_FONT, MATH_FONT]
}

pub fn symbols() -> Vec<(u32, char)> {
    let mut out = Vec::new();
    fn walk(m: codex::Module, out: &mut Vec<(u32, char)>) {
        for (_, b) in m.iter() {
            match b.def {
                codex::Def::Module(m) => walk(m, out),
                codex::Def::Symbol(s) => {
                    for (_, v, dep) in s.variants() {
                        let mut it = v.chars();
                        if let (Some(c), None) = (it.next(), it.next())
                            && dep.is_none()
                            && !c.is_whitespace()
                        {
                            let id = out.len() as u32;
                            out.push((id, c));
                        }
                    }
                }
            }
        }
    }
    walk(codex::SYM, &mut out);
    out
}

pub fn with_aliases(syms: &[(u32, char)]) -> Vec<(u32, char)> {
    let mut v = syms.to_vec();
    for &(id, c) in syms {
        for a in handwriting_aliases(c) {
            v.push((id, a));
        }
    }
    v
}

pub struct QueryFont {
    pub name: &'static str,
    pub data: Vec<u8>,
}

fn installed_font(file: &str) -> Option<Vec<u8>> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut dirs = vec![
        "/usr/share/fonts".into(),
        "/usr/local/share/fonts".into(),
        std::path::Path::new(&home).join(".local/share/fonts"),
        "C:/Windows/Fonts".into(),
    ];
    while let Some(dir) = dirs.pop() {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => dirs.push(e.path()),
                _ if e.file_name() == file => return std::fs::read(e.path()).ok(),
                _ => {}
            }
        }
    }
    None
}

pub fn query_fonts() -> Vec<QueryFont> {
    [
        ("NotoSansMath", "NotoSansMath-Regular.ttf"),
        ("DejaVuMathTeXGyre", "DejaVuMathTeXGyre.ttf"),
        ("DejaVuSans", "DejaVuSans.ttf"),
    ]
    .into_iter()
    .filter_map(|(name, file)| installed_font(file).map(|data| QueryFont { name, data }))
    .collect()
}

pub fn equivalence(math: &[u8], syms: &[(u32, char)], tau: f32) -> HashMap<u32, Vec<u32>> {
    let face = ttf_parser::Face::parse(math, 0).unwrap();
    const N: usize = 28;
    let bm: Vec<(u32, Vec<u64>)> = syms
        .iter()
        .filter_map(|&(id, c)| {
            let b = sim::bitmap(&face, c, N)?;
            let mut w = vec![0u64; (N * N).div_ceil(64)];
            for (i, &x) in b.iter().enumerate() {
                if x {
                    w[i / 64] |= 1 << (i % 64);
                }
            }
            Some((id, w))
        })
        .collect();
    let mut acc: HashMap<u32, Vec<u32>> = HashMap::new();
    for (id, _) in &bm {
        acc.entry(*id).or_default().push(*id);
    }
    for i in 0..bm.len() {
        for j in 0..bm.len() {
            if i == j || bm[i].0 == bm[j].0 {
                continue;
            }
            let (mut inter, mut uni) = (0u32, 0u32);
            for (a, b) in bm[i].1.iter().zip(&bm[j].1) {
                inter += (a & b).count_ones();
                uni += (a | b).count_ones();
            }
            if uni > 0 && inter as f32 / uni as f32 >= tau {
                acc.get_mut(&bm[i].0).unwrap().push(bm[j].0);
            }
        }
    }
    acc
}

#[derive(Debug, Default, Clone)]
pub struct Score {
    pub n: usize,
    pub top1: usize,
    pub top5: usize,
    pub top10: usize,
    pub top50: usize,
    pub rec_time: std::time::Duration,
    pub rec_max: std::time::Duration,
    pub misses: Vec<(u32, char, Vec<u32>)>,
}

impl Score {
    pub fn pct(&self) -> (f32, f32, f32) {
        let n = self.n.max(1) as f32;
        (
            100.0 * self.top1 as f32 / n,
            100.0 * self.top5 as f32 / n,
            100.0 * self.top10 as f32 / n,
        )
    }
}

#[derive(Clone, Copy)]
pub struct Opts {
    pub distort: bool,
    pub trials: usize,
    pub italic_greek_only: bool,
    pub seed: u64,
    pub rot: Option<f32>,
}

pub fn rotate(strokes: &[Stroke], deg: f32) -> Vec<Stroke> {
    let (s, c) = deg.to_radians().sin_cos();
    let n = strokes.iter().map(std::vec::Vec::len).sum::<usize>().max(1) as f32;
    let m = strokes
        .iter()
        .flatten()
        .fold([0.0f32; 2], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n]);
    strokes
        .iter()
        .map(|v| {
            v.iter()
                .map(|p| {
                    let (x, y) = (p[0] - m[0], p[1] - m[1]);
                    [m[0] + x * c - y * s, m[1] + x * s + y * c]
                })
                .collect()
        })
        .collect()
}

pub fn query(strokes: &[Stroke], id: u32, t: usize, o: &Opts) -> Vec<Stroke> {
    let mut rng = Rng::new(o.seed ^ (u64::from(id) << 8) ^ t as u64);
    let q = if o.distort {
        let d = Distortion {
            rot_deg: if o.rot.is_some() {
                0.0
            } else {
                Distortion::default().rot_deg
            },
            ..Distortion::default()
        };
        sim::distort(strokes, &mut rng, &d)
    } else {
        sim::plain(strokes)
    };
    match o.rot {
        Some(a) => rotate(&q, if rng.f32() < 0.5 { -a } else { a }),
        None => q,
    }
}

pub const PAIRS: &[(char, char)] = &[
    ('→', '↑'),
    ('↑', '→'),
    ('←', '↓'),
    ('→', '←'),
    ('∪', '⊂'),
    ('⊂', '∪'),
    ('∩', '⊃'),
    ('⊃', '∩'),
    ('⊂', '⊃'),
    ('≤', '≥'),
    ('≥', '≤'),
    ('<', '>'),
    ('>', '<'),
    ('∧', '∨'),
    ('∨', '∧'),
    ('∧', '<'),
    ('⊥', '⊤'),
    ('⊤', '⊥'),
    ('∈', '∋'),
];

pub fn pair_order(
    rec: &Recognizer,
    cfg: &Config,
    qdata: &[u8],
    syms: &[(u32, char)],
    o: Opts,
) -> (usize, usize, usize) {
    let Ok(qface) = ttf_parser::Face::parse(qdata, 0) else {
        return (0, 0, 0);
    };
    let id_of = |c: char| syms.iter().find(|s| s.1 == c).map(|s| s.0);
    let ch = |id: u32| syms.iter().find(|s| s.0 == id).map(|s| s.1);
    let (mut ok, mut top1, mut n) = (0, 0, 0);
    for &(a, b) in PAIRS {
        let Some(ia) = id_of(a) else {
            continue;
        };
        let Some(strokes) = sim::glyph_strokes(&qface, a, cfg) else {
            continue;
        };
        let trials = if o.distort { o.trials } else { 1 };
        for t in 0..trials {
            let hits = rec.recognize(&query(&strokes, ia, t, &o), 50);
            let rank = |c| {
                hits.iter()
                    .position(|m| ch(m.id) == Some(c))
                    .unwrap_or(usize::MAX)
            };
            let (ra, rb) = (rank(a), rank(b));
            n += 1;
            ok += usize::from(ra < rb);
            top1 += usize::from(ra == 0);
        }
    }
    (ok, top1, n)
}

pub fn evaluate(
    rec: &Recognizer,
    cfg: &Config,
    qdata: &[u8],
    syms: &[(u32, char)],
    accept: &HashMap<u32, Vec<u32>>,
    o: Opts,
) -> Score {
    let Ok(qface) = ttf_parser::Face::parse(qdata, 0) else {
        return Score::default();
    };
    let have: HashSet<u32> = rec.ids().iter().copied().collect();
    let mut sc = Score::default();
    for &(id, c0) in syms {
        if !have.contains(&id) {
            continue;
        }
        let c = if o.italic_greek_only {
            match handwriting_aliases(c0).next() {
                Some(a) => a,
                None => continue,
            }
        } else {
            c0
        };
        if qface.glyph_index(c).is_none() {
            continue;
        }
        let Some(strokes) = sim::glyph_strokes(&qface, c, cfg) else {
            continue;
        };
        let ok = accept.get(&id).cloned().unwrap_or_else(|| vec![id]);
        let trials = if o.distort { o.trials } else { 1 };
        for t in 0..trials {
            let q = query(&strokes, id, t, &o);
            let t0 = std::time::Instant::now();
            let hits = rec.recognize(&q, 50);
            let dt = t0.elapsed();
            sc.rec_time += dt;
            sc.rec_max = sc.rec_max.max(dt);
            let rank = hits.iter().position(|m| ok.contains(&m.id));
            sc.n += 1;
            if rank.is_some() {
                sc.top50 += 1;
            }
            match rank {
                Some(0) => {
                    sc.top1 += 1;
                    sc.top5 += 1;
                    sc.top10 += 1;
                }
                Some(r) if r < 5 => {
                    sc.top5 += 1;
                    sc.top10 += 1;
                }
                Some(r) if r < 10 => sc.top10 += 1,
                _ => sc
                    .misses
                    .push((id, c0, hits.iter().take(3).map(|m| m.id).collect())),
            }
        }
    }
    sc
}

pub mod formula;
