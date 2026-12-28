use crate::common::RICH;
use iron_sheets_md::*;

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

const HTML: &str = "<iframe\n  id=\"a\"\n  width=\"3\"\n\nsrc=\"x&amp;y\">\n</iframe>\n\ntext <b\nclass='c'>bold</b> | x\n- item <img\n  alt=\"two\n  lines\"/>\n\n| a | b |\n|---|---|\n| <br> | 2 |\n\n";

const PIECES: &[&str] = &[
    "<iframe",
    "<a b=\"",
    "x=\"1\"",
    "y='2'\n",
    "\">",
    ">",
    "/>",
    "&amp;",
    "a",
    "b",
    " ",
    "\n",
    "\n\n",
    "`",
    "```",
    "~~~",
    "$",
    "$$",
    "$$\n",
    "---",
    "---\n",
    "<div>",
    "</div>",
    "<!--",
    "-->",
    "%%",
    "*",
    "**",
    "_",
    "[",
    "]",
    "(",
    ")",
    "[[",
    "]]",
    "|",
    "|---|",
    "| a | b |\n",
    "> ",
    "- ",
    "- [ ] ",
    "1. ",
    "# ",
    "## ",
    "\r\n",
    "é",
    "日本",
    "#tag",
    "http://x.y",
    "\\",
    "==",
    "![",
    "\t",
    "    ",
    "    - ",
    "...",
    "===",
];

fn per_byte(text: &str) -> Vec<Tok> {
    let mut v = Vec::new();
    highlight(text, &mut v);
    let mut out = vec![Tok::Text; text.len()];
    for s in v {
        for t in &mut out[s.range] {
            *t = s.tok;
        }
    }
    out
}

fn window_bytes(w: &WindowHighlighter, text: &str, start: usize, end: usize) -> (usize, Vec<Tok>) {
    let mut toks = Vec::new();
    w.tokens(text, start, end, &mut toks);
    let mut out = Vec::new();
    for (len, t) in toks {
        out.extend(std::iter::repeat_n(t, len as usize));
    }
    (start, out)
}

fn corpus(size: usize) -> String {
    let mut s = String::new();
    while s.len() < size {
        s.push_str(RICH);
    }
    s
}

fn check(
    w: &mut WindowHighlighter,
    prev: &Option<(String, Vec<Tok>)>,
    text: &str,
    rng: &mut Rng,
    ctx: &str,
) -> Vec<Tok> {
    let window = [usize::MAX, 8, 64, 700][rng.below(4)];
    let known = prev
        .as_ref()
        .filter(|_| rng.below(2) == 0)
        .map(|(old, _)| diff_texts(old, text));
    let dirty = w.update_windowed(prev.as_ref().map(|p| p.0.as_str()), text, known, window);
    let want = per_byte(text);
    if let Some((old, oldhl)) = prev {
        let n = text.len();
        let delta = n as isize - old.len() as isize;
        let ob = old.as_bytes();
        let nb = text.as_bytes();
        let p = ob.iter().zip(nb).take_while(|(a, b)| a == b).count();
        let s = ob[p..]
            .iter()
            .rev()
            .zip(nb[p..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        for i in 0..dirty.start.min(n).min(p) {
            assert_eq!(
                oldhl[i], want[i],
                "{ctx}: byte {i} before dirty {dirty:?} changed"
            );
        }
        for (i, &w) in want.iter().enumerate().skip(dirty.end.max(n - s)) {
            let o = (i as isize - delta) as usize;
            if oldhl[o] != w {
                let lo = p.saturating_sub(60);
                panic!(
                    "{ctx}: byte {i} after dirty {dirty:?} changed (edit p={p} s={s})\nOLD {:?}\nNEW {:?}",
                    &old[lo..(p + 90).min(old.len())],
                    &text[lo..(p + 90).min(n)]
                );
            }
        }
    }
    let b = text.as_bytes();
    for k in 0..6 {
        let at = rng.below(text.len() + 1);
        let start = b[..at]
            .iter()
            .rposition(|&c| c == b'\n')
            .map_or(0, |i| i + 1);
        let mut end = start;
        for _ in 0..rng.below(if k == 0 { 4000 } else { 6 }) {
            match b[end..].iter().position(|&c| c == b'\n') {
                Some(i) if end + i + 1 < b.len() => end += i + 1,
                _ => break,
            }
        }
        let pend = if end > start {
            end - 1
        } else {
            b[end..]
                .iter()
                .position(|&c| c == b'\n')
                .map_or(b.len(), |i| end + i)
        };
        let (s0, got) = window_bytes(w, text, start, pend);
        let upto = (s0 + got.len()).min(want.len());
        if got[..upto - s0] != want[s0..upto] {
            let d = (0..upto - s0)
                .find(|&i| got[i] != want[s0 + i])
                .unwrap_or(0);
            let at = s0 + d;
            let lo = text[..at].rfind('\n').map_or(0, |i| i + 1);
            let ctx_start = text[..lo.saturating_sub(1)]
                .rfind('\n')
                .map_or(0, |i| i + 1);
            panic!(
                "{ctx}: window {start}..{pend} differs at {at}: got {:?} want {:?}\ntext from previous line: {:?}",
                got[d],
                want[at],
                &text[ctx_start..(at + 40).min(text.len())]
            );
        }
        assert!(
            upto > pend || pend >= b.len() || got.len() > pend - start,
            "{ctx}: window too short"
        );
    }
    want
}

fn run(mut text: String, edits: usize, seed: u64, small_only: bool) {
    let mut rng = Rng(seed);
    let mut w = WindowHighlighter::new();
    let mut prev: Option<(String, Vec<Tok>)> = None;
    let hl = check(&mut w, &prev, &text, &mut rng, "initial");
    prev = Some((text.clone(), hl));
    for i in 0..edits {
        let mut at = rng.below(text.len() + 1);
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        match rng.below(if small_only { 4 } else { 6 }) {
            0 | 1 => text.insert_str(at, PIECES[rng.below(PIECES.len())]),
            2 | 3 => {
                let mut end = (at + rng.below(6)).min(text.len());
                while !text.is_char_boundary(end) {
                    end += 1;
                }
                text.replace_range(at..end, "");
            }
            4 => {
                let mut end = (at + rng.below(300)).min(text.len());
                while !text.is_char_boundary(end) {
                    end += 1;
                }
                text.replace_range(at..end, "");
            }
            _ => {
                let mut a = rng.below(text.len() + 1);
                while !text.is_char_boundary(a) {
                    a -= 1;
                }
                let mut b = (a + rng.below(200)).min(text.len());
                while !text.is_char_boundary(b) {
                    b += 1;
                }
                let chunk = text[a..b].to_string();
                text.insert_str(at, &chunk);
            }
        }
        let hl = check(&mut w, &prev, &text, &mut rng, &format!("edit {i}"));
        prev = Some((text.clone(), hl));
    }
}

#[test]
fn windows_rich_note() {
    run(corpus(3_000), 2500, 7, false);
}

#[test]
fn windows_big_note() {
    run(corpus(60_000), 1200, 11, false);
}

#[test]
fn windows_many_seeds() {
    for seed in 1..=150u64 {
        run(corpus(1_500), 150, seed * 7919, seed % 2 == 0);
    }
}

#[test]
fn windows_front_matter_tables_fences() {
    run(
        format!("---\ntitle: x\n---\n{}", corpus(2_000)),
        800,
        3,
        false,
    );
    run(
        "| a | b |\n|---|---|\n| 1 | 2 |\n\n```\ncode\n```\n$$\nx\n$$\n<!--\nc\n-->\n%%\nz\n%%\n"
            .repeat(30),
        800,
        5,
        true,
    );
    run(HTML.repeat(12), 2500, 13, true);
}

const TABLES: &str = "| a | b |\n|---|---|\n| 1 | 2 |\n| `x` | <b |\n===\n| $y$ | 4 |\n\na | b\n- | -\n1 | ~~~\n~~~ | 3\n2 | <i\n\n> | q | r |\n> |:-:|---|\n> | 1 | ``` |\n\n- | l | m |\n  |---|---|\n  | 1 | %%c%% |\n\nno | table\nx | <a\n~~~ | y\n~~~\n\n";

#[test]
fn windows_long_tables() {
    for seed in 1..=60u64 {
        run(TABLES.repeat(6), 200, seed * 104_729, seed % 2 == 0);
    }
    let rows = "| 1 | `2` | <br> |\n".repeat(300);
    run(format!("| a | b | c |\n|-|-|-|\n{rows}"), 400, 17, true);
    let rows = "1 | `2` | *x*\n".repeat(300);
    run(format!("a | b | c\n-|-|-\n{rows}"), 400, 19, true);
}

#[test]
fn a_window_low_in_a_table_does_not_highlight_the_rows_above() {
    let rows = "| some *words* | `code` and [[Link]] |\n".repeat(20_000);
    let text = format!("| a | b |\n|---|---|\n{rows}");
    let mut w = WindowHighlighter::new();
    w.update(None, &text);
    let t = std::time::Instant::now();
    let want = per_byte(&text);
    let full = t.elapsed();
    let ls = text[..text.len() - 1].rfind('\n').map_or(0, |p| p + 1);
    let t = std::time::Instant::now();
    for _ in 0..200 {
        let (_, got) = window_bytes(&w, &text, ls, text.len());
        assert_eq!(got[..], want[ls..]);
    }
    let windows = t.elapsed();
    assert!(windows < full * 5, "200 windows {windows:?}, all {full:?}");
}

fn open_rows(rows: usize) -> String {
    format!("a | b\n- | -\n{}", "some *words* | `code`\n".repeat(rows))
}

fn ask_last_lines(w: &WindowHighlighter, text: &str, lines: usize) -> std::time::Duration {
    let mut starts: Vec<usize> = text.match_indices('\n').map(|(p, _)| p + 1).collect();
    starts.pop();
    let mut toks = Vec::new();
    let t = std::time::Instant::now();
    for &ls in &starts[starts.len() - lines..] {
        w.tokens(text, ls, ls + 5, &mut toks);
        assert!(toks.iter().any(|t| t.1 == Tok::TableSep));
    }
    t.elapsed()
}

#[test]
fn a_screen_of_lines_low_in_open_rows_goes_up_once() {
    let text = open_rows(20_000);
    let mut w = WindowHighlighter::new();
    w.update(None, &text);
    let first = ask_last_lines(&w, &text, 1);
    w.update(None, &text);
    let all = ask_last_lines(&w, &text, 400);
    assert!(all < first * 100, "400 lines {all:?}, the first {first:?}");
}

#[test]
fn an_edit_above_open_rows_reaches_a_line_that_was_asked_before() {
    let table = open_rows(50);
    let mut w = WindowHighlighter::new();
    w.update(None, &table);
    let ls = table.trim_end().rfind('\n').expect("lines") + 1;
    let mut toks = Vec::new();
    let mut is_table = |w: &WindowHighlighter, text: &str| {
        w.tokens(text, ls, ls + 5, &mut toks);
        toks.iter().any(|t| t.1 == Tok::TableSep)
    };
    assert!(is_table(&w, &table) && is_table(&w, &table));
    let words = table.replacen("- | -", "- . -", 1);
    w.update(Some(&table), &words);
    assert!(!is_table(&w, &words) && !is_table(&w, &words));
    w.update(Some(&words), &table);
    assert!(is_table(&w, &table));
}

#[test]
#[ignore = "perf measurement"]
fn asked_line_time_low_in_100000_open_rows() {
    let text = open_rows(100_000);
    let mut w = WindowHighlighter::new();
    let mut ms: Vec<f64> = (0..15)
        .map(|_| {
            w.update(None, &text);
            ask_last_lines(&w, &text, 40).as_secs_f64() * 1000.0
        })
        .collect();
    ms.sort_by(f64::total_cmp);
    println!(
        "PERF 40 lines asked in one frame: median {:.2} ms, {:.2}-{:.2}",
        ms[7], ms[0], ms[14]
    );
}

#[test]
fn unterminated_fence_reaches_the_end_and_closing_fixes_it() {
    let mut text = String::from("intro\n\n");
    for i in 0..200 {
        text.push_str(&format!("line {i} with **bold**\n"));
    }
    let mut w = WindowHighlighter::new();
    w.update(None, &text);
    let mut toks = Vec::new();
    let mid = text.find("line 100").unwrap();
    w.tokens(&text, mid, mid + 5, &mut toks);
    assert!(toks.iter().any(|t| t.1 == Tok::Bold));
    let old = text.clone();
    text.insert_str(0, "```\n");
    let d = w.update(Some(&old), &text);
    assert!(d.end >= text.len() - 30, "{d:?}");
    let mid = text.find("line 100").unwrap();
    w.tokens(&text, mid, mid + 5, &mut toks);
    assert!(toks.iter().all(|t| t.1 == Tok::CodeBlock), "{toks:?}");
}

#[test]
fn unterminated_front_matter_is_closed_and_reopened_by_edits() {
    let mut w = WindowHighlighter::default();
    let mut text = format!("---\ntitle: x\n{}", corpus(2_000));
    let steps = [
        ("", ""),
        ("title: x\n", "title: y\n"),
        ("title: y\n", "title: y\n---\n"),
        ("title: y\n---\n", "title: y\n--\n"),
        ("title: y\n--\n", "title: y\n--"),
        ("title: y\n--", "title: y\n---"),
        ("title: y\n---", "title: y\n- -"),
        ("title: y\n- -", "title: y\n..."),
    ];
    for (i, (from, to)) in steps.iter().enumerate() {
        let next = text.replacen(from, to, 1);
        let old = std::mem::replace(&mut text, next);
        w.update((i > 0).then_some(old.as_str()), &text);
        assert_eq!(
            window_bytes(&w, &text, 0, text.len()).1,
            per_byte(&text),
            "step {i}"
        );
    }
}

#[test]
fn fence_block_finds_opener_and_body() {
    let t = "a\n\n```rust\nfn a()\n\nlet b\n```\n\n~~~\nx\n~~~\n> ```c\n> y\n> ```\n  ```sh\n  z\n  ```\n```py\nopen";
    let mut hl = WindowHighlighter::new();
    hl.update(None, t);
    let at = |s: &str| t.find(s).unwrap();
    let ls = |s: &str| t[..at(s)].rfind('\n').map_or(0, |p| p + 1);
    let (op, body) = hl.fence_block(t, ls("let b")).unwrap();
    assert_eq!((&t[op], &t[body]), ("```rust\n", "fn a()\n\nlet b\n"));
    assert_eq!(hl.fence_block(t, ls("fn a")).unwrap().1.start, at("fn a"));
    assert!(hl.fence_block(t, at("\n\nlet") + 1).is_some());
    assert!(hl.fence_block(t, t.rfind("```\n\n~~~").unwrap()).is_none());
    assert!(hl.fence_block(t, 0).is_none());
    for (s, op) in [("> y", "> ```c\n"), ("  z", "  ```sh\n")] {
        let (o, body) = hl.fence_block(t, ls(s)).unwrap();
        assert_eq!((&t[o], &t[body]), (op, &t[ls(s)..=ls(s) + s.len()]));
    }
    let (op, body) = hl.fence_block(t, ls("open")).unwrap();
    assert_eq!((&t[op], &t[body]), ("```py\n", "open"));
}

#[test]
fn edit_in_a_big_note_rehighlights_only_its_block() {
    let mut text = String::new();
    let mut fence = (0, 0);
    let mut i = 0;
    while text.len() < 1_000_000 {
        if i == 6_000 {
            fence.0 = text.len();
            text.push_str("```rust\nlet a = 1;\nlet b = 2;\nlet c = 3;\n```\n");
            fence.1 = text.len();
        }
        text.push_str(&format!(
            "Line {i} with *emphasis*, `code` and [[Link {i}]] to read.\n"
        ));
        i += 1;
    }
    let mut w = WindowHighlighter::new();
    w.update(None, &text);
    let lines = |t: &str, r: std::ops::Range<usize>| t[r].matches('\n').count();
    let at = text.len() / 2;
    let at = at + text[at..].find("emphasis").expect("word") + 2;
    let mut edited = text.clone();
    edited.insert(at, 'X');
    let r = w.update(Some(&text), &edited);
    eprintln!(
        "paragraph edit: {} lines re-highlighted",
        lines(&edited, r.clone())
    );
    assert!(lines(&edited, r) <= 8);
    let text = edited;
    let inside = text[fence.0..fence.1].find("let b").expect("body") + fence.0 + 4;
    let mut edited = text.clone();
    edited.insert(inside, 'X');
    let r = w.update(Some(&text), &edited);
    eprintln!("fence edit: {r:?} within {fence:?}");
    let (a, b) = (r.start, r.end);
    assert!(
        a + 100 >= fence.0 && b <= fence.1 + 100,
        "range {a}..{b} stays near the block {fence:?}"
    );
    assert!(lines(&edited, r) <= 8);
}

fn same_from_every_line(w: &WindowHighlighter, text: &str) {
    let want = per_byte(text);
    let starts = std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1));
    for ls in starts.filter(|&ls| ls < text.len()) {
        let (_, got) = window_bytes(w, text, ls, text.len());
        assert_eq!(got[..], want[ls..ls + got.len()], "{text:?} from byte {ls}");
    }
}

fn edit_keeps_bytes_outside_dirty(old: &str, new: &str) {
    let mut w = WindowHighlighter::new();
    w.update(None, old);
    let dirty = w.update(Some(old), new);
    same_from_every_line(&w, new);
    let (o, n) = (per_byte(old), per_byte(new));
    let delta = new.len() as isize - old.len() as isize;
    for i in (0..dirty.start).chain(dirty.end..new.len()) {
        let j = if i < dirty.start {
            i
        } else {
            (i as isize - delta) as usize
        };
        assert_eq!(
            n[i], o[j],
            "{old:?} -> {new:?}: byte {i} outside dirty {dirty:?}"
        );
    }
}

#[test]
fn list_context_for_indented_lines_matches_the_full_pass_from_any_line() {
    for text in [
        "- a\n\n    - [ ] nested\n\npara\n    - [ ] lazy\n\n    - [ ] code\n```\n\n- [x] in fence\n```\n- b\nlazy\n\n      - [ ] code in b\n\n\t- [ ] tab\n",
        "x\n- a\n    - ```\n- [ ] x\n```\nz\n",
        "- a\n  - b\n\n      - [ ] c\n  - d\n        - [ ] e\n   - f\n       - [ ] g\n",
        "- a\n    - - -\n        - [ ] x\n  - |-\n      - [ ] y\n",
        "> para\n>     - [ ] x\n> - a\n>\n>       - [ ] y\n",
        "- top\n  - one\n    - two\n      - three\n        text\n    ```\n    - [ ] in\n    ```\n",
        "* l1\n    * l2a\n    * l2b\n        - [ ] x\n    * l2c\n\n            - [ ] code\n",
        "> * l1\n>     * l2a\n>     * l2b\n>         - [ ] x\nend\n",
        "- a\n\t- b\n\t- c\n\t\t- d\n\t\t- [ ] e\n",
        "- a\n    > q\n    - b\n        - [ ] x\n",
        "- a\n  - b\n    > q\n    - [ ] c\n",
        "> - a\n>   > q\n>   - b\n>     - [ ] x\n",
        "- a\n  - b\n\n          > code\n  - c\n      - [ ] x\n",
    ] {
        let mut w = WindowHighlighter::new();
        w.update(None, text);
        same_from_every_line(&w, text);
    }
}

#[test]
fn edits_that_change_the_list_context_keep_the_rest_as_it_was() {
    edit_keeps_bytes_outside_dirty("- a\n\n    - [ ] x\n\nend\n", "a\n\n    - [ ] x\n\nend\n");
    edit_keeps_bytes_outside_dirty(
        "- a\n\n    - ```\n- [ ] x\n```\nz\n",
        "- a\n\n    - ```\n- [ ] xy\n```\nz\n",
    );
    edit_keeps_bytes_outside_dirty(
        "a\n    - ```\n- [ ] x\n```\nz\n",
        "- a\n    - ```\n- [ ] x\n```\nz\n",
    );
}

#[test]
fn an_edit_inside_an_open_math_block_rehighlights_only_its_lines() {
    let mut text = String::from("# Open\n\n$$\n");
    for i in 0..20_000 {
        text.push_str(&format!("x_{i} + sin alpha\n"));
    }
    let mut w = WindowHighlighter::new();
    w.update(None, &text);
    let at = text.len() / 2;
    let at = at + text[at..].find("sin").expect("word");
    let mut edited = text.clone();
    edited.insert(at, 'X');
    let r = w.update(Some(&text), &edited);
    let lines = edited[r.clone()].matches('\n').count();
    assert!(lines <= 4, "dirty {r:?} covers {lines} lines");
    let ls = edited[..at].rfind('\n').map_or(0, |p| p + 1);
    let opener = text.find("$$").expect("opener");
    assert_eq!(w.math_block(&edited, ls), Some(opener..edited.len()));
    assert_eq!(w.math_block(&edited, opener), Some(opener..edited.len()));
    assert_eq!(w.math_block(&edited, 0), None);
    let (s0, got) = window_bytes(&w, &edited, ls, ls + 200);
    assert_eq!(got[..], per_byte(&edited)[s0..s0 + got.len()]);
}

#[test]
fn math_block_spans_opener_to_closer() {
    let t = "a\n\n$$\nx\ny\n$$\nb\n";
    let mut w = WindowHighlighter::new();
    w.update(None, t);
    let open = t.find("$$").expect("open");
    let close_end = t.rfind("$$").expect("close") + 3;
    for line in ["$$\nx", "x\n", "y\n", "$$\nb"] {
        let ls = t.find(line).expect("line");
        assert_eq!(w.math_block(t, ls), Some(open..close_end), "{line:?}");
    }
    assert_eq!(w.math_block(t, t.find("b\n").expect("b")), None);
    edit_keeps_bytes_outside_dirty(t, "a\n\n$$\nx\nyz\n$$\nb\n");
    edit_keeps_bytes_outside_dirty(t, "a\n\n$$\nx\ny $$\n$$\nb\n");
}

#[test]
fn a_paste_that_splits_a_math_block_in_a_list_restyles_the_lines_after_it() {
    let old = "- item\n  $$\n  a\n  b\n  $$\n    - x \n\nafter\n";
    let at = old.find("  b").expect("b");
    let new = format!("{}$$\nfoo\n$$\n{}", &old[..at], &old[at..]);
    edit_keeps_bytes_outside_dirty(old, &new);
    let mut w = WindowHighlighter::new();
    w.update(None, old);
    w.update(Some(old), &new);
    let cont = new.find("    - x ").expect("cont");
    let (s0, got) = window_bytes(&w, &new, cont, cont + 8);
    assert_eq!(got[..], per_byte(&new)[s0..s0 + got.len()]);
}

#[test]
fn no_math_block_opens_on_a_line_that_closes_another_region() {
    for t in [
        "<!--\nx\n--> $$\ny\n$$\n",
        "```\nx\n``` $$\ny\n$$\n",
        "$$\nx\n$$ $$\ny\n$$\n",
    ] {
        let mut w = WindowHighlighter::new();
        w.update(None, t);
        let y = t.find("y\n").expect("y");
        let inside = per_byte(t)[y] == Tok::Math;
        assert_eq!(w.math_block(t, y).is_some(), inside, "{t:?}");
        same_from_every_line(&w, t);
    }
}
