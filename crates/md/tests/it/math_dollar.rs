use crate::common::*;
use iron_sheets_md::*;

fn inline_math(text: &str) -> Vec<String> {
    let d = parse_checked(text);
    let mut v = Vec::new();
    for b in &d.blocks {
        if let BlockKind::Paragraph(i) = &b.kind {
            for o in &i.objects {
                if let ObjectKind::Math { source } = &o.kind {
                    v.push(source.clone());
                }
            }
        }
    }
    v
}

fn hl_math(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    highlight(text, &mut out);
    out.iter()
        .filter(|s| s.tok == Tok::Math)
        .map(|s| text[s.range.clone()].to_owned())
        .collect()
}

const CASES: &[(&str, &[&str])] = &[
    ("strict $x+y$ ok", &["x+y"]),
    ("space before closer $x + y $ ok", &["x + y"]),
    ("typst style $ x + y $ ok", &["x + y"]),
    ("space after opener $ x+y$ ok", &["x+y"]),
    ("at line start $x + y $ and end $ a^2 $", &["x + y", "a^2"]),
    ("$ x $", &["x"]),
    ("costs $5 and $10", &[]),
    ("$5 – $10 range", &[]),
    ("a $ 5 here", &[]),
    ("lone $ sign", &[]),
    ("echo $HOME and $PATH", &[]),
    ("price $ 5 and $ 10", &[]),
    ("escaped \\$x + y \\$ text", &[]),
    ("code `$x + y $` span", &[]),
    ("double ``a $x + y $`` span", &[]),
    ("two $a + b $ and $ c + d $ end", &["a + b", "c + d"]),
    ("after failure $5 and $ x + y $", &["x + y"]),
    ("$$ x + y $$ display inline", &["x + y"]),
    ("$a\\\\$ b$", &["a\\\\"]),
    ("$a\\$ b$", &["a\\$ b"]),
    ("$$ a \\$$ b $$ end", &["a \\$$ b"]),
];

#[test]
fn rule_cases_in_preview() {
    for (text, want) in CASES {
        assert_eq!(inline_math(text), *want, "{text:?}");
    }
}

#[test]
fn highlighter_agrees_with_preview() {
    for (text, want) in CASES {
        let hl: Vec<String> = hl_math(text);
        assert_eq!(hl.len(), want.len(), "{text:?}: {hl:?}");
        for (h, w) in hl.iter().zip(*want) {
            assert_eq!(h.trim_matches('$').trim(), *w, "{text:?}");
        }
    }
}

#[test]
fn soft_line_break_inside_formula() {
    let t = "first $x +\ny $ rest\n";
    assert_eq!(inline_math(t), ["x +\ny"]);
    assert!(inline_math("first $x +\n\ny $ rest\n").is_empty());
}

#[test]
fn fenced_code_keeps_dollars() {
    let d = parse_checked("```\n$x + y $ and $ z $\n```\n");
    assert_eq!(
        d.blocks[0].kind,
        BlockKind::Code {
            lang: "".into(),
            text: "$x + y $ and $ z $".into()
        }
    );
}

#[test]
fn text_without_mask_leaks() {
    for t in [
        "> $ x + y $\n",
        "- $x + y $\n",
        "| a | $ x + y $ |\n|---|---|\n| 1 | 2 |\n",
        "# H $ x + y $\n",
    ] {
        let d = parse_checked(t);
        let s = format!("{d:?}");
        assert!(!s.contains("\\u{1}"), "{t:?}: {s}");
    }
}

#[test]
fn display_block_unchanged() {
    let d = parse_checked("$$ x + y $$\n\n$$\na\n$$\n");
    assert_eq!(
        d.blocks[0].kind,
        BlockKind::Math {
            source: "x + y".into()
        }
    );
}

#[test]
fn line_mapping_is_unchanged() {
    let relaxed = "# T $ a + b $\n\n- item $x + y $\n  - nested $ q + r $ more\n\n> quote $ a - b $\n> second $c + d $\n\n```\n$ code $\n```\n\npara $ x\n= y $\nend\n\n| a | b |\n|---|---|\n| $ x + y $ | 2 |\n\n- [ ] task $ t + u $\n\nlast $v + w $\n";
    let mut strict = String::new();
    let b = relaxed.as_bytes();
    for (i, &c) in b.iter().enumerate() {
        let next_dollar = b.get(i + 1) == Some(&b'$');
        let prev_dollar = i > 0 && b[i - 1] == b'$';
        if c == b' ' && (next_dollar || prev_dollar) && !relaxed[..i].ends_with("```\n") {
            strict.push('q');
        } else {
            strict.push(c as char);
        }
    }
    let (a, s) = (parse_checked(relaxed), parse_checked(&strict));
    assert_eq!(a.line_count, s.line_count);
    let la: Vec<_> = a.blocks.iter().map(|b| b.lines.clone()).collect();
    let ls: Vec<_> = s.blocks.iter().map(|b| b.lines.clone()).collect();
    assert_eq!(la, ls);
    assert!(
        inline_math(relaxed).len() >= 7,
        "{:?}",
        inline_math(relaxed)
    );
}

#[test]
fn linear_time() {
    let text = "$ a + b $ and $c $ and 5$ 6$ $\n".repeat(20_000);
    let t = std::time::Instant::now();
    let d = parse(&text);
    let ms = t.elapsed().as_millis();
    assert!(!d.blocks.is_empty());
    assert!(ms < 1500, "{ms} ms");
}

fn blocks(text: &str) -> Vec<(std::ops::Range<u32>, String)> {
    parse_checked(text)
        .blocks
        .iter()
        .map(|b| {
            (
                b.lines.clone(),
                if let BlockKind::Math { source } = &b.kind {
                    source.clone()
                } else {
                    String::new()
                },
            )
        })
        .collect()
}

#[test]
fn display_block_with_blank_lines() {
    assert_eq!(
        blocks("$$\n\nA + B = C\n\n$$\n"),
        [(0..5, "A + B = C".to_owned())]
    );
    assert_eq!(
        blocks("text\n$$\na\n\nb\n$$\nafter\n"),
        [
            (0..1, String::new()),
            (1..6, "a\nb".to_owned()),
            (6..7, String::new())
        ]
    );
    assert_eq!(blocks("$$ x +\n\ny\n$$\n"), [(0..4, "x +\ny".to_owned())]);
    assert_eq!(blocks("  $$\n\nx\n\n  $$\n"), [(0..5, "x".to_owned())]);
}

#[test]
fn display_block_edge_cases() {
    let d = blocks("$$\n\nA\n\nB\n");
    assert_eq!(d.len(), 3, "{d:?}");
    assert!(d.iter().all(|b| b.1.is_empty()), "{d:?}");
    assert!(blocks("$$\n\nA\n\n$$ b\n").iter().all(|b| b.1.is_empty()));
    let d = parse_checked("```\n$$\n\nA\n\n$$\n```\n");
    assert!(matches!(d.blocks[0].kind, BlockKind::Code { .. }), "{d:?}");
    assert_eq!(d.blocks.len(), 1);
    assert_eq!(
        blocks("$$\r\n\r\nA\r\n\r\n$$\r\n"),
        [(0..5, "A".to_owned())]
    );
    let t = "$$\n\nx\n$$\n- [ ] t\n";
    let d = parse_checked(t);
    assert_eq!(d.blocks[1].lines, 4..5);
    let off = d.blocks[1].containers.iter().find_map(|c| {
        if let ContainerKind::ListItem { task: Some(k), .. } = &c.kind {
            Some(k.offset)
        } else {
            None
        }
    });
    assert_eq!(off, Some(t.find("[ ]").unwrap() as u32 + 1));
}

#[test]
fn display_block_highlighted() {
    let t = "$$\n\nA + B = C\n\n$$\n";
    let m = hl_math(t).concat();
    assert!(
        m.starts_with("$$") && m.contains("A + B = C") && m.trim_end().ends_with("$$"),
        "{m:?}"
    );
}
