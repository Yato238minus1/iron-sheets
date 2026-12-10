use crate::{Config, Recognizer, Stroke, handwriting_aliases};

pub type BBox = [f32; 4];

const NAMES: &[(char, &str, &str)] = &[
    ('+', "+", "+"),
    ('\u{2212}', "-", "-"),
    ('\u{D7}', "times", "\\times"),
    ('\u{22C5}', "dot.op", "\\cdot"),
    ('\u{F7}', "div", "\\div"),
    ('\u{B1}', "plus.minus", "\\pm"),
    ('=', "=", "="),
    ('\u{2260}', "!=", "\\neq"),
    ('<', "<", "<"),
    ('>', ">", ">"),
    ('\u{2264}', "<=", "\\leq"),
    ('\u{2265}', ">=", "\\geq"),
    ('\u{2248}', "approx", "\\approx"),
    ('\u{2192}', "->", "\\to"),
    ('\u{221E}', "infinity", "\\infty"),
    ('\u{2202}', "partial", "\\partial"),
    ('\u{2207}', "nabla", "\\nabla"),
    ('\u{2208}', "in", "\\in"),
    ('(', "(", "("),
    (')', ")", ")"),
    ('[', "[", "["),
    (']', "]", "]"),
    ('{', "brace.l", "\\{"),
    ('}', "brace.r", "\\}"),
    ('|', "|", "|"),
    (',', ",", ","),
    ('.', ".", "."),
    ('!', "!", "!"),
    ('/', "slash", "/"),
    ('\u{221A}', "\u{221A}", "\\surd"),
    ('\u{2211}', "sum", "\\sum"),
    ('\u{220F}', "product", "\\prod"),
    ('\u{222B}', "integral", "\\int"),
    ('\u{3B1}', "alpha", "\\alpha"),
    ('\u{3B2}', "beta", "\\beta"),
    ('\u{3B3}', "gamma", "\\gamma"),
    ('\u{3B4}', "delta", "\\delta"),
    ('\u{3B5}', "epsilon", "\\varepsilon"),
    ('\u{3B6}', "zeta", "\\zeta"),
    ('\u{3B7}', "eta", "\\eta"),
    ('\u{3B8}', "theta", "\\theta"),
    ('\u{3BA}', "kappa", "\\kappa"),
    ('\u{3BB}', "lambda", "\\lambda"),
    ('\u{3BC}', "mu", "\\mu"),
    ('\u{3BE}', "xi", "\\xi"),
    ('\u{3C0}', "pi", "\\pi"),
    ('\u{3C1}', "rho", "\\rho"),
    ('\u{3C3}', "sigma", "\\sigma"),
    ('\u{3C4}', "tau", "\\tau"),
    ('\u{3C6}', "phi", "\\varphi"),
    ('\u{3C7}', "chi", "\\chi"),
    ('\u{3C8}', "psi", "\\psi"),
    ('\u{3C9}', "omega", "\\omega"),
    ('\u{393}', "Gamma", "\\Gamma"),
    ('\u{394}', "Delta", "\\Delta"),
    ('\u{398}', "Theta", "\\Theta"),
    ('\u{39B}', "Lambda", "\\Lambda"),
    ('\u{3A6}', "Phi", "\\Phi"),
    ('\u{3A8}', "Psi", "\\Psi"),
    ('\u{3A9}', "Omega", "\\Omega"),
];

const MINUS: char = '\u{2212}';
const DOT: char = '\u{22C5}';
const SQRT: char = '\u{221A}';
const NO_TEMPLATE: &[char] = &[',', '.', '\u{22C5}', '\u{2212}', '='];

pub fn alphabet() -> impl Iterator<Item = char> {
    ('0'..='9')
        .chain('a'..='z')
        .chain('A'..='Z')
        .chain(NAMES.iter().map(|n| n.0))
}

pub fn names(c: char) -> (String, String) {
    match NAMES.iter().find(|n| n.0 == c) {
        Some(&(_, t, l)) => (t.into(), l.into()),
        None if c.is_ascii_punctuation() => {
            let latex = match c {
                '\\' => "\\textbackslash{}".into(),
                '^' => "\\wedge".into(),
                '~' => "\\sim".into(),
                '#' | '$' | '%' | '&' | '_' | '{' | '}' => format!("\\{c}"),
                _ => c.to_string(),
            };
            (format!("\\{c}"), latex)
        }
        None => (c.to_string(), c.to_string()),
    }
}

const OPERATORS: &[&str] = &[
    "sin", "cos", "tan", "cot", "sec", "csc", "arcsin", "arccos", "arctan", "sinh", "cosh", "tanh",
    "log", "ln", "lg", "exp", "lim", "max", "min", "sup", "inf", "det", "dim", "ker", "deg", "gcd",
    "arg", "mod",
];

fn typst_text(t: &str) -> String {
    if OPERATORS.contains(&t) {
        return t.into();
    }
    format!("\"{}\"", t.replace('\\', "\\\\").replace('"', "\\\""))
}

fn latex_text(t: &str) -> String {
    if OPERATORS.contains(&t) {
        return if t == "mod" { "\\bmod".into() } else { format!("\\{t}") };
    }
    let mut out = String::from("\\text{");
    for c in t.chars() {
        match c {
            '\\' => out.push_str("\\textbackslash{}"),
            '^' => out.push_str("\\textasciicircum{}"),
            '~' => out.push_str("\\textasciitilde{}"),
            '#' | '$' | '%' | '&' | '_' | '{' | '}' => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out.push('}');
    out
}

fn italic(c: char) -> Option<char> {
    match c {
        'h' => Some('\u{210E}'),
        'a'..='z' => char::from_u32(0x1D44E + (c as u32 - 'a' as u32)),
        'A'..='Z' => char::from_u32(0x1D434 + (c as u32 - 'A' as u32)),
        _ => None,
    }
}

pub fn place(x: f64, y: f64, w: f64, h: f64, angle: f64, points: &[[f64; 2]]) -> Stroke {
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let (s, c) = if angle.is_finite() {
        angle.sin_cos()
    } else {
        (0.0, 1.0)
    };
    points
        .iter()
        .map(|p| {
            let (dx, dy) = (x + p[0] - cx, y + p[1] - cy);
            [(cx + dx * c - dy * s) as f32, (cy + dx * s + dy * c) as f32]
        })
        .filter(|p| p[0].is_finite() && p[1].is_finite())
        .collect()
}

#[derive(Debug, Clone, Default)]
pub struct Input {
    pub strokes: Vec<Stroke>,
    pub texts: Vec<(String, BBox)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Symbol {
    pub bbox: BBox,
    pub strokes: Vec<usize>,
    pub alts: Vec<(char, f32)>,
    pub pick: usize,
    pub text: Option<String>,
}

impl Symbol {
    pub fn new(bbox: BBox, alts: Vec<(char, f32)>) -> Symbol {
        Symbol {
            bbox,
            strokes: Vec::new(),
            alts,
            pick: 0,
            text: None,
        }
    }

    pub fn label(&self) -> Option<char> {
        if self.text.is_some() {
            return None;
        }
        self.alts.get(self.pick).map(|a| a.0)
    }

    fn score(&self) -> f32 {
        self.alts.get(self.pick).map_or(1.0, |a| a.1)
    }

    fn w(&self) -> f32 {
        self.bbox[2] - self.bbox[0]
    }

    fn h(&self) -> f32 {
        self.bbox[3] - self.bbox[1]
    }

    fn cx(&self) -> f32 {
        (self.bbox[0] + self.bbox[2]) / 2.0
    }

    fn cy(&self) -> f32 {
        (self.bbox[1] + self.bbox[3]) / 2.0
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Sym(usize),
    Frac(Vec<Node>, Vec<Node>),
    Sqrt(Vec<Node>),
    Scripts {
        base: Box<Node>,
        sub: Vec<Node>,
        sup: Vec<Node>,
    },
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Formula {
    pub symbols: Vec<Symbol>,
    pub tree: Vec<Node>,
}

impl Formula {
    pub fn new(symbols: Vec<Symbol>) -> Formula {
        let tree = layout(&symbols);
        Formula { symbols, tree }
    }

    pub fn is_empty(&self) -> bool {
        self.tree.is_empty()
    }

    pub fn choose(&mut self, sym: usize, alt: usize) {
        if let Some(s) = self.symbols.get_mut(sym)
            && alt < s.alts.len()
        {
            s.pick = alt;
            self.tree = layout(&self.symbols);
        }
    }

    pub fn typst(&self) -> String {
        emit_row(&self.symbols, &self.tree, false, false)
    }

    pub fn latex(&self) -> String {
        emit_row(&self.symbols, &self.tree, true, false)
    }

    pub fn order(&self) -> Vec<usize> {
        fn walk(nodes: &[Node], out: &mut Vec<usize>) {
            for n in nodes {
                match n {
                    Node::Sym(i) => out.push(*i),
                    Node::Frac(a, b) => {
                        walk(a, out);
                        walk(b, out);
                    }
                    Node::Sqrt(b) => walk(b, out),
                    Node::Scripts { base, sub, sup } => {
                        walk(std::slice::from_ref(base), out);
                        walk(sub, out);
                        walk(sup, out);
                    }
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.tree, &mut out);
        out
    }
}

pub struct Engine {
    rec: Recognizer,
}

impl Engine {
    pub fn config() -> Config {
        Config {
            min_score: 0.0,
            rots: vec![0.0],
            ..Config::default()
        }
    }

    pub fn build(fonts: &[&[u8]]) -> Engine {
        Self::build_with(fonts, Self::config())
    }

    pub fn build_with(fonts: &[&[u8]], cfg: Config) -> Engine {
        let mut pairs = Vec::new();
        for c in alphabet().filter(|c| !NO_TEMPLATE.contains(c)) {
            pairs.push((c as u32, c));
            pairs.extend(italic(c).map(|a| (c as u32, a)));
            pairs.extend(handwriting_aliases(c).map(|a| (c as u32, a)));
        }
        Engine {
            rec: Recognizer::build_with(fonts, pairs, cfg),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.rec.is_empty()
    }

    pub fn recognize(&self, input: &Input) -> Formula {
        let strokes: Vec<(usize, &Stroke)> = input
            .strokes
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.is_empty())
            .collect();
        let boxes: Vec<BBox> = strokes.iter().map(|(_, s)| bbox_of([*s])).collect();
        let scale = median(boxes.iter().map(|b| (b[2] - b[0]).max(b[3] - b[1]))).max(1e-3);
        let cands: Vec<std::ops::Range<usize>> = (1..=boxes.len())
            .flat_map(|end| (end.saturating_sub(MAX_GROUP)..end).map(move |st| st..end))
            .filter(|r| joinable(&boxes[r.clone()], scale))
            .collect();
        let classes = par_map(&cands, |r| {
            let ss: Vec<&Stroke> = strokes[r.clone()].iter().map(|s| s.1).collect();
            self.classify(&ss, scale)
        });
        let mut table: std::collections::HashMap<(usize, usize), Vec<(char, f32)>> = cands
            .iter()
            .map(|r| (r.start, r.end))
            .zip(classes)
            .collect();
        let groups = segment(&boxes, scale, |r| {
            table.remove(&(r.start, r.end)).unwrap_or_default()
        });
        let mut symbols: Vec<Symbol> = groups
            .into_iter()
            .map(|(r, alts)| Symbol {
                bbox: bbox_of(strokes[r.clone()].iter().map(|s| s.1)),
                strokes: strokes[r].iter().map(|s| s.0).collect(),
                alts,
                pick: 0,
                text: None,
            })
            .collect();
        self.merge_dots(&mut symbols, &input.strokes, scale);
        merge_bars(&mut symbols);
        for (t, b) in &input.texts {
            let t = t.trim();
            if t.is_empty() {
                continue;
            }
            let mut cs = t.chars();
            let mut s = Symbol::new(*b, Vec::new());
            match (cs.next(), cs.next()) {
                (Some(c), None) => s.alts.push((c, 1.0)),
                _ => s.text = Some(t.to_string()),
            }
            symbols.push(s);
        }
        place_dots(&mut symbols);
        let tree = layout(&symbols);
        rerank(&mut symbols, &tree);
        Formula::new(symbols)
    }

    fn classify(&self, strokes: &[&Stroke], scale: f32) -> Vec<(char, f32)> {
        let b = bbox_of(strokes.iter().copied());
        let (w, h) = (b[2] - b[0], b[3] - b[1]);
        if strokes.len() == 1 && w.max(h) < 0.2 * scale {
            return vec![('.', 0.7), (DOT, 0.65), (',', 0.3)];
        }
        let hl: Vec<bool> = strokes.iter().map(|s| is_hline(s, scale)).collect();
        if hl.iter().all(|&x| x) {
            match strokes.len() {
                1 => return vec![(MINUS, 0.9)],
                2 => {
                    let (p, q) = (bbox_of([strokes[0]]), bbox_of([strokes[1]]));
                    let ov = p[2].min(q[2]) - p[0].max(q[0]);
                    let gap = (p[1] + p[3] - q[1] - q[3]).abs() / 2.0;
                    if ov > 0.5 * (p[2] - p[0]).min(q[2] - q[0])
                        && gap < 0.6 * (p[2] - p[0]).max(q[2] - q[0])
                    {
                        return vec![('=', 0.92)];
                    }
                    return vec![('=', 0.2)];
                }
                _ => {}
            }
        }
        let owned: Vec<Stroke> = strokes.iter().map(|s| (*s).clone()).collect();
        let mut alts = self.top(&owned);
        if strokes.len() == 1 && w > 1.4 * h {
            let s = strokes[0];
            let lim = b[0] + 0.8 * h;
            let head: Stroke = s.iter().copied().filter(|p| p[0] <= lim).collect();
            if head.len() > 2
                && let Some(&(_, sc)) = self.top(&[head]).iter().take(3).find(|a| a.0 == SQRT)
                && alts.first().is_none_or(|a| a.1 < sc + 0.05)
            {
                alts.retain(|a| a.0 != SQRT);
                alts.insert(0, (SQRT, sc.max(0.6)));
            }
        }
        if alts.is_empty() {
            alts.push(('?', 0.01));
        }
        alts
    }

    fn top(&self, strokes: &[Stroke]) -> Vec<(char, f32)> {
        let mut v: Vec<(char, f32)> = self
            .rec
            .recognize(strokes, 8)
            .into_iter()
            .filter_map(|m| char::from_u32(m.id).map(|c| (c, m.score * prior(c))))
            .collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1));
        v.truncate(5);
        v
    }

    fn merge_dots(&self, symbols: &mut Vec<Symbol>, strokes: &[Stroke], scale: f32) {
        let mut i = 0;
        while i < symbols.len() {
            let d = &symbols[i];
            if d.strokes.len() != 1 || d.label() != Some('.') {
                i += 1;
                continue;
            }
            let reach = |s: &Symbol| 0.8 * s.h().max(0.5 * scale);
            let host = symbols.iter().enumerate().position(|(j, s)| {
                j != i
                    && s.label() != Some('.')
                    && s.w() < 1.1 * s.h()
                    && (d.cx() - s.cx()).abs() < 0.3 * scale
                    && ((d.cy() < s.bbox[1] && s.bbox[1] - d.bbox[3] < reach(s))
                        || (d.cy() > s.bbox[3]
                            && d.bbox[1] - s.bbox[3] < reach(s)
                            && s.w() < 0.4 * s.h()))
            });
            let Some(j) = host else {
                i += 1;
                continue;
            };
            let mut ids = symbols[j].strokes.clone();
            ids.extend_from_slice(&symbols[i].strokes);
            ids.sort_unstable();
            let ss: Vec<&Stroke> = ids.iter().filter_map(|&k| strokes.get(k)).collect();
            let alts = self.classify(&ss, scale);
            if let Some(pick) = alts
                .iter()
                .take(3)
                .position(|a| matches!(a.0, 'i' | 'j' | '!'))
            {
                let b = bbox_of(ss.iter().copied());
                symbols[j] = Symbol {
                    bbox: b,
                    strokes: ids,
                    alts,
                    pick,
                    text: None,
                };
                symbols.remove(i);
                i = 0;
            } else {
                i += 1;
            }
        }
    }
}

fn prior(c: char) -> f32 {
    match c {
        'a'..='z' | '0'..='9' | '+' | '=' | '(' | ')' => 1.0,
        'A'..='Z' | '<' | '>' | '[' | ']' | '\u{221A}' | '\u{2211}' | '\u{222B}' => 0.92,
        '\u{3B1}' | '\u{3B2}' | '\u{3B8}' | '\u{3BB}' | '\u{3C0}' | '\u{3C3}' => 0.85,
        _ => 0.78,
    }
}

const MAX_GROUP: usize = 4;

fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let k = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(8)
        .min(items.len());
    if k <= 1 {
        return items.iter().map(f).collect();
    }
    let f = &f;
    let parts: Vec<Vec<(usize, R)>> = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..k)
            .map(|t| {
                sc.spawn(move || {
                    items
                        .iter()
                        .enumerate()
                        .skip(t)
                        .step_by(k)
                        .map(|(i, x)| (i, f(x)))
                        .collect()
                })
            })
            .collect();
        hs.into_iter()
            .map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    });
    let mut all: Vec<(usize, R)> = parts.into_iter().flatten().collect();
    all.sort_by_key(|p| p.0);
    all.into_iter().map(|p| p.1).collect()
}

fn median(it: impl Iterator<Item = f32>) -> f32 {
    let mut v: Vec<f32> = it.filter(|x| x.is_finite()).collect();
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f32::total_cmp);
    v[v.len() / 2]
}

pub fn bbox_of<'a>(strokes: impl IntoIterator<Item = &'a Stroke>) -> BBox {
    let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for p in strokes.into_iter().flatten() {
        b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
    }
    if b[0] > b[2] { [0.0; 4] } else { b }
}

fn union(a: BBox, b: BBox) -> BBox {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

fn gap(a: BBox, b: BBox) -> f32 {
    let dx = (a[0] - b[2]).max(b[0] - a[2]).max(0.0);
    let dy = (a[1] - b[3]).max(b[1] - a[3]).max(0.0);
    dx.max(dy)
}

fn is_hline(s: &Stroke, scale: f32) -> bool {
    let b = bbox_of([s]);
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let len: f32 = s
        .windows(2)
        .map(|p| (p[1][0] - p[0][0]).hypot(p[1][1] - p[0][1]))
        .sum();
    w > 0.3 * scale && w > 4.0 * h && len < 1.4 * w
}

pub type Alts = Vec<(char, f32)>;

pub fn segment(
    boxes: &[BBox],
    scale: f32,
    mut classify: impl FnMut(std::ops::Range<usize>) -> Alts,
) -> Vec<(std::ops::Range<usize>, Alts)> {
    let n = boxes.len();
    let mut best: Vec<(f32, usize, Alts)> = vec![(f32::INFINITY, 0, Vec::new()); n + 1];
    best[0].0 = 0.0;
    for end in 1..=n {
        for start in end.saturating_sub(MAX_GROUP)..end {
            if !best[start].0.is_finite() || !joinable(&boxes[start..end], scale) {
                continue;
            }
            let alts = classify(start..end);
            let sc = alts.first().map_or(0.01, |a| a.1).max(0.01);
            let spread = boxes[start..end]
                .windows(2)
                .map(|w| gap(w[0], w[1]) / scale)
                .sum::<f32>();
            let extra = (end - start - 1) as f32;
            let cost = best[start].0 - sc.ln() + 0.1 + 0.25 * extra * (1.0 - sc) + 0.3 * spread;
            if cost < best[end].0 {
                best[end] = (cost, start, alts);
            }
        }
    }
    let mut out = Vec::new();
    let mut end = n;
    while end > 0 {
        let start = best[end].1;
        out.push((start..end, std::mem::take(&mut best[end].2)));
        end = start;
    }
    out.reverse();
    out
}

fn joinable(boxes: &[BBox], scale: f32) -> bool {
    let mut u = boxes[0];
    let flat = |b: BBox| b[3] - b[1] < 0.25 * (b[2] - b[0]);
    for &b in &boxes[1..] {
        let bars = flat(u) && flat(b) && gap(u, b) < 0.8 * (b[2] - b[0]).max(u[2] - u[0]);
        if gap(u, b) > 0.3 * scale && !bars {
            return false;
        }
        u = union(u, b);
    }
    boxes.len() == 1 || (u[2] - u[0]).max(u[3] - u[1]) < 2.5 * scale
}

fn merge_bars(symbols: &mut Vec<Symbol>) {
    let mut i = 0;
    while i < symbols.len() {
        let bar = &symbols[i];
        let host = (bar.label() == Some(MINUS))
            .then(|| {
                symbols.iter().position(|s| {
                    let ov = s.bbox[2].min(bar.bbox[2]) - s.bbox[0].max(bar.bbox[0]);
                    matches!(s.label(), Some('<' | '>'))
                        && ov > 0.5 * s.w().min(bar.w())
                        && bar.cy() > s.bbox[3] - 0.1 * s.h()
                        && bar.bbox[1] - s.bbox[3] < 0.6 * s.h()
                })
            })
            .flatten();
        let Some(j) = host else {
            i += 1;
            continue;
        };
        let c = if symbols[j].label() == Some('<') { '\u{2264}' } else { '\u{2265}' };
        let bar = symbols.remove(i);
        let j = if j > i { j - 1 } else { j };
        let h = &mut symbols[j];
        h.bbox = union(h.bbox, bar.bbox);
        h.strokes.extend(bar.strokes);
        h.strokes.sort_unstable();
        let sc = h.score();
        h.alts.insert(0, (c, sc));
        h.pick = 0;
        i = 0;
    }
}

fn place_dots(symbols: &mut [Symbol]) {
    for i in 0..symbols.len() {
        let s = &symbols[i];
        if s.text.is_some() || !s.alts.iter().any(|a| a.0 == '.') || s.alts.len() > 3 {
            continue;
        }
        let near = symbols
            .iter()
            .enumerate()
            .filter(|(j, o)| *j != i && o.h() > 2.0 * s.h())
            .min_by(|a, b| {
                (a.1.cx() - s.cx())
                    .abs()
                    .total_cmp(&(b.1.cx() - s.cx()).abs())
            })
            .map(|(_, o)| o.bbox);
        let Some(nb) = near else { continue };
        let low = s.cy() > nb[3] - 0.25 * (nb[3] - nb[1]);
        let want = if low { '.' } else { DOT };
        if let Some(k) = symbols[i].alts.iter().position(|a| a.0 == want) {
            symbols[i].pick = k;
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Asc,
    Desc,
    Mid,
    Op,
    Tall,
}

fn shape(c: char) -> Shape {
    match c {
        '0'..='9'
        | 'A'..='Z'
        | 'b'
        | 'd'
        | 'f'
        | 'h'
        | 'k'
        | 'l'
        | 't'
        | 'i'
        | '!'
        | '\u{3B4}'
        | '\u{3B8}'
        | '\u{3BB}'
        | '\u{2202}'
        | '\u{393}'..='\u{3A9}' => Shape::Asc,
        'g' | 'p' | 'q' | 'y' | '\u{3B3}' | '\u{3B7}' | '\u{3BC}' | '\u{3C1}' | '\u{3C7}' => {
            Shape::Desc
        }
        '(' | ')' | '[' | ']' | '{' | '}' | '|' | '/' | 'j' | 'β' | 'ζ' | 'ξ' | 'φ' | 'ψ'
        | '\u{2211}' | '\u{220F}' | '\u{222B}' | '\u{221A}' => Shape::Tall,
        c if class(c) != Class::Operand => Shape::Op,
        _ => Shape::Mid,
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Class {
    Operand,
    Bin,
    Sign,
    Rel,
    Open,
    Close,
    Punct,
    BigOp,
}

fn class(c: char) -> Class {
    match c {
        '+' | '\u{D7}' | '\u{22C5}' | '\u{F7}' | '/' => Class::Bin,
        '\u{2212}' | '\u{B1}' => Class::Sign,
        '=' | '\u{2260}' | '<' | '>' | '\u{2264}' | '\u{2265}' | '\u{2248}' | '\u{2192}'
        | '\u{2208}' => Class::Rel,
        '(' | '[' | '{' => Class::Open,
        ')' | ']' | '}' => Class::Close,
        ',' | '.' | '!' => Class::Punct,
        '\u{2211}' | '\u{220F}' | '\u{222B}' => Class::BigOp,
        _ => Class::Operand,
    }
}

struct Tok {
    node: Node,
    b: BBox,
    mid: f32,
    xh: f32,
    label: Option<char>,
}

pub fn layout(symbols: &[Symbol]) -> Vec<Node> {
    let scale = median(
        symbols
            .iter()
            .filter(|s| s.label().is_none_or(|c| shape(c) != Shape::Op))
            .map(Symbol::h),
    );
    let scale = if scale > 0.0 {
        scale
    } else {
        symbols.iter().map(Symbol::h).fold(1.0, f32::max)
    };
    row(symbols, (0..symbols.len()).collect(), scale, 0)
}

pub const MAX_DEPTH: usize = 64;

fn row(syms: &[Symbol], mut ids: Vec<usize>, scale: f32, depth: usize) -> Vec<Node> {
    let mut toks: Vec<Tok> = Vec::new();
    let mut bars: Vec<usize> = ids
        .iter()
        .copied()
        .filter(|&i| syms[i].label() == Some(MINUS))
        .collect();
    bars.sort_by(|&a, &b| syms[b].w().total_cmp(&syms[a].w()));
    for bar in bars {
        if !ids.contains(&bar) {
            continue;
        }
        let s = &syms[bar];
        let (x0, x1) = (s.bbox[0] - 0.1 * s.w(), s.bbox[2] + 0.1 * s.w());
        let col = |above: bool| -> Vec<usize> {
            ids.iter()
                .copied()
                .filter(|&i| {
                    let o = &syms[i];
                    i != bar
                        && o.cx() > x0
                        && o.cx() < x1
                        && if above {
                            o.cy() < s.cy() && s.cy() - o.bbox[3] < 2.5 * scale
                        } else {
                            o.cy() > s.cy() && o.bbox[1] - s.cy() < 2.5 * scale
                        }
                })
                .collect()
        };
        let (num, den) = (col(true), col(false));
        if num.is_empty() || den.is_empty() {
            continue;
        }
        let wide = |v: &[usize]| {
            let u = v.iter().fold(syms[v[0]].bbox, |u, &i| union(u, syms[i].bbox));
            u[2] - u[0]
        };
        if wide(&num).max(wide(&den)) > 1.5 * s.w() {
            continue;
        }
        let mut b = s.bbox;
        for &i in num.iter().chain(&den) {
            b = union(b, syms[i].bbox);
        }
        ids.retain(|i| *i != bar && !num.contains(i) && !den.contains(i));
        toks.push(Tok {
            node: Node::Frac(row(syms, num, scale, depth + 1), row(syms, den, scale, depth + 1)),
            b,
            mid: s.cy(),
            xh: 0.6 * scale,
            label: None,
        });
    }
    let mut roots: Vec<usize> = ids
        .iter()
        .copied()
        .filter(|&i| syms[i].label() == Some(SQRT))
        .collect();
    roots.sort_by(|&a, &b| syms[b].w().total_cmp(&syms[a].w()));
    for r in roots {
        if !ids.contains(&r) {
            continue;
        }
        let s = &syms[r];
        let inner: Vec<usize> = ids
            .iter()
            .copied()
            .filter(|&i| {
                let o = &syms[i];
                i != r
                    && o.cx() > s.bbox[0] + (0.3 * s.w()).min(0.6 * s.h())
                    && o.cx() < s.bbox[2] + 0.1 * s.w()
                    && o.cy() > s.bbox[1]
                    && o.cy() < s.bbox[3]
            })
            .collect();
        let mut b = s.bbox;
        let mut ib = None::<BBox>;
        for &i in &inner {
            b = union(b, syms[i].bbox);
            ib = Some(ib.map_or(syms[i].bbox, |u| union(u, syms[i].bbox)));
        }
        ids.retain(|i| *i != r && !inner.contains(i));
        let mid = ib.map_or(s.cy(), |u| (u[1] + u[3]) / 2.0);
        toks.push(Tok {
            node: Node::Sqrt(row(syms, inner, scale, depth + 1)),
            b,
            mid,
            xh: 0.6 * scale,
            label: None,
        });
    }
    let ops: Vec<usize> = ids
        .iter()
        .copied()
        .filter(|&i| syms[i].label().is_some_and(|c| class(c) == Class::BigOp))
        .collect();
    for op in ops {
        if !ids.contains(&op) {
            continue;
        }
        let s = &syms[op];
        let (x0, x1) = (s.bbox[0] - 0.3 * s.w(), s.bbox[2] + 0.3 * s.w());
        let lim = |above: bool| -> Vec<usize> {
            ids.iter()
                .copied()
                .filter(|&i| {
                    let o = &syms[i];
                    i != op
                        && o.cx() > x0
                        && o.cx() < x1
                        && o.h() < 0.9 * s.h()
                        && if above {
                            o.bbox[3] < s.bbox[1] + 0.15 * s.h()
                                && s.bbox[1] - o.bbox[3] < 1.2 * scale
                        } else {
                            o.bbox[1] > s.bbox[3] - 0.15 * s.h()
                                && o.bbox[1] - s.bbox[3] < 1.2 * scale
                        }
                })
                .collect()
        };
        let (up, down) = (lim(true), lim(false));
        if up.is_empty() && down.is_empty() {
            continue;
        }
        let mut b = s.bbox;
        for &i in up.iter().chain(&down) {
            b = union(b, syms[i].bbox);
        }
        ids.retain(|i| *i != op && !up.contains(i) && !down.contains(i));
        toks.push(Tok {
            node: Node::Scripts {
                base: Box::new(Node::Sym(op)),
                sub: row(syms, down, scale, depth + 1),
                sup: row(syms, up, scale, depth + 1),
            },
            b,
            mid: s.cy(),
            xh: 0.5 * s.h(),
            label: None,
        });
    }
    for i in ids {
        let s = &syms[i];
        let h = s.h();
        let label = s.label();
        let (mid, xh) = match label.map_or(Shape::Mid, shape) {
            Shape::Asc => (s.bbox[3] - 0.3 * h, 0.6 * h),
            Shape::Desc => (s.bbox[1] + 0.3 * h, 0.6 * h),
            Shape::Mid => (s.cy(), h),
            Shape::Tall => (s.cy(), 0.5 * h),
            Shape::Op => (s.cy(), 0.5 * scale),
        };
        toks.push(Tok {
            node: Node::Sym(i),
            b: s.bbox,
            mid,
            xh: xh.max(0.35 * scale),
            label,
        });
    }
    baseline(toks, scale, depth)
}

fn baseline(mut toks: Vec<Tok>, scale: f32, depth: usize) -> Vec<Node> {
    toks.sort_by(|a, b| a.b[0].total_cmp(&b.b[0]));
    if depth > MAX_DEPTH {
        return toks.into_iter().map(|t| t.node).collect();
    }
    let mut out = Vec::new();
    let mut it = toks.into_iter().peekable();
    while let Some(base) = it.next() {
        let scriptable = base.label.is_none_or(|c| {
            matches!(class(c), Class::Operand | Class::Close | Class::BigOp)
        });
        let (mut sup, mut sub) = (Vec::new(), Vec::new());
        let mut right = base.b[2];
        while scriptable && let Some(t) = it.peek() {
            let rel = (base.mid - (t.b[1] + t.b[3]) / 2.0) / base.xh;
            let infix = t
                .label
                .is_some_and(|c| matches!(class(c), Class::Bin | Class::Rel | Class::Punct));
            let near = t.b[0] - right < 1.2 * scale && !(infix && sup.is_empty() && sub.is_empty());
            right = right.max(t.b[2]);
            if near && rel > 0.3 && t.b[3] < base.mid + 0.3 * base.xh {
                sup.extend(it.next());
            } else if near && rel < -0.3 && t.b[1] > base.mid - 0.3 * base.xh {
                sub.extend(it.next());
            } else {
                break;
            }
        }
        if sup.is_empty() && sub.is_empty() {
            out.push(base.node);
        } else {
            out.push(Node::Scripts {
                base: Box::new(base.node),
                sub: baseline(sub, scale, depth + 1),
                sup: baseline(sup, scale, depth + 1),
            });
        }
    }
    out
}

fn row_labels(nodes: &[Node], rows: &mut Vec<Vec<(Option<usize>, bool)>>) {
    let mut r = Vec::new();
    for n in nodes {
        match n {
            Node::Sym(i) => r.push((Some(*i), false)),
            Node::Frac(a, b) => {
                r.push((None, false));
                row_labels(a, rows);
                row_labels(b, rows);
            }
            Node::Sqrt(b) => {
                r.push((None, false));
                row_labels(b, rows);
            }
            Node::Scripts { base, sub, sup } => {
                match **base {
                    Node::Sym(i) => r.push((Some(i), true)),
                    ref other => {
                        r.push((None, true));
                        row_labels(std::slice::from_ref(other), rows);
                    }
                }
                row_labels(sub, rows);
                row_labels(sup, rows);
            }
        }
    }
    rows.push(r);
}

fn penalty(syms: &[Symbol], row: &[(Option<usize>, bool)]) -> f32 {
    let cls = |k: usize| {
        row[k]
            .0
            .and_then(|i| syms[i].label())
            .map_or(Class::Operand, class)
    };
    let digit = |k: usize| {
        row[k]
            .0
            .and_then(|i| syms[i].label())
            .is_some_and(|c| c.is_ascii_digit())
    };
    let n = row.len();
    let mut p = 0.0;
    let mut depth = 0i32;
    for (k, slot) in row.iter().enumerate() {
        let c = cls(k);
        let infix = matches!(c, Class::Bin | Class::Rel);
        if infix && (k == 0 || k + 1 == n) {
            p += 1.0;
        }
        if c == Class::Sign && k + 1 == n {
            p += 1.0;
        }
        if k > 0 {
            let prev = cls(k - 1);
            if prev == Class::Operand && c == Class::Operand {
                p += 0.1;
            }
            if matches!(prev, Class::Bin | Class::Rel | Class::Sign)
                && matches!(c, Class::Bin | Class::Rel)
            {
                p += 1.0;
            }
            if prev == Class::Open && matches!(c, Class::Bin | Class::Rel | Class::Close) {
                p += 1.0;
            }
            if matches!(prev, Class::Bin | Class::Rel | Class::Sign) && c == Class::Close {
                p += 1.0;
            }
        }
        if slot.1 && matches!(c, Class::Bin | Class::Rel | Class::Sign | Class::Open) {
            p += 1.0;
        }
        match c {
            Class::Open => depth += 1,
            Class::Close if depth > 0 => depth -= 1,
            Class::Close => p += 1.0,
            _ => {}
        }
        let look = slot.0.and_then(|i| syms[i].label());
        if matches!(look, Some('l' | 'I' | '|' | 'O' | 'o'))
            && ((k > 0 && digit(k - 1)) || (k + 1 < n && digit(k + 1)))
        {
            p += 0.5;
        }
    }
    p + depth as f32
}

const STRUCTURAL: &[char] = &['\u{2212}', '\u{221A}', '\u{2211}', '\u{220F}', '\u{222B}'];

pub fn rerank(symbols: &mut [Symbol], tree: &[Node]) {
    let mut rows = Vec::new();
    row_labels(tree, &mut rows);
    let total = |syms: &[Symbol], rows: &[Vec<(Option<usize>, bool)>]| {
        let fit: f32 = rows
            .iter()
            .flatten()
            .filter_map(|r| r.0)
            .map(|i| syms[i].score().max(0.01).ln())
            .sum();
        fit - rows.iter().map(|r| penalty(syms, r)).sum::<f32>()
    };
    let slots: Vec<usize> = rows.iter().flatten().filter_map(|r| r.0).collect();
    let mut cur = total(symbols, &rows);
    for _ in 0..3 {
        let mut changed = false;
        for &i in &slots {
            if symbols[i].label().is_none_or(|c| STRUCTURAL.contains(&c)) {
                continue;
            }
            let keep = symbols[i].pick;
            for a in 0..symbols[i].alts.len() {
                if a == keep || STRUCTURAL.contains(&symbols[i].alts[a].0) {
                    continue;
                }
                let prev = symbols[i].pick;
                symbols[i].pick = a;
                let t = total(symbols, &rows);
                if t > cur + 1e-4 {
                    cur = t;
                    changed = true;
                } else {
                    symbols[i].pick = prev;
                }
            }
        }
        if !changed {
            break;
        }
    }
}

fn atom(s: &str) -> bool {
    let mut cs = s.chars();
    match (cs.next(), cs.next()) {
        (Some(_), None) => true,
        (Some(_), Some(_)) => s.chars().all(|c| c.is_ascii_alphabetic() || c == '.'),
        _ => false,
    }
}

fn group(s: String, latex: bool) -> String {
    if latex {
        if s.chars().count() == 1 {
            s
        } else {
            format!("{{{s}}}")
        }
    } else if atom(&s) {
        s
    } else {
        format!("({s})")
    }
}

fn emit_node(syms: &[Symbol], n: &Node, latex: bool, args: bool) -> String {
    match n {
        Node::Sym(i) => {
            let s = &syms[*i];
            match (&s.text, s.label()) {
                (Some(t), _) if latex => latex_text(t),
                (Some(t), _) => typst_text(t),
                (None, Some(',')) if args && !latex => "comma".into(),
                (None, Some(c)) => {
                    let (t, l) = names(c);
                    if latex { l } else { t }
                }
                (None, None) => String::new(),
            }
        }
        Node::Frac(a, b) => {
            let (a, b) = (emit_row(syms, a, latex, true), emit_row(syms, b, latex, true));
            if latex {
                format!("\\frac{{{a}}}{{{b}}}")
            } else {
                format!("frac({a}, {b})")
            }
        }
        Node::Sqrt(b) if b.is_empty() => if latex { "\\surd" } else { "\u{221A}" }.into(),
        Node::Sqrt(b) => {
            let b = emit_row(syms, b, latex, true);
            if latex {
                format!("\\sqrt{{{b}}}")
            } else {
                format!("sqrt({b})")
            }
        }
        Node::Scripts { base, sub, sup } => {
            let (base, sub, sup) = match &**base {
                Node::Scripts {
                    base: inner,
                    sub: s2,
                    sup: p2,
                } if (sub.is_empty() || s2.is_empty()) && (sup.is_empty() || p2.is_empty()) => (
                    emit_node(syms, inner, latex, args),
                    if sub.is_empty() { s2 } else { sub },
                    if sup.is_empty() { p2 } else { sup },
                ),
                b @ Node::Scripts { .. } => {
                    let t = emit_node(syms, b, latex, args);
                    (if latex { format!("{{{t}}}") } else { format!("({t})") }, sub, sup)
                }
                b => (emit_node(syms, b, latex, args), sub, sup),
            };
            let mut out = base;
            if !sub.is_empty() {
                out.push('_');
                out.push_str(&group(emit_row(syms, sub, latex, args), latex));
            }
            if !sup.is_empty() {
                out.push('^');
                out.push_str(&group(emit_row(syms, sup, latex, args), latex));
            }
            out
        }
    }
}

fn emit_row(syms: &[Symbol], nodes: &[Node], latex: bool, args: bool) -> String {
    let numeric = |n: &Node| match n {
        Node::Sym(i) => syms[*i]
            .label()
            .is_some_and(|c| c.is_ascii_digit() || c == '.'),
        _ => false,
    };
    let mut out = String::new();
    let mut prev_num = false;
    for n in nodes {
        let t = emit_node(syms, n, latex, args);
        if t.is_empty() {
            continue;
        }
        let num = numeric(n);
        if !out.is_empty() && !(prev_num && num) {
            out.push(' ');
        }
        out.push_str(&t);
        prev_num = num;
    }
    out
}

#[cfg(test)]
mod tests;
