use iron_sheets_symrec::expr::{self, Input, bbox_of};
use iron_sheets_symrec::sim::{self, Distortion, Rng};
use iron_sheets_symrec::{Config, Stroke};
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub enum F {
    S(char),
    Frac(Vec<F>, Vec<F>),
    Sqrt(Vec<F>),
    Scripts(Box<F>, Vec<F>, Vec<F>),
}

pub const SPECS: &[&str] = &[
    "x^2",
    "a + b",
    "x^2 + y^2 = z^2",
    "a_i",
    "x_1 + x_2",
    "frac(a, b)",
    "frac(1, 2)",
    "frac(x + 1, y)",
    "sqrt(x)",
    "sqrt(2)",
    "e^(x + 1)",
    "sum_(i = 1)^n i",
    "alpha + beta",
    "2 x + 3 = 7",
    "a - b",
    "( a + b )^2",
    "f ( x ) = x^2",
    "y = m x + b",
    "pi r^2",
    "a < b",
    "x <= 1",
    "n !",
    "frac(a + b, c - d)",
    "sqrt(a^2 + b^2)",
    "E = m c^2",
    "lambda_1",
    "12 + 34",
    "sigma^2",
    "a times b",
    "integral_0^1 x",
    "theta = frac(pi, 2)",
    "e^(i pi) + 1 = 0",
    "x^n",
    "k_n + 1",
    "frac(1, n^2)",
    "3 y - 5",
    "omega t",
    "a_n = 2 n",
    "sqrt(x + 1)",
    "z > 0",
];

pub fn parse(spec: &str) -> Vec<F> {
    let cs: Vec<char> = spec.chars().collect();
    let mut i = 0;
    let row = row(&cs, &mut i);
    assert_eq!(i, cs.len(), "trailing input in {spec:?} at {i}");
    row
}

fn row(cs: &[char], i: &mut usize) -> Vec<F> {
    let mut out = Vec::new();
    loop {
        while cs.get(*i) == Some(&' ') {
            *i += 1;
        }
        match cs.get(*i) {
            None | Some(',') => return out,
            Some(')') if cs[*i - 1] != ' ' => return out,
            _ => {}
        }
        let a = atom(cs, i);
        out.extend(scripts(a, cs, i));
    }
}

fn arg(cs: &[char], i: &mut usize) -> Vec<F> {
    if cs.get(*i) == Some(&'(') {
        *i += 1;
        let r = row(cs, i);
        assert_eq!(cs.get(*i), Some(&')'));
        *i += 1;
        r
    } else {
        vec![atom(cs, i)]
    }
}

fn scripts(base: F, cs: &[char], i: &mut usize) -> Vec<F> {
    let (mut sub, mut sup) = (Vec::new(), Vec::new());
    loop {
        match cs.get(*i) {
            Some('_') => {
                *i += 1;
                sub = arg(cs, i);
            }
            Some('^') => {
                *i += 1;
                sup = arg(cs, i);
            }
            _ => break,
        }
    }
    if sub.is_empty() && sup.is_empty() {
        vec![base]
    } else {
        vec![F::Scripts(Box::new(base), sub, sup)]
    }
}

fn by_name(name: &str) -> char {
    let mut it = name.chars();
    if let (Some(c), None) = (it.next(), it.next()) {
        return if c == '-' { '\u{2212}' } else { c };
    }
    expr::alphabet()
        .find(|&c| expr::names(c).0 == name)
        .unwrap_or_else(|| panic!("unknown name {name:?}"))
}

fn atom(cs: &[char], i: &mut usize) -> F {
    let c = cs[*i];
    if c.is_ascii_alphabetic() {
        let st = *i;
        while cs.get(*i).is_some_and(|c| c.is_ascii_alphabetic() || *c == '.') {
            *i += 1;
        }
        let name: String = cs[st..*i].iter().collect();
        if cs.get(*i) == Some(&'(') && (name == "frac" || name == "sqrt") {
            *i += 1;
            let a = row(cs, i);
            if name == "sqrt" {
                assert_eq!(cs.get(*i), Some(&')'));
                *i += 1;
                return F::Sqrt(a);
            }
            assert_eq!(cs.get(*i), Some(&','));
            *i += 1;
            let b = row(cs, i);
            assert_eq!(cs.get(*i), Some(&')'));
            *i += 1;
            return F::Frac(a, b);
        }
        return F::S(by_name(&name));
    }
    for op in ["<=", ">=", "!=", "->"] {
        if cs[*i..].iter().take(2).collect::<String>() == op {
            *i += 2;
            return F::S(by_name(op));
        }
    }
    *i += 1;
    F::S(by_name(&c.to_string()))
}

pub fn chars(f: &[F], out: &mut Vec<char>) {
    for n in f {
        match n {
            F::S(c) => out.push(*c),
            F::Frac(a, b) => {
                chars(a, out);
                out.push('\u{2212}');
                chars(b, out);
            }
            F::Sqrt(a) => {
                out.push('\u{221A}');
                chars(a, out);
            }
            F::Scripts(b, s, t) => {
                chars(std::slice::from_ref(b), out);
                chars(s, out);
                chars(t, out);
            }
        }
    }
}

pub struct Pen<'a> {
    faces: Vec<ttf_parser::Face<'a>>,
    cfg: Config,
    cache: HashMap<char, Option<(usize, Vec<Stroke>)>>,
    pub rng: Rng,
    pub distort: bool,
}

fn shift(s: &mut [Stroke], dx: f32, dy: f32) {
    for p in s.iter_mut().flatten() {
        p[0] += dx;
        p[1] += dy;
    }
}

fn width(s: &[Stroke]) -> (f32, BBoxF) {
    let b = bbox_of(s.iter());
    (b[2] - b[0], b)
}

type BBoxF = [f32; 4];

impl<'a> Pen<'a> {
    pub fn new(fonts: &[&'a [u8]], seed: u64, distort: bool) -> Pen<'a> {
        Pen {
            faces: fonts
                .iter()
                .map(|f| ttf_parser::Face::parse(f, 0).expect("font parses"))
                .collect(),
            cfg: Config::default(),
            cache: HashMap::new(),
            rng: Rng::new(seed),
            distort,
        }
    }

    fn glyph(&mut self, c: char, size: f32) -> Vec<Stroke> {
        if c == '\u{2212}' {
            return vec![line([0.0, -0.3 * size], [0.6 * size, -0.3 * size], 8)];
        }
        if c == '=' {
            return vec![
                line([0.0, -0.4 * size], [0.6 * size, -0.4 * size], 8),
                line([0.0, -0.17 * size], [0.6 * size, -0.17 * size], 8),
            ];
        }
        if c == '.' {
            return vec![line([0.0, -0.03 * size], [0.06 * size, 0.0], 3)];
        }
        let faces = &self.faces;
        let cfg = &self.cfg;
        let found = self
            .cache
            .entry(c)
            .or_insert_with(|| {
                faces
                    .iter()
                    .enumerate()
                    .find_map(|(k, f)| sim::glyph_strokes(f, c, cfg).map(|s| (k, s)))
            })
            .clone();
        let Some((fi, raw)) = found else {
            panic!("no glyph for {c:?}");
        };
        let raw = chain(raw);
        let face = &self.faces[fi];
        let gid = face.glyph_index(c).expect("glyph");
        let gb = face.glyph_bounding_box(gid).expect("bbox");
        let k = size / face.units_per_em() as f32;
        let target = [
            gb.x_min as f32 * k,
            -(gb.y_max as f32) * k,
            gb.x_max as f32 * k,
            -(gb.y_min as f32) * k,
        ];
        let q = if self.distort {
            let d = Distortion {
                rot_deg: 4.0,
                scale: 0.12,
                shear: 0.15,
                ..Distortion::default()
            };
            let mut q = sim::distort(&raw, &mut self.rng, &d);
            q.sort_by(|a, b| bbox_of([a])[0].total_cmp(&bbox_of([b])[0]));
            q
        } else {
            raw
        };
        let sb = bbox_of(q.iter());
        let (sw, sh) = ((sb[2] - sb[0]).max(1e-3), (sb[3] - sb[1]).max(1e-3));
        let (tw, th) = (target[2] - target[0], target[3] - target[1]);
        let (kx, ky) = if self.distort {
            let u = (tw / sw).max(th / sh).min(if tw < 0.15 * th { th / sh } else { f32::MAX });
            (u.min(th / sh * 1.3), th / sh)
        } else {
            (tw / sw, th / sh)
        };
        let (cx, cy) = ((target[0] + target[2]) / 2.0, (target[1] + target[3]) / 2.0);
        q.into_iter()
            .map(|s| {
                s.into_iter()
                    .map(|p| {
                        [
                            cx + (p[0] - (sb[0] + sb[2]) / 2.0) * kx,
                            cy + (p[1] - (sb[1] + sb[3]) / 2.0) * ky,
                        ]
                    })
                    .collect()
            })
            .collect()
    }

    pub fn render(&mut self, f: &[F], size: f32) -> Vec<Stroke> {
        let mut out: Vec<Stroke> = Vec::new();
        let mut x = 0.0;
        for n in f {
            let mut s = self.node(n, size);
            if s.is_empty() {
                continue;
            }
            let (_, b) = width(&s);
            shift(&mut s, x - b[0], 0.0);
            x += b[2] - b[0] + 0.22 * size;
            out.extend(s);
        }
        out
    }

    fn node(&mut self, n: &F, size: f32) -> Vec<Stroke> {
        match n {
            F::S(c) => self.glyph(*c, size),
            F::Frac(a, b) => {
                let k = 0.85;
                let (mut a, mut b) = (self.render(a, size * k), self.render(b, size * k));
                let (wa, ba) = width(&a);
                let (wb, bb) = width(&b);
                let w = wa.max(wb) + 0.3 * size;
                let axis = -0.3 * size;
                shift(&mut a, (w - wa) / 2.0 - ba[0], axis - 0.15 * size - ba[3]);
                shift(&mut b, (w - wb) / 2.0 - bb[0], axis + 0.15 * size - bb[1]);
                let mut out = a;
                out.push(line([0.0, axis], [w, axis], 12));
                out.extend(b);
                out
            }
            F::Sqrt(a) => {
                let mut a = self.render(a, size);
                let (wa, ba) = width(&a);
                shift(&mut a, 0.75 * size - ba[0], 0.0);
                let top = ba[1].min(-0.7 * size) - 0.12 * size;
                let bot = ba[3].max(0.0) + 0.05 * size;
                let tip = [0.4 * size, bot];
                let mut sign = vec![[0.0, -0.35 * size], [0.15 * size, -0.42 * size]];
                sign.extend(line([0.15 * size, -0.42 * size], tip, 6).into_iter().skip(1));
                sign.extend(line(tip, [0.65 * size, top], 10).into_iter().skip(1));
                sign.extend(line([0.65 * size, top], [0.85 * size + wa, top], 14).into_iter().skip(1));
                let mut out = vec![sign];
                out.extend(a);
                out
            }
            F::Scripts(base, sub, sup) => {
                let big = matches!(**base, F::S('\u{2211}' | '\u{220F}'));
                let mut b = self.node(base, if big { size * 1.5 } else { size });
                let (wb, bb) = width(&b);
                shift(&mut b, -bb[0], 0.0);
                let mut out = b;
                let k = 0.62;
                let (mut s, mut t) = (self.render(sub, size * k), self.render(sup, size * k));
                if big {
                    if !s.is_empty() {
                        let (ws, bs) = width(&s);
                        shift(&mut s, (wb - ws) / 2.0 - bs[0], bb[3] + 0.15 * size - bs[1]);
                    }
                    if !t.is_empty() {
                        let (wt, bt) = width(&t);
                        shift(&mut t, (wb - wt) / 2.0 - bt[0], bb[1] - 0.15 * size - bt[3]);
                    }
                    out.extend(s);
                    out.extend(t);
                } else {
                    if !s.is_empty() {
                        let (_, bs) = width(&s);
                        let top = bb[1] + 0.55 * (bb[3] - bb[1]);
                        shift(&mut s, wb + 0.08 * size - bs[0], top - bs[1]);
                    }
                    if !t.is_empty() {
                        let (_, bt) = width(&t);
                        let bottom = bb[1] + 0.4 * (bb[3] - bb[1]);
                        shift(&mut t, wb + 0.08 * size - bt[0], bottom - bt[3]);
                    }
                    out.extend(s);
                    out.extend(t);
                }
                out
            }
        }
    }

    pub fn input(&mut self, spec: &str, size: f32) -> Input {
        Input {
            strokes: self.render(&parse(spec), size),
            texts: Vec::new(),
        }
    }
}

pub fn line(a: [f32; 2], b: [f32; 2], n: usize) -> Stroke {
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]
        })
        .collect()
}

pub fn symbol_hits(spec: &str, got: &expr::Formula) -> (usize, usize) {
    let mut want = Vec::new();
    chars(&parse(spec), &mut want);
    let mut have: Vec<char> = got
        .symbols
        .iter()
        .filter_map(|s| s.label())
        .collect();
    let n = want.len();
    let mut hit = 0;
    for c in want {
        if let Some(k) = have.iter().position(|&h| h == c) {
            have.swap_remove(k);
            hit += 1;
        }
    }
    (hit, n)
}

fn chain(mut rest: Vec<Stroke>) -> Vec<Stroke> {
    let b = bbox_of(rest.iter());
    let tol = 0.12 * (b[2] - b[0]).max(b[3] - b[1]);
    let d = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let mut out: Vec<Stroke> = Vec::new();
    while !rest.is_empty() {
        let mut cur = rest.remove(0);
        while let (Some(&head), Some(&end)) = (cur.first(), cur.last()) {
            let best = rest
                .iter()
                .enumerate()
                .flat_map(|(k, s)| {
                    let (f, l) = (s[0], s[s.len() - 1]);
                    [(d(end, f), k, 0), (d(end, l), k, 1), (d(head, l), k, 2), (d(head, f), k, 3)]
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            match best {
                Some((dist, k, how)) if dist < tol => {
                    let mut s = rest.remove(k);
                    match how {
                        0 => cur.extend(s),
                        1 => {
                            s.reverse();
                            cur.extend(s);
                        }
                        2 => {
                            s.extend(cur);
                            cur = s;
                        }
                        _ => {
                            s.reverse();
                            s.extend(cur);
                            cur = s;
                        }
                    }
                }
                _ => break,
            }
        }
        out.push(cur);
    }
    out
}
