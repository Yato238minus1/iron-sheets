use iron_sheets_md::{IncrementalParser, parse};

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
    "|",
    "---\n",
    "*",
    "**",
    "`",
    "\\",
    "#tag ",
    "[[Note]]",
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
    if got != want {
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
    let text = "# A\n\n- item\n  -\n- next\n\n# B\n\ntext\n";
    let mut p = IncrementalParser::new();
    check(&mut p, text, "first");
    check(&mut p, &text.replace("text", "texts"), "edit below");
    check(&mut p, &text.replace("next", "nexts"), "edit in the list");
    assert_eq!(p.full_parses(), 1);
    assert_eq!(p.parse(text).outline().count(), 2);
}

#[test]
fn an_escaped_bracket_link_definition_takes_the_whole_parse() {
    let text = "# A\n\n[a\\]]: /url\n\n# B\n\nSee [a\\]] here.\n";
    let mut p = IncrementalParser::new();
    check(&mut p, text, "first");
    check(&mut p, &text.replace("See", "Look"), "edit");
}
