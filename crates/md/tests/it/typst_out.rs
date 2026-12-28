use iron_sheets_md::typst_out::{Hooks, TypstOut, to_typst};

fn resolve(t: &str) -> Option<String> {
    let t = t.strip_prefix("./").unwrap_or(t);
    (!t.starts_with("missing") && !t.contains('#')).then(|| format!("sub/{t}"))
}

fn latex(s: &str) -> Result<String, String> {
    if s.contains("\\bad") {
        Err("bad".into())
    } else {
        Ok(s.replace("\\alpha", "alpha"))
    }
}

fn math_ok(eq: &str) -> bool {
    !eq.contains("bad")
}

fn run(md: &str, latex_math: bool) -> TypstOut {
    let hooks = Hooks {
        resolve: &resolve,
        latex_math,
        latex: &latex,
        math_ok: &math_ok,
    };
    to_typst(md, &hooks)
}

fn body(md: &str) -> String {
    let out = run(md, false).source;
    let pre = run("", false).source;
    out[pre.trim_end().len()..].trim().to_owned()
}

#[test]
fn heading_and_paragraph() {
    assert_eq!(
        body("# Title\n\nSome text\nmore"),
        "#heading(level: 1)[Title];\n\nSome text\nmore"
    );
}

#[test]
fn emphasis() {
    assert_eq!(body("*a* **b** ~~c~~"), "#emph[a]; #strong[b]; #strike[c];");
    assert_eq!(body("***x***"), "#strong(emph[x]);");
}

#[test]
fn inline_code_and_hard_break() {
    assert_eq!(body("a `x\"\\y` b"), "a #raw(\"x\\\"\\\\y\"); b");
    assert_eq!(body("a  \nb"), "a\\\nb");
}

#[test]
fn fenced_code() {
    assert_eq!(
        body("```rust\nfn x() {}\n\"q\"\n```"),
        "#raw(block: true, lang: \"rust\", \"fn x() {}\\n\\\"q\\\"\");"
    );
    assert_eq!(body("```\nx\n```"), "#raw(block: true, \"x\");");
}

#[test]
fn links() {
    assert_eq!(
        body("[a *b*](https://x.org/\"q)"),
        "#link(\"https://x.org/\\\"q\")[a #emph[b];];"
    );
    assert_eq!(
        body("<https://x.org>"),
        "#link(\"https://x.org\")[https:\\/\\/x.org];"
    );
}

#[test]
fn images() {
    assert_eq!(
        body("![alt](img/a%20b.png)"),
        "#image(\"sub/img/a b.png\", alt: \"alt\");"
    );
    assert_eq!(
        body("![pic](https://e.com/p.png)"),
        "#link(\"https://e.com/p.png\")[pic];"
    );
    assert_eq!(body("![pic](missing.png)"), "#md-missing[pic];");
    let part = run("![](v.svg#part)\n\n![x]() ![](#y)\n", false);
    assert!(part.source.contains("#image(\"sub/v.svg\");"));
    assert_eq!(part.missing, ["./#y"], "an empty address names no picture");
    assert_eq!(
        body("x ![i](a.png) y"),
        "x #box(image(\"sub/a.png\", alt: \"i\")); y"
    );
    let img = "image(\"sub/a.png\", width: w, height: h, fit: \"stretch\")";
    assert_eq!(
        body("![[a.png|300x200]]"),
        format!("#md-image(225pt, 150pt, (w, h) => {img});")
    );
    assert_eq!(
        body("x <img src=\"a.png\" width=\"50%\"> <img src=\"a.png\" height=\"40\">"),
        format!(
            "x #box(md-image(50%, auto, (w, h) => {img})); #box(md-image(auto, 30pt, (w, h) => {img}));"
        )
    );
}

#[test]
fn quote_and_callout() {
    assert_eq!(body("> a\n>\n> b"), "#quote(block: true)[a\n\nb];");
    assert_eq!(
        body("> [!warning]- Be *careful*\n> body"),
        "#md-callout(\"warning\", [Be careful])[body];"
    );
    assert_eq!(
        body("> [!tip]\n> body"),
        "#md-callout(\"tip\", [Tip])[body];"
    );
}

#[test]
fn lists() {
    assert_eq!(
        body("- a\n- b\n  - c\n\nafter"),
        "#list.item[a];\n#list.item[b\n#list.item[c];];\n\nafter"
    );
    assert_eq!(body("3. x\n4. y"), "#enum.item(3)[x];\n#enum.item(4)[y];");
    assert_eq!(
        body("- [ ] todo\n- [x] done"),
        "#list.item[#md-task(false); todo];\n#list.item[#md-task(true); done];"
    );
}

#[test]
fn table() {
    assert_eq!(
        body("| a | b | c |\n|:--|:-:|--|\n| 1 | *2* |\n"),
        "#table(columns: 3, align: (left, center, auto), table.header([a], [b], [c]), [1], [#emph[2];], []);"
    );
}

#[test]
fn links_to_a_heading_of_the_same_note_reach_it() {
    let t = body("[[#Two x]] [[#two *x*|b]] [[#Gone]] [c](#one)\n\n# One\n\n# Two *x*\n\n# One\n");
    assert!(t.contains("#link(<md-h-2>)["), "{t}");
    assert!(t.contains("#link(<md-h-2>)[b];"), "{t}");
    assert!(t.contains("#link(<md-h-1>)[c];"), "{t}");
    assert_eq!(t.matches("[One]<md-h-1>\n").count(), 1, "first of two: {t}");
    assert!(t.ends_with("[One];"), "{t}");
    assert_eq!(t.matches("#link").count(), 3, "{t}");
    let t = body("[[#A]] [[#B]]\n\n<ul><li><h2>A</h2></li><li><h2>B</h2></li></ul>\n");
    assert_eq!(t.matches("[A]<md-h-1>").count(), 1, "{t}");
    assert_eq!(t.matches("[B]<md-h-2>").count(), 1, "{t}");
    let r = run("[[#A]]\n\n> # A\n\nend *x*\n", false);
    let end = r.lines.iter().find(|l| l.0 == 4).expect("line");
    assert!(r.source[end.1..].starts_with("end"), "{:?}", r.lines);
}

#[test]
fn a_header_that_opens_a_footnote_is_not_repeated() {
    let t = body("|a[^1]|b|\n|-|-|\n|c|d[^1]|\n\n[^1]: N.\n");
    assert!(
        t.contains("table.header(repeat: false, [a#footnote[N.]<md-fn-0>]"),
        "{t}"
    );
    let t = body("|a|b|\n|-|-|\n|c[^1]|d|\n\n[^1]: N.\n");
    assert!(t.contains("table.header([a]"), "{t}");
}

#[test]
fn rule_footnote_html_frontmatter() {
    assert_eq!(body("a\n\n---\n\nb"), "a\n\n#line(length: 100%);\n\nb");
    assert_eq!(
        body("x[^1] y\n\n[^1]: The *note*."),
        "x#footnote[The #emph[note];.]<md-fn-0> y"
    );
    assert_eq!(
        body("x[^1] y[^b] z[^1]\n\n[^1]: One.\n\n[^b]: Two."),
        "x#footnote[One.]<md-fn-0> y#footnote[Two.]<md-fn-1> z#footnote(<md-fn-0>);",
        "one note, one number"
    );
    assert_eq!(body("---\ntitle: x\n---\n\ntext"), "text");
    assert_eq!(body("<!-- c -->\n\ntext"), "text");
    assert_eq!(
        body("<custom-x>\nhi\n</custom-x>"),
        "#raw(block: true, lang: \"html\", \"<custom-x>\\nhi\\n</custom-x>\");"
    );
}

#[test]
fn wiki_links_and_embeds() {
    assert_eq!(body("[[Note]]"), "#link(\"sub/Note\")[Note];");
    assert_eq!(body("[[Note|alias]]"), "#link(\"sub/Note\")[alias];");
    assert_eq!(body("[[Note#Head]]"), "#link(\"sub/Note\")[Note > Head];");
    assert_eq!(body("[[missing]]"), "#md-missing[missing];");
    assert_eq!(body("![[a.png]]"), "#image(\"sub/a.png\");");
    assert_eq!(body("![[Doc]]"), "#link(\"sub/Doc\")[Doc];");
    assert_eq!(body("![[missing.png]]"), "#md-missing[missing.png];");
    let md = "![](missing%20a.png)\n\n![](b.png) ![[missing.svg]] [[missing]]\n\n![[missing note]] ![](https://e.org/missing.png)\n";
    assert_eq!(run(md, false).missing, ["./missing a.png", "missing.svg"]);
}

#[test]
fn math_typst_and_latex() {
    assert_eq!(body("a $x^2$ b"), "a $x^2$ b");
    assert_eq!(body("$$\nx + y\n$$"), "$ x + y $");
    let l = |md: &str| {
        let o = run(md, true).source;
        let p = run("", true).source;
        o[p.trim_end().len()..].trim().to_owned()
    };
    assert_eq!(l("a $\\alpha$ b"), "a $alpha$ b");
    assert_eq!(l("$$\n\\alpha\n$$"), "$ alpha $");
    assert_eq!(l("a $\\bad$"), "a #raw(\"\\\\bad\");");
}

#[test]
fn math_cannot_break_out() {
    assert_eq!(body("$a // c$"), "$a // c\n$");
    assert_eq!(body("$a /* c$"), "$a /* c*/$");
    assert_eq!(body("$\"s$"), "$\"s\"$");
}

#[test]
fn escaping_adversarial_text() {
    let s = body("\\*a\\* \\_b\\_ \\# \\$ @ref \\<lbl> \\[x\\] \\` ~ / // /* = + -- ...");
    assert_eq!(
        s,
        "\\*a\\* \\_b\\_ \\# \\$ \\@ref \\<lbl> \\[x\\] \\` \\~ \\/ \\/\\/ \\/\\* \\= \\+ \\-\\- \\.\\.."
    );
    assert_eq!(body("a\n\\- b\n1\\. c"), "a\n\\- b\n1\\. c");
    assert_eq!(body("x-ray"), "x-ray");
    assert_eq!(body("a \\\\u{41}"), "a \\\\u{41}");
}

#[test]
fn calls_end_with_semicolon_before_text() {
    assert_eq!(body("**a**.b(c)[d]"), "#strong[a];.b(c)\\[d\\]");
}

#[test]
fn line_map() {
    let md = "# A\n\ntext\n\n- x\n- y\n";
    let out = run(md, false);
    let lines: Vec<u32> = out.lines.iter().map(|l| l.0).collect();
    assert_eq!(lines, vec![0, 2, 4, 5]);
    let at = |i: usize| &out.source[out.lines[i].1..];
    assert!(at(0).starts_with("#heading"));
    assert!(at(1).starts_with("text"));
    assert!(at(2).starts_with("#list.item[x]"));
    assert!(at(3).starts_with("#list.item[y]"));
}

#[test]
fn line_map_inside_paragraphs() {
    let md = "intro\n\nfirst\nsecond  \nthird $a\nb$\nfourth\n";
    let out = run(md, false);
    let lines: Vec<u32> = out.lines.iter().map(|l| l.0).collect();
    assert_eq!(lines, vec![0, 2, 3, 4, 5, 6]);
    let at = |i: usize| &out.source[out.lines[i].1..];
    assert!(at(1).starts_with("first"));
    assert!(at(2).starts_with("second"));
    assert!(at(3).starts_with("third"));
    assert!(at(5).starts_with("fourth"));
}

#[test]
fn failing_math_becomes_raw() {
    assert_eq!(body("x $bad(#`$ y"), "x #raw(\"bad(#`\"); y");
    assert_eq!(
        body("$$\nbad #foo(\n$$"),
        "#raw(block: true, \"bad #foo(\");"
    );
    assert_eq!(body("$a + b$"), "$a + b$");
}

#[test]
fn preamble_defines_helpers() {
    let p = run("", false).source;
    assert!(p.contains("#let md-callout("));
    assert!(p.contains("#let md-missing("));
}

#[test]
fn a_long_paragraph_stays_one_typst_paragraph() {
    let md: String = (0..1000)
        .map(|i| format!("line {i} of one long paragraph\n"))
        .collect();
    let out = body(&md);
    assert!(
        !out.trim().contains("\n\n"),
        "no paragraph break inside: {}",
        &out[..out.len().min(400)]
    );
}

#[test]
fn a_huge_line_stays_one_typst_paragraph() {
    let md: String = (0..40_000).map(|i| format!("w{i} ")).collect();
    let out = body(&md);
    assert!(
        !out.trim().contains("\n\n"),
        "{}",
        &out[..out.len().min(400)]
    );
    assert!(out.contains("w39999"));
}

#[test]
fn a_huge_paragraph_keeps_every_hard_break() {
    let md: String = (0..2000)
        .map(|i| format!("line {i} with words\\\n"))
        .collect();
    let md = format!("{md}end\n");
    assert!(md.len() > 32 * 1024);
    let out = body(&md);
    assert_eq!(out.matches("\\\n").count(), 2000, "{}", &out[..400]);
}

#[test]
fn a_huge_inline_code_span_stays_one_raw() {
    let code = "x".repeat(10_000);
    let words: String = (0..2000).map(|i| format!("w{i} ")).collect();
    let out = body(&format!("{words}`{code}` {words}\n"));
    assert!(out.contains(&code), "code span was split");
}

#[test]
fn html_colour_small_abbr_align_and_details() {
    assert_eq!(
        body("a <span style=\"color:red\">red</span> <small>tiny</small>"),
        "a #text.with(fill: rgb(255, 0, 0))[red]; #text.with(size: 0.8em)[tiny];"
    );
    assert_eq!(
        body("<abbr title=\"HyperText\">HTML</abbr> and <abbr title=\"HyperText\">HTML</abbr>"),
        "HTML (HyperText) and HTML"
    );
    assert_eq!(
        body("<p align=\"center\">mid</p>\n\n<h2 align=\"right\">T</h2>\n\nplain"),
        "#align(center)[mid];\n\n#align(right)[#heading(level: 2)[T];];\n\nplain"
    );
    assert_eq!(
        body("<details>\n<summary>More</summary>\n\nhidden\n\n</details>"),
        "#block[#strong[More]\n\nhidden];"
    );
}

#[test]
fn html_table_spans_and_caption() {
    assert_eq!(
        body(
            "<table>\n<caption>Cap</caption>\n<tr><th colspan=\"2\">AB</th></tr>\n<tr><td rowspan=\"2\">x</td><td>1</td></tr>\n<tr><td>3</td></tr>\n</table>"
        ),
        "#align(center)[Cap];\n\n#table(columns: 2, align: (auto, auto), table.header(table.cell(colspan: 2)[#strong[AB];]), table.cell(rowspan: 2)[x], [1], [3]);"
    );
    assert_eq!(
        body("<table><tr><td>a</td></tr></table>"),
        "#table(columns: 1, align: (auto,), [a]);"
    );
}
