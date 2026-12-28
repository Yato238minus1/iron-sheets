use iron_sheets_md::*;

fn fx(s: &str) -> (String, std::ops::Range<usize>) {
    if let Some(a) = s.find('«') {
        let t = s.replacen('«', "", 1);
        let b = t.find('»').unwrap();
        let t = t.replacen('»', "", 1);
        (t, a..b)
    } else {
        let a = s.find('|').unwrap();
        (s.replacen('|', "", 1), a..a)
    }
}

fn show(text: &str, op: &EditOp) -> String {
    let t = op.apply(text);
    assert!(
        t.is_char_boundary(op.select.start) && t.is_char_boundary(op.select.end),
        "{op:?}"
    );
    let (s, e) = (op.select.start, op.select.end);
    if s == e {
        format!("{}|{}", &t[..s], &t[s..])
    } else {
        format!("{}«{}»{}", &t[..s], &t[s..e], &t[e..])
    }
}

fn enter(s: &str) -> Option<String> {
    let (t, c) = fx(s);
    on_enter(&t, c.start).map(|op| show(&t, &op))
}

fn tab(s: &str, outdent: bool) -> Option<String> {
    let (t, c) = fx(s);
    on_tab(&t, c, outdent).map(|op| show(&t, &op))
}

fn wrap(s: &str, m: &str) -> String {
    let (t, c) = fx(s);
    show(&t, &toggle_wrap(&t, c, m))
}

#[test]
fn enter_continues_bullets() {
    assert_eq!(enter("- item|").unwrap(), "- item\n- |");
    assert_eq!(enter("* item|").unwrap(), "* item\n* |");
    assert_eq!(enter("+ item|").unwrap(), "+ item\n+ |");
    assert_eq!(enter("  - nested|").unwrap(), "  - nested\n  - |");
    assert_eq!(enter("\t- tab|").unwrap(), "\t- tab\n\t- |");
    assert_eq!(enter("-   wide|").unwrap(), "-   wide\n-   |");
}

#[test]
fn enter_splits_the_line() {
    assert_eq!(enter("- ab|cd").unwrap(), "- ab\n- |cd");
    assert_eq!(enter("- |cd").unwrap(), "- \n- |cd");
    assert_eq!(
        enter("line one\n- ab|cd\nafter").unwrap(),
        "line one\n- ab\n- |cd\nafter"
    );
}

#[test]
fn enter_ordered_increments() {
    assert_eq!(enter("1. a|").unwrap(), "1. a\n2. |");
    assert_eq!(enter("9. a|").unwrap(), "9. a\n10. |");
    assert_eq!(enter("3) a|").unwrap(), "3) a\n4) |");
    assert_eq!(enter("  12. a|").unwrap(), "  12. a\n  13. |");
}

#[test]
fn enter_tasks_and_quotes() {
    assert_eq!(enter("- [ ] todo|").unwrap(), "- [ ] todo\n- [ ] |");
    assert_eq!(enter("- [x] done|").unwrap(), "- [x] done\n- [ ] |");
    assert_eq!(enter("1. [X] done|").unwrap(), "1. [X] done\n2. [ ] |");
    assert_eq!(enter("> quote|").unwrap(), "> quote\n> |");
    assert_eq!(enter("> > deep|").unwrap(), "> > deep\n> > |");
    assert_eq!(enter(">> deep|").unwrap(), ">> deep\n>> |");
    assert_eq!(enter("> - item|").unwrap(), "> - item\n> - |");
    assert_eq!(enter("> 1. item|").unwrap(), "> 1. item\n> 2. |");
}

#[test]
fn enter_on_empty_item_removes_marker() {
    assert_eq!(enter("- |").unwrap(), "|");
    assert_eq!(enter("-|").unwrap(), "|");
    assert_eq!(enter("  - |").unwrap(), "|");
    assert_eq!(enter("1. |").unwrap(), "|");
    assert_eq!(enter("- [ ] |").unwrap(), "|");
    assert_eq!(enter("> |").unwrap(), "|");
    assert_eq!(enter("> - |").unwrap(), "> |");
    assert_eq!(enter("a\n- x\n- |\nb").unwrap(), "a\n- x\n|\nb");
}

#[test]
fn enter_default_cases() {
    assert_eq!(enter("plain text|"), None);
    assert_eq!(enter("|"), None);
    assert_eq!(enter("|- item"), None);
    assert_eq!(enter("-| item"), None);
    assert_eq!(enter("**bold** text|"), None);
    assert_eq!(enter("-nospace|"), None);
    assert_eq!(enter("1.nospace|"), None);
    assert_eq!(enter("2024|"), None);
    assert_eq!(enter("# heading|"), None);
}

#[test]
fn enter_multibyte() {
    assert_eq!(enter("- é日本😀|").unwrap(), "- é日本😀\n- |");
    assert_eq!(enter("- é日|本😀").unwrap(), "- é日\n- |本😀");
    assert_eq!(enter("日本\n- 日本|\n語").unwrap(), "日本\n- 日本\n- |\n語");
    assert_eq!(enter("1. ünï|").unwrap(), "1. ünï\n2. |");
}

#[test]
fn enter_clamps_bad_offsets() {
    assert!(on_enter("- é", 100).is_some());
    assert!(on_enter("- é", 3).is_some());
    assert_eq!(on_enter("", 0), None);
    assert_eq!(on_enter("", 5), None);
}

#[test]
fn tab_indents_list_item() {
    assert_eq!(tab("- item|", false).unwrap(), "  - item|");
    assert_eq!(tab("- it|em", false).unwrap(), "  - it|em");
    assert_eq!(tab("1. item|", false).unwrap(), "    1. item|");
    assert_eq!(tab("  - item|", false).unwrap(), "    - item|");
    assert_eq!(tab("|- item", false).unwrap(), "  |- item");
    assert_eq!(tab("a\n- x|\nb", false).unwrap(), "a\n  - x|\nb");
    assert_eq!(tab("- [ ] t|", false).unwrap(), "  - [ ] t|");
    assert_eq!(tab("> - q|", false).unwrap(), "  > - q|");
}

#[test]
fn tab_outdents_list_item() {
    assert_eq!(tab("  - item|", true).unwrap(), "- item|");
    assert_eq!(tab("    - item|", true).unwrap(), "  - item|");
    assert_eq!(tab("    1. item|", true).unwrap(), "1. item|");
    assert_eq!(tab(" - item|", true).unwrap(), "- item|");
    assert_eq!(tab("\t- item|", true).unwrap(), "- item|");
    assert_eq!(tab("  - it|em", true).unwrap(), "- it|em");
    assert_eq!(tab("  |- item", true).unwrap(), "|- item");
    assert_eq!(tab("- item|", true), None);
}

#[test]
fn tab_plain_text_defaults() {
    assert_eq!(tab("plain|", false), None);
    assert_eq!(tab("|", false), None);
    assert_eq!(tab("«sel»ected", false), None);
    assert_eq!(tab("plain|", true), None);
    assert_eq!(tab("  plain|", true).unwrap(), "plain|");
}

#[test]
fn tab_multi_line_selection() {
    assert_eq!(tab("«a\nb\nc»", false).unwrap(), "«  a\n  b\n  c»");
    assert_eq!(tab("a\n«b\nc»\nd", false).unwrap(), "a\n«  b\n  c»\nd");
    assert_eq!(tab("a«b\nc»d", false).unwrap(), "  a«b\n  c»d");
    assert_eq!(tab("«  a\n    b»", true).unwrap(), "«a\n  b»");
    assert_eq!(tab("«- a\n1. b»", false).unwrap(), "«  - a\n    1. b»");
    assert_eq!(tab("«a\n\nb»", false).unwrap(), "«  a\n\n  b»");
    assert_eq!(tab("«a\nb\n»c", false).unwrap(), "«  a\n  b\n»c");
    assert_eq!(tab("«a\nb»", true), None);
}

#[test]
fn tab_multibyte() {
    assert_eq!(tab("- é日|", false).unwrap(), "  - é日|");
    assert_eq!(tab("«日本\n語»", false).unwrap(), "«  日本\n  語»");
    assert_eq!(tab("  - 😀|", true).unwrap(), "- 😀|");
}

#[test]
fn tab_selection_is_remapped_inside_lines() {
    assert_eq!(tab("a«bc\nde»f", false).unwrap(), "  a«bc\n  de»f");
    assert_eq!(tab("  a«bc\n  de»f", true).unwrap(), "a«bc\nde»f");
}

#[test]
fn wrap_selection() {
    assert_eq!(wrap("a «bold» b", "**"), "a **«bold»** b");
    assert_eq!(wrap("a «it» b", "*"), "a *«it»* b");
    assert_eq!(wrap("a «s» b", "~~"), "a ~~«s»~~ b");
    assert_eq!(wrap("a «c» b", "`"), "a `«c»` b");
    assert_eq!(wrap("a «h» b", "=="), "a ==«h»== b");
    assert_eq!(wrap("«»", "**"), "**|**");
}

#[test]
fn unwrap_selection() {
    assert_eq!(wrap("a «**bold**» b", "**"), "a «bold» b");
    assert_eq!(wrap("a **«bold»** b", "**"), "a «bold» b");
    assert_eq!(wrap("a «`c`» b", "`"), "a «c» b");
    assert_eq!(wrap("a ~~«s»~~ b", "~~"), "a «s» b");
}

#[test]
fn wrap_roundtrip() {
    for m in ["**", "*", "~~", "`", "=="] {
        let (t, c) = fx("x «word» y");
        let op1 = toggle_wrap(&t, c, m);
        let t1 = op1.apply(&t);
        let op2 = toggle_wrap(&t1, op1.select, m);
        assert_eq!(op2.apply(&t1), t, "marker {m}");
        assert_eq!(op2.select, 2..6, "marker {m}");
    }
}

#[test]
fn italic_vs_bold_runs() {
    assert_eq!(wrap("«**b**»", "*"), "*«**b**»*");
    assert_eq!(wrap("*«**b**»*", "*"), "«**b**»");
    assert_eq!(wrap("***«b»***", "*"), "**«b»**");
    assert_eq!(wrap("***«b»***", "**"), "*«b»*");
    assert_eq!(wrap("**«b»**", "*"), "***«b»***");
}

#[test]
fn wrap_empty_selection_uses_word() {
    assert_eq!(wrap("a wo|rd b", "**"), "a **wo|rd** b");
    assert_eq!(wrap("a word| b", "**"), "a **word|** b");
    assert_eq!(wrap("a |word b", "**"), "a **|word** b");
    assert_eq!(wrap("a **wo|rd** b", "**"), "a wo|rd b");
    assert_eq!(wrap("a **|word** b", "**"), "a |word b");
    assert_eq!(wrap("a `wo|rd` b", "`"), "a wo|rd b");
}

#[test]
fn wrap_empty_selection_without_word() {
    assert_eq!(wrap("a | b", "**"), "a **|** b");
    assert_eq!(wrap("|", "*"), "*|*");
    assert_eq!(wrap("a **|** b", "**"), "a | b");
    assert_eq!(wrap("a.|", "`"), "a.`|`");
}

#[test]
fn wrap_multibyte() {
    assert_eq!(wrap("a «é日本» b", "**"), "a **«é日本»** b");
    assert_eq!(wrap("日本|語 x", "~~"), "~~日本|語~~ x");
    assert_eq!(wrap("😀 «😀»", "=="), "😀 ==«😀»==");
    assert_eq!(wrap("**é|**", "**"), "é|");
}

#[test]
fn wrap_edges() {
    assert_eq!(wrap("«abc»", "**"), "**«abc»**");
    assert_eq!(wrap("abc|", "**"), "**abc|**");
    assert_eq!(wrap("|abc", "**"), "**|abc**");
    let op = toggle_wrap("abc", 1..1, "");
    assert_eq!(op.apply("abc"), "abc");
    let op = toggle_wrap("abc", std::ops::Range { start: 99, end: 2 }, "*");
    assert_eq!(op.apply("abc"), "ab*c*");
}

#[test]
fn a_line_gets_a_checkbox_or_changes_the_one_it_has() {
    for (from, to) in [
        ("a\nb‸c\nd", "a\n- [ ] b‸c\nd"),
        ("  ‸", "  - [ ] ‸"),
        ("", "- [ ] ‸"),
        ("  * it‸em", "  * [ ] it‸em"),
        ("‸2. item", "‸2. [ ] item"),
        ("> 1) q‸", "> 1) [ ] q‸"),
        ("- [ ] é‸", "- [x] é‸"),
        ("- [X] [a]‸(b)", "- [ ] [a]‸(b)"),
        ("- [l‸ink](u)", "- [ ] [l‸ink](u)"),
    ] {
        let pos = from.find('‸').unwrap_or(0);
        let mut text = from.replace('‸', "");
        let op = toggle_task_line(&text, pos);
        text.replace_range(op.range.clone(), &op.insert);
        text.insert(op.select.start, '‸');
        assert_eq!(text, to);
    }
}

#[test]
fn task_toggle() {
    let t = "- [ ] a\n- [x] b\n- [X] c\n";
    let op = toggle_task(t, 3).unwrap();
    assert_eq!(op.apply(t), "- [x] a\n- [x] b\n- [X] c\n");
    assert_eq!(op.range, 3..4);
    let op = toggle_task(t, 11).unwrap();
    assert_eq!(op.apply(t), "- [ ] a\n- [ ] b\n- [X] c\n");
    let op = toggle_task(t, 19).unwrap();
    assert_eq!(op.apply(t), "- [ ] a\n- [x] b\n- [ ] c\n");
    assert_eq!(toggle_task(t, 3).unwrap().select, 4..4);
}

#[test]
fn task_toggle_rejects_non_tasks() {
    let t = "- [ ] a é\n";
    assert_eq!(toggle_task(t, 0), None);
    assert_eq!(toggle_task(t, 1), None);
    assert_eq!(toggle_task(t, 4), None);
    assert_eq!(toggle_task(t, 999), None);
    assert_eq!(toggle_task("", 0), None);
    assert_eq!(toggle_task("é[ ]", 2), None);
    assert!(toggle_task("é[ ]", 3).is_some());
    let t = "- [é] a";
    let op = toggle_task(t, 3).unwrap();
    assert_eq!(op.apply(t), "- [ ] a");
}

#[test]
fn link_insertion() {
    let (t, c) = fx("see «this» now");
    let op = insert_link(&t, c);
    assert_eq!(show(&t, &op), "see [this](|) now");
    let (t, c) = fx("see | now");
    assert_eq!(show(&t, &insert_link(&t, c)), "see [|]() now");
    let (t, c) = fx("«日本»");
    assert_eq!(show(&t, &insert_link(&t, c)), "[日本](|)");
    assert_eq!(show("", &insert_link("", 0..0)), "[|]()");
    assert_eq!(show("x", &insert_link("x", 1..1)), "x[|]()");
}

#[test]
fn wikilink_ctx() {
    let t = "see [[Not";
    assert_eq!(
        wikilink_context(t, t.len()),
        Some(WikiCtx {
            start: 6,
            query: "Not"
        })
    );
    let t = "[[";
    assert_eq!(
        wikilink_context(t, 2),
        Some(WikiCtx {
            start: 2,
            query: ""
        })
    );
    let t = "![[im";
    assert_eq!(
        wikilink_context(t, 5),
        Some(WikiCtx {
            start: 3,
            query: "im"
        })
    );
    assert_eq!(wikilink_context("[[a]] b", 7), None);
    assert_eq!(wikilink_context("[[a|b", 5), None);
    assert_eq!(wikilink_context("[[a#h", 5), None);
    assert_eq!(wikilink_context("[[a\nb", 5), None);
    assert_eq!(
        wikilink_context("[[Note]] x", 4),
        Some(WikiCtx {
            start: 2,
            query: "No"
        })
    );
    let t = "[[a]] and [[b";
    assert_eq!(
        wikilink_context(t, t.len()),
        Some(WikiCtx {
            start: 12,
            query: "b"
        })
    );
    let t = "x [[é日";
    assert_eq!(
        wikilink_context(t, t.len()),
        Some(WikiCtx {
            start: 4,
            query: "é日"
        })
    );
    assert_eq!(wikilink_context("[a", 2), None);
    assert_eq!(wikilink_context("", 0), None);
    assert_eq!(
        wikilink_context("[[é", 3),
        Some(WikiCtx {
            start: 2,
            query: ""
        })
    );
    assert!(wikilink_context("[[é", 99).is_some());
}

fn m(s: &str) -> bool {
    let (t, c) = fx(s);
    in_math(&t, c.start)
}

#[test]
fn math_inline() {
    assert!(m("a $x|$ b"));
    assert!(m("a $|x$ b"));
    assert!(m("a $x+y|"));
    assert!(!m("a |$x$ b"));
    assert!(!m("a $x$| b"));
    assert!(!m("a $x$ b|"));
    assert!(m("$x$ and $y|$"));
    assert!(!m("no math here|"));
    assert!(!m("|"));
    assert!(!m("costs $5 and $6|"));
    assert!(!m("lone $ |sign"));
    assert!(m("esc \\$ then $x|$"));
    assert!(!m("esc \\$x|"));
}

#[test]
fn math_display() {
    assert!(m("$$x|$$"));
    assert!(m("$$\nx^2|\n$$"));
    assert!(m("$$\nline1\nline2|\n$$"));
    assert!(!m("$$\nx\n$$\nafter|"));
    assert!(m("text $$ a|b $$ more"));
    assert!(!m("text $$ ab $$ m|ore"));
    assert!(!m("$|$ x"));
    assert!(m("$$\na $ b|\n$$"));
}

#[test]
fn math_inline_does_not_span_lines() {
    assert!(!m("a $x\nb|"));
    assert!(m("a $x\n$y|$"));
}

#[test]
fn math_multibyte() {
    assert!(m("日本 $é日|$ 語"));
    assert!(!m("日本 $é日$ |語"));
    assert!(in_math("é$x", 99));
    assert!(!in_math("é$x$", 1));
}

#[test]
fn pasting_a_url_over_a_selection_makes_a_link() {
    let t = "see the docs here";
    let sel = 8..12;
    assert_eq!(
        link_paste(t, sel.clone(), " https://x.org/a "),
        Some("[docs](https://x.org/a)".into())
    );
    assert_eq!(
        link_paste(t, sel.clone(), "mailto:me@x.org"),
        Some("[docs](mailto:me@x.org)".into())
    );
    assert_eq!(
        link_paste(t, sel.clone(), "https://x.org/a_(b)"),
        Some("[docs](<https://x.org/a_(b)>)".into())
    );
    for not_url in [
        "docs",
        "https://",
        "https://a b",
        "javascript:alert(1)",
        "two\nlines",
    ] {
        assert_eq!(link_paste(t, sel.clone(), not_url), None, "{not_url}");
    }
    assert_eq!(link_paste(t, 8..8, "https://x.org"), None, "no selection");
    assert_eq!(link_paste("a\nb", 0..3, "https://x.org"), None, "two lines");
    assert_eq!(
        link_paste("`code` x", 1..5, "https://x.org"),
        None,
        "in code"
    );
    assert_eq!(
        link_paste("a `code` b", 3..7, "https://x.org"),
        None,
        "in code mid-line"
    );
    assert_eq!(
        link_paste("a $x+y$ b", 3..6, "https://x.org"),
        None,
        "in math"
    );
    assert_eq!(
        link_paste("a `c` docs", 6..10, "https://x.org"),
        Some("[docs](https://x.org)".into())
    );
    assert_eq!(
        link_paste(t, sel, "https://x.org/a>b"),
        None,
        "> cannot be written"
    );
    assert_eq!(
        link_paste("[[Note]] x", 2..6, "https://x.org"),
        None,
        "in a wiki link"
    );
    assert_eq!(
        link_paste("[text](u) x", 1..5, "https://x.org"),
        None,
        "in a link"
    );
    assert_eq!(
        link_paste("[t](https://old) x", 4..15, "https://x.org"),
        None,
        "in a url"
    );
    assert_eq!(
        link_paste("é docs", 3..7, "https://x.org"),
        Some("[docs](https://x.org)".into())
    );
}

#[test]
fn heading_detection() {
    assert_eq!(heading_line("# a", 0), Some(1));
    assert_eq!(heading_line("###### a", 3), Some(6));
    assert_eq!(heading_line("####### a", 0), None);
    assert_eq!(heading_line("#a", 0), None);
    assert_eq!(heading_line("#", 0), Some(1));
    assert_eq!(heading_line("  ## a", 0), Some(2));
    assert_eq!(heading_line("    # code", 0), None);
    assert_eq!(heading_line("a\n## b\nc", 4), Some(2));
    assert_eq!(heading_line("a\n## b\nc", 1), None);
    assert_eq!(heading_line("", 0), None);
    assert_eq!(heading_line("# é日", 99), Some(1));
}

fn sh(s: &str, level: u8) -> String {
    let (t, c) = fx(s);
    show(&t, &set_heading(&t, c.start, level))
}

#[test]
fn heading_set_toggle() {
    assert_eq!(sh("title|", 1), "# title|");
    assert_eq!(sh("ti|tle", 2), "## ti|tle");
    assert_eq!(sh("|title", 3), "### |title");
    assert_eq!(sh("# ti|tle", 2), "## ti|tle");
    assert_eq!(sh("## ti|tle", 2), "ti|tle");
    assert_eq!(sh("# title|", 0), "title|");
    assert_eq!(sh("title|", 0), "title|");
    assert_eq!(sh("title|", 9), "###### title|");
    assert_eq!(sh("a\nb|\nc", 1), "a\n# b|\nc");
    assert_eq!(sh("|", 1), "# |");
    assert_eq!(sh("#| x", 1), "|x");
    assert_eq!(sh("#|x y", 2), "## #|x y");
}

#[test]
fn heading_multibyte() {
    assert_eq!(sh("日本|語", 1), "# 日本|語");
    assert_eq!(sh("# 日本|語", 3), "### 日本|語");
    assert_eq!(sh("##  é|", 1), "# é|");
    let op = set_heading("é", 1, 1);
    assert_eq!(op.apply("é"), "# é");
}

#[test]
fn tag_context_follows_the_indexer_rules() {
    use iron_sheets_md::edit::tag_context;
    fn q(t: &str) -> Option<(usize, &str)> {
        tag_context(t, t.len()).map(|c| (c.start, c.query))
    }
    assert_eq!(q("see #pro/x"), Some((5, "pro/x")));
    assert_eq!(q("#pr"), Some((1, "pr")));
    assert_eq!(q("(#é"), Some((2, "é")));
    for none in [
        "#",
        "# pr",
        "## pr",
        "##pr",
        "a#pr",
        "http://x/#pr",
        "#123",
        "`#pr",
        "~~~\n#pr",
        "$#pr",
        "x #",
        "[t](#an",
    ] {
        assert_eq!(q(none), None, "{none:?}");
    }
    assert_eq!(q("```\ncode\n```\n#pr"), Some((14, "pr")));
}

#[test]
fn tab_width_sets_the_indent() {
    use iron_sheets_md::edit::on_tab_width;
    let op = on_tab_width("- a", 3..3, false, 4, true).unwrap();
    assert_eq!(op.insert, "    - a");
    let op = on_tab_width("1. a", 4..4, false, 2, true).unwrap();
    assert_eq!(op.insert, "    1. a", "ordered items keep 4");
    let op = on_tab_width("   - a", 6..6, true, 2, true).unwrap();
    assert_eq!(op.insert, " - a");
}

#[test]
fn block_markdown_pasted_after_text_starts_its_own_line() {
    let t = "abc def\n";
    assert_eq!(
        paste_on_line(t, 3..3, "## Head").as_deref(),
        Some("\n## Head\n")
    );
    assert_eq!(
        paste_on_line(t, 7..7, "## Head").as_deref(),
        Some("\n## Head")
    );
    assert_eq!(
        paste_on_line(t, 7..7, "| a | b |\n|---|---|\n| 1 | 2 |").as_deref(),
        Some("\n| a | b |\n|---|---|\n| 1 | 2 |")
    );
    assert_eq!(
        paste_on_line(t, 0..0, "| a | b |\n|---|---|\n| 1 | 2 |\n").as_deref(),
        None,
        "at a line start with a line break already"
    );
    assert_eq!(
        paste_on_line(t, 0..0, "| a | b |\n|---|---|\n| 1 | 2 |").as_deref(),
        Some("| a | b |\n|---|---|\n| 1 | 2 |\n"),
        "text after the table goes to the next line"
    );
    assert_eq!(paste_on_line(t, 3..3, "plain words"), None);
    assert_eq!(
        paste_on_line(t, 3..3, "#hashtag"),
        None,
        "a tag, not a heading"
    );
    assert_eq!(
        paste_on_line("  \n", 2..2, "# H"),
        None,
        "only blanks before"
    );
    assert_eq!(
        paste_on_line(t, 3..3, "```\ncode\n```").as_deref(),
        Some("\n```\ncode\n```\n")
    );
    assert_eq!(
        paste_on_line(t, 3..3, "## H\n\ntext\n\n| a | b |\n| --- | --- |").as_deref(),
        Some("\n## H\n\ntext\n\n| a | b |\n| --- | --- |\n"),
        "a paste that ends in a table"
    );
}

#[test]
fn code_and_table_rows_take_pasted_text_as_is() {
    let t = "a `co de` b\n```rust\nfn x\n```\n| c | d |\n~~~\n";
    let at = |s: &str| t.find(s).unwrap_or(0);
    assert!(paste_as_text(t, at("de"), false), "inline code");
    assert!(!paste_as_text(t, at(" b"), false), "after the code span");
    assert!(paste_as_text(t, at("fn x"), false), "fenced code");
    assert!(
        !paste_as_text(t, at("| c") + 2, false),
        "a table row in Live"
    );
    assert!(
        paste_as_text(t, at("| c") + 2, true),
        "a table row in Source"
    );
    assert!(paste_as_text(t, t.len(), false), "an unclosed fence");
    assert!(!paste_as_text("a\n", 1, false));
}

#[test]
fn tab_on_a_numbered_item_starts_a_sub_list_at_one_and_renumbers_the_parent() {
    assert_eq!(
        tab("1. a\n2. b|\n3. c", false).unwrap(),
        "1. a\n    1. b|\n2. c"
    );
    assert_eq!(
        tab("1. a\n    1. x\n2. b|\n3. c", false).unwrap(),
        "1. a\n    1. x\n    2. b|\n2. c"
    );
    assert_eq!(
        tab("1. a\n\n2. b|\n\n3. c", false).unwrap(),
        "1. a\n\n    1. b|\n\n2. c"
    );
    assert_eq!(tab("1) a\n2) b|", false).unwrap(), "1) a\n    1) b|");
    assert_eq!(
        tab("9. i\n10. j|\n11. k", false).unwrap(),
        "9. i\n    1. j|\n10. k"
    );
    assert_eq!(
        tab("1. a\n2. b|\n\npara\n\n5. x", false).unwrap(),
        "1. a\n    1. b|\n\npara\n\n5. x"
    );
    assert_eq!(tab("1. item|", false).unwrap(), "    1. item|");
}

#[test]
fn outdenting_a_numbered_item_rejoins_the_parent_list() {
    assert_eq!(
        tab("1. a\n    1. b|\n2. c", true).unwrap(),
        "1. a\n2. b|\n3. c"
    );
    assert_eq!(
        tab("1. a\n    1. b|\n    2. c\n2. d", true).unwrap(),
        "1. a\n2. b|\n    1. c\n3. d"
    );
    assert_eq!(tab("    1. item|", true).unwrap(), "1. item|");
}

#[test]
fn renumbering_keeps_lists_the_tab_did_not_touch() {
    assert_eq!(
        tab("1. a\n2. b|\n3. c\n    5. x\n    6. y", false).unwrap(),
        "1. a\n    1. b|\n2. c\n    5. x\n    6. y"
    );
    assert_eq!(
        tab("1. a\n2. b|\n- z\n7. q", false).unwrap(),
        "1. a\n    1. b|\n- z\n7. q"
    );
    assert_eq!(
        tab(
            "1. a\n2. b|\n3. c\n   ```\n   1. foo\n   1. bar\n   ```\n4. d",
            false
        )
        .unwrap(),
        "1. a\n    1. b|\n2. c\n   ```\n   1. foo\n   1. bar\n   ```\n3. d"
    );
    assert_eq!(
        tab(
            "1. a\n2. b|\n3. c\n\n       1. foo\n       1. bar\n4. d",
            false
        )
        .unwrap(),
        "1. a\n    1. b|\n2. c\n\n       1. foo\n       1. bar\n3. d"
    );
}

#[test]
fn tab_over_a_selection_ending_in_plain_lines_renumbers_inside_it() {
    let (t, sel) = fx("1. a\n«2. b\nc\nd\ne\nf\ng\nh»");
    let op = on_tab(&t, sel, false).expect("an edit");
    assert!(op.range.end <= t.len(), "{op:?}");
    assert_eq!(op.apply(&t), "1. a\n    1. b\n  c\n  d\n  e\n  f\n  g\n  h");
}

#[test]
#[ignore]
fn bench_tab_on_a_numbered_item_in_a_big_note() {
    let mut t = String::from("1. a\n2. b\n3. c\n\n");
    for i in 0..100_000 {
        t.push_str(&format!("line {i} with some text in it\n"));
    }
    let mut us = Vec::new();
    for _ in 0..20 {
        let s = std::time::Instant::now();
        let op = on_tab(&t, 9..9, false).expect("an edit");
        us.push(s.elapsed().as_secs_f64() * 1e6);
        assert!(op.insert.starts_with("    1. b"));
    }
    us.sort_by(f64::total_cmp);
    eprintln!(
        "TAB 100k lines ({} KB): median {:.1} us, max {:.1} us",
        t.len() / 1024,
        us[10],
        us[19]
    );
}

#[test]
fn a_list_pasted_into_an_empty_item_continues_that_list() {
    let paste = |t: &str, p: &str| {
        let at = t.find('|').expect("a caret");
        let text = t.replace('|', "");
        let new = paste_in_item(&text, at..at, p)?;
        Some(format!("{}{new}{}", &text[..at], &text[at..]))
    };
    let ok = |t, p| paste(t, p).unwrap_or_else(|| panic!("{t:?} {p:?}"));
    assert_eq!(ok("- a\n- |\n- z", "- b\n- c"), "- a\n- b\n- c\n- z");
    assert_eq!(ok("- a\n  - |", "- b\n  - c\n"), "- a\n  - b\n    - c\n");
    assert_eq!(ok("- |", "  - b\n    - c\n\n  - d"), "- b\n  - c\n\n- d");
    assert_eq!(ok("> - |", "- b\n- c"), "> - b\n> - c");
    assert_eq!(ok("- [ ] |", "- [ ] b\n- [x] c"), "- [ ] b\n- [x] c");
    assert_eq!(ok("- |", "- [x] b"), "- [x] b");
    assert_eq!(ok("1. |", "1. b\n2. c"), "1. b\n2. c");
    for (t, p) in [
        ("- a|", "- b"),
        ("- |a", "- b\n- c"),
        ("|- ", "- b"),
        ("- |", "b\nc"),
        ("|", "- b"),
        ("- |", ""),
        ("- [ ] |", "- [x] b"),
        ("- |", "1. b\n2. c"),
        ("1. |", "24. Dezember 2026"),
        ("- |", "* * *"),
    ] {
        assert_eq!(paste(t, p), None, "{t:?} {p:?}");
    }
}

#[test]
fn a_pasted_list_takes_the_markers_of_the_item_and_keeps_every_text() {
    let paste = |t: &str, p: &str| {
        let at = t.find('|').expect("a caret");
        let text = t.replace('|', "");
        let new = paste_in_item(&text, at..at, p).unwrap_or_else(|| panic!("{t:?} {p:?}"));
        format!("{}{new}{}", &text[..at], &text[at..])
    };
    for (t, p, want) in [
        ("- |", "* b\n* c", "- b\n- c"),
        ("- |", "- b\n> - c", "- b\n> - c"),
        ("- |", "* b\n* * *\n* c", "- b\n* * *\n* c"),
        ("- |", "- b\n\n```\n* c\n```", "- b\n\n```\n* c\n```"),
        ("1. a\n2. |", "1. b\n2. c", "1. a\n2. b\n3. c"),
        ("3) |", "1. b\n2. c", "3) b\n4) c"),
        ("2. |", "2. b\n3. c", "2. b\n3. c"),
        ("2. |", "1. b\n24. Dezember", "2. b\n24. Dezember"),
        (
            "9. |",
            "1. b\n2. c\n   - x\n3. d",
            "9. b\n10. c\n    - x\n11. d",
        ),
        ("10. |", "1. b\n   - x", "10. b\n    - x"),
        (
            "> [!note]\n> - |",
            "- b\n\n- c",
            "> [!note]\n> - b\n>\n> - c",
        ),
        ("  - |", "- b\n\n- c", "  - b\n\n  - c"),
    ] {
        assert_eq!(paste(t, p), want, "{t:?} {p:?}");
    }
    let t = "- [ ] foo";
    let all = paste_in_item(t, 2..t.len(), "- [ ] b");
    assert_eq!(all.as_deref(), Some("[ ] b"), "the box was selected too");
}

#[test]
fn md_link_ctx() {
    fn at(t: &str) -> Option<MdLinkCtx<'_>> {
        md_link_context(t, t.len())
    }
    assert_eq!(
        at("see [readme](./REA"),
        Some(MdLinkCtx {
            start: 13,
            path: "./REA",
            heading: None,
            angle: false
        })
    );
    assert_eq!(
        at("![pic]("),
        Some(MdLinkCtx {
            start: 7,
            path: "",
            heading: None,
            angle: false
        })
    );
    assert_eq!(
        at("[a](<my no"),
        Some(MdLinkCtx {
            start: 5,
            path: "my no",
            heading: None,
            angle: true
        })
    );
    assert_eq!(
        at("[a](Plan.md#Goa"),
        Some(MdLinkCtx {
            start: 4,
            path: "Plan.md",
            heading: Some((12, "Goa")),
            angle: false
        })
    );
    assert_eq!(at("[a](my no").map(|c| c.path), Some("my no"));
    assert_eq!(at("[a](#to").map(|c| c.heading), Some(Some((5, "to"))));
    for t in [
        "[a](b) c",
        "[a](b.md \"c",
        "](x",
        "[a](https://x",
        "[a](x#y#z",
        "[a]\n(x",
    ] {
        assert_eq!(at(t), None, "{t:?}");
    }
}
