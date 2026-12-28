use iron_sheets_md::{IncrementalParser, parse, parse_head};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

const FRONT: &str = "---\ntitle: Note\n# yaml comment\n\n# still yaml\n---\n\n";

const CHUNK: &str = "# Title {n}\n\nIntro with **bold**, [[Link {n}]] and #tag{n}.\n\n## Tasks {n}\n\n- [ ] open {n}\n- [x] done\n  - nested\n\n1. one\n2. two\n\n```sh\n\n# not a heading {n}\necho hi\n```\n\n$$\nx^{n}\n\n# inside math\n$$\n\n> [!NOTE] Title\n> body {n}\n\n| a | b |\n|---|---|\n| {n} | x{n} |\n\n<div>\nhtml {n}\n</div>\n\n# Title {n}\n\nSame heading again for slugs.\n\n";

const PIECES: &[&str] = &[
    "a",
    " ",
    "\n",
    "\n\n",
    "# ",
    "\n\n## H\n\n",
    "```",
    "~~~",
    "$$",
    "$",
    "- ",
    "- [ ] ",
    "1. ",
    "> ",
    "> [!NOTE]\n",
    "<!--",
    "-->",
    "<div>",
    "</div>",
    "<div align=\"center\">",
    "<ul>",
    "<li>",
    "</ul>",
    "<details>",
    "</details>",
    "|",
    "---\n",
    "--- \n",
    "*",
    "**",
    "`",
    "\\",
    "#tag ",
    "[[Note]]",
    "[t](my note.md)",
    "![](a b.png \"t\")",
    "![[img.png]]",
    "\t",
    "    ",
    "é",
    "日本",
    "^",
    "==",
    "<",
    ">",
];

const FULL_PATH: &[&str] = &[
    "%%",
    "[a]: /u\n",
    "\r\n",
    "\u{feff}",
    "[^f1]",
    "\n\n[^f1]: def\n\n",
    "![a[^f1]](p.png)",
    "[a\\]]: /u\n",
];

fn corpus(n: usize) -> String {
    let mut s = FRONT.to_string();
    for i in 0..n {
        s.push_str(&CHUNK.replace("{n}", &i.to_string()));
    }
    s
}

fn check(p: &mut IncrementalParser, text: &str, ctx: &str) {
    let got = p.parse(text);
    let want = parse(text);
    if *got != want {
        let at = got
            .blocks
            .iter()
            .zip(&want.blocks)
            .position(|(a, b)| a != b)
            .unwrap_or(got.blocks.len().min(want.blocks.len()));
        panic!(
            "{ctx}: block {at} differs ({} vs {} blocks)\n got  {:?}\n want {:?}\ntext {text:?}",
            got.blocks.len(),
            want.blocks.len(),
            got.blocks.get(at),
            want.blocks.get(at)
        );
    }
}

fn run(mut text: String, edits: usize, seed: u64, pieces: &[&str]) -> IncrementalParser {
    let mut rng = Rng(seed);
    let mut p = IncrementalParser::new();
    check(&mut p, &text, "initial");
    for i in 0..edits {
        let mut at = rng.below(text.len() + 1);
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        match rng.below(5) {
            0..=2 => text.insert_str(at, pieces[rng.below(pieces.len())]),
            3 => {
                let mut end = (at + rng.below(8)).min(text.len());
                while !text.is_char_boundary(end) {
                    end += 1;
                }
                text.replace_range(at..end, "");
            }
            _ => {
                let mut end = (at + rng.below(200)).min(text.len());
                while !text.is_char_boundary(end) {
                    end += 1;
                }
                text.replace_range(at..end, "");
            }
        }
        check(&mut p, &text, &format!("edit {i}"));
    }
    p
}

#[test]
fn section_cache_equals_full_parse_under_random_edits() {
    let all: Vec<&str> = PIECES.iter().chain(FULL_PATH).copied().collect();
    let mut full = 0;
    for seed in 1..=16u64 {
        let seed = seed.wrapping_mul(0x2545F4914F6CDD1D) | 1;
        full += run(corpus(8), 400, seed, PIECES).full_parses();
        run(corpus(3), 200, seed, &all);
    }
    let cached = 16 * 400 - full;
    eprintln!(
        "{cached} of {} random-edit parses took the section cache",
        16 * 400
    );
    assert!(
        cached > 500,
        "the section cache must be exercised: {cached} cached parses"
    );
}

#[test]
fn typing_in_one_section_reuses_the_others() {
    let mut text = corpus(200);
    assert!(text.len() > 60_000);
    let mut p = IncrementalParser::new();
    check(&mut p, &text, "initial");
    let mut rng = Rng(9);
    for i in 0..200 {
        let anchors: Vec<usize> = text
            .match_indices("for slugs")
            .map(|(k, m)| k + m.len())
            .collect();
        let at = anchors[rng.below(anchors.len())];
        text.insert_str(at, ["x", " ", "y z", "é"][rng.below(4)]);
        check(&mut p, &text, &format!("typing {i}"));
    }
    assert_eq!(p.full_parses(), 1, "only the first parse is a full one");
    let at = text.find("Intro with").unwrap_or(0);
    text.insert_str(at, "a footnote[^zz] ");
    check(&mut p, &text, "footnote reference");
    let end = text.len();
    text.insert_str(end, "\n\n[^zz]: late def\n");
    check(&mut p, &text, "footnote definition");
}

#[test]
fn an_empty_sub_bullet_stays_a_bullet_in_a_reused_section() {
    for marker in ["-", "*"] {
        let text = format!("# A\n\n- item\n  {marker}\n- next\n\n# B\n\ntext\n");
        let mut p = IncrementalParser::new();
        check(&mut p, &text, "first");
        check(&mut p, &text.replace("text", "texts"), "edit below");
        check(&mut p, &text.replace("next", "nexts"), "edit in the list");
        assert_eq!(p.full_parses(), 1);
        assert_eq!(p.parse(&text).outline().count(), 2);
    }
}

#[test]
fn an_escaped_bracket_link_definition_takes_the_whole_parse() {
    let text = "# A\n\n[a\\]]: /url\n\n# B\n\nSee [a\\]] here.\n";
    let mut p = IncrementalParser::new();
    check(&mut p, text, "first");
    check(&mut p, &text.replace("See", "Look"), "edit");
}

#[test]
fn a_long_paragraph_is_split_the_same_way_by_the_section_cache() {
    let mut text = corpus(4);
    for i in 0..1000 {
        text.push_str(&format!("long paragraph line {i} with words\n"));
    }
    text.push_str("\n# After\n\nend\n");
    let mut p = IncrementalParser::new();
    check(&mut p, &text, "initial");
    let at = text.find("line 500").unwrap_or(0);
    text.insert_str(at, "typed ");
    check(&mut p, &text, "typing");
    assert!(p.parse(&text).blocks.len() > 20);
}

#[test]
fn a_huge_line_is_split_the_same_way_by_the_section_cache() {
    let mut text = corpus(4);
    let long: String = (0..30_000).map(|i| format!("w{i} `c {i}` ")).collect();
    text.push_str(&format!(
        "start `multi\nline` x\n{long}\n\n# After\n\nend\n"
    ));
    let mut p = IncrementalParser::new();
    check(&mut p, &text, "initial");
    let at = text.find("w15000 ").unwrap_or(0);
    text.insert_str(at, "typed ");
    check(&mut p, &text, "typing");
    let d = p.parse(&text);
    let chunks = d
        .blocks
        .iter()
        .filter(|b| b.spacing == iron_sheets_md::Spacing::None);
    assert!(chunks.count() > 50);
}

#[test]
fn html_open_across_a_heading_keeps_the_full_parse() {
    for text in [
        "intro\n\n<div align=\"center\">\n\n# Title\n\ntext\n\n</div>\n\n# B\n\nend\n",
        "intro\n\n<ul>\n\n# Title\n\n<li>x</li>\n</ul>\n\n# B\n\nend\n",
    ] {
        let mut p = IncrementalParser::new();
        check(&mut p, text, "first");
        check(
            &mut p,
            &text.replace("intro", "intros"),
            "edit in section 1",
        );
        check(&mut p, &text.replace("text", "texts"), "edit in section 2");
        check(
            &mut p,
            &text.replace("end", "ends"),
            "edit in the last section",
        );
    }
}

#[test]
fn an_empty_sub_bullet_inside_an_html_item_does_not_leak_the_item() {
    let text = "<ul>\n<li>\n\ntext\n-\n\n</li>\n</ul>\n\nafter\n\n# B\n\nend\n";
    let doc = parse(text);
    let after = doc.blocks.iter().find(|b| b.lines.start == 9);
    assert!(
        after.is_some_and(|b| b.containers.is_empty()),
        "{:?}",
        doc.blocks
    );
    let mut p = IncrementalParser::new();
    check(&mut p, text, "first");
    check(&mut p, &text.replace("after", "afters"), "edit");
    check(&mut p, &text.replace("end", "ends"), "edit last");
}

#[test]
fn an_unclosed_plain_div_keeps_the_section_cache() {
    let text = "<div>\n\nintro\n\n# A\n\none\n\n# B\n\ntwo\n";
    let mut p = IncrementalParser::new();
    check(&mut p, text, "first");
    check(&mut p, &text.replace("two", "twos"), "edit");
    assert_eq!(p.full_parses(), 1);
}

#[test]
fn a_misnested_close_after_a_heading_aligns_the_same_in_cache_and_full_parse() {
    for text in [
        "<div>\n\nintro\n\n# H\n\n<p align=\"right\"></div>\n\ny\n\n</p>\n\n# B\n\nend\n",
        "<div align=\"center\"></div><div>\n\nintro\n\n# H\n\n<p align=\"right\"></div>\n\ny\n\n</p>\n\n# B\n\nend\n",
        "<p>\n\nintro\n\n# H\n\n<div align=\"right\"></p>\n\ny\n\n</div>\n\n# B\n\nend\n",
    ] {
        let mut p = IncrementalParser::new();
        check(&mut p, text, "first");
        check(&mut p, &text.replace("intro", "intros"), "edit before");
        check(&mut p, &text.replace("y\n", "ys\n"), "edit after");
        check(&mut p, &text.replace("end", "ends"), "edit last");
    }
}

#[test]
fn the_parser_shares_the_document_instead_of_copying_it() {
    let mut text = corpus(20);
    let mut p = IncrementalParser::new();
    for _ in 0..2 {
        let doc = p.parse(&text);
        assert_eq!(
            std::sync::Arc::strong_count(&doc),
            2,
            "ours and the parser's"
        );
        text.push('x');
    }
    let doc = p.parse(&format!("{text}\r\n"));
    assert_eq!(std::sync::Arc::strong_count(&doc), 1, "nothing to reuse");
}

fn check_head(text: &str, max: usize) -> usize {
    let Some(head) = parse_head(text, max) else {
        return 0;
    };
    let whole = parse(text);
    let n = head.blocks.len();
    assert_eq!(head.line_count, whole.line_count);
    if let Some(i) = (0..n).find(|&i| whole.blocks.get(i) != Some(&head.blocks[i])) {
        panic!(
            "max {max}: block {i} of {n}\n got  {:?}\n want {:?}\ntext {text:?}",
            head.blocks[i],
            whole.blocks.get(i)
        );
    }
    n
}

#[test]
fn the_head_is_the_start_of_the_whole_parse() {
    assert!(check_head(&corpus(20), 4000) > 50);
    let all: Vec<&str> = PIECES.iter().chain(FULL_PATH).copied().collect();
    let mut shown = 0;
    for seed in 1..=400u64 {
        let mut rng = Rng(seed.wrapping_mul(0x2545F4914F6CDD1D) | 1);
        let pieces = if seed % 4 == 0 { &all[..] } else { PIECES };
        let mut text = corpus(6);
        for _ in 0..12 {
            let mut at = rng.below(text.len() + 1);
            while !text.is_char_boundary(at) {
                at -= 1;
            }
            text.insert_str(at, pieces[rng.below(pieces.len())]);
            let max = rng.below(text.len() + 100);
            shown += usize::from(check_head(&text, max) > 0);
        }
    }
    eprintln!("{shown} of 4800 heads");
    assert!(shown > 1000, "{shown} heads");
}

#[test]
fn no_head_where_the_rest_of_the_note_could_change_it() {
    let rest = "word\n".repeat(100);
    assert_eq!(parse_head(&rest, 100), None, "no heading to cut at");
    assert_eq!(parse_head("", 100), None);
    let note = format!("a [b] c\n\n# H\n\n{rest}");
    assert!(parse_head(&note, 100).is_some());
    for end in ["[b]: /u\n", "[^1]: note\n", "%%", "\r\n"] {
        assert_eq!(parse_head(&format!("{note}{end}"), 100), None, "{end:?}");
    }
    for open in ["$$\nx", "<!-- x", "```\nx", "<details>"] {
        assert_eq!(
            parse_head(&format!("{open}\n\n{note}"), 100),
            None,
            "{open:?}"
        );
    }
}

#[test]
fn equal_sections_share_one_entry_and_keep_their_own_places() {
    let same = "# Same\n\n- [ ] task\n  - nested\n\n> quote\n\n";
    let mut text = same.repeat(6);
    let mut p = IncrementalParser::new();
    check(&mut p, &text, "first");
    for at in [0, 3, 5] {
        text.insert(at * same.len() + 2, 'x');
        check(&mut p, &text, "edit");
        text.insert_str(at * same.len(), "new line above\n\n");
        check(&mut p, &text, "line above");
    }
    assert_eq!(p.full_parses(), 1);
}

#[test]
fn front_matter_that_ends_late_or_loosely_is_not_shown_as_text() {
    let rest = "word\n".repeat(100);
    for (open, inside) in [("--- ", "a: 1"), ("---\t", "a: 1"), ("---", "a: 1\n$$")] {
        let note =
            |end: &str| format!("{open}\n{inside}\n\n# note\n\n{rest}\n{end}\n\n# H\n\n{rest}");
        for end in ["---", "--- "] {
            check_head(&note(end), 100);
            check_head(&note(end), 700);
            let mut p = IncrementalParser::new();
            let mut text = note(end);
            check(&mut p, &text, "first");
            text.push('x');
            check(&mut p, &text, "edit at the end");
            text.insert(open.len() + 2, 'x');
            check(&mut p, &text, "edit inside");
        }
    }
}
