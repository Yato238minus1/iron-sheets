use iron_sheets_typst::math_completions;

#[test]
fn typst_table_has_symbols_with_glyphs_and_function_snippets() {
    let t = math_completions(false);
    let alpha = t.iter().find(|c| c.label == "alpha").expect("alpha");
    assert_eq!(alpha.glyph, Some('α'));
    assert!(alpha.snippet.is_none());
    assert!(t.iter().any(|c| c.label == "arrow.r" && c.glyph == Some('→')));
    let frac = t.iter().find(|c| c.label == "frac").expect("frac");
    assert_eq!(frac.snippet.as_deref(), Some("frac($1, $2)$0"));
    assert!(t.iter().all(|c| !c.label.is_empty()));
    let mut names: Vec<&str> = t.iter().map(|c| c.label.as_str()).collect();
    names.sort_unstable();
    let n = names.len();
    names.dedup();
    assert_eq!(n, names.len(), "labels are unique");
}

#[test]
fn latex_table_has_commands_with_glyphs_and_snippets() {
    let t = math_completions(true);
    let alpha = t.iter().find(|c| c.label == "\\alpha").expect("alpha");
    assert_eq!(alpha.glyph, Some('α'));
    let frac = t.iter().find(|c| c.label == "\\frac").expect("frac");
    assert_eq!(frac.snippet.as_deref(), Some("\\frac{$1}{$2}$0"));
    assert!(t.iter().any(|c| c.label == "\\begin{pmatrix}"));
    assert!(t.len() > 300, "{}", t.len());
    assert!(t.iter().all(|c| c.label.starts_with('\\')));
}

#[test]
fn glyphs_are_only_those_the_math_font_draws() {
    let face = ttf_parser::Face::parse(iron_sheets_typst::EMBEDDED_FONTS[0], 0).expect("font");
    for latex in [false, true] {
        let t = math_completions(latex);
        assert!(t.iter().filter(|c| c.glyph.is_some()).count() > 300);
        for c in t {
            if let Some(g) = c.glyph {
                assert!(face.glyph_index(g).is_some(), "{} {g}", c.label);
            }
        }
    }
}
