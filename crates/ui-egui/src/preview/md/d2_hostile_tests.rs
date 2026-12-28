use super::super::mermaid_render;
use super::tests::still;
use super::*;
use std::fmt::Write as _;

const FULL: usize = 60 << 10;
const TEXT: usize = 8000;

fn job(src: &str) -> Job {
    Job {
        w_pts: 800.0,
        ..still(src)
    }
}

fn outcome(src: &str) -> Result<Rendered, String> {
    mermaid_render::render(&job(src)).map_err(|e| e.msg)
}

fn beside(folder: &std::path::Path, src: &str) -> Result<[u32; 2], String> {
    let mut job = job(src);
    job.context.note = folder.join("n.md");
    let files = super::super::d2_files::with_roots(&job.context, vec![folder.into()]);
    let cancel = CancellationToken::default();
    let drawn = move || draw(&job, &Arc::new(files), (&cancel, &cancel), |_| 1.0);
    let thread = std::thread::Builder::new().stack_size(16 << 20);
    let drawn = thread.spawn(drawn).unwrap().join().unwrap();
    drawn.map(|r| r.dims)
}

fn nest(open: &str, close: &str, bytes: usize) -> String {
    let n = bytes / (open.len() + close.len());
    format!("{}a{}", open.repeat(n), close.repeat(n))
}

fn steps(indent: &str) -> String {
    let mut all = String::new();
    let mut deep = String::new();
    while all.len() + deep.len() + 8 < TEXT {
        let _ = writeln!(all, "{deep}- a");
        deep += indent;
    }
    all
}

const NESTED: &str = "a text in the diagram has too many quotes or lists in each other";
const LONG: &str = "a text in the diagram is longer than 8 kB, 1000 lines or 20000 table cells";

#[test]
fn a_text_that_nests_without_end_is_refused() {
    for (what, text) in [
        ("quotes", nest(">", "", TEXT)),
        ("spaced quotes", nest("> ", "", TEXT)),
        ("lists in one line", nest("- ", "", TEXT)),
        ("numbers in one line", nest("1. ", "", TEXT)),
        ("lists in quotes", nest("> - 1) ", "", TEXT)),
        ("lists with tabs", steps("\t")),
        ("stars", nest("**", "**", TEXT)),
        ("stars and words", nest("*a ", " a*", TEXT)),
        ("underscores", nest("__", "__", TEXT)),
        ("tags", nest("<b>", "", TEXT)),
        ("closed tags", nest("<b>", "</b>", TEXT)),
        ("tables", nest("<table><tr><td>", "</td></tr></table>", 400)),
    ] {
        let got = outcome(&format!("x: |md\n{text}\n|\n")).map(|r| r.dims);
        assert_eq!(got, Err(NESTED.into()), "{what}");
    }
}

#[test]
fn a_text_that_only_looks_nested_is_drawn() {
    for (what, text) in [
        ("brackets", nest("[", "", TEXT)),
        ("links", nest("[", "](b)", TEXT)),
        ("pictures", nest("![", "](b)", TEXT)),
        ("open pictures", nest("![", "", TEXT)),
        ("a line of stars", nest("*", "", TEXT)),
        ("a line of underscores", nest("_", "", TEXT)),
        ("tildes", nest("~", "", TEXT)),
        ("struck", nest("~~", "~~", TEXT)),
        ("stars and underscores", nest("*_", "_*", TEXT)),
        ("indented lists", steps("  ")),
        ("deep quotes", nest("> ", "", 198)),
        ("tables", nest("<table><tr><td>", "</td></tr></table>", 100)),
        (
            "a long letter",
            "> **Dear** _reader_\n\n1. one\n   - two\n\n".repeat(150),
        ),
    ] {
        let got = outcome(&format!("x: |md\n{text}\n|\n")).map(|r| r.dims);
        assert!(got.is_ok(), "{what}: {got:?}");
    }
}

#[test]
fn every_text_of_a_diagram_is_checked() {
    let quotes = nest("> ", "", TEXT);
    let deep = format!("|md\n{quotes}\n|");
    let stars = nest("*", "*", TEXT);
    for src in [
        format!("x -> y: {deep}\n"),
        format!("x: a {{tooltip: {deep}}}\n"),
        format!("x: a {{tooltip: {deep} {{near: top-center}}}}\n"),
        format!("x: a {{tooltip: \"{quotes}\"}}\n"),
        format!("x: a {{tooltip: \"data:{stars}\"}}\n"),
        format!("x: a {{annotation: {deep}}}\n"),
        format!("x: a {{annotation: \"data:{stars}\"}}\n"),
        format!("annotation: {deep}\nx\n"),
        format!("\"icon\": {deep}\n"),
        format!("layers: {{icon: {{a -> b: {deep}}}}}\n"),
        format!("x: |txt\n{quotes}\n| {{shape: rectangle}}\n"),
        format!("x\nsteps: {{1: {{x: {deep}}}}}\n"),
        format!("x -> y: {{source-arrowhead.label: {deep}}}\n"),
        format!("classes: {{c: {{label: {deep}}}}}\nx.class: c\n"),
        format!("vars: {{q: {deep}}}\nx: ${{q}}\n"),
        format!("vars: {{q: \"{quotes}\"}}\nx: |md\n${{q}}\n|\n"),
    ] {
        let got = outcome(&src).map(|r| r.dims);
        let head: String = src.chars().take(60).collect();
        assert_eq!(got, Err(NESTED.into()), "{head}");
    }
}

#[test]
fn a_text_that_nests_only_after_its_variables_are_filled_in_is_refused() {
    for (n, want) in [(2, NESTED), (8, NESTED), (130, NESTED), (140, LONG)] {
        for rest in [
            "",
            "steps: {1: {y}}\n",
            "steps: {1: {y}; 2: {z}}\n",
            "layers: {1: {y: ${q}}}\n",
        ] {
            let src = format!(
                "vars: {{q: \"{}\"}}\nx: |md\n{}\\${{z}}\n|\n{rest}",
                ">".repeat(60),
                "${q}".repeat(n)
            );
            let got = outcome(&src).map(|r| r.dims);
            assert_eq!(got, Err(want.into()), "{n} {rest}");
        }
    }
}

#[test]
fn a_text_that_would_fill_the_memory_is_refused() {
    let quoted = |line: &str, n: usize| format!("x: \"{}\"\n", line.repeat(n));
    let table = |bars: usize, rows: usize| {
        let (head, rule) = ("|".repeat(bars), "|-".repeat(bars - 2));
        format!("x: |'md\n{head}\n{rule}\n{}'|\n", "|\n".repeat(rows))
    };
    let links = |address: usize, n: usize| {
        let (to, uses) = ("b".repeat(address), "[a] ".repeat(n));
        format!("x: |md\n[a]: {to}\n\n{uses}\n|\n")
    };
    let sources = |n: usize| {
        [
            ("quoted headings", quoted(">#\\n", n)),
            ("open instructions", quoted("a<?\\n", n)),
            ("open comments", quoted("a<!--\\n", n)),
        ]
    };
    let huge = sources(FULL / 8).into_iter().chain([
        ("a wide table", table(1002, 990)),
        ("a long table", table(20, 1900)),
        ("links", links(FULL / 2, FULL / 8)),
    ]);
    for (what, src) in huge {
        let got = outcome(&src).map(|r| r.dims);
        assert_eq!(got, Err(LONG.into()), "{what}");
    }
    let largest = sources(998).into_iter().chain([
        ("a wide table", table(1002, 16)),
        ("a long table", table(20, 990)),
        ("links", links(TEXT / 8, TEXT / 8)),
    ]);
    for (what, src) in largest {
        let got = outcome(&src).map(|r| r.dims);
        assert!(got.is_ok(), "{what}: {got:?}");
    }
}

#[test]
fn a_picture_in_its_address_is_no_text() {
    let picture = format!("data:image/png;base64,{}", "iVBORw0KGgo".repeat(3000));
    let got = outcome(&format!("x: {{icon: \"{picture}\"}}\n")).map(|r| r.dims);
    assert!(got.is_ok(), "{got:?}");
    let got = outcome(&format!("x: {{tooltip: \"{picture}\"}}\n")).map(|r| r.dims);
    assert_eq!(got, Err(LONG.into()));
}

#[test]
fn a_text_of_many_shapes_can_hold_variables_but_not_in_an_import() {
    let d = tempfile::tempdir().unwrap();
    let import = |src: &str| {
        std::fs::write(d.path().join("part.d2"), src).unwrap();
        beside(d.path(), "...@part\n")
    };
    for shapes in ["x -> y -> z", "x; y; *.tooltip"] {
        let src =
            |v: &str| format!("vars: {{v: \"{v}\"}}\n{shapes}: |md ${{v}}, from `${{v}}` |\n");
        let got = outcome(&src("1.0")).map(|r| r.dims);
        assert!(got.is_ok(), "{shapes}: {got:?}");
        let got = outcome(&src(&"a ".repeat(TEXT / 2 + 100))).map(|r| r.dims);
        assert_eq!(got, Err(LONG.into()), "{shapes}");
        let got = import(&src("1.0")).unwrap_err();
        let why = "a text with variables in an imported file cannot belong to several shapes";
        assert!(got.contains(why), "{shapes}: {got}");
    }
    assert!(import("vars: {v: 1}\nx: |md ${v}, from `${v}` |\n").is_ok());
}

#[test]
fn a_text_with_variables_cannot_itself_stand_in_a_variable() {
    let why = "a text with variables cannot itself stand in a variable";
    let table = format!("{}\n{}\n", "|".repeat(51), "|-".repeat(50) + "|");
    let rows = "|\n".repeat(200);
    let text = "|md\n${t}${h}\n\\${z}\n|";
    let values = format!("vars: {{t: {table:?}; h: {rows:?}}}\n");
    for src in [
        format!("vars: {{v: {{p: {{label: {text}}}}}}}\na: {{...${{v}}}}\n"),
        format!("vars: {{v: {{label: {text}}}}}\na: ${{v}} {{y: 1}}\n"),
        format!("vars.note: {text}\na: ${{note}}\n"),
        format!("steps: {{1: {{Vars: {{note: {text}}}; a: ${{note}}}}}}\n"),
        format!("vars.v.a -> vars.v.b: {text}\nx: {{...${{v}}}}\n"),
        format!("vars.v.a -> vars.v.b: {{label: {text}}}\nx: {{...${{v}}}}\n"),
        format!("vars.v.a -> vars.v.b\n(vars.v.a -> vars.v.b)[0]: {text}\nx: {{...${{v}}}}\n"),
        format!("q: {{_.vars.v.a -> _.vars.v.b: {text}}}\nx: {{...${{v}}}}\n"),
    ] {
        let got = outcome(&format!("{values}{src}")).map(|r| r.dims);
        assert_eq!(got, Err(why.into()), "{src}");
    }
    for ends in [
        "[vars.v.a; vars.v.c] -> vars.v.b",
        "vars.v.b -> [vars.v.a; vars.v.c]",
        "vars.v.p -> [\n  vars.v.a\n  vars.v.c\n]",
        "vars.v.* -> vars.v.b",
        "vars.v.b -> vars.v.*",
        "vars.** -> vars.v.b",
        "\"vars\".v.p -> VARS.v.b",
        "v*rs.v.p -> vars.v.b",
        "v*rs.v.p -> v*rs.v.b",
        "*.v.p -> *.v.b",
        "**.p -> **.b",
        "***.p -> ***.b",
        "(vars.v.p -> vars.v.b)[*]",
        "(vars.v.* -> vars.v.*)[*]",
        "(** -> **)[*]",
        "(*** -> ***)[*]",
        "v*rs.v.p",
        "**.p",
        "***.p",
        "*.v.*",
    ] {
        for value in [
            text.to_string(),
            format!("{{label: {text}}}"),
            format!("{{tooltip: {text}}}"),
        ] {
            let src =
                format!("vars: {{v: {{p; b; p -> b}}}}\n{ends}: {value}\nx: {{...${{v}}}}\nw\n");
            let got = outcome(&format!("{values}{src}")).map(|r| r.dims);
            if ends.to_lowercase().contains("vars") {
                assert_eq!(got, Err(why.into()), "{src}");
            }
            let wide = format!("{}\n{}\n", "|".repeat(1000), "|-".repeat(999) + "|");
            let far = format!("vars: {{t: {wide:?}; h: {:?}}}\n", "|\n".repeat(2500));
            let got = outcome(&format!(
                "{far}{}",
                src.replace("${h}", "${h}${h}${h}${h}${h}")
            ));
            let got = got.map(|r| r.dims);
            assert!(
                got == Err(why.into()) || got == Err(LONG.into()) || got.is_ok_and(|d| d[0] < 400),
                "{src}"
            );
        }
    }
    assert!(outcome("vars: {note: |md **bold** |}\na: ${note}\n").is_ok());
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("part.d2"), format!("label: {text}\n")).unwrap();
    std::fs::write(d.path().join("plain.d2"), "label: |md **bold** |\n").unwrap();
    for src in [
        "vars: {v: @part}\na: {...${v}}\n",
        "vars: {v: {...@part}}\na: ${v} {y: 1}\n",
        "b: @part\nvars: {v: @plain}\na: {...${v}}\n",
        "vars.v.a -> vars.v.b: {...@part}\nx: {...${v}}\n",
    ] {
        let got = beside(d.path(), &format!("{values}{src}")).unwrap_err();
        assert!(got.contains(why), "{src}: {got}");
    }
    let got = beside(d.path(), "vars: {v: @plain}\na: {...${v}}\n");
    assert!(got.is_ok(), "{got:?}");
}

#[test]
fn the_texts_of_a_diagram_have_a_limit_in_all_also_with_imports() {
    let texts = |name: &str, n: usize| {
        let lines = ("a ".repeat(38) + " \n").repeat(100);
        let text = |i: usize| format!("{name}{i}: |md\n{name}{i} {lines}\n|\n");
        (0..n).map(text).collect::<String>()
    };
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("part.d2"), texts("p", 2)).unwrap();
    let got = beside(d.path(), &texts("m", 3));
    assert!(got.is_ok(), "{got:?}");
    let got = beside(d.path(), &format!("...@part\n{}", texts("m", 3)));
    let why = "the texts and tables in the diagram are longer than 32 kB in all";
    assert_eq!(got, Err(why.into()));
}

#[test]
fn a_code_label_is_as_long_as_a_text_and_plain_when_colouring_it_takes_too_long() {
    let code = |language: &str, text: String| {
        let got = outcome(&format!("x -> y: |`{language}\n{text}\n`|\n"));
        got.map(|r| r.dims)
    };
    let got = code("go", "x += 1; ".repeat(1000));
    assert!(got.is_ok(), "{got:?}");
    assert_eq!(code("go", "x += 1; ".repeat(1100)), Err(LONG.into()));
    let began = std::time::Instant::now();
    let got = code("objectpascal", "0".repeat(TEXT));
    assert!(got.is_ok(), "{got:?}");
    let took = began.elapsed();
    assert!(took < Duration::from_secs(5), "{took:?}");
}

#[test]
fn slow_code_labels_used_twice_share_one_time_limit() {
    let mut src = String::new();
    for i in 0..24 {
        let code = format!("|`objectpascal\n{}\n`|", "0".repeat(440 + 2 * i));
        let _ = writeln!(src, "a{i}: {code}\nb{i}: {code}");
    }
    let began = std::time::Instant::now();
    let got = outcome(&src).map(|r| r.dims);
    let took = began.elapsed();
    assert!(got.is_ok(), "{took:?}: {got:?}");
    assert!(took < Duration::from_secs(5), "{took:?}");
}

#[test]
fn a_code_label_is_no_markdown() {
    for (tag, text) in [
        ("html", nest("<table><tr><td>", "</td></tr></table>", 1000)),
        ("json", nest("[", "]", 4000)),
        ("yaml", steps("  ")),
    ] {
        let got = outcome(&format!("x: |`{tag}\n{text}\n`|\n")).map(|r| r.dims);
        assert!(got.is_ok(), "{tag}: {got:?}");
    }
}

#[test]
fn a_formula_that_would_never_end_is_refused() {
    for (a, z) in [("{", "}^2"), (r"\left(", r"\right)"), ("x_{", "}")] {
        let tex = format!("|latex\n{}x{}\n|", a.repeat(40), z.repeat(40));
        for src in [
            format!("x: {tex}\n"),
            format!("\"icon\": {tex}\n"),
            format!("layers: {{icon: {{a -> b: {tex}}}}}\n"),
        ] {
            let got = outcome(&src).map(|r| r.dims);
            let why = "a formula in the diagram is nested too deeply";
            assert_eq!(got, Err(why.into()), "{a}");
        }
    }
    assert!(outcome("x: |latex\n\\left(\\frac{a^2}{b_1}\\right)^{2}\n|\n").is_ok());
}

#[test]
fn a_key_of_many_parts_is_refused_also_in_an_import() {
    let why = "the diagram is nested too deeply";
    let dots = |n: usize| vec!["a"; n].join(".");
    for src in [dots(FULL / 2), format!("{} -> b", dots(FULL / 2 - 4))] {
        let got = outcome(&src).map(|r| r.dims).unwrap_err();
        assert!(got.ends_with(why), "{got}");
    }
    assert!(outcome(&dots(40)).is_ok());
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("part.d2"), dots(500_000)).unwrap();
    let got = beside(d.path(), "...@part\n").unwrap_err();
    assert!(got.contains(why), "{got}");
}

#[test]
fn many_shapes_below_long_names_are_refused() {
    let inside = |inner: String| {
        let open = format!("\"{}\": {{", "k".repeat(500));
        format!("{}{inner}{}\n", open.repeat(60), "}".repeat(60))
    };
    let shapes = |n| (0..n).map(|i| format!("a{i};")).collect::<String>();
    let rows = |n| (0..n).map(|i| format!("a{i}: int;")).collect::<String>();
    let got = outcome(&inside(shapes(10))).map(|r| r.dims);
    assert!(got.is_ok(), "{got:?}");
    for (what, inner) in [
        ("shapes", shapes(200)),
        ("rows", format!("x: {{shape: sql_table; {}}}", rows(200))),
        ("lines", "a -> b;".repeat(200)),
    ] {
        let got = outcome(&inside(inner)).map(|r| r.dims);
        assert_eq!(
            got,
            Err("the diagram has too many or too long names".into()),
            "{what}"
        );
    }
    let styled = "*.style: {fill: red; stroke: blue; opacity: 0.5; bold: true}";
    let got = outcome(&format!("{}\n{styled}\n", shapes(900))).map(|r| r.dims);
    assert!(got.is_ok(), "{got:?}");
}

#[test]
fn maps_and_lists_without_end_are_refused_also_in_an_import() {
    let d = tempfile::tempdir().unwrap();
    for (what, open, close) in [
        ("maps", "a: {", "}"),
        ("open maps", "a: {", ""),
        ("boards", "layers: {a: {", "}}"),
        ("lists", "[", "]"),
        ("open lists", "[", ""),
        ("lists in maps", "a: [{", "}]"),
    ] {
        let src = |bytes| {
            let head = if open == "[" { "a: " } else { "" };
            format!("{head}{}\n", nest(open, close, bytes))
        };
        let got = outcome(&src(FULL)).map(|r| r.dims);
        assert!(got.is_err(), "{what}: {got:?}");
        std::fs::write(d.path().join("part.d2"), src(1 << 19)).unwrap();
        let got = beside(d.path(), "...@part\n");
        assert!(got.is_err(), "{what} in an import: {got:?}");
    }
    let colons = format!("x: {}\n", nest("a: [", "]", 1000));
    assert!(outcome(&colons).is_ok(), "one long label is no list");
}

#[test]
fn links_to_scripts_and_local_files_are_dropped() {
    let own = |url: &str| {
        let src = format!("a: {{link: \"{url}\"}}\nc\na -> c: {{link: \"{url}\"}}\n");
        let r = match outcome(&src) {
            Ok(r) => r,
            Err(e) => {
                assert!(e.contains("unsafe URL"), "{url}: {e}");
                return 0;
            }
        };
        let links = r.text.spots.iter().filter(|s| s.link.is_some()).count();
        links + r.text.labels.iter().filter(|l| l.link.is_some()).count()
    };
    for url in [
        "javascript:alert(1)",
        "JavaScript:alert(1)",
        " javascript:alert(1)",
        "vbscript:x",
        "data:text/html,x",
        "file:///etc/passwd",
    ] {
        assert_eq!(own(url), 0, "{url}");
    }
    assert!(own("https://example.com") > 0);
}

#[test]
fn imports_have_a_number_and_a_size() {
    let t = tempfile::tempdir().unwrap();
    let part = |name: String, text: &str| std::fs::write(t.path().join(name), text).unwrap();
    (0..65).for_each(|i| part(format!("p{i}.d2"), "x\n"));
    let long = format!(
        "x\n{}",
        "# a line that says nothing at all\n".repeat(18_000)
    );
    (0..2).for_each(|i| part(format!("long{i}.d2"), &long));
    let many = |n: usize| (0..n).map(|i| format!("a{i}: @p{i}\n")).collect::<String>();
    assert!(beside(t.path(), &many(64)).is_ok());
    let e = beside(t.path(), &many(65)).unwrap_err();
    assert!(
        e.contains("\"p64.d2\": a diagram can import 64 files at most"),
        "{e}"
    );
    assert!(beside(t.path(), "a: @long0\n").is_ok());
    let e = beside(t.path(), "a: @long0\nb: @long1\n").unwrap_err();
    assert!(
        e.contains("\"long1.d2\": the imported files are larger than 1 MB"),
        "{e}"
    );
    let gone = format!("{}z: @gone\n", many(64));
    let e = beside(t.path(), &gone).unwrap_err();
    assert!(
        e.contains("64 files at most"),
        "read before it was counted: {e}"
    );
}

#[test]
fn a_diagram_with_far_too_many_lines_ends_when_it_is_stopped() {
    let list = |n: usize, one: &dyn Fn(usize) -> String| (0..n).map(one).collect::<String>();
    let ports = list(2000, &|i| format!("p{i};"));
    let tied = list(200, &|i| format!("x.p{i} -> b;"));
    let own = "x -> x;".repeat(3000);
    let lines = "x -> b;".repeat(3000);
    let past = "a -> c;".repeat(6000);
    let loops = "a -> a;".repeat(6000);
    let sources = [
        (
            "own lines",
            format!("grid-rows: 1\nx: {{*: {{shape: port; shape.side: right}}; {ports}}}\n{own}\n"),
        ),
        (
            "lines",
            format!(
                "grid-rows: 1\nx: {{*: {{shape: port; shape.side: right}}; {ports}}}\n{lines}\n"
            ),
        ),
        (
            "lines on ports",
            format!(
                "grid-rows: 1\nx: {{*: {{shape: port; shape.side: right}}; {ports}}}\n{tied}\n{lines}\n"
            ),
        ),
        (
            "a shape between",
            format!("layout: grid {{map: | a b c |}}\nb\n{past}\n"),
        ),
        (
            "loops in a map",
            format!("layout: grid {{map: | a b |}}\nb\n{loops}\n"),
        ),
    ];
    let stopped = |what: &'static str, src: String| {
        let cancel = CancellationToken::default();
        let stop = cancel.clone();
        let drawn = std::thread::Builder::new().stack_size(16 << 20);
        let drawn = drawn.spawn(move || {
            let job = job(&src);
            let files = super::super::d2_files::with_roots(&job.context, Vec::new());
            let _ = draw(&job, &Arc::new(files), (&stop, &stop), |_| 1.0);
        });
        (what, cancel, drawn.unwrap())
    };
    let all = sources.map(|(what, src)| stopped(what, src));
    std::thread::sleep(Duration::from_secs(8));
    all.iter().for_each(|(_, cancel, _)| cancel.expire());
    let end = Instant::now() + Duration::from_secs(3);
    for (what, _, drawn) in all {
        while !drawn.is_finished() {
            assert!(Instant::now() < end, "{what} goes on");
            std::thread::sleep(Duration::from_millis(20));
        }
        drawn.join().unwrap();
    }
}
