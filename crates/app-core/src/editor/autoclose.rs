use super::motion::{line_end, line_start};
use super::transaction::{Assoc, map_pos};
use crate::docs::Doc;
use iron_sheets_md::edit::EditOp;
use std::ops::Range;

fn closer(open: char, markdown: bool) -> Option<char> {
    match open {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '"' | '\'' => Some(open),
        '`' if markdown => Some(open),
        _ => None,
    }
}

fn is_closer(c: char, markdown: bool) -> bool {
    matches!(c, ')' | ']' | '}' | '"' | '\'') || (markdown && c == '`')
}

fn symmetric(c: char) -> bool {
    matches!(c, '"' | '\'' | '`')
}

fn is_fence(line: &str) -> bool {
    let t = line.trim_start_matches([' ', '\t']);
    t.starts_with("```") || t.starts_with("~~~")
}

fn scan_fences(text: &str, a: usize, b: usize, out: &mut Vec<usize>) {
    let mut ls = a;
    loop {
        if is_fence(&text[ls..]) {
            out.push(ls);
        }
        match text[ls..b].find('\n') {
            Some(i) => ls += i + 1,
            None => return,
        }
    }
}

fn map_closers(at: &mut Vec<usize>, edits: &[(Range<usize>, usize)]) {
    at.retain_mut(|p| {
        if edits.iter().any(|(r, _)| r.contains(p)) {
            return false;
        }
        *p = map_pos(edits.iter().cloned(), *p, Assoc::After);
        true
    });
}

const MAX_DIRTY: usize = 64;

#[derive(Default)]
pub(crate) struct Fences {
    version: Option<u64>,
    lines: Vec<usize>,
}

impl Fences {
    pub(crate) fn sync(&mut self, doc: &Doc) {
        if self.version == Some(doc.version) {
            return;
        }
        let text = doc.text.as_str();
        let steps = self.version.and_then(|v| doc.changes_since(v));
        self.version = Some(doc.version);
        let mut dirty: Vec<Range<usize>> = Vec::new();
        for edits in steps.into_iter().flatten() {
            if dirty.len() > MAX_DIRTY {
                break;
            }
            let m = |p, a| map_pos(edits.iter().cloned(), p, a);
            for f in &mut self.lines {
                *f = m(*f, Assoc::Before);
            }
            for d in &mut dirty {
                *d = m(d.start, Assoc::Before)..m(d.end, Assoc::After);
            }
            let mut shift = 0isize;
            for (r, n) in edits {
                let s = r.start.saturating_add_signed(shift);
                dirty.push(s..s + n);
                shift += *n as isize - r.len() as isize;
            }
        }
        if dirty.is_empty() || dirty.len() > MAX_DIRTY {
            self.lines.clear();
            scan_fences(text, 0, text.len(), &mut self.lines);
            return;
        }
        for d in dirty {
            let a = line_start(text, d.start.min(text.len()));
            let b = line_end(text, d.end.min(text.len()));
            self.lines.retain(|&f| f < a || f > b);
            scan_fences(text, a, b, &mut self.lines);
        }
        self.lines.sort_unstable();
        self.lines.dedup();
    }

    pub(crate) fn in_code(&self, text: &str, at: usize) -> bool {
        let ls = line_start(text, at);
        self.lines.partition_point(|&f| f < ls) % 2 == 1
            || text[ls..at].matches('`').count() % 2 == 1
    }
}

type Planned = (Range<usize>, usize, Option<usize>);

#[derive(Default)]
pub struct Closers {
    version: Option<u64>,
    at: Vec<usize>,
    planned: Option<Planned>,
    fences: Fences,
}

impl Closers {
    pub fn forget(&mut self) {
        self.at.clear();
    }

    pub fn observe(&mut self, doc: &Doc) {
        if self.version != Some(doc.version) {
            let planned = self.planned.take();
            match self.version.and_then(|v| doc.changes_since(v)) {
                Some(steps) => {
                    for (i, edits) in steps.enumerate() {
                        map_closers(&mut self.at, edits);
                        if let Some((r, n, new)) = planned.as_ref().filter(|_| i == 0) {
                            if *edits == [(r.clone(), *n)] {
                                self.at.extend(*new);
                            }
                        }
                    }
                }
                None => self.at.clear(),
            }
            self.version = Some(doc.version);
        }
        if self.fences.version.is_some() {
            self.fences.sync(doc);
        }
    }

    fn sync(&mut self, doc: &Doc, cursor: usize, markdown: bool) {
        self.observe(doc);
        let text = &doc.text;
        self.at.retain(|&p| {
            p >= cursor
                && text
                    .get(p..)
                    .and_then(|t| t.chars().next())
                    .is_some_and(|c| is_closer(c, markdown))
        });
    }

    fn in_code(&mut self, doc: &Doc, at: usize) -> bool {
        self.fences.sync(doc);
        self.fences.in_code(&doc.text, at)
    }

    fn plan(&mut self, op: EditOp, closer: Option<usize>) -> Option<EditOp> {
        self.planned = Some((op.range.clone(), op.insert.len(), closer));
        Some(op)
    }

    pub fn on_text(
        &mut self,
        doc: &Doc,
        sel: Range<usize>,
        ch: char,
        markdown: bool,
    ) -> Option<EditOp> {
        let text = doc.text.as_str();
        let (s, e) = (sel.start, sel.end);
        if !text.is_char_boundary(s) || !text.is_char_boundary(e) {
            return None;
        }
        if !is_closer(ch, markdown) && closer(ch, markdown).is_none() {
            return None;
        }
        self.sync(doc, s, markdown);
        let next = text[e..].chars().next();
        if s == e && next == Some(ch) && self.at.contains(&s) {
            let at = s + ch.len_utf8();
            let op = EditOp {
                range: s..s,
                insert: String::new(),
                select: at..at,
            };
            self.at.retain(|&p| p != s);
            return Some(op);
        }
        if markdown && self.in_code(doc, s) {
            return None;
        }
        let close = closer(ch, markdown)?;
        if s != e {
            let inner = &text[s..e];
            let op = EditOp {
                range: s..e,
                insert: format!("{ch}{inner}{close}"),
                select: s + ch.len_utf8()..e + ch.len_utf8(),
            };
            return self.plan(op, None);
        }
        let prev = text[..s].chars().next_back();
        if symmetric(ch) && prev.is_some_and(|p| p.is_alphanumeric() || p == ch) {
            return None;
        }
        if next.is_some_and(|n| !n.is_whitespace() && !is_closer(n, markdown)) {
            return None;
        }
        if ch == '`'
            && text[text[..s].rfind('\n').map_or(0, |i| i + 1)..s]
                .trim_start()
                .chars()
                .all(|c| c == '`')
            && prev == Some('`')
        {
            return None;
        }
        let at = s + ch.len_utf8();
        let op = EditOp {
            range: s..s,
            insert: format!("{ch}{close}"),
            select: at..at,
        };
        self.plan(op, Some(at))
    }

    pub fn on_backspace(&mut self, doc: &Doc, sel: Range<usize>, markdown: bool) -> Option<EditOp> {
        let text = doc.text.as_str();
        if sel.start != sel.end || !text.is_char_boundary(sel.start) {
            return None;
        }
        self.sync(doc, sel.start, markdown);
        if !self.at.contains(&sel.start) {
            return None;
        }
        let (prev, next) = (
            text[..sel.start].chars().next_back()?,
            text[sel.start..].chars().next()?,
        );
        if closer(prev, markdown) != Some(next)
            || (markdown && self.in_code(doc, sel.start - prev.len_utf8()))
        {
            return None;
        }
        let (a, b) = (sel.start - prev.len_utf8(), sel.start + next.len_utf8());
        let op = EditOp {
            range: a..b,
            insert: String::new(),
            select: a..a,
        };
        self.plan(op, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(text: &str, at: usize, ch: char) -> Option<String> {
        Closers::default()
            .on_text(&Doc::scratch(text), at..at, ch, true)
            .map(|o| o.apply(text))
    }

    fn apply(d: &mut Doc, op: &EditOp) -> usize {
        assert!(d.apply_edit(op.range.clone(), &op.insert));
        op.select.start
    }

    fn type_all(c: &mut Closers, d: &mut Doc, cur: &mut usize, s: &str) {
        for ch in s.chars() {
            let at = *cur + ch.len_utf8();
            let op = c.on_text(d, *cur..*cur, ch, true).unwrap_or(EditOp {
                range: *cur..*cur,
                insert: ch.to_string(),
                select: at..at,
            });
            *cur = apply(d, &op);
        }
    }

    #[test]
    fn pairs_brackets_and_quotes() {
        assert_eq!(typed("", 0, '('), Some("()".into()));
        assert_eq!(
            Closers::default()
                .on_text(&Doc::scratch(""), 0..0, '[', true)
                .map(|o| o.select),
            Some(1..1)
        );
        assert_eq!(typed("a ", 2, '"'), Some("a \"\"".into()));
        assert_eq!(typed("x", 1, 'y'), None, "plain chars are left alone");
    }

    #[test]
    fn dollar_is_never_paired() {
        assert_eq!(typed("a ", 2, '$'), None);
        assert_eq!(typed("costs ", 6, '$'), None, "`$5` stays `$5`");
    }

    #[test]
    fn quotes_and_code_marks_not_inside_a_word() {
        assert_eq!(typed("don", 3, '\''), None);
        assert_eq!(typed("don ", 4, '\''), Some("don ''".into()));
        assert_eq!(typed("(", 1, '"'), Some("(\"\"".into()));
        assert_eq!(typed("x", 0, '\''), None, "not before a letter");
        assert_eq!(typed("x", 0, '"'), None, "not before a letter");
    }

    #[test]
    fn only_an_auto_inserted_closer_is_skipped() {
        let mut c = Closers::default();
        let (mut d, mut cur) = (Doc::scratch(""), 0);
        type_all(&mut c, &mut d, &mut cur, "(a");
        assert_eq!(d.text, "(a)");
        let o = c.on_text(&d, 2..2, ')', true).expect("skip");
        assert_eq!((o.insert.as_str(), o.select), ("", 3..3));
        assert!(
            Closers::default()
                .on_text(&Doc::scratch("f()"), 2..2, ')', true)
                .is_none()
        );
        assert!(
            Closers::default()
                .on_text(&Doc::scratch("\"a\""), 2..2, '"', true)
                .is_none()
        );
    }

    #[test]
    fn nested_pairs_skip_in_order() {
        let mut c = Closers::default();
        let (mut d, mut cur) = (Doc::scratch(""), 0);
        type_all(&mut c, &mut d, &mut cur, "f(g[x");
        assert_eq!(d.text, "f(g[x])");
        for (at, ch) in [(5, ']'), (6, ')')] {
            let o = c.on_text(&d, at..at, ch, true).expect("skip");
            assert_eq!(o.select, at + 1..at + 1);
            apply(&mut d, &o);
        }
    }

    #[test]
    fn tracked_closers_follow_edits_elsewhere() {
        let mut c = Closers::default();
        let (mut d, mut cur) = (Doc::scratch("x\n"), 2);
        type_all(&mut c, &mut d, &mut cur, "(");
        assert_eq!((d.text.as_str(), cur), ("x\n()", 3));
        assert!(d.apply_edit(4..4, " tail"), "after the closer");
        assert!(d.apply_edit(0..0, "head\n"), "before the caret");
        cur += 5;
        let o = c.on_text(&d, cur..cur, ')', true).expect("still ours");
        assert_eq!(o.select, cur + 1..cur + 1);
        assert!(d.apply_edit(cur..cur + 1, ""), "our closer deleted");
        assert!(d.apply_edit(cur..cur, ")"), "a typed one in its place");
        assert!(c.on_text(&d, cur..cur, ')', true).is_none());
    }

    #[test]
    fn a_dropped_op_adds_no_closer() {
        let mut c = Closers::default();
        let mut d = Doc::scratch("a  b");
        c.on_text(&d, 2..2, '(', true).expect("planned");
        assert!(d.apply_edit(2..2, ")"), "something else was applied");
        assert!(c.on_text(&d, 2..2, ')', true).is_none(), "not ours");
    }

    #[test]
    fn observed_typing_keeps_the_closer_past_the_change_log() {
        let mut c = Closers::default();
        let (mut d, mut cur) = (Doc::scratch(""), 0);
        type_all(&mut c, &mut d, &mut cur, "(");
        for _ in 0..100 {
            c.observe(&d);
            assert!(d.apply_edit(cur..cur, "w"));
            cur += 1;
        }
        let o = c.on_text(&d, cur..cur, ')', true).expect("skip");
        assert_eq!((o.insert.as_str(), o.select), ("", cur + 1..cur + 1));
    }

    #[test]
    fn closing_backtick_of_a_code_span_skips_over() {
        let mut c = Closers::default();
        let (mut d, mut cur) = (Doc::scratch(""), 0);
        type_all(&mut c, &mut d, &mut cur, "`code");
        assert_eq!(d.text, "`code`");
        let o = c
            .on_text(&d, 5..5, '`', true)
            .expect("skip, not a stray backtick");
        assert_eq!((o.insert.as_str(), o.select), ("", 6..6));
    }

    #[test]
    fn selection_is_wrapped() {
        let o = Closers::default()
            .on_text(&Doc::scratch("a word b"), 2..6, '[', true)
            .expect("wrap");
        assert_eq!(o.apply("a word b"), "a [word] b");
        assert_eq!(o.select, 3..7);
    }

    #[test]
    fn not_before_a_word_and_not_in_code() {
        assert_eq!(typed("x", 0, '('), None, "next char is a word char");
        assert_eq!(typed("a `b ", 5, '('), None, "inside an inline code span");
        assert_eq!(typed("```\ncode ", 9, '('), None, "inside a fence");
        assert_eq!(typed("  ~~~\n", 6, '('), None, "an indented tilde fence");
        assert_eq!(
            typed("```\ncode\n```\n", 13, '('),
            Some("```\ncode\n```\n()".into()),
            "after the fence"
        );
        assert_eq!(typed("``", 2, '`'), None, "third backtick of a fence");
    }

    #[test]
    fn deep_in_a_huge_note_code_is_still_told_apart() {
        let big = "word word\n".repeat(20_000);
        assert!(typed(&big, big.len(), '(').is_some(), "prose far down");
        let fenced = format!("```\n{big}");
        assert_eq!(
            typed(&fenced, fenced.len(), '('),
            None,
            "a fence opened 200 KB above"
        );
        let long_line = "a ".repeat(40_000);
        assert!(typed(&long_line, long_line.len(), '(').is_some());
    }

    fn full(text: &str) -> Vec<usize> {
        let mut v = Vec::new();
        scan_fences(text, 0, text.len(), &mut v);
        v
    }

    #[test]
    fn fences_follow_edits_like_a_full_scan() {
        let pieces = [
            "```\n",
            "~~~",
            "x",
            "\n",
            "  ```rust\n",
            "`",
            "\n\n",
            "ab\n",
        ];
        let mut d = Doc::scratch(&"para\n```\ncode\n```\n".repeat(40));
        let mut f = Fences::default();
        f.sync(&d);
        assert_eq!(f.lines, full(&d.text));
        let mut seed = 7u64;
        let mut rnd = |n: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n.max(1)
        };
        for round in 0..400 {
            for _ in 0..1 + rnd(3) {
                let len = d.text.len();
                let a = rnd(len + 1);
                let b = (a + rnd(8)).min(len);
                let ins = if rnd(3) == 0 {
                    ""
                } else {
                    pieces[rnd(pieces.len())]
                };
                assert!(d.apply_edit(a..b, ins));
            }
            if round % 50 == 49 {
                for _ in 0..70 {
                    assert!(d.apply_edit(0..0, "x"));
                }
            }
            f.sync(&d);
            assert_eq!(f.lines, full(&d.text), "round {round}: {:?}", d.text);
        }
    }

    #[test]
    fn typst_has_no_backtick_or_dollar_pairs() {
        let d = Doc::scratch("");
        assert_eq!(Closers::default().on_text(&d, 0..0, '$', false), None);
        assert_eq!(
            Closers::default()
                .on_text(&d, 0..0, '(', false)
                .map(|o| o.insert),
            Some("()".into())
        );
    }

    #[test]
    fn backspace_removes_only_our_empty_pair() {
        let mut c = Closers::default();
        let mut d = Doc::scratch("a  b");
        let o = c.on_text(&d, 2..2, '(', true).expect("pair");
        apply(&mut d, &o);
        assert_eq!(d.text, "a () b");
        let o = c.on_backspace(&d, 3..3, true).expect("pair");
        assert_eq!(o.apply(&d.text), "a  b");
        assert_eq!(o.select, 2..2);
        assert!(
            Closers::default()
                .on_backspace(&Doc::scratch("a()b"), 2..2, true)
                .is_none()
        );
        let mut c = Closers::default();
        let (mut d, mut cur) = (Doc::scratch(""), 0);
        type_all(&mut c, &mut d, &mut cur, "(x");
        assert!(c.on_backspace(&d, 2..2, true).is_none());
        assert!(
            c.on_backspace(&d, 0..2, true).is_none(),
            "a selection is deleted normally"
        );
    }

    #[test]
    fn backspace_pair_delete_respects_code() {
        let d = Doc::scratch("`()");
        let mut c = Closers::default();
        c.at.push(2);
        c.version = Some(d.version);
        assert!(
            c.on_backspace(&d, 2..2, true).is_none(),
            "inside an inline code span"
        );
    }
}
