use std::sync::Arc;

use iron_sheets_typst::internals::{MathJob, Shared, render_batch, render_one};

pub const FORMULAS: &[&str] = &[
    "a^2 + b^2 = c^2",
    "ab + cd",
    "\\frac{a}{b} + \\frac12",
    "\\sqrt{x^2+y^2} + \\sqrt[3]{x}",
    "\\sum_{i=1}^{n} \\alpha_i x^i",
    "\\int_0^\\infty e^{-x}\\,dx = 1",
    "\\prod_{k=1}^{n} (1 + x_k)",
    "\\lim_{x \\to 0} \\frac{\\sin x}{x} = 1",
    "\\left( \\frac{a}{b} \\right)^2",
    "\\left[ 0, 1 \\right) \\cup \\left\\{ 2, 3 \\right\\}",
    "\\left\\langle u, v \\right\\rangle \\leq \\|u\\| \\|v\\|",
    "\\mathbb{R}^n \\ni \\mathbf{v}",
    "\\mathrm{d}x + \\mathrm{sin}\\, x + \\operatorname{rank} A",
    "\\text{for all } x \\in \\mathcal{X}",
    "x \\cdot y \\times z \\pm w \\neq 0",
    "A \\subseteq B \\Rightarrow C \\iff D",
    "\\begin{pmatrix} a & b \\\\ c & d \\end{pmatrix}",
    "\\begin{bmatrix} 1 & 0 \\\\ 0 & 1 \\end{bmatrix}",
    "\\begin{vmatrix} a & b \\\\ c & d \\end{vmatrix} = ad - bc",
    "f(x) = \\begin{cases} x^2 & x \\geq 0 \\\\ -x & \\text{otherwise} \\end{cases}",
    "\\begin{aligned} a &= b + c \\\\ &= d \\end{aligned}",
    "\\binom{n}{k} = \\frac{n!}{k!(n-k)!}",
    "\\hat{x} + \\vec{v} + \\bar{y} + \\tilde{z} + \\dot{q} + \\ddot{q}",
    "\\overline{AB} + \\underline{CD}",
    "\\underbrace{a + b}_{n} + \\overbrace{c + d}^{m}",
    "\\partial_t u = \\nabla^2 u",
    "f'(x) + f''(x)",
    "a/b + c|d",
    "x_{i,j}^{(k)}",
    "\\sum\\limits_{i} x_i + \\int\\nolimits_a^b f",
    "\\alpha\\beta\\gamma\\delta\\epsilon\\varepsilon\\zeta\\eta\\theta\\vartheta\\phi\\varphi\\omega\\Omega\\Gamma\\Delta",
    "\\ldots \\cdots \\vdots \\ddots",
    "a \\quad b \\qquad c \\, d \\; e \\: f \\! g",
    "\\forall x \\exists y : x < y",
    "\\hbar \\omega \\ell \\infty \\emptyset",
    "\\color{red} x + y",
    "\\begin{aligned} \\color{red} a &= \\color{blue} b \\\\ c &= \\textcolor[HTML]{00AA00}{d}^2 \\end{aligned}",
    "\\left( \\color{teal} \\frac{a}{b} \\right)_1 \\color{red} a &= b \\\\ &= c",
    "\\boxed{a = b}",
    "x \\pmod{n} + y \\bmod n",
    "\\overset{!}{=} \\underset{x}{\\min}",
    "1.5 + 2.25 \\times 10^{-3}",
    "\\frac{\\partial^2 f}{\\partial x \\partial y}",
    "\\begin{array}{cc} 1 & 2 \\\\ 3 & 4 \\end{array}",
    "\\mathfrak{g} \\mathsf{A} \\mathtt{t} \\boldsymbol{\\mu}",
    "\"quote\" \\& \\# \\% \\$ \\_ \\{ \\}",
    "\\pmatrix{a & b \\cr c & d} + \\bmatrix{1 \\cr 2} + \\matrix{x} + \\vmatrix{a} + \\Vmatrix{b} + \\Bmatrix{c}",
    "f(x) = \\cases{1 & x > 0 \\cr 0 & \\text{else}}",
    "\\begin{Bmatrix} a \\end{Bmatrix} \\begin{Vmatrix} b \\end{Vmatrix} \\begin{smallmatrix} 1 & 2 \\\\ 3 & 4 \\end{smallmatrix}",
    "\\begin{align*} a &= b \\\\ c &= d \\end{align*}",
    "\\begin{gather} a \\\\ b \\end{gather}",
    "\\begin{equation} E = mc^2 \\end{equation}",
    "\\dfrac{a}{b} + \\tfrac{1}{2} + \\cfrac{1}{1 + \\cfrac{1}{x}} + \\dbinom{n}{k} + \\tbinom{n}{k}",
    "a \\not= b, x \\not\\in A, \\not\\le, \\not\\subseteq, \\not\\equiv, \\not\\sim, \\not\\mid, \\not\\exists",
    "A \\xrightarrow{f} B \\xleftarrow[g]{h} C",
    "a \\hspace{1em} b \\hspace*{-2pt} c \\hspace{1ex} d",
    "\\sum_{\\substack{0 < i < n \\\\ j \\ne i}} a_{ij}",
    "\\left. \\frac{df}{dx} \\right|_{x=0}",
    "\\underbrace{a + b}_{\\text{sum}} \\overbrace{c}^{2}",
    "\\mathit{diff} \\mathrm{d} \\color{red}{x}",
    "a \\hphantom{\\frac{x}{y}}_i b \\vphantom{\\int}^2 c \\phantom{x} d \\mathstrut",
    "\\begin{pmatrix} a \\\\[2pt] b \\end{pmatrix} \\begin{cases} a \\\\[1ex] b \\end{cases}",
];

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

#[test]
fn every_formula_compiles() {
    let shared = Arc::new(Shared::new());
    let mut bad = Vec::new();
    for (i, f) in FORMULAS.iter().enumerate() {
        for display in [false, true] {
            if let Err(e) = render_one(&shared, &job(f, true, display), i as u64) {
                bad.push(format!(
                    "{f}  =>  {} : {e}",
                    iron_sheets_typst::latex_to_typst(f).unwrap_or_default()
                ));
            }
        }
    }
    assert!(bad.is_empty(), "failed:\n{}", bad.join("\n"));
}

#[test]
fn coloured_parts_are_drawn_in_their_colour_and_keep_the_layout() {
    let shared = Arc::new(Shared::new());
    let render = |f: &str| match render_one(&shared, &job(f, true, true), 1) {
        Ok(m) => m,
        Err(e) => panic!("{f}: {e}"),
    };
    let ink = |m: &iron_sheets_typst::MathImage, red: bool| {
        m.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] > 200 && (p[0] > 200 && p[1] < 60) == red)
            .count()
    };
    let plain = render(r"a + \sum_{i=1}^n x = b");
    assert_eq!(ink(&plain, true), 0);
    for f in [
        r"a \textcolor{red}{+ \sum_{i=1}^n x} = b",
        r"a + {\color{red} \sum_{i=1}^n x} = b",
        r"a + \color{red} \sum_{i=1}^n x \color{black} = b",
    ] {
        let m = render(f);
        assert!(ink(&m, true) > 50 && ink(&m, false) > 50, "{f}");
        assert_eq!(m.size_pt, plain.size_pt, "{f}");
    }
}

#[test]
fn black_inside_a_colour_is_the_text_colour() {
    let shared = Arc::new(Shared::new());
    let light = MathJob {
        color: [250, 250, 250, 255],
        ..job(r"\textcolor{red}{a \textcolor{black}{b}}", true, true)
    };
    let m = render_one(&shared, &light, 1).expect("renders");
    let px = m.rgba.as_chunks::<4>().0;
    let count = |f: fn(&[u8; 4]) -> bool| px.iter().filter(|p| p[3] > 200 && f(p)).count();
    assert!(
        count(|p| p[0] > 200 && p[1] > 200) > 20,
        "b in the text colour"
    );
    assert!(count(|p| p[0] > 200 && p[1] < 60) > 20, "a in red");
    assert_eq!(count(|p| p[0] < 60), 0, "nothing black");
}

#[test]
fn one_sided_phantoms_keep_one_size_and_row_gaps_apply() {
    let shared = Arc::new(Shared::new());
    let size = |f: &str| match render_one(&shared, &job(f, true, false), 1) {
        Ok(m) => m.size_pt,
        Err(e) => panic!("{f}: {e}"),
    };
    let plain = size("a b");
    let full = size("a \\phantom{\\frac{X}{Y}} b");
    let h = size("a \\hphantom{\\frac{X}{Y}} b");
    let v = size("a \\vphantom{\\frac{X}{Y}} b");
    let near = |a: f32, b: f32| (a - b).abs() < 0.6;
    assert!(
        full[0] > plain[0] + 3.0 && full[1] > plain[1] + 3.0,
        "{full:?} {plain:?}"
    );
    assert!(
        near(h[0], full[0]) && near(h[1], plain[1]),
        "h {h:?} full {full:?} plain {plain:?}"
    );
    assert!(
        near(v[0], plain[0]) && near(v[1], full[1]),
        "v {v:?} full {full:?} plain {plain:?}"
    );
    let rel = size("a = b");
    let rel_v = size("a = \\vphantom{X} b");
    let rel_h = size("a = \\hphantom{X} b");
    let rel_x = size("a = X b");
    assert!(
        near(rel_v[0], rel[0]) && near(rel_h[0], rel_x[0]),
        "{rel:?} {rel_v:?} {rel_h:?} {rel_x:?}"
    );
    let tight = size("\\begin{matrix} a \\\\ b \\end{matrix}");
    let loose = size("\\begin{matrix} a \\\\[10pt] b \\end{matrix}");
    assert!(near(loose[1] - tight[1], 10.0), "{tight:?} {loose:?}");
    let display = |f: &str| match render_one(&shared, &job(f, true, true), 1) {
        Ok(m) => m.size_pt,
        Err(e) => panic!("{f}: {e}"),
    };
    let sum = display("a \\sum_{i=1}^n b");
    let hidden = display("a \\phantom{\\sum_{i=1}^n} b");
    assert!(
        near(sum[0], hidden[0]) && near(sum[1], hidden[1]),
        "{sum:?} {hidden:?}"
    );
}

#[test]
fn batch_isolates_conversion_and_compile_errors() {
    let shared = Arc::new(Shared::new());
    let jobs: Vec<(MathJob, u64)> = vec![
        (job("a + b", true, false), 1),
        (job("\\foo", true, false), 2),
        (job("\\frac{a}{b}", true, true), 3),
        (job("x^", true, false), 4),
        (job("sum_(i=1)^n i", false, false), 5),
    ];
    let r = render_batch(&shared, &jobs);
    assert!(r[0].is_ok());
    assert!(
        r[1].as_ref()
            .unwrap_err()
            .contains("unsupported LaTeX command")
    );
    assert!(r[2].is_ok());
    assert!(r[3].is_err());
    assert!(r[4].is_ok());
}

#[test]
fn latex_and_typst_modes_differ() {
    let shared = Arc::new(Shared::new());
    assert!(render_one(&shared, &job("\\alpha", false, false), 1).is_err());
    assert!(render_one(&shared, &job("\\alpha", true, false), 1).is_ok());
    assert!(render_one(&shared, &job("alpha", true, false), 1).is_ok());
}

#[test]
fn every_table_symbol_compiles() {
    let src = include_str!("../../src/latex.rs");
    let region = &src[src.find("const SYMBOLS").unwrap()..src.find("fn symbol(").unwrap()];
    let mut names: Vec<String> = region
        .lines()
        .filter_map(|l| l.trim().strip_prefix("(\""))
        .filter_map(|l| l.split('"').next())
        .filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphabetic()))
        .map(str::to_string)
        .collect();
    names.extend(
        tex2typst_rs::map::SYMBOL_MAP
            .keys()
            .filter(|n| n.chars().all(|c| c.is_ascii_alphabetic()))
            .filter(|n| iron_sheets_typst::latex_to_typst(&format!("\\{n}")).is_ok())
            .map(std::string::ToString::to_string),
    );
    names.sort();
    names.dedup();
    assert!(names.len() > 800, "{}", names.len());
    let shared = Arc::new(Shared::new());
    let jobs: Vec<(MathJob, u64)> = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            (
                job(&format!("a \\{n}_i^2 b \\frac{{\\{n}}}{{c}}"), true, false),
                i as u64,
            )
        })
        .collect();
    let mut bad = Vec::new();
    for (chunk, names) in jobs.chunks(40).zip(names.chunks(40)) {
        for (r, n) in render_batch(&shared, chunk).iter().zip(names) {
            if let Err(e) = r {
                bad.push(format!("\\{n}: {e}"));
            }
        }
    }
    assert!(bad.is_empty(), "failed:\n{}", bad.join("\n"));
}
