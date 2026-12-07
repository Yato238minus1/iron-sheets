use iron_sheets_md::typst_out::{Hooks, TypstOut, to_typst};

fn resolve(t: &str) -> Option<String> {
    (!t.starts_with("missing")).then(|| format!("sub/{t}"))
}

fn latex(s: &str) -> Result<String, String> {
    if s.contains("\\bad") {
        Err("bad".into())
    } else {
        Ok(s.replace("\\alpha", "alpha"))
    }
}

fn run(md: &str, latex_math: bool) -> TypstOut {
    let hooks = Hooks {
        resolve: &resolve,
        latex_math,
        latex: &latex,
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
    assert_eq!(
        body("x ![i](a.png) y"),
        "x #box(image(\"sub/a.png\", alt: \"i\")); y"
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
fn rule_footnote_html_frontmatter() {
    assert_eq!(body("a\n\n---\n\nb"), "a\n\n#line(length: 100%);\n\nb");
    assert_eq!(
        body("x[^1] y\n\n[^1]: The *note*."),
        "x#footnote[The #emph[note];.]; y"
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
fn preamble_defines_helpers() {
    let p = run("", false).source;
    assert!(p.contains("#let md-callout("));
    assert!(p.contains("#let md-missing("));
}
