use super::*;
use std::sync::Arc;
use std::time::Duration;

const LARGE: usize = 1_000_000;
const SMALL: usize = 60_000;
const LIMIT: Duration = Duration::from_secs(30);

fn nest(open: &str, close: &str, n: usize) -> String {
    format!("{}a -> b{}", open.repeat(n), close.repeat(n))
}

fn sources(size: usize) -> Vec<(&'static str, String)> {
    let many = |s: &str| s.repeat(size / s.len());
    let list = |n: usize| format!("[{}]", vec!["a"; n].join(";"));
    let numbered = |f: fn(usize) -> String, share: usize| {
        let mut out = String::new();
        (0..)
            .map(f)
            .take_while(|t| {
                out += t;
                out.len() < size / 100 * share
            })
            .for_each(drop);
        out
    };
    vec![
        ("open groups", many("(")),
        ("open groups with arrows", many("(-> ")),
        ("groups in groups", nest("(", ")[0]", size / 6)),
        ("groups in a line", many("(a)[0] ")),
        ("open lists", many("[")),
        ("open lists with arrows", many("a -> [")),
        ("lists in a line", format!("{}c", many("[a; b] -> "))),
        ("two long lists", format!("{0} -> {0}", list(size / 4))),
        (
            "a list with a large map",
            format!("{} -> c: {{\n{}}}", list(2000), many("# x\n")),
        ),
        ("many lists", many("[a; b] -> c\n")),
        ("many parts", vec!["a"; size / 2].join(".")),
        (
            "many parts at an end",
            format!("a -> {}", vec!["b"; size / 2].join(".")),
        ),
        ("containers", nest("a: {", "}", size / 20)),
        ("stars", format!("{}a", many("*."))),
        ("globs", many("*.style.fill: red\n")),
        (
            "globs with filters",
            many("*: {&shape: circle; style.fill: red}\n"),
        ),
        (
            "filters and classes",
            numbered(
                |i| {
                    format!("classes.c{i}.shape: circle\n*: {{&shape: circle; label: {i}}}\n")
                },
                100,
            ),
        ),
        (
            "shapes and globs",
            numbered(|i| format!("s{i}: {{shape: circle}}\n"), 95)
                + &numbered(|i| format!("*.style.opacity: 0.{i}\n"), 1),
        ),
        (
            "many classes",
            numbered(|i| format!("classes.c{i}.shape: circle\n"), 95) + "*.width: 9\n",
        ),
        (
            "globs and boards",
            numbered(|i| format!("steps.s{i}.b.shape: circle\n"), 45)
                + &numbered(|i| format!("*: {{!&shape: circle; width: {i}}}\n"), 50),
        ),
        (
            "our own marks",
            "[d2-endpoints-0-\u{2063}; b] -> c\n'd2-line-\u{2063}(a -> b)[0]' -> c\na: d2-null-\u{2063}\n".into(),
        ),
        (
            "ports",
            numbered(|i| format!("a.p{i}: {{shape: port}}\nb -> a.p{i}\n"), 100),
        ),
        (
            "lines on a line",
            "a -> b\n".to_owned() + &numbered(|i| format!("(a -> b)[0] -> c{i}\n"), 95),
        ),
        (
            "a line on each line",
            numbered(|i| format!("a{i} -> b{i}\n(a{i} -> b{i})[0] -> c{i}\n"), 100),
        ),
        (
            "lines on missing lines",
            numbered(|i| format!("(x{i} -> y)[0] -> c{i}\n"), 100),
        ),
        (
            "layouts",
            "classes.g.layout: grid {gap: 3}\n".to_owned()
                + &numbered(|i| format!("c{i}: {{class: g; a -> b}}\nd{i}.layout: cycle\n"), 95),
        ),
        (
            "a class with many options",
            format!(
                "classes.g.layout: grid {{{}}}\n{}",
                numbered(|i| format!("a{i}: 1; "), 55),
                numbered(|i| format!("s{i}.class: g\n"), 40)
            ),
        ),
        (
            "a large map with many gaps",
            format!(
                "classes.g: {{layout: grid {{map: | {}|}}}}\n{}",
                "a ".repeat(size / 7),
                numbered(|i| format!("s{i}: {{class: g; layout.gap: {i}; a}}\n"), 60)
            ),
        ),
        (
            "a long key with a list",
            format!("\"{}\".{} -> b", "x".repeat(size / 2), list(size / 4)),
        ),
        (
            "a list of long names",
            format!("[{0}; {0}] -> [{1}]", "x".repeat(size / 4), vec!["b"; 500].join(";")),
        ),
        (
            "long class properties and filters",
            numbered(|i| format!("classes.{}{i}.shape: circle\n", "k".repeat(1000)), 35)

                + &many("*: {&shape: rectangle}\n")[..size / 2],
        ),
        (
            "a map for every shape",
            format!("*.layout: grid {{map: | {}|}}\n", numbered(|i| format!("a{i} "), 40))
                + &numbered(|i| format!("s{i}\n"), 55),
        ),
        (
            "a long name in the map of every shape",
            format!("*.layout: grid {{map: | \"{}\" |}}\n", "x".repeat(size / 2))
                + &numbered(|i| format!("s{i}.layout.gap: {i}\n"), 45),
        ),
        (
            "ports and deep containers",
            format!("p.q.shape: port\n{}", nest("a: {", "}", 126).replace(
                "a -> b",
                &numbered(|i| format!("b{i}: {{c}}\n"), 95),
            )),
        ),
        ("quotes", many("\"")),
        ("blocks", many("|")),
        ("a long line", many("a ")),
    ]
}

type Tool = fn(&str);

const TOOLS: [(&str, usize, Tool); 5] = [
    ("prepare", LARGE, |t| drop(prepare(t))),
    ("outline", SMALL, |t| drop(outline(t))),
    ("format", SMALL, |t| drop(format(t))),
    ("complete", LARGE, |t| drop(complete(t, t.len(), &[]))),
    ("check", LARGE, |t| {
        drop(check(t, Arc::new(|_| Err("none".into()))));
    }),
];

#[test]
fn hostile_sources_end_soon_and_without_a_crash() {
    let late = |(name, size, tool): (&str, usize, Tool)| {
        let mut late = Vec::new();
        for (what, text) in sources(size) {
            let most = if size == SMALL {
                MAX_AT_ONCE
            } else {
                MAX_BYTES
            };
            assert!(text.len() <= most, "{what}: {}", text.len());
            let (tx, done) = std::sync::mpsc::channel();
            let run = std::thread::Builder::new().stack_size(STACK);
            let run = run.spawn(move || {
                tool(&text);
                let _ = tx.send(());
            });
            assert!(run.is_ok());
            if done.recv_timeout(LIMIT).is_err() {
                late.push(format!("{what}: {name}"));
            }
        }
        late
    };
    let late: Vec<String> = std::thread::scope(|s| {
        let all = TOOLS.map(|t| s.spawn(move || late(t)));
        all.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    assert!(late.is_empty(), "{late:#?}");
}

#[test]
fn the_tools_of_the_window_need_little_stack() {
    for text in [
        nest("a: {", "}", 128),
        nest("a: {", "}", SMALL / 4),
        format!("layers: {{a: {}}}", nest("{b: ", "}", 126)),
    ] {
        for tool in [TOOLS[1].2, TOOLS[2].2] {
            let text = text.clone();
            let run = std::thread::Builder::new().stack_size(1 << 20);
            run.spawn(move || tool(&text)).unwrap().join().unwrap();
        }
    }
}

fn chain(levels: usize, files: usize) -> Opener {
    Arc::new(move |path: &str| {
        let own = path.strip_prefix('p').and_then(|p| p.strip_suffix(".d2"));
        let n: usize = own.and_then(|n| n.parse().ok()).ok_or("no number")?;
        let next = if n < files {
            format!("...@p{}", n + 1)
        } else {
            "z".into()
        };
        let (open, close) = ("a: {".repeat(levels), "}".repeat(levels));
        Ok(format!("{open}{next}{close}").into_bytes())
    })
}

fn variables(n: usize) -> String {
    let (open, close) = ("a: {".repeat(100), "}".repeat(100));
    let each = (1..=n).map(|i| format!("v{i}: {{{open}...${{v{}}}{close}}}\n", i - 1));
    let each: String = each.collect();
    format!("vars: {{\nv0: {{a: 1}}\n{each}}}\nx: {{...${{v{n}}}}}\n")
}

#[test]
fn what_nests_through_files_or_variables_is_refused_or_stopped() {
    let (imports, deep) = ("...@p1".to_owned(), "nested too deeply");
    for (what, text, open, want) in [
        ("64 files", imports.clone(), chain(0, 64), None),
        (
            "65 files",
            imports.clone(),
            chain(0, 65),
            Some("64 files at most"),
        ),
        ("a few levels", imports.clone(), chain(25, 10), None),
        ("levels", imports.clone(), chain(120, 9), Some(deep)),
        ("many levels", imports, chain(120, 60), Some("")),
        ("variables", variables(8), chain(0, 0), Some(deep)),
        ("many variables", variables(120), chain(0, 0), Some("")),
    ] {
        let tries = if want.is_some_and(|w| !w.is_empty()) {
            10
        } else {
            1
        };
        let run = std::thread::Builder::new().stack_size(STACK);
        let checks = move || {
            (0..tries)
                .map(|_| check(&text, open.clone()))
                .find(|found| !found.is_empty())
                .unwrap_or_default()
        };
        let found = run.spawn(checks).unwrap().join().unwrap();
        let wrong = found.iter().find(|p| !p.warning).map(|p| &p.message);
        match want {
            Some("") => assert!(wrong.is_some() || found.is_empty(), "{what}: {found:?}"),
            Some(want) => assert!(wrong.is_some_and(|m| m.contains(want)), "{what}: {found:?}"),
            None => assert_eq!(wrong, None, "{what}"),
        }
    }
}

#[test]
fn imported_files_have_a_size() {
    let file = |n: usize| "# nothing to see\n".repeat(n / 17).into_bytes();
    let open: Opener = Arc::new(move |_| Ok(file(600_000)));
    let said = |text: &str| check(text, open.clone());
    assert_eq!(said("a: @x\n"), []);
    let found = said("a: @x\nb: @y\n");
    let more = "larger than 1 MB in all";
    assert!(found.iter().any(|p| p.message.contains(more)), "{found:?}");
}

#[test]
fn what_is_too_large_is_named_at_its_place() {
    let said = |t: String| prepare(&t).err().unwrap_or_default();
    let parts = |n: usize| format!("x\n{}", vec!["a"; n].join("."));
    assert_eq!(said(parts(129)), "2:1: the diagram is nested too deeply");
    assert_eq!(said(parts(128)), "");
    let lists = |n: usize| "x\n[a; b] -> c\n".repeat(n);
    assert_eq!(said(lists(512)), "");
    let e = said(lists(513));
    assert!(
        e.starts_with("1026:1: too many connections from lists"),
        "{e}"
    );
    let long = format!("[a; b] -> c: |md\n{}|", "x\n".repeat(300_000));
    let e = said(long);
    assert!(e.starts_with("1:1: too many connections"), "{e}");
}

#[test]
#[ignore = "perf: cargo test --profile perf -p iron-sheets-app-core --features d2 d2_tool_times -- --ignored --nocapture"]
fn d2_tool_times() {
    for bytes in [4 << 10, 64 << 10, 1 << 20] {
        let line =
            |i: usize| format!("box{i}: Name {i} {{shape: circle; in{i} -> out{i}: says}}\n");
        let mut text = String::new();
        let mut i = 0;
        while text.len() + 80 < bytes {
            text += &line(i);
            i += 1;
        }
        for (name, _, tool) in TOOLS {
            let text = text.clone();
            let run = std::thread::Builder::new().stack_size(1 << 20);
            let best = run.spawn(move || {
                let once = |_| {
                    let t = std::time::Instant::now();
                    tool(&text);
                    t.elapsed().as_secs_f64() * 1e3
                };
                (0..5).map(once).fold(f64::MAX, f64::min)
            });
            let best = best.unwrap().join().unwrap();
            eprintln!("d2 {name} of {} KB: {best:.2} ms", bytes >> 10);
        }
    }
}

#[test]
fn a_text_with_variables_is_no_way_to_fill_the_memory_of_the_check() {
    let wide = format!("{}\n{}\n", "|".repeat(1000), "|-".repeat(999) + "|");
    let values = format!("t: {wide:?}; h: {:?}", "|\n".repeat(2500));
    let text = "|md\n${t}${h}${h}${h}${h}${h}\n\\${z}\n|";
    let why = "a text with variables cannot itself stand in a variable";
    for src in [
        format!("vars: {{{values}; v: {{p}}}}\nvars.v.a -> vars.v.b: {text}\nx: {{...${{v}}}}\n"),
        format!(
            "vars: {{{values}; v: {{p}}}}\n[vars.v.a; vars.v.p] -> vars.v.b: {text}\nx: {{...${{v}}}}\n"
        ),
        format!("vars: {{{values}; v: {{p: {text}}}}}\nx: {{...${{v}}}}\n"),
    ] {
        let got = check(&src, std::sync::Arc::new(|_| Err(String::new())));
        assert!(got.iter().any(|p| p.message.contains(why)), "{got:?}");
    }
    let many = format!("vars: {{{values}}}\n*.label: {text}\na; b\n");
    let got = check(&many, std::sync::Arc::new(|_| Err(String::new())));
    assert!(
        got.iter().any(|p| p.message.contains("table cells")),
        "{got:?}"
    );
}
