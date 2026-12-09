use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MathCompletion {
    pub label: String,
    pub glyph: Option<char>,
    pub snippet: Option<String>,
}

const TYPST_FUNCS: &[(&str, &str)] = &[
    ("frac", "frac($1, $2)$0"),
    ("sqrt", "sqrt($1)$0"),
    ("root", "root($1, $2)$0"),
    ("binom", "binom($1, $2)$0"),
    ("vec", "vec($1)$0"),
    ("mat", "mat($1)$0"),
    ("cases", "cases($1)$0"),
    ("lr", "lr($1)$0"),
    ("mid", "mid($1)$0"),
    ("abs", "abs($1)$0"),
    ("norm", "norm($1)$0"),
    ("floor", "floor($1)$0"),
    ("ceil", "ceil($1)$0"),
    ("round", "round($1)$0"),
    ("attach", "attach($1, t: $2, b: $3)$0"),
    ("limits", "limits($1)$0"),
    ("scripts", "scripts($1)$0"),
    ("op", "op(\"$1\")$0"),
    ("cancel", "cancel($1)$0"),
    ("overline", "overline($1)$0"),
    ("underline", "underline($1)$0"),
    ("overbrace", "overbrace($1, $2)$0"),
    ("underbrace", "underbrace($1, $2)$0"),
    ("overbracket", "overbracket($1, $2)$0"),
    ("underbracket", "underbracket($1, $2)$0"),
    ("hat", "hat($1)$0"),
    ("tilde", "tilde($1)$0"),
    ("macron", "macron($1)$0"),
    ("breve", "breve($1)$0"),
    ("acute", "acute($1)$0"),
    ("grave", "grave($1)$0"),
    ("accent", "accent($1, $2)$0"),
    ("bold", "bold($1)$0"),
    ("italic", "italic($1)$0"),
    ("upright", "upright($1)$0"),
    ("serif", "serif($1)$0"),
    ("sans", "sans($1)$0"),
    ("mono", "mono($1)$0"),
    ("cal", "cal($1)$0"),
    ("frak", "frak($1)$0"),
    ("bb", "bb($1)$0"),
    ("display", "display($1)$0"),
    ("inline", "inline($1)$0"),
    ("stretch", "stretch($1)$0"),
    ("class", "class(\"$1\", $2)$0"),
    ("primes", "primes($1)$0"),
];

const LATEX_SNIPPETS: &[(&str, &str)] = &[
    ("frac", "\\frac{$1}{$2}$0"),
    ("dfrac", "\\dfrac{$1}{$2}$0"),
    ("tfrac", "\\tfrac{$1}{$2}$0"),
    ("binom", "\\binom{$1}{$2}$0"),
    ("sqrt", "\\sqrt{$1}$0"),
    ("sqrt[n]", "\\sqrt[$1]{$2}$0"),
    ("sum", "\\sum_{$1}^{$2}$0"),
    ("prod", "\\prod_{$1}^{$2}$0"),
    ("int", "\\int_{$1}^{$2}$0"),
    ("oint", "\\oint_{$1}$0"),
    ("lim", "\\lim_{$1 \\to $2}$0"),
    ("bigcup", "\\bigcup_{$1}^{$2}$0"),
    ("bigcap", "\\bigcap_{$1}^{$2}$0"),
    ("left(", "\\left( $1 \\right)$0"),
    ("left[", "\\left[ $1 \\right]$0"),
    ("left\\{", "\\left\\{ $1 \\right\\}$0"),
    ("left|", "\\left| $1 \\right|$0"),
    ("langle", "\\langle $1 \\rangle$0"),
    ("text", "\\text{$1}$0"),
    ("mathrm", "\\mathrm{$1}$0"),
    ("mathbf", "\\mathbf{$1}$0"),
    ("mathit", "\\mathit{$1}$0"),
    ("mathbb", "\\mathbb{$1}$0"),
    ("mathcal", "\\mathcal{$1}$0"),
    ("mathfrak", "\\mathfrak{$1}$0"),
    ("mathsf", "\\mathsf{$1}$0"),
    ("mathtt", "\\mathtt{$1}$0"),
    ("boldsymbol", "\\boldsymbol{$1}$0"),
    ("operatorname", "\\operatorname{$1}$0"),
    ("hat", "\\hat{$1}$0"),
    ("widehat", "\\widehat{$1}$0"),
    ("tilde", "\\tilde{$1}$0"),
    ("widetilde", "\\widetilde{$1}$0"),
    ("bar", "\\bar{$1}$0"),
    ("overline", "\\overline{$1}$0"),
    ("underline", "\\underline{$1}$0"),
    ("vec", "\\vec{$1}$0"),
    ("dot", "\\dot{$1}$0"),
    ("ddot", "\\ddot{$1}$0"),
    ("overbrace", "\\overbrace{$1}^{$2}$0"),
    ("underbrace", "\\underbrace{$1}_{$2}$0"),
    ("overset", "\\overset{$1}{$2}$0"),
    ("underset", "\\underset{$1}{$2}$0"),
    ("stackrel", "\\stackrel{$1}{$2}$0"),
    ("cancel", "\\cancel{$1}$0"),
    ("boxed", "\\boxed{$1}$0"),
    ("xrightarrow", "\\xrightarrow{$1}$0"),
    ("xleftarrow", "\\xleftarrow{$1}$0"),
    ("begin{matrix}", "\\begin{matrix}\n$1\n\\end{matrix}$0"),
    ("begin{pmatrix}", "\\begin{pmatrix}\n$1\n\\end{pmatrix}$0"),
    ("begin{bmatrix}", "\\begin{bmatrix}\n$1\n\\end{bmatrix}$0"),
    ("begin{vmatrix}", "\\begin{vmatrix}\n$1\n\\end{vmatrix}$0"),
    ("begin{Vmatrix}", "\\begin{Vmatrix}\n$1\n\\end{Vmatrix}$0"),
    ("begin{cases}", "\\begin{cases}\n$1 & $2\n\\end{cases}$0"),
    ("begin{aligned}", "\\begin{aligned}\n$1 &= $2\n\\end{aligned}$0"),
    ("begin{array}", "\\begin{array}{$1}\n$2\n\\end{array}$0"),
    ("begin{split}", "\\begin{split}\n$1\n\\end{split}$0"),
    ("begin{gathered}", "\\begin{gathered}\n$1\n\\end{gathered}$0"),
];

fn drawable(c: Option<char>) -> Option<char> {
    static FACE: OnceLock<Option<ttf_parser::Face<'static>>> = OnceLock::new();
    let face = FACE.get_or_init(|| ttf_parser::Face::parse(crate::EMBEDDED_FONTS[0], 0).ok());
    c.filter(|&c| face.as_ref().is_some_and(|f| f.glyph_index(c).is_some()))
}

fn typst_table() -> Vec<MathCompletion> {
    let mut out: Vec<MathCompletion> = TYPST_FUNCS
        .iter()
        .map(|&(n, s)| MathCompletion {
            label: n.to_string(),
            glyph: None,
            snippet: Some(s.to_string()),
        })
        .collect();
    let mut seen: rustc_hash::FxHashSet<&str> = TYPST_FUNCS.iter().map(|f| f.0).collect();
    for s in crate::symbols() {
        if !s.deprecated && seen.insert(s.name.as_str()) {
            out.push(MathCompletion {
                label: s.name.clone(),
                glyph: drawable(s.ch),
                snippet: None,
            });
        }
    }
    out
}

fn latex_table() -> Vec<MathCompletion> {
    let mut out: Vec<MathCompletion> = LATEX_SNIPPETS
        .iter()
        .map(|&(n, s)| MathCompletion {
            label: format!("\\{n}"),
            glyph: drawable(crate::latex::latex_symbol_char(
                n.split(['{', '[', '(']).next().unwrap_or(n),
            )),
            snippet: Some(s.to_string()),
        })
        .collect();
    let mut seen: rustc_hash::FxHashSet<String> = out.iter().map(|c| c.label.clone()).collect();
    for name in crate::latex::latex_names() {
        let label = format!("\\{name}");
        if seen.insert(label.clone()) {
            out.push(MathCompletion {
                label,
                glyph: drawable(crate::latex::latex_symbol_char(name)),
                snippet: None,
            });
        }
    }
    out
}

pub fn math_completions(latex: bool) -> &'static [MathCompletion] {
    static TYPST: OnceLock<Vec<MathCompletion>> = OnceLock::new();
    static LATEX: OnceLock<Vec<MathCompletion>> = OnceLock::new();
    if latex {
        LATEX.get_or_init(latex_table)
    } else {
        TYPST.get_or_init(typst_table)
    }
}
