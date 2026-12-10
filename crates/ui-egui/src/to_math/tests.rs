use super::*;
use iron_sheets_symrec::expr::{alphabet, names};

const DRAWING: &str = r##"{"type":"excalidraw","elements":[
 {"id":"t","type":"text","x":0,"y":0,"width":10,"height":20,"text":"a"},
 {"id":"bar","type":"freedraw","x":-5,"y":25,"width":20,"height":0,"points":[[0,0],[10,0],[20,0]]},
 {"id":"rot","type":"line","x":100,"y":0,"width":10,"height":0,"angle":1.5707963,"points":[[0,0],[10,0]]},
 {"id":"r","type":"rectangle","x":0,"y":0,"width":5,"height":5},
 {"id":"gone","type":"freedraw","isDeleted":true,"x":0,"y":0,"points":[[0,0],[1,1]]},
 {"id":"empty","type":"text","x":0,"y":0,"text":"  "}
]}"##;

#[test]
fn elements_keep_strokes_and_text_in_scene_order() {
    let el = elements(DRAWING).unwrap();
    assert_eq!(el.len(), 3);
    assert_eq!(el[0].text.as_deref(), Some("a"));
    assert_eq!(el[1].bbox, [-5.0, 25.0, 15.0, 25.0]);
    let b = el[2].bbox;
    assert!((b[0] - 105.0).abs() < 0.01 && (b[1] + 5.0).abs() < 0.01 && (b[3] - 5.0).abs() < 0.01, "{b:?}");
    assert!(elements("nope").is_err());
}

#[test]
fn rectangle_lasso_and_click_selection() {
    let el = elements(DRAWING).unwrap();
    assert_eq!(select_rect(&el, [20.0, 30.0, -10.0, -1.0]), vec![0, 1]);
    assert_eq!(select_rect(&el, [-10.0, 20.0, 0.0, 30.0]), Vec::<usize>::new());
    assert_eq!(select_rect(&el, [-10.0, 20.0, 6.0, 30.0]), vec![1]);
    let tri = [[-20.0, -10.0], [60.0, -10.0], [-20.0, 60.0]];
    assert_eq!(select_lasso(&el, &tri), vec![0, 1]);
    assert!(select_lasso(&el, &tri[..2]).is_empty());
    assert_eq!(hit(&el, [3.0, 26.0], 2.0), Some(1));
    assert_eq!(hit(&el, [5.0, 10.0], 2.0), Some(0));
    assert_eq!(hit(&el, [60.0, 60.0], 2.0), None);
    let inp = input(&el, &[1, 0, 1, 9]);
    assert_eq!((inp.strokes.len(), inp.texts.len()), (1, 1));
}

#[test]
fn heading_insertion_in_markdown_and_typst() {
    let md = "# A\n\npara\n\n## B\n\nb\n# C\nc";
    let block = display_block("x^2", false);
    assert_eq!(block, "$$\nx^2\n$$\n");
    let (at, ins, found) = insert_at_heading(md, Some("A"), false, &block);
    assert!(found);
    let mut out = md.to_string();
    out.insert_str(at, &ins);
    assert_eq!(out, "# A\n\npara\n\n## B\n\nb\n\n$$\nx^2\n$$\n\n# C\nc");
    let (at, ins, _) = insert_at_heading(md, None, false, &block);
    assert_eq!((at, ins.as_str()), (md.len(), "\n\n$$\nx^2\n$$\n"));
    let (at, _, found) = insert_at_heading(md, Some("missing"), false, &block);
    assert_eq!((at, found), (md.len(), false));
    let typ = "= A\ntext\n== Sub\nmore\n= B\n";
    let (at, ins, _) = insert_at_heading(typ, Some("a"), true, &display_block("x", true));
    let mut out = typ.to_string();
    out.insert_str(at, &ins);
    assert_eq!(out, "= A\ntext\n== Sub\nmore\n\n$ x $\n\n= B\n");
    assert_eq!(insert_at_heading("", None, false, "$$\nx\n$$\n").1, "$$\nx\n$$\n");
}

#[test]
fn minimal_edit_replaces_only_the_changed_middle() {
    assert_eq!(minimal_edit("abcdef", "abXYef"), (2..4, "XY".into()));
    assert_eq!(minimal_edit("aaa", "aaaa"), (3..3, "a".into()));
    assert_eq!(minimal_edit("héllo", "héllö"), (5..6, "ö".into()));
    assert_eq!(minimal_edit("", "x"), (0..0, "x".into()));
}

#[test]
fn defaults_and_fixture_format() {
    let mut cfg = AppConfig::default();
    assert!(default_latex(&cfg));
    cfg.math_empty_syntax = MathFallback::Typst;
    assert!(!default_latex(&cfg));
    cfg.math_syntax = MathSyntax::Latex;
    assert!(default_latex(&cfg));
    let inp = Input {
        strokes: vec![vec![[1.0, 2.0], [3.25, 4.0]]],
        texts: Vec::new(),
    };
    assert_eq!(fixture("x", &inp), "# expect: x\n1.0,2.0 3.2,4.0\n");
}

#[test]
fn symbol_names_agree_with_the_typst_and_latex_tables() {
    let table = iron_sheets_typst::symbols();
    let mut bad = Vec::new();
    for c in alphabet().filter(|&c| c != '\u{221A}') {
        let (t, l) = names(c);
        if t.len() > 1 && t.chars().all(|x| x.is_ascii_alphabetic() || x == '.') {
            let ok = table.iter().any(|s| s.name == t && s.ch == Some(c));
            if !ok {
                bad.push(format!("typst {t} for {c:?}"));
            }
            let back = iron_sheets_typst::latex_to_typst(&l);
            let alias = c == '\u{221E}' && back.as_deref() == Ok("oo");
            if l.starts_with('\\') && back.as_deref() != Ok(t.as_str()) && !alias {
                bad.push(format!("latex {l} -> {:?}, want {t}", iron_sheets_typst::latex_to_typst(&l)));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn recognising_typed_text_and_bars_gives_a_fraction() {
    let el = elements(
        r##"{"type":"excalidraw","elements":[
 {"id":"a","type":"text","x":0,"y":0,"width":10,"height":20,"text":"a"},
 {"id":"bar","type":"freedraw","x":-5,"y":25,"width":20,"height":0,"points":[[0,0],[10,0],[20,0]]},
 {"id":"b","type":"text","x":0,"y":30,"width":10,"height":20,"text":"b"}
]}"##,
    )
    .unwrap();
    let f = recognize(&input(&el, &[0, 1, 2])).unwrap();
    assert_eq!((f.typst().as_str(), f.latex().as_str()), ("frac(a, b)", "\\frac{a}{b}"));
}

#[test]
fn typst_headings_inside_raw_blocks_and_equations_do_not_end_the_section() {
    let typ = "= A\n```\n= fake\n```\n$\n= x\n$\ntail\n= B\n";
    let (at, _, found) = insert_at_heading(typ, Some("A"), true, "$ y $\n");
    assert!(found);
    assert_eq!(&typ[at..], "\n= B\n");
    let setext = "Title\n=====\n\ntext\n";
    let (at, _, found) = insert_at_heading(setext, Some("Title"), false, "$$\nx\n$$\n");
    assert_eq!((at, found), (setext.len(), false));
}

#[test]
fn all_skips_text_and_inserted_formulas_are_never_read() {
    let el = elements(
        r##"{"type":"excalidraw","elements":[
 {"id":"a","type":"text","x":0,"y":0,"width":10,"height":20,"text":"a"},
 {"id":"s","type":"freedraw","x":0,"y":30,"width":20,"height":0,"points":[[0,0],[20,0]]},
 {"id":"mathAbCd","type":"text","x":0,"y":60,"width":10,"height":20,"text":"frac(a, b)"}
]}"##,
    )
    .unwrap();
    assert_eq!(el.len(), 2);
    assert_eq!(strokes_only(&el), vec![1]);
    assert!(is_inserted("mathAbCd") && !is_inserted("math") && !is_inserted("t1"));
}
