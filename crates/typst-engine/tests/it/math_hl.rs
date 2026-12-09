use iron_sheets_typst::{TypTok as T, math_tokens};

fn toks(src: &str, latex: bool) -> Vec<(&str, T)> {
    let mut out = Vec::new();
    math_tokens(src, latex, &mut out);
    let mut pos = 0;
    for (r, _) in &out {
        assert_eq!(r.start, pos, "{src}: tokens cover the text without gaps");
        pos = r.end;
    }
    assert_eq!(pos, src.len(), "{src}");
    out.into_iter().map(|(r, t)| (&src[r], t)).collect()
}

fn has(v: &[(&str, T)], text: &str, tok: T) -> bool {
    v.iter().any(|&(s, t)| s == text && t == tok)
}

#[test]
fn typst_math_marks_functions_operators_and_symbols() {
    let v = toks("frac(a, 2)^n + alpha_i \"txt\"", false);
    assert!(has(&v, "frac", T::Function), "{v:?}");
    assert!(has(&v, "^", T::MathOp), "{v:?}");
    assert!(has(&v, "_", T::MathOp), "{v:?}");
    assert!(has(&v, "alpha", T::Interpolated), "{v:?}");
    assert!(has(&v, "\"txt\"", T::String), "{v:?}");
}

#[test]
fn latex_math_marks_commands_groups_scripts_numbers_and_comments() {
    let v = toks(r"\frac{a}{12}^{n} + x_i \\ \left( y \right) % note", true);
    assert!(has(&v, r"\frac", T::Function), "{v:?}");
    assert!(has(&v, "{", T::MathDelim), "{v:?}");
    assert!(has(&v, "}", T::MathDelim), "{v:?}");
    assert!(has(&v, "12", T::Number), "{v:?}");
    assert!(has(&v, "^", T::MathOp), "{v:?}");
    assert!(has(&v, "_", T::MathOp), "{v:?}");
    assert!(has(&v, r"\\", T::MathOp), "{v:?}");
    assert!(has(&v, r"\left", T::Function), "{v:?}");
    assert!(has(&v, "% note", T::Comment), "{v:?}");
}

#[test]
fn latex_environments_and_escapes() {
    let v = toks(r"\begin{pmatrix} a & b \end{pmatrix} \, \{", true);
    assert!(has(&v, r"\begin", T::Keyword), "{v:?}");
    assert!(has(&v, "pmatrix", T::String), "{v:?}");
    assert!(has(&v, "&", T::MathOp), "{v:?}");
    assert!(has(&v, r"\,", T::Escape), "{v:?}");
    assert!(has(&v, r"\{", T::Escape), "{v:?}");
}

#[test]
fn broken_input_never_panics() {
    for s in ["", "\\", "{", "frac(", "\"", "x^", "é\\é", "% only", "\\begin{"] {
        toks(s, true);
        toks(s, false);
    }
}

#[test]
fn tokenizing_a_formula_is_fast() {
    let f = r"\sum_{i=0}^{n} \frac{x_i^2}{\sqrt{1 + \alpha}} + \int_0^1 f(x) \, dx";
    let g = "sum_(i=0)^n x_i^2 / sqrt(1 + alpha) + integral_0^1 f(x) dif x";
    let mut out = Vec::new();
    let n = 2000;
    for (src, latex) in [(f, true), (g, false)] {
        let t = std::time::Instant::now();
        for _ in 0..n {
            math_tokens(std::hint::black_box(src), latex, &mut out);
        }
        let us = t.elapsed().as_secs_f64() * 1e6 / n as f64;
        eprintln!("math_tokens latex={latex}: {us:.2} us per {}-byte formula", src.len());
        assert!(us < 200.0, "{us} us");
    }
}
