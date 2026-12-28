use crate::engine::{harness, tmp_dir};
use iron_sheets_core::typst_paths::{find, placed, reference, scan};
use std::collections::BTreeSet;
use typst_syntax::{LinkedNode, Source, SyntaxKind};

const FIRST: &[&str] = &[
    "image",
    "read",
    "csv",
    "json",
    "toml",
    "yaml",
    "cbor",
    "xml",
    "plugin",
    "embed",
    "attach",
    "path",
    "bibliography",
    "link",
];

const GAPS: &[(&str, &str)] = &[
    ("a choice", r#"#image(if a { "a.png" } else { "b.png" })"#),
    ("a list handed over", r#"#("a.png", "b.png").map(image)"#),
    ("spread arguments", r#"#image(..("a.png",))"#),
    (
        "a function of the user",
        r#"#let fig(p) = image(p); #fig("a.png")"#,
    ),
];

fn callee(node: &LinkedNode) -> String {
    let idents: Vec<String> = match node.kind() {
        SyntaxKind::Ident => vec![node.leaf_text().to_string()],
        SyntaxKind::FieldAccess => node
            .children()
            .filter(|c| !c.kind().is_trivia() && c.kind() != SyntaxKind::Dot)
            .map(|c| callee(&c))
            .collect(),
        _ => Vec::new(),
    };
    let with = idents.len() > 1 && idents.last().is_some_and(|n| n == "with");
    let at = idents.len().checked_sub(1 + usize::from(with));
    at.map(|i| idents[i].clone()).unwrap_or_default()
}

fn parts<'a>(node: &LinkedNode<'a>) -> Vec<LinkedNode<'a>> {
    let mark = |k: SyntaxKind| {
        k.is_trivia()
            || matches!(
                k,
                SyntaxKind::LeftParen
                    | SyntaxKind::RightParen
                    | SyntaxKind::Comma
                    | SyntaxKind::Colon
            )
    };
    node.children().filter(|c| !mark(c.kind())).collect()
}

fn strings(node: &LinkedNode, out: &mut BTreeSet<(usize, usize)>) {
    match node.kind() {
        SyntaxKind::Str => {
            let r = node.range();
            let inner = &node.leaf_text()[1..r.len() - 1];
            if !inner.is_empty() && !inner.contains("://") {
                out.insert((r.start + 1, r.end - 1));
            }
        }
        SyntaxKind::Parenthesized | SyntaxKind::Array => {
            parts(node).iter().for_each(|c| strings(c, out));
        }
        _ => {}
    }
}

fn wanted(node: &LinkedNode, out: &mut BTreeSet<(usize, usize)>) {
    let below = parts(node);
    match node.kind() {
        SyntaxKind::ModuleImport | SyntaxKind::ModuleInclude => {
            let source = below
                .iter()
                .find(|c| !matches!(c.kind(), SyntaxKind::Import | SyntaxKind::Include));
            if let Some(s) = source.filter(|s| !s.leaf_text().starts_with("\"@")) {
                strings(s, out);
            }
        }
        SyntaxKind::FuncCall if below.len() == 2 => {
            let name = callee(&below[0]);
            let args = parts(&below[1]);
            let named = |k| matches!(k, SyntaxKind::Named | SyntaxKind::Spread);
            let first = args.iter().find(|a| !named(a.kind()));
            if let Some(a) = first.filter(|_| FIRST.contains(&name.as_str())) {
                strings(a, out);
            }
            if matches!(name.as_str(), "raw" | "cite" | "bibliography") {
                for a in args.iter().filter(|a| a.kind() == SyntaxKind::Named) {
                    let pair = parts(a);
                    let key = pair[0].leaf_text().as_str();
                    if matches!(key, "theme" | "syntaxes" | "style") {
                        strings(&pair[1], out);
                    }
                }
            }
        }
        SyntaxKind::SetRule => {
            let name = callee(&below[1]);
            for a in below.iter().filter(|c| c.kind() == SyntaxKind::Args) {
                for a in parts(a).iter().filter(|a| a.kind() == SyntaxKind::Named) {
                    let pair = parts(a);
                    let key = pair[0].leaf_text().as_str();
                    if matches!(name.as_str(), "raw" | "cite" | "bibliography")
                        && matches!(key, "theme" | "syntaxes" | "style")
                    {
                        strings(&pair[1], out);
                    }
                }
            }
        }
        _ => {}
    }
    node.children().for_each(|c| wanted(&c, out));
}

fn aliases(node: &LinkedNode, out: &mut BTreeSet<(usize, usize)>) {
    let below = parts(node);
    let whole = !node.children().any(|c| c.kind() == SyntaxKind::Colon);
    if node.kind() == SyntaxKind::ModuleImport && whole && below[1].kind() == SyntaxKind::Str {
        let end = below[1].range().end;
        let name = below.iter().find(|c| c.kind() == SyntaxKind::Ident);
        if !below[1].leaf_text().starts_with("\"@") {
            out.insert((end, name.map_or(end, |n| n.range().end)));
        }
    }
    node.children().for_each(|c| aliases(&c, out));
}

fn broken(text: &str) -> bool {
    !Source::detached(text)
        .root()
        .errors_and_warnings()
        .0
        .is_empty()
}

fn differs(text: &str) -> Option<String> {
    let source = Source::detached(text);
    if broken(text) {
        return None;
    }
    let mut tree = BTreeSet::new();
    wanted(&LinkedNode::new(source.root()), &mut tree);
    let mut names = BTreeSet::new();
    aliases(&LinkedNode::new(source.root()), &mut names);
    let all = find(text);
    if all.unclosed {
        return Some(format!(
            "{text:?}\n  is taken for a note with an open bracket"
        ));
    }
    let renamed: BTreeSet<_> = (all.imports.iter())
        .map(|i| (i.alias.start, i.alias.end))
        .collect();
    if renamed != names {
        return Some(format!("{text:?}\n  names {renamed:?}, not {names:?}"));
    }
    let found: BTreeSet<_> = all
        .args
        .into_iter()
        .filter(|f| !f.1.built)
        .map(|f| (f.0.start, f.0.end))
        .collect();
    let show = |s: &BTreeSet<(usize, usize)>, o: &BTreeSet<(usize, usize)>| {
        s.difference(o)
            .map(|&(a, b)| format!("{a}:{}", &text[a..b]))
            .collect::<Vec<_>>()
    };
    (tree != found).then(|| {
        format!(
            "{text:?}\n  wrongly found {:?}\n  missed {:?}",
            show(&found, &tree),
            show(&tree, &found)
        )
    })
}

fn report(kind: &str, checked: usize, bad: Vec<String>) {
    println!("{kind}: {checked} sources compared, {} differ", bad.len());
    let mut bad = bad;
    bad.sort_by_key(String::len);
    bad.truncate(12);
    assert!(bad.is_empty(), "{kind}\n{}", bad.join("\n"));
}

#[test]
fn the_scanner_and_the_parser_agree_on_nasty_sources() {
    let list = [
        r#"#if draft [Draft] The call image("a.png") is shown."#,
        r#"#context { x } read("a.png")"#,
        "#if draft [Draft] a 5\" pipe\n#image(\"a.png\")\n#image(\"b.png\")",
        "#context counter(page).display() of 5\" x\n#include \"ch/a.typ\"",
        "$ x #if b [y] $\nHe said \"hi\n#image(\"a.png\")",
        "#if a [b] (see\nimage(\"a.png\") #image(\"b.png\")",
        r#"#if a == [x] [y] else if b {c} else [d] image("a.png") #image("b.png")"#,
        r#"#if f[a] [b] read("a.png")"#,
        r#"#if (a) [b] elsewhere image("a.png")"#,
        "#for (k, v) in d.pairs() [#k: #v] image(\"a.png\") 5\" #image(\"b.png\")",
        "#for x in (1, 2) {x} read(\"a.png\")",
        "#while i < 3 { i += 1 } 5\"\n#image(\"b.png\")",
        r#"#context if a [b] image("a.png")"#,
        r#"#context [b] image("a.png")"#,
        r#"#context text.size image("a.png")"#,
        r#"#context include "b.typ"; image("a.png")"#,
        r#"#let x = if a [b] else [c]; image("a.png")"#,
        "#let x = if a [b]\nelse image(\"a.png\")",
        "#set text(red) if a; image(\"a.png\")",
        r#"#if x == <a> [b] image("a.png")"#,
        r#"#if "x" in ("a", "b") [b] image("a.png")"#,
        r#"#if if a {b} else {c} [d] image("a.png")"#,
        r#"#if not a and b or c [d] image("a.png")"#,
        r#"#"x".len() image("a.png")"#,
        r#"#{x}[y] image("a.png")"#,
        r#"#$x$ image("a.png")"#,
        r#"#`x` image("a.png")"#,
        r#"#5pt image("a.png")"#,
        r#"#x/**/(image("a.png"))"#,
        r#"#x (image("a.png"))"#,
        r#"#x. image("a.png")"#,
        r#"#x.include("a.png")"#,
        r#"#x.if [b] image("a.png")"#,
        r#"See “#x” image("a.png") #image("b.png")"#,
        r#"#x.“image("a.png")” #image("b.png")"#,
        r#"https://x.org/a_(b)//c #image("a.png")"#,
        r#"[https://x.org/a] #image("a.png")"#,
        r#"(https://x.org/a) // #image("a.png")"#,
        r#"#image("a.png") // #image("b.png")"#,
        r#"/*/ image */ #image("b.png")"#,
        r#"#image.with("a.png") #std.image.with("b.png")()"#,
        r#"#image("a.png".trim())"#,
        r#"#image(("a.png"))"#,
        r#"#import "a.typ": b, c as d"#,
        r#"#import "a.typ" as b: *; image("b.png")"#,
        r#"#import "@preview/x:1.0.0": *"#,
        "#{\n  import \"a.typ\": (\n    x,\n  )\n  include \"b.typ\"\n}",
        "#show heading: it => [5\" #it]\n#show: doc => { image(\"a.png\"); doc }",
        "#show <a>: set text(red)\n#image(\"a.png\")",
        "= 5\" [#image(\"a.png\")]\n- \"#read(\"b.txt\")\"",
        "$ \"5 #x\" #image(\"a.png\") f(\"b.png\") image(\"c.png\") $",
        "$ a \\$ \" \\\" \" $ #image(\"a.png\")",
        "```typ #image(\"a.png\")``` `` #image(\"b.png\")",
        "#raw(\"a.txt\", theme: \"t.tmTheme\") #raw(theme: (\"x\"), \"b\")",
        "#set raw(syntaxes: (\"a.yaml\", \"b.yaml\")); \"image(\"c.png\")\"",
        "#cite(<a>, style: \"own.csl\") #bibliography((\"a.bib\", \"b.yml\"), style: \"c.csl\")",
        "#link(\"a.md\")[5\" image(\"a.png\")] #link(\"https://x.org\")",
        "#figure(\n  image(\"a.png\", width: 80%),\n  caption: [A \"5\" b],\n) <fig>\n@fig[p. \"x\"]",
        "#let (a, b) = (json(\"a.json\"), csv(\"b.csv\"))\n#a.b \"image(\"c.png\")\"",
        "#let f(x, y: image(\"a.png\")) = { return x }\n#f(1)[\"image(\"b.png\")]",
        "#table(columns: 2, ..csv(\"a.csv\").flatten()) \"image(\"b.png\")",
        "#set page(header: context [#counter(page).display() of 5\"], margin: 1cm)\n#image(\"a.png\")",
        "#set page(background: image(\"a.png\"))\n#show \"x\": image(\"b.png\")",
        "#show regex(\"\\\"\"): [x]\n#image(\"a.png\")",
        "#let data = toml(\"a.toml\"); #for (a, b) in data [\n  + #a \"5\n] #xml(\"b.xml\")",
        "#let img = read(\"a.svg\", encoding: none)\n#image(bytes(img)) #image(plugin(\"p.wasm\").x())",
        "#context {\n  let x = query(<a>)\n  if x.len() > 0 [5\"] else { image(\"a.png\") }\n} image(\"b.png\")",
    ];
    let bad = list.iter().filter_map(|t| differs(t)).collect();
    report("list", list.len(), bad);
    for t in list {
        assert!(!broken(t), "not valid: {t}");
    }
}

#[test]
fn known_gaps_are_still_gaps() {
    for (name, text) in GAPS {
        assert!(!broken(text), "{name}");
        let plain = scan(text).iter().any(|f| !f.1.built);
        assert!(!plain, "no gap any more, take it off the list: {name}");
    }
}

struct Gen {
    seed: u64,
    n: u32,
}

impl Gen {
    fn below(&mut self, n: usize) -> usize {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed >> 20) as usize % n
    }

    fn of<'a>(&mut self, list: &[&'a str]) -> &'a str {
        list[self.below(list.len())]
    }

    fn file(&mut self) -> String {
        self.n += 1;
        let odd = self.of(&[
            "", "", "a b", "\\\"", "ü", "#", "[", "(", "//x", "$", "\\u{e4}",
        ]);
        format!("\"{odd}{}.png\"", self.n)
    }

    fn gap(&mut self) -> &'static str {
        self.of(&["", "", "", " ", "/* \" ( */", " /**/ "])
    }

    fn call(&mut self, d: u32) -> String {
        let (file, gap) = (self.file(), self.gap());
        let name = self.of(&[
            "image",
            "read",
            "std.image",
            "json",
            "link",
            "image.with",
            "f",
        ]);
        let rest = match self.below(5) {
            0 => format!(", width: {}", self.expr(d)),
            1 => format!(", {}", self.expr(d)),
            2 => ",".into(),
            _ => String::new(),
        };
        let body = if self.below(5) == 0 {
            self.block(d)
        } else {
            String::new()
        };
        format!("{name}({gap}{file}{gap}{rest}){body}")
    }

    fn block(&mut self, d: u32) -> String {
        format!("[{}]", self.markup(d))
    }

    fn braces(&mut self, d: u32) -> String {
        let n = self.below(3);
        let list: Vec<_> = (0..n).map(|_| self.statement(d)).collect();
        let sep = self.of(&["; ", "\n"]);
        format!("{{ {} }}", list.join(sep))
    }

    fn body(&mut self, d: u32) -> String {
        if self.below(2) == 0 {
            self.block(d)
        } else {
            self.braces(d)
        }
    }

    fn choice(&mut self, d: u32) -> String {
        let mut out = format!("if {} {}", self.expr(d), self.body(d));
        if self.below(3) == 0 {
            out += &format!(" else if {} {}", self.expr(d), self.body(d));
        }
        if self.below(2) == 0 {
            out += &format!("{}else {}", self.of(&[" ", "", " /*\"*/ "]), self.body(d));
        }
        out
    }

    fn loops(&mut self, d: u32) -> String {
        let head = self.of(&["for x in", "for (a, b) in", "while", "for _ in"]);
        format!("{head} {} {}", self.expr(d), self.body(d))
    }

    fn expr(&mut self, d: u32) -> String {
        if d == 0 {
            return self
                .of(&[
                    "x", "1", "2.5em", "50%", "none", "\"5\"", "a.b", "<l>", "-1", "`\"`", "$x$",
                    "()",
                ])
                .into();
        }
        let d = d - 1;
        match self.below(14) {
            0 | 1 => self.call(d),
            2 => format!(
                "{} {} {}",
                self.expr(d),
                self.of(&["+", "==", "and", "in", "not in", "<", "*"]),
                self.expr(0)
            ),
            3 => format!("not {}", self.expr(d)),
            4 => format!("({}, {})", self.expr(d), self.expr(d)),
            5 => format!("(k: {}, \"image(\": {})", self.expr(d), self.expr(d)),
            6 => self.block(d),
            7 => self.braces(d),
            8 => self.choice(d),
            9 => format!("context {}", self.expr(d)),
            10 => format!("f({}){}", self.expr(d), self.block(d)),
            11 => format!("({})", self.expr(d)),
            12 => format!("${}$", self.math(d)),
            _ => format!("(x, y: {}) => {}", self.expr(d), self.expr(d)),
        }
    }

    fn statement(&mut self, d: u32) -> String {
        match self.below(12) {
            0 => format!("let x = {}", self.expr(d)),
            11 => format!("import {}", self.file()),
            9 => format!("let (a, b) = {}", self.expr(d)),
            10 => format!("return {}", self.expr(d)),
            1 => format!("let f(a, b: {}) = {}", self.expr(d), self.expr(d)),
            2 => format!("set text(size: {})", self.expr(d)),
            3 => format!("set f(x) if {}", self.expr(d)),
            4 => format!("show heading: {}", self.expr(d)),
            5 => format!(
                "import {}: {}",
                self.file(),
                self.of(&["a", "*", "a, b as c", "(a, b)"])
            ),
            6 => format!("import {} as m", self.file()),
            7 => format!("include {}", self.file()),
            _ => self.expr(d),
        }
    }

    fn math(&mut self, d: u32) -> String {
        let one = match self.below(5) {
            0 => format!("#{}", self.atom(d)),
            1 => "\"5 $ #x\"".into(),
            2 => "vec(1, \"image(\") / 2".into(),
            _ => "x^2 \\ y".into(),
        };
        format!(" {one} ")
    }

    fn atom(&mut self, d: u32) -> String {
        match self.below(9) {
            0 | 1 => self.call(d),
            2 => format!("x.f({})", self.expr(d)),
            3 => self.choice(d),
            4 => self.loops(d),
            5 => format!("context {}", self.atom(d.saturating_sub(1))),
            6 => format!("({})", self.expr(d)),
            7 => self.body(d),
            _ => self.of(&["x", "a.b", "\"5\"", "1pt", "`\"`", "$x$"]).into(),
        }
    }

    fn markup(&mut self, d: u32) -> String {
        let mut out = String::new();
        for _ in 0..=self.below(4) {
            let d = d.saturating_sub(1);
            let part = match self.below(16) {
                0..=3 if d > 0 => format!("#{}", self.atom(d)),
                4 | 5 if d > 0 => format!(
                    "#{}{}",
                    self.statement(d),
                    self.of(&["\n", ";", " ;", " // \"\n"])
                ),
                6 if d > 0 => format!("${}$", self.math(d)),
                7 => "\n#image(\"real.png\")\n".into(),
                8 => " image(\"prose.png\") ".into(),
                9 => " 5\" ".into(),
                10 => "\n= Head \"\n".into(),
                11 => " https://x.org/(a)//b ".into(),
                12 => " `#image(\"raw.png\")` ".into(),
                13 => " \\#image(\"esc.png\") \\\" ".into(),
                14 => "\n// 5\" #x(\n".into(),
                _ => self
                    .of(&[
                        " (see ", " a) ", " .b ", " else ", "\n", " [x] ", " {", "} ", " ü ", " ; ",
                    ])
                    .into(),
            };
            out += &part;
        }
        out
    }
}

#[test]
fn the_scanner_and_the_parser_agree_on_generated_sources() {
    let (mut checked, mut bad) = (0, Vec::new());
    for seed in 1..=40_000u64 {
        let mut g = Gen {
            seed: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15),
            n: 0,
        };
        let text = g.markup(4);
        if broken(&text) {
            continue;
        }
        checked += 1;
        bad.extend(differs(&text));
    }
    assert!(checked > 10_000, "too few valid sources: {checked}");
    report("generated", checked, bad);
}

#[test]
fn prose_of_a_broken_source_is_almost_never_taken_for_a_path() {
    let (mut checked, mut named, mut bad) = (0, 0, Vec::new());
    for seed in 1..=20_000u64 {
        let mut g = Gen {
            seed: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15),
            n: 0,
        };
        let mut text = g.markup(4);
        if text.is_empty() || broken(&text) {
            continue;
        }
        let at = g.below(text.len());
        let Some(at) = (at..text.len()).find(|&i| text.is_char_boundary(i)) else {
            continue;
        };
        text.remove(at);
        if !broken(&text) {
            continue;
        }
        checked += 1;
        let found = find(&text);
        let prose = |t: &str| ["prose.png", "raw.png", "esc.png"].contains(&t);
        if found.args.iter().any(|(_, a)| prose(&a.target)) {
            named += 1;
            if !found.unclosed {
                bad.push(text);
            }
        }
    }
    println!(
        "{checked} broken, {named} with prose, {} not seen as broken",
        bad.len()
    );
    assert!(checked > 3000);
    assert!(bad.len() * 500 < checked, "{bad:#?}");
}

#[test]
fn a_dropped_file_compiles_wherever_it_lands() {
    let dir = tmp_dir("dropped");
    std::fs::write(dir.join("a b.typ"), "Part\n").unwrap();
    std::fs::write(dir.join("two.typ"), "= Two\n").unwrap();
    std::fs::write(dir.join("note.md"), "x\n").unwrap();
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"><rect width="9" height="9"/></svg>"#;
    std::fs::write(dir.join("p.svg"), svg).unwrap();
    let note = dir.join("main.typ");
    let roots = [dir.clone()];
    let calls = |names: &[&str]| {
        let all: Vec<_> = names
            .iter()
            .map(|n| reference(&dir.join(n), &note, &roots))
            .collect();
        (all.join(" "), all.len())
    };
    let h = harness(false);
    let mut version = 0;
    for place in [
        "|",
        "|Some text",
        "Some | text",
        "Some |(text) #x",
        "|[x] a",
        "|.first",
        "Text at the end|",
        "Text\n\n|",
        "See https://x.org|",
        "- item |\n- two",
        "= Head |\nText",
        "#box[|]",
        "#figure(|, caption: [c])",
        "#figure([|])",
        "#let x = |\n#x",
        "#{\n  |\n}",
        "#{ let y = 1\n | }",
        "#context |",
        "#if true [a]|",
        "#if true { | }",
        "$ x | y $",
        "#let y = 1|",
        "#set text(red)| more",
        "#text(\"|\")",
    ] {
        let at = place.find('|').unwrap();
        let text = format!("#let x = 1\n{}", place.replace('|', ""));
        let at = at + "#let x = 1\n".len();
        for names in [
            &["a b.typ"][..],
            &["p.svg"],
            &["note.md"],
            &["a b.typ", "two.typ"],
            &["p.svg", "a b.typ", "note.md"],
        ] {
            let (links, n) = calls(names);
            let mut now = text.clone();
            now.insert_str(at, &placed(&text, at..at, &links, n));
            version += 1;
            h.engine.set_document(
                1,
                Some(note.clone()),
                Some(dir.clone()),
                now.clone(),
                version,
            );
            let snap = h.doc(1, version);
            assert!(snap.ok, "{now:?}\n{:?}", snap.diagnostics);
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
