use crate::common::*;
use iron_sheets_md::*;

fn hl(text: &str) -> Vec<HlSpan> {
    let mut out = Vec::new();
    highlight(text, &mut out);
    check_cov(text, &out);
    out
}

fn check_cov(text: &str, spans: &[HlSpan]) {
    let mut at = 0;
    for s in spans {
        assert_eq!(s.range.start, at, "gap/overlap in {text:?}: {spans:?}");
        assert!(s.range.end > s.range.start, "empty span in {text:?}");
        assert!(
            text.is_char_boundary(s.range.start) && text.is_char_boundary(s.range.end),
            "{text:?}"
        );
        at = s.range.end;
    }
    assert_eq!(at, text.len(), "must cover {text:?}: {spans:?}");
}

fn marked(text: &str) -> Vec<(&str, Tok)> {
    hl(text)
        .iter()
        .filter(|s| s.tok != Tok::Text)
        .map(|s| (&text[s.range.clone()], s.tok))
        .collect()
}

fn count_chars(m: &[(&str, Tok)], tok: Tok, c: char) -> usize {
    m.iter()
        .filter(|(_, t)| *t == tok)
        .map(|(s, _)| s.matches(c).count())
        .sum()
}

fn has(text: &str, slice: &str, tok: Tok) -> bool {
    marked(text).iter().any(|(s, t)| *s == slice && *t == tok)
}

#[test]
fn empty_and_tiny() {
    assert!(hl("").is_empty());
    for t in [
        "a", "\n", "\r\n", "#", "*", "`", "[", "![", "<", "$", "%", "|", "\\", "-", "1.", ">",
        "---", "```",
    ] {
        hl(t);
    }
}

#[test]
fn setext_title_lines_are_headings() {
    let m = marked("Title one\n===\n\nTitle *two*\n---\n\nplain\n\n- item\n---\n    code\n===\n");
    assert!(m.contains(&("Title one\n", Tok::Heading(1))), "{m:?}");
    assert!(m.contains(&("Title ", Tok::Heading(2))), "{m:?}");
    assert!(m.contains(&("===\n", Tok::HeadingMark)), "{m:?}");
    assert!(
        !m.iter()
            .any(|(s, t)| s.contains("item") && matches!(t, Tok::Heading(_)))
    );
    assert!(
        !m.iter()
            .any(|(s, t)| s.contains("code") && matches!(t, Tok::Heading(_)))
    );
    assert!(
        !m.iter()
            .any(|(s, t)| s.contains("plain") && matches!(t, Tok::Heading(_)))
    );
}

#[test]
fn headings() {
    let m = marked("# Title\n## Two ##\n###### Six\n####### seven\n#hashtag\n");
    assert!(m.contains(&("#", Tok::HeadingMark)));
    assert!(m.contains(&("##", Tok::HeadingMark)));
    assert!(m.contains(&("######", Tok::HeadingMark)));
    let spans = hl("# Title\n");
    assert_eq!(
        spans[0],
        HlSpan {
            range: 0..1,
            tok: Tok::HeadingMark
        }
    );
    assert_eq!(spans[1].tok, Tok::Heading(1));
    assert!(
        !marked("####### seven\n")
            .iter()
            .any(|(_, t)| *t == Tok::HeadingMark)
    );
    assert!(has("#hashtag\n", "#hashtag", Tok::Tag));
    let m = marked("## Two ##\n");
    assert_eq!(m.iter().filter(|(_, t)| *t == Tok::HeadingMark).count(), 2);
    assert!(has("# a **b**\n", "b", Tok::Bold));
    assert!(has("Title\n=====\n", "=====\n", Tok::HeadingMark));
}

#[test]
fn emphasis() {
    assert!(has("a *b* c", "b", Tok::Italic));
    assert!(has("a _b_ c", "b", Tok::Italic));
    assert!(has("a **b** c", "b", Tok::Bold));
    assert!(has("a __b__ c", "b", Tok::Bold));
    assert!(has("a ***b*** c", "b", Tok::BoldItalic));
    assert!(has("a **b *c* d** e", "c", Tok::BoldItalic));
    assert!(has("a **b *c* d** e", " d", Tok::Bold));
    assert!(has("~~gone~~", "gone", Tok::Strike));
    assert!(has("==hot==", "hot", Tok::Highlight));
    assert!(has("**é日本**", "é日本", Tok::Bold));
    assert!(has("*a*", "*", Tok::MarkupPunct));
    assert!(marked("snake_case_word and 2 * 3 * 4\n").is_empty());
    assert!(marked("a * b\n").is_empty());
    assert!(marked("unclosed *star and **bold\n").is_empty());
    assert!(marked("a\\*b\\*\n").iter().all(|(_, t)| *t == Tok::Escape));
}

#[test]
fn code() {
    assert!(has("a `b` c", "`b`", Tok::Code));
    assert!(has("a ``b ` c`` d", "``b ` c``", Tok::Code));
    assert!(has("a ```b``` d", "```b```", Tok::Code));
    assert!(marked("a `unclosed\n").is_empty());
    assert_eq!(marked("`*a*`"), vec![("`*a*`", Tok::Code)]);
    assert!(has("x `a` y `b` z", "`b`", Tok::Code));
}

#[test]
fn fences() {
    let t = "```rust\nlet x = *1*;\n```\nafter *em*\n";
    let m = marked(t);
    assert_eq!(m[0], ("```rust\n", Tok::CodeFence));
    assert_eq!(m[1], ("let x = *1*;\n", Tok::CodeBlock));
    assert_eq!(m[2], ("```\n", Tok::CodeFence));
    assert!(has(t, "em", Tok::Italic));
    let t = "````\n```\nstill code\n````\ntext\n";
    let m = marked(t);
    assert_eq!(m.len(), 3);
    assert_eq!(m[1].1, Tok::CodeBlock);
    assert!(m[1].0.contains("still code"));
    let t = "~~~\n```\nx\n~~~\n";
    assert_eq!(marked(t).len(), 3);
    let t = "```\nabc\ndef";
    let s = hl(t);
    assert_eq!(s.last().unwrap().tok, Tok::CodeBlock);
    assert!(has("```not a fence```\n", "```not a fence```", Tok::Code));
    let t = "- item\n  ```py\n  x = 1\n  ```\n- next\n";
    let m = marked(t);
    assert!(
        m.iter()
            .any(|(s, t)| *t == Tok::CodeBlock && s.contains("x = 1"))
    );
    assert!(m.iter().filter(|(_, t)| *t == Tok::ListMark).count() == 2);
    let t = "> ```\n> code\n> ```\nplain\n";
    let m = marked(t);
    assert!(
        m.iter()
            .any(|(s, t)| *t == Tok::CodeBlock && s.contains("code"))
    );
    assert_eq!(count_chars(&m, Tok::QuoteMark, '>'), 3);
}

#[test]
fn links_images_urls() {
    let m = marked("[text](http://a.b/c_d \"title\") and ![alt](img.png)\n");
    assert!(m.contains(&("text", Tok::LinkText)));
    assert!(m.contains(&("http://a.b/c_d", Tok::LinkUrl)));
    assert!(m.contains(&("![alt](img.png)", Tok::Image)));
    assert!(has("[a][ref]", "ref", Tok::LinkUrl));
    assert!(has("[a](b(c)d)", "b(c)d", Tok::LinkUrl));
    assert!(has(
        "see https://x.y/z. next",
        "https://x.y/z",
        Tok::LinkUrl
    ));
    assert!(has("(https://x.y/z) next", "https://x.y/z", Tok::LinkUrl));
    assert!(has("<https://x.y>", "<https://x.y>", Tok::LinkUrl));
    assert!(has("[![b](i.svg)](http://x)", "http://x", Tok::LinkUrl));
    assert!(marked("[not a link] text\n").is_empty());
    assert!(marked("[unclosed(\n").is_empty());
}

#[test]
fn wikilinks_tags_footnotes() {
    assert!(has("a [[Note|Alias]] b", "[[Note|Alias]]", Tok::WikiLink));
    assert!(has("a [[Note#^blk]] b", "[[Note#^blk]]", Tok::WikiLink));
    assert!(has("![[pic.png]]", "![[pic.png]]", Tok::Image));
    assert!(marked("a [[unclosed b\n").is_empty());
    assert!(has("x #tag/sub y", "#tag/sub", Tok::Tag));
    assert!(has("#start", "#start", Tok::Tag));
    assert!(!has("a#b", "#b", Tok::Tag));
    assert!(!has("issue #123 here", "#123", Tok::Tag));
    assert!(has("note[^1] text", "[^1]", Tok::Footnote));
    assert!(has("[^note]: text", "[^note]:", Tok::Footnote));
}

#[test]
fn lists_tasks_quotes_rules() {
    let m = marked("- a\n* b\n+ c\n1. d\n12) e\n  - nested\n");
    assert_eq!(m.iter().filter(|(_, t)| *t == Tok::ListMark).count(), 6);
    assert!(m.contains(&("12)", Tok::ListMark)));
    let m = marked("- [ ] open\n- [x] done\n* [X] big\n- [y] no\n");
    assert_eq!(m.iter().filter(|(_, t)| *t == Tok::TaskMark).count(), 3);
    let m = marked("> a\n>> b\n> - [ ] c\n");
    assert_eq!(count_chars(&m, Tok::QuoteMark, '>'), 4);
    assert!(m.contains(&("[ ]", Tok::TaskMark)));
    for r in ["---\n", "***\n", "___\n", "- - -\n", " * * *\n", "-----\n"] {
        let t = format!("para\n\n{r}");
        assert!(marked(&t).iter().any(|(_, t)| *t == Tok::Rule), "{r:?}");
    }
    assert!(!marked("**bold**\n").iter().any(|(_, t)| *t == Tok::Rule));
    assert!(!marked("a - b\n").iter().any(|(_, t)| *t == Tok::ListMark));
}

#[test]
fn every_sibling_of_a_nested_list_is_a_list_item() {
    for (text, n) in [
        ("* l1\n    * l2a\n    * l2b\n", 3),
        ("- a\n  - b\n  - c\n    - d\n    - e\n  - f\n- g\n", 7),
        ("1. a\n   - b\n   - c\n     - d\n     - e\n", 5),
        ("- a\n    - b\n    - c\n        - d\n        - e\n", 5),
        ("- a\n\t- b\n\t- c\n\t\t- d\n\t\t- e\n", 5),
        ("- a\n  - b\n\n  - c\n    text\n  - d\n", 4),
        ("> * l1\n>     * l2a\n>     * l2b\n", 3),
        (
            "> [!note]\n> - a\n>   - b\n>   - c\n>     - d\n>     - e\n",
            5,
        ),
    ] {
        let m = marked(text);
        assert_eq!(
            m.iter().filter(|(_, t)| *t == Tok::ListMark).count(),
            n,
            "{text:?}: {m:?}"
        );
        assert!(!m.iter().any(|(_, t)| *t == Tok::CodeBlock), "{text:?}");
    }
    let m = marked("- a\n  - b\n\n        - [ ] code\n");
    assert!(!m.iter().any(|(_, t)| *t == Tok::TaskMark), "{m:?}");
    for (text, quotes, items) in [
        ("- a\n    > q\n", 1, 1),
        ("- a\n    > q\n    - b\n", 1, 2),
        ("- a\n  - b\n    > q\n", 1, 2),
        ("> - a\n>   > q\n>   - b\n", 4, 2),
        ("- a\n    > [!note] t\n    > body\n", 2, 1),
    ] {
        let m = marked(text);
        let count = |k: Tok| m.iter().filter(|(_, t)| *t == k).count();
        assert_eq!(count(Tok::QuoteMark), quotes, "{text:?}: {m:?}");
        assert_eq!(count(Tok::ListMark), items, "{text:?}: {m:?}");
        assert_eq!(count(Tok::CodeBlock), 0, "{text:?}: {m:?}");
    }
    let m = marked("- a\n  - b\n\n          > code\n  - c\n");
    assert_eq!(
        m.iter().filter(|(_, t)| *t == Tok::ListMark).count(),
        3,
        "a > in indented code keeps the list: {m:?}"
    );
}

#[test]
fn front_matter() {
    let t = "---\ntitle: x\n---\n# H\n";
    let m = marked(t);
    assert_eq!(m[0], ("---\ntitle: x\n---\n", Tok::FrontMatter));
    assert!(
        !marked("---\nfoo\n")
            .iter()
            .any(|(_, t)| *t == Tok::FrontMatter)
    );
    assert!(
        !marked("\n---\ntitle: x\n---\n")
            .iter()
            .any(|(_, t)| *t == Tok::FrontMatter)
    );
    assert_eq!(marked("---\r\na: 1\r\n...\r\n")[0].1, Tok::FrontMatter);
}

#[test]
fn math() {
    assert!(has("a $x^2$ b", "$x^2$", Tok::Math));
    assert!(has("a $$x$$ b", "$$x$$", Tok::Math));
    assert!(marked("costs $5 and $6 total\n").is_empty());
    assert!(marked("lone $ dollar\n").is_empty());
    let t = "$$\n\\frac{a}{*b*}\n$$\nafter *i*\n";
    let m = marked(t);
    assert_eq!(m[0].1, Tok::Math);
    assert!(m[0].0.starts_with("$$\n") && m[0].0.ends_with("$$\n"));
    assert!(has(t, "i", Tok::Italic));
}

#[test]
fn html_and_comments() {
    assert!(has("a <b>x</b> c", "b", Tok::HtmlTag));
    assert!(has("a <b>x</b> c", "</", Tok::Html));
    assert!(has("x <!-- c --> y", "<!-- c -->", Tok::Comment));
    assert!(marked("1 < 2 and 3 > 2\n").is_empty());
    let t = "a <!-- start\n**not bold**\nend --> *it*\n";
    let m = marked(t);
    assert!(
        m.iter()
            .any(|(s, t)| *t == Tok::Comment && s.contains("not bold"))
    );
    assert!(!m.iter().any(|(_, t)| *t == Tok::Bold));
    assert!(has(t, "it", Tok::Italic));
    assert!(has("a %%hidden%% b", "%%hidden%%", Tok::Comment));
    let t = "%%\nblock *x*\n%%\n*after*\n";
    let m = marked(t);
    assert!(
        m.iter()
            .any(|(s, t)| *t == Tok::Comment && s.contains("block *x*"))
    );
    assert!(has(t, "after", Tok::Italic));
    hl("<!-- never closed\nmore\n");
    hl("%% never closed\nmore\n");
}

#[test]
fn escapes() {
    let m = marked("a \\* b \\_ \\\\ \\a end\n");
    assert_eq!(m.iter().filter(|(_, t)| *t == Tok::Escape).count(), 3);
}

#[test]
fn tables() {
    let t = "| a | b |\n|---|:-:|\n| 1 | `x|y` |\n\nplain | text\n";
    let m = marked(t);
    assert!(
        m.iter()
            .any(|(s, t)| *t == Tok::TableSep && s.contains("---"))
    );
    assert!(count_chars(&m, Tok::TableSep, '|') >= 8);
    let spans = hl(t);
    let last = spans.last().unwrap();
    assert_eq!(last.tok, Tok::Text);
    let t = "a | b\n--|--\n1 | 2\n";
    assert!(count_chars(&marked(t), Tok::TableSep, '|') >= 3);
    assert!(marked("a | b\n").is_empty());
}

#[test]
fn crlf_input() {
    let t = "# H\r\n- [ ] a\r\n```\r\ncode\r\n```\r\n";
    let m = marked(t);
    assert!(
        m.iter()
            .any(|(s, t)| *t == Tok::CodeBlock && s.contains("code"))
    );
    assert!(m.iter().any(|(_, t)| *t == Tok::TaskMark));
}

#[test]
fn rich_sample_is_stable_and_covering() {
    let a = hl(RICH);
    let b = hl(RICH);
    assert_eq!(a, b);
    let mut out = vec![
        HlSpan {
            range: 0..1,
            tok: Tok::Bold
        };
        3
    ];
    highlight("x", &mut out);
    assert_eq!(
        out,
        vec![HlSpan {
            range: 0..1,
            tok: Tok::Text
        }]
    );
}

#[test]
fn rich_prefixes() {
    for (i, _) in RICH.char_indices() {
        hl(&RICH[..i]);
    }
    hl(RICH);
}

#[test]
fn byte_soup() {
    let mut rng = Rng(0xdeadbeefcafef00d);
    let iters: usize = std::env::var("MD_FUZZ_ITERS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3000);
    for _ in 0..iters {
        let len = (rng.next() % 500) as usize;
        let s = soup(&mut rng, len);
        hl(&s);
    }
    for _ in 0..1000 {
        let len = (rng.next() % 300) as usize;
        let s: String = (0..len).map(|_| (rng.next() % 128) as u8 as char).collect();
        hl(&s);
    }
}

pub fn runs_within<T>(limit_ms: u128, f: impl Fn() -> T) -> bool {
    (0..5).any(|_| {
        let t = std::time::Instant::now();
        std::hint::black_box(f());
        t.elapsed().as_millis() < limit_ms
    })
}

#[test]
fn pathological_lines_are_not_quadratic() {
    let n = 200_000;
    for unit in [
        "*a ", "` ", "[", "<", "$a ", "[a](", "_a ", "~", "==", "%", "![", "\\", "| ",
    ] {
        let s = unit.repeat(n);
        assert!(
            runs_within(10_000, || hl(&s)),
            "{unit:?} took over 10 s in every attempt"
        );
    }
    for s in [
        ">".repeat(n),
        "+ ".repeat(n),
        "1. ".repeat(n),
        format!("{}>", "<a ".repeat(n)),
        format!("http://{}", ")".repeat(5 * n)),
        format!("*a {}", "\\$x ".repeat(n)),
    ] {
        assert!(runs_within(10_000, || hl(&s)), "{:?}", &s[..12]);
    }
    let s = format!("{}x{}", "*a ".repeat(50_000), " b*".repeat(50_000));
    hl(&s);
}

#[test]
fn closers_inside_code_spans_are_ignored() {
    let line = "up to ~700 KB with it (`builder.rs:556`). Selection `text_selection/visuals.rs:~30`). Typical notes";
    assert!(
        marked(line).iter().all(|(_, t)| *t != Tok::Strike),
        "{:?}",
        marked(line)
    );
    for (src, tok) in [
        ("*a `b*` c", Tok::Italic),
        ("**a `b**` c", Tok::Bold),
        ("_a `b_` c", Tok::Italic),
        ("==a `b==` c", Tok::Highlight),
        ("~~a `b~~` c", Tok::Strike),
    ] {
        assert!(
            marked(src).iter().all(|(_, t)| *t != tok),
            "{src}: {:?}",
            marked(src)
        );
    }
    let m = marked("~~a `b~~` c~~ d");
    assert!(
        m.contains(&("~~a `b~~` c~~", Tok::Strike))
            || m.iter().any(|(s, t)| *t == Tok::Strike && s.ends_with('c')),
        "{m:?}"
    );
    assert!(
        m.iter().any(|(s, t)| *s == "`b~~`" && *t == Tok::Code),
        "{m:?}"
    );
    assert!(marked("*a ` b*").iter().any(|(_, t)| *t == Tok::Italic));
}

#[test]
fn emphasis_matches_comrak() {
    use comrak::{Arena, Options, nodes::NodeValue, parse_document};
    let cases = [
        "~x~",
        "~~x~~",
        "a ~ b ~ c",
        "~a ~b",
        "~a b~",
        "*x*",
        "**x**",
        "***x***",
        "a * b * c",
        "_x_",
        "snake_case_name",
        "a_b_ c",
        "_a b_c",
        "==x==",
        "a == b == c",
        "*a `b*` c",
        "~a `b~` c",
        "~a $b~$ c",
        "x ~700 `y:~30` z",
        "*a\\*b*",
        "~~a~~b~~",
    ];
    let mut o = Options::default();
    o.extension.strikethrough = true;
    o.extension.highlight = true;
    o.extension.math_dollars = true;
    for src in cases {
        let arena = Arena::new();
        let root = parse_document(&arena, src, &o);
        let (mut st, mut em, mut sg) = (false, false, false);
        for n in root.descendants() {
            match n.data().value {
                NodeValue::Strikethrough(_) => st = true,
                NodeValue::Emph(_) => em = true,
                NodeValue::Strong(_) => sg = true,
                _ => {}
            }
        }
        let m = marked(src);
        let any = |t: Tok| m.iter().any(|(_, x)| *x == t);
        assert_eq!(any(Tok::Strike), st, "strike {src:?}: {m:?}");
        let bi = any(Tok::BoldItalic);
        assert_eq!(any(Tok::Italic) || bi, em, "italic {src:?}: {m:?}");
        assert_eq!(any(Tok::Bold) || bi, sg, "bold {src:?}: {m:?}");
    }
}

#[test]
fn a_failed_emphasis_search_does_not_hide_a_later_code_span() {
    assert!(
        has("*x \\` a `b` c", "`b`", Tok::Code),
        "{:?}",
        marked("*x \\` a `b` c")
    );
}

#[test]
fn unmatched_backtick_runs_do_not_rescan_the_line() {
    let mut fail_heavy = String::from("*a **a ***a _a __a ___a ~a ~~a ==a ");
    for n in 1..400 {
        fail_heavy.push_str(&"`".repeat(n));
        fail_heavy.push(' ');
    }
    for s in ["`*".repeat(10_000), "*`".repeat(10_000), fail_heavy] {
        assert!(
            runs_within(100, || hl(&s)),
            "{} bytes took over 100 ms in every attempt",
            s.len()
        );
    }
}

#[test]
fn fences_in_lists_and_callouts_are_code() {
    for (t, body) in [
        (
            "* bullet\n   * sub\n```json\n{ \"a\": 1 }\n```\n",
            "{ \"a\": 1 }\n",
        ),
        (
            "* bullet\n   * sub\n     ```json\n     { \"a\": 1 }\n     ```\n",
            "     { \"a\": 1 }\n",
        ),
        (
            "> [!note]\n> ```json\n> { \"a\": 1 }\n> ```\n",
            " { \"a\": 1 }\n",
        ),
    ] {
        let m = marked(t);
        assert!(
            m.iter()
                .any(|(s, k)| *k == Tok::CodeFence && s.starts_with("```json")),
            "{t:?}: {m:?}"
        );
        assert!(m.contains(&(body, Tok::CodeBlock)), "{t:?}: {m:?}");
    }
}

#[test]
fn fence_info_skips_list_and_quote_prefixes() {
    use iron_sheets_md::highlight::fence_info;
    assert_eq!(fence_info("```rs\n"), Some((0, "rs")));
    assert_eq!(fence_info("  > ~~~ json \n"), Some((4, "json")));
    assert_eq!(fence_info("- ```\n"), Some((2, "")));
    assert_eq!(fence_info("text ```\n"), None);
    assert_eq!(fence_info("> ``x\n"), None);
}

fn html_of<'a>(m: &[(&'a str, Tok)], tok: Tok) -> Vec<&'a str> {
    m.iter().filter(|x| x.1 == tok).map(|x| x.0).collect()
}

#[test]
fn html_tags_have_names_attributes_values_and_entities() {
    let m = marked("x <a href=\"u?a=1&amp;b\" title='q > r' disabled n=4>t</a> &copy; &#169; &x\n");
    assert_eq!(html_of(&m, Tok::HtmlTag), ["a", "a"]);
    assert_eq!(
        html_of(&m, Tok::HtmlAttr),
        ["href", "title", "disabled", "n"]
    );
    assert_eq!(
        html_of(&m, Tok::HtmlValue),
        ["\"u?a=1", "b\"", "'q > r'", "4"]
    );
    assert_eq!(html_of(&m, Tok::HtmlEntity), ["&amp;", "&copy;", "&#169;"]);
    assert!(has("`&amp;`", "`&amp;`", Tok::Code));
    assert!(has(
        "<https://a.b/?x=1>",
        "<https://a.b/?x=1>",
        Tok::LinkUrl
    ));
}

const IFRAME: &str = "<iframe\n  id=\"inlineFrameExample\"\n  width=\"300\"\n\nsrc=\"https://www.openstreetmap.org/export/embed.html?bbox=-0.004%2C51.47&amp;layer=mapnik\">\n</iframe>\n\n**after**\n";

#[test]
fn an_html_tag_is_coloured_across_lines_and_one_blank_line() {
    for t in [IFRAME.to_string(), IFRAME.replace('\n', "\r\n")] {
        let m = marked(&t);
        assert_eq!(html_of(&m, Tok::HtmlTag), ["iframe", "iframe"]);
        assert_eq!(html_of(&m, Tok::HtmlAttr), ["id", "width", "src"]);
        assert_eq!(html_of(&m, Tok::HtmlEntity), ["&amp;"]);
        assert_eq!(html_of(&m, Tok::HtmlValue).len(), 4, "{m:?}");
        assert!(html_of(&m, Tok::LinkUrl).is_empty());
        assert!(html_of(&m, Tok::Bold).contains(&"after"), "{m:?}");
    }
    let m = marked("see <img\n  src=\"a\"\n  alt=\"two\nlines\"> *it*\n");
    assert_eq!(html_of(&m, Tok::HtmlAttr), ["src", "alt"]);
    assert_eq!(html_of(&m, Tok::HtmlValue), ["\"a\"", "\"two\nlines\""]);
    assert_eq!(html_of(&m, Tok::Italic), ["it"]);
}

#[test]
fn an_unclosed_html_tag_never_swallows_prose() {
    for t in [
        "<iframe\nThis is *prose* now\n",
        "<iframe\n\nThis is *prose* now\n",
        "<iframe\n  id=\"a\"\n\nword\n\nx=1 *prose*\n",
        "<a href=\"x\n\n*prose*\n",
        "if a <b and *prose*\nx=1\n",
        "a <b\nword\n*prose*\n",
        "if a <b\n> *prose*\n",
        "if a <b\n> # Heading *prose*\n",
        "> <img\n> *prose*\n",
        "| <a | b |\n|---|---|\n| x=1 | *prose* |\n",
    ] {
        let m = marked(t);
        assert_eq!(html_of(&m, Tok::Italic), ["prose"], "{t:?}: {m:?}");
        assert!(!m.iter().any(|x| x.1 == Tok::HtmlAttr && x.0 == "This"));
        if t.starts_with("if a <b\n>") {
            assert!(html_of(&m, Tok::HtmlTag).is_empty(), "{t:?}: {m:?}");
            assert!(!html_of(&m, Tok::QuoteMark).is_empty(), "{t:?}: {m:?}");
        }
    }
    let t = format!("<div\n{}*prose*\n", "a=1\n".repeat(200));
    let m = marked(&t);
    assert!(html_of(&m, Tok::HtmlAttr).len() < 50, "capped");
    assert_eq!(html_of(&m, Tok::Italic), ["prose"]);
}
