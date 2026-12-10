use super::*;

fn sym(c: char, b: BBox) -> Symbol {
    Symbol::new(b, vec![(c, 0.8)])
}

fn alts(b: BBox, a: &[(char, f32)]) -> Symbol {
    Symbol::new(b, a.to_vec())
}

fn both(syms: Vec<Symbol>) -> (String, String) {
    let f = Formula::new(syms);
    (f.typst(), f.latex())
}

#[test]
fn place_rotates_around_the_element_centre() {
    let s = place(10.0, 20.0, 10.0, 0.0, std::f64::consts::FRAC_PI_2, &[[0.0, 0.0], [10.0, 0.0]]);
    let r: Vec<[i32; 2]> = s.iter().map(|p| [p[0].round() as i32, p[1].round() as i32]).collect();
    assert_eq!(r, vec![[15, 15], [15, 25]]);
    assert!(place(0.0, 0.0, 1.0, 1.0, 0.0, &[[f64::NAN, 0.0]]).is_empty());
}

#[test]
fn segment_groups_touching_strokes_and_never_far_ones() {
    let boxes = [
        [0.0, 0.0, 10.0, 1.0],
        [0.0, 4.0, 10.0, 5.0],
        [40.0, 0.0, 50.0, 10.0],
    ];
    let segs = segment(&boxes, 10.0, |r| match (r.start, r.end) {
        (0, 2) => vec![('=', 0.9)],
        (0, 1) | (1, 2) => vec![('\u{2212}', 0.9)],
        (2, 3) => vec![('x', 0.8)],
        _ => vec![('?', 0.2)],
    });
    let got: Vec<(std::ops::Range<usize>, char)> =
        segs.into_iter().map(|(r, a)| (r, a[0].0)).collect();
    assert_eq!(got, vec![(0..2, '='), (2..3, 'x')]);

    let mut asked = Vec::new();
    segment(&[[0.0, 0.0, 10.0, 10.0], [30.0, 0.0, 40.0, 10.0]], 10.0, |r| {
        asked.push(r);
        vec![('a', 0.8)]
    });
    assert!(!asked.contains(&(0..2)), "{asked:?}");
}

#[test]
fn superscripts_subscripts_and_baseline() {
    let syms = vec![
        sym('x', [0.0, 10.0, 8.0, 20.0]),
        sym('2', [9.0, 2.0, 14.0, 9.0]),
        sym('+', [17.0, 12.0, 23.0, 18.0]),
        sym('y', [26.0, 10.0, 34.0, 25.0]),
        sym('2', [35.0, 2.0, 40.0, 9.0]),
        sym('=', [43.0, 13.0, 50.0, 17.0]),
        sym('a', [53.0, 10.0, 61.0, 20.0]),
        sym('i', [62.0, 17.0, 65.0, 24.0]),
    ];
    assert_eq!(
        both(syms),
        ("x^2 + y^2 = a_i".into(), "x^2 + y^2 = a_i".into())
    );
}

#[test]
fn sub_and_sup_on_one_base_and_nested_scripts() {
    let syms = vec![
        sym('x', [0.0, 10.0, 8.0, 20.0]),
        sym('i', [9.0, 17.0, 12.0, 24.0]),
        sym('2', [9.5, 2.0, 14.0, 9.0]),
    ];
    assert_eq!(both(syms), ("x_i^2".into(), "x_i^2".into()));
    let syms = vec![
        sym('e', [0.0, 10.0, 8.0, 20.0]),
        sym('x', [9.0, 3.0, 14.0, 8.0]),
        sym('2', [15.0, -2.0, 18.0, 2.0]),
    ];
    assert_eq!(both(syms), ("e^(x^2)".into(), "e^{x^2}".into()));
}

#[test]
fn fraction_root_and_big_operator_limits() {
    let frac = vec![
        sym('a', [5.0, 0.0, 13.0, 8.0]),
        sym('+', [15.0, 1.0, 21.0, 7.0]),
        sym('1', [23.0, -2.0, 27.0, 8.0]),
        sym('\u{2212}', [2.0, 11.0, 30.0, 12.0]),
        sym('b', [12.0, 15.0, 20.0, 27.0]),
    ];
    assert_eq!(
        both(frac),
        ("frac(a + 1, b)".into(), "\\frac{a + 1}{b}".into())
    );
    let root = vec![
        sym('\u{221A}', [0.0, 0.0, 30.0, 16.0]),
        sym('x', [10.0, 5.0, 18.0, 14.0]),
        sym('2', [20.0, 1.0, 26.0, 14.0]),
        sym('+', [33.0, 5.0, 39.0, 11.0]),
        sym('1', [42.0, 2.0, 46.0, 14.0]),
    ];
    assert_eq!(
        both(root),
        ("sqrt(x 2) + 1".into(), "\\sqrt{x 2} + 1".into())
    );
    let sum = vec![
        sym('n', [4.0, 0.0, 10.0, 6.0]),
        sym('\u{2211}', [0.0, 9.0, 14.0, 27.0]),
        sym('i', [0.0, 30.0, 3.0, 37.0]),
        sym('=', [4.0, 32.0, 9.0, 35.0]),
        sym('1', [10.0, 30.0, 13.0, 37.0]),
        sym('i', [17.0, 13.0, 20.0, 23.0]),
    ];
    assert_eq!(
        both(sum),
        ("sum_(i = 1)^n i".into(), "\\sum_{i = 1}^n i".into())
    );
}

#[test]
fn a_bar_without_both_parts_stays_a_minus() {
    let syms = vec![
        sym('a', [0.0, 10.0, 8.0, 20.0]),
        sym('\u{2212}', [11.0, 15.0, 18.0, 16.0]),
        sym('b', [21.0, 6.0, 29.0, 20.0]),
    ];
    assert_eq!(both(syms), ("a - b".into(), "a - b".into()));
}

#[test]
fn digits_join_and_names_map() {
    let syms = vec![
        sym('1', [0.0, 0.0, 4.0, 10.0]),
        sym('2', [5.0, 0.0, 10.0, 10.0]),
        sym('\u{3B1}', [12.0, 3.0, 20.0, 10.0]),
        sym('\u{2264}', [23.0, 2.0, 30.0, 9.0]),
        sym('\u{221E}', [33.0, 3.0, 43.0, 10.0]),
    ];
    assert_eq!(
        both(syms),
        ("12 alpha <= infinity".into(), "12 \\alpha \\leq \\infty".into())
    );
}

#[test]
fn script_after_closing_bracket_and_typed_text() {
    let mut t = Symbol::new([0.0, 0.0, 20.0, 10.0], Vec::new());
    t.text = Some("sin".into());
    let syms = vec![
        t,
        sym('(', [22.0, -2.0, 25.0, 13.0]),
        sym('x', [26.0, 2.0, 33.0, 10.0]),
        sym(')', [34.0, -2.0, 37.0, 13.0]),
        sym('2', [38.0, -8.0, 42.0, -1.0]),
    ];
    assert_eq!(both(syms), ("sin ( x )^2".into(), "\\sin ( x )^2".into()));
}

#[test]
fn rerank_fixes_brackets_and_operators_by_context() {
    let mut syms = vec![
        sym('(', [0.0, -2.0, 3.0, 13.0]),
        sym('a', [5.0, 2.0, 12.0, 10.0]),
        alts([14.0, 3.0, 20.0, 9.0], &[('t', 0.7), ('+', 0.65)]),
        sym('b', [22.0, -1.0, 29.0, 10.0]),
        alts([31.0, -2.0, 34.0, 13.0], &[('1', 0.75), (')', 0.7)]),
    ];
    let tree = layout(&syms);
    rerank(&mut syms, &tree);
    let f = Formula::new(syms);
    assert_eq!(f.typst(), "( a + b )");
}

#[test]
fn choose_relabels_and_relayouts() {
    let mut f = Formula::new(vec![
        sym('a', [5.0, 0.0, 13.0, 8.0]),
        alts([2.0, 11.0, 16.0, 12.0], &[('_', 0.6), ('\u{2212}', 0.5)]),
        sym('b', [5.0, 15.0, 13.0, 27.0]),
    ]);
    assert_eq!(f.order().len(), 3);
    f.choose(1, 1);
    assert_eq!(f.typst(), "frac(a, b)");
    assert_eq!(f.order(), vec![0, 2]);
    f.choose(1, 9);
    assert_eq!(f.symbols[1].pick, 1);
}

#[test]
fn empty_input_gives_an_empty_formula() {
    let f = Formula::new(Vec::new());
    assert!(f.is_empty());
    assert_eq!(f.typst(), "");
}


#[test]
fn a_bar_under_less_than_becomes_less_or_equal() {
    let mut syms = vec![
        sym('x', [-20.0, 2.0, -10.0, 10.0]),
        sym('<', [0.0, 0.0, 10.0, 10.0]),
        sym('\u{2212}', [0.0, 12.0, 10.0, 13.0]),
    ];
    merge_bars(&mut syms);
    assert_eq!(syms.len(), 2);
    assert_eq!(syms[1].label(), Some('\u{2264}'));
    assert_eq!(Formula::new(syms).latex(), "x \\leq");
}

fn text(t: &str, b: BBox) -> Symbol {
    let mut s = Symbol::new(b, Vec::new());
    s.text = Some(t.into());
    s
}

#[test]
fn typed_text_and_odd_characters_are_escaped() {
    let syms = vec![
        text("speed", [0.0, 0.0, 30.0, 10.0]),
        sym('=', [33.0, 2.0, 40.0, 8.0]),
        text("50%", [43.0, 0.0, 60.0, 10.0]),
        text("a\"b\\", [63.0, 0.0, 80.0, 10.0]),
    ];
    assert_eq!(
        both(syms),
        (
            "\"speed\" = \"50%\" \"a\\\"b\\\\\"".into(),
            "\\text{speed} = \\text{50\\%} \\text{a\"b\\textbackslash{}}".into()
        )
    );
    let mut x = 0.0;
    let mut syms = Vec::new();
    for c in ['#', '$', '_', '&', '%'] {
        syms.push(sym(c, [x, 0.0, x + 5.0, 10.0]));
        x += 8.0;
    }
    assert_eq!(
        both(syms),
        ("\\# \\$ \\_ \\& \\%".into(), "\\# \\$ \\_ \\& \\%".into())
    );
}

#[test]
fn commas_in_arguments_and_empty_roots() {
    let frac = vec![
        sym('a', [5.0, 0.0, 13.0, 8.0]),
        sym(',', [14.0, 6.0, 16.0, 9.0]),
        sym('b', [18.0, -2.0, 26.0, 8.0]),
        sym('\u{2212}', [2.0, 11.0, 30.0, 12.0]),
        sym('c', [12.0, 15.0, 20.0, 23.0]),
    ];
    assert_eq!(
        both(frac),
        ("frac(a comma b, c)".into(), "\\frac{a , b}{c}".into())
    );
    let root = vec![sym('\u{221A}', [0.0, 0.0, 20.0, 16.0]), sym('x', [30.0, 5.0, 38.0, 14.0])];
    assert_eq!(both(root), ("\u{221A} x".into(), "\\surd x".into()));
}

#[test]
fn slash_is_a_slash_in_both_and_limits_do_not_double_scripts() {
    let syms = vec![
        sym('a', [0.0, 2.0, 8.0, 10.0]),
        sym('/', [10.0, -2.0, 14.0, 12.0]),
        sym('b', [16.0, -1.0, 24.0, 10.0]),
    ];
    assert_eq!(both(syms), ("a slash b".into(), "a / b".into()));
    let base = Node::Scripts {
        base: Box::new(Node::Sym(0)),
        sub: vec![Node::Sym(1)],
        sup: vec![Node::Sym(2)],
    };
    let f = Formula {
        symbols: vec![
            sym('\u{2211}', [0.0; 4]),
            sym('i', [0.0; 4]),
            sym('n', [0.0; 4]),
            sym('2', [0.0; 4]),
            sym('k', [0.0; 4]),
        ],
        tree: vec![
            Node::Scripts {
                base: Box::new(base),
                sub: vec![],
                sup: vec![Node::Sym(3)],
            },
            Node::Scripts {
                base: Box::new(Node::Scripts {
                    base: Box::new(Node::Sym(4)),
                    sub: vec![Node::Sym(1)],
                    sup: vec![],
                }),
                sub: vec![],
                sup: vec![Node::Sym(3)],
            },
        ],
    };
    assert_eq!(f.latex(), "{\\sum_i^n}^2 k_i^2");
    assert_eq!(f.typst(), "(sum_i^n)^2 k_i^2");
}

#[test]
fn deep_nesting_is_capped() {
    let mut syms = Vec::new();
    let (mut y, mut x) = (10000.0f32, 0.0f32);
    for _ in 0..400 {
        syms.push(sym('x', [x, y - 10.0, x + 10.0, y]));
        x += 10.5;
        y -= 6.0;
    }
    let f = Formula::new(syms);
    assert_eq!(f.order().len(), 400);
    assert!(f.typst().matches('^').count() <= MAX_DEPTH + 1);
}
