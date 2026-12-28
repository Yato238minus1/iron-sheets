use super::motion::{char_after, char_before, next_word, prev_word};
use super::selection::{Sel, Selections};
use super::transaction::{Edit, EditError, Origin, Transaction};
use crate::docs::Doc;
use iron_sheets_md::edit::{self, EditOp};
use std::ops::Range;

pub const MAX_PASTE: usize = 64 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    Char,
    Word,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditAction {
    Insert(String),
    Paste(String),
    Commit(String),
    Delete {
        motion: Motion,
        forward: bool,
    },
    Newline,
    Cut,
    Undo,
    Redo,
    Tab {
        outdent: bool,
        width: u8,
        spaces: bool,
    },
    MoveLines {
        up: bool,
    },
    DuplicateLines {
        up: bool,
    },
    Format(Format),
    Op(EditOp, Origin),
    Edits(iron_sheets_md::table::Edits, Origin),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Bold,
    Italic,
    Code,
    Link,
    Task,
}

pub fn table_at(text: &str, at: usize) -> Option<iron_sheets_md::table::Table> {
    near_delimiter_row(text, at)
        .then(|| find_table(text, at))
        .flatten()
}

fn near_delimiter_row(text: &str, at: usize) -> bool {
    let is_row = |l: &str| l.contains('|');
    let is_delimiter = |l: &str| {
        is_row(l)
            && l.contains('-')
            && l.chars()
                .all(|c| matches!(c, '|' | '-' | ':' | '>') || c.is_whitespace())
    };
    let start = edit::line_start(text, super::floor_boundary(text, at));
    let (above, below) = text.split_at(start);
    below.lines().take(2).any(is_delimiter)
        || (above.lines().rev().take_while(|l| is_row(l))).any(is_delimiter)
}

fn find_table(text: &str, at: usize) -> Option<iron_sheets_md::table::Table> {
    let mut h = iron_sheets_md::IncrementalHighlighter::new();
    h.update(text);
    let b = iron_sheets_md::live::blocks(&h).into_iter().find(|b| {
        b.kind == iron_sheets_md::live::BlockKind::Table && b.range.start <= at && at <= b.range.end
    })?;
    iron_sheets_md::table::parse(text, b.range)
}

pub fn selected_text(text: &str, sel: &Selections) -> String {
    let parts: Vec<&str> = sel
        .ranges()
        .iter()
        .filter_map(|s| text.get(s.range()))
        .filter(|p| !p.is_empty())
        .collect();
    parts.join("\n")
}

pub fn whole_lines(text: &str, sel: &Selections) -> Option<Selections> {
    sel.ranges().iter().all(Sel::is_empty).then(|| {
        let line = |s: &Sel| {
            let end = edit::line_end(text, s.head);
            Sel::new(edit::line_start(text, s.head), (end + 1).min(text.len()))
        };
        Selections::new(sel.ranges().iter().map(line).collect(), sel.primary_index())
    })
}

pub fn normalize_paste(s: &str) -> std::borrow::Cow<'_, str> {
    if !s.contains('\r') {
        return s.into();
    }
    s.replace("\r\n", "\n").replace('\r', "\n").into()
}

pub fn plan(
    text: &str,
    sel: &Selections,
    action: &EditAction,
    markdown: bool,
) -> Option<Transaction> {
    match action {
        EditAction::Insert(s) => replace_all(sel, &normalize_paste(s), Origin::Typing),
        EditAction::Paste(s) => replace_all(sel, &normalize_paste(s), Origin::Paste),
        EditAction::Commit(s) => replace_all(sel, &normalize_paste(s), Origin::Ime),
        EditAction::Newline => newline(text, sel, markdown),
        EditAction::Cut => removing(sel, Origin::Command, |s| (!s.is_empty()).then(|| s.range())),
        EditAction::Delete { motion, forward } => removing(sel, Origin::Typing, |s| {
            if !s.is_empty() {
                return Some(s.range());
            }
            let at = s.head;
            let r = match (motion, forward) {
                (Motion::Char, false) => char_before(text, at)..at,
                (Motion::Char, true) => at..char_after(text, at),
                (Motion::Word, false) => prev_word(text, at)..at,
                (Motion::Word, true) => at..next_word(text, at),
            };
            (!r.is_empty()).then_some(r)
        }),
        EditAction::Op(op, origin) => Some(from_op(op.clone(), *origin)),
        EditAction::Edits(e, origin) => (!e.edits.is_empty()).then(|| Transaction {
            edits: e
                .edits
                .iter()
                .map(|(r, s)| Edit {
                    range: r.clone(),
                    insert: s.clone(),
                })
                .collect(),
            select: Some(Selections::caret(e.caret)),
            origin: *origin,
        }),
        EditAction::Tab {
            outdent,
            width,
            spaces,
        } => tab(
            text,
            sel,
            *outdent,
            markdown,
            (*width).clamp(1, 8) as usize,
            *spaces,
        ),
        EditAction::MoveLines { up } => {
            edit::move_lines(text, sel.primary_range(), *up).map(|op| from_op(op, Origin::Command))
        }
        EditAction::DuplicateLines { up } => Some(from_op(
            edit::duplicate_lines(text, sel.primary_range(), *up),
            Origin::Command,
        )),
        EditAction::Format(f) => markdown.then(|| {
            let r = sel.primary_range();
            from_op(
                match f {
                    Format::Bold => edit::toggle_wrap(text, r, "**"),
                    Format::Italic => edit::toggle_wrap(text, r, "*"),
                    Format::Code => edit::toggle_wrap(text, r, "`"),
                    Format::Link => edit::insert_link(text, r),
                    Format::Task => edit::toggle_task_line(text, r.start),
                },
                Origin::Command,
            )
        }),
        EditAction::Undo | EditAction::Redo => None,
    }
}

fn from_op(op: EditOp, origin: Origin) -> Transaction {
    Transaction {
        edits: vec![Edit {
            range: op.range,
            insert: op.insert,
        }],
        select: Some(Selections::single(op.select)),
        origin,
    }
}

fn tab(
    text: &str,
    sel: &Selections,
    outdent: bool,
    markdown: bool,
    width: usize,
    spaces: bool,
) -> Option<Transaction> {
    if markdown {
        if let Some(op) = edit::on_tab_width(text, sel.primary_range(), outdent, width, spaces) {
            return Some(from_op(op, Origin::Command));
        }
        if outdent {
            return None;
        }
    }
    if !outdent {
        return if spaces {
            replace_all(sel, &" ".repeat(width), Origin::Typing)
        } else {
            replace_all(sel, "\t", Origin::Typing)
        };
    }
    let ls = super::motion::line_start(text, sel.primary().head);
    let n = if text[ls..].starts_with('\t') {
        1
    } else {
        text[ls..]
            .bytes()
            .take(width)
            .take_while(|&c| c == b' ')
            .count()
    };
    (n > 0).then(|| Transaction {
        edits: vec![Edit {
            range: ls..ls + n,
            insert: String::new(),
        }],
        select: None,
        origin: Origin::Command,
    })
}

pub struct Outcome {
    pub select: Selections,
    pub tx: Transaction,
}

pub fn perform(
    doc: &mut Doc,
    sel: &Selections,
    action: &EditAction,
    markdown: bool,
) -> Result<Option<Outcome>, EditError> {
    perform_at(doc, sel, action, markdown, std::time::Instant::now())
}

pub fn perform_at(
    doc: &mut Doc,
    sel: &Selections,
    action: &EditAction,
    markdown: bool,
    now: std::time::Instant,
) -> Result<Option<Outcome>, EditError> {
    match action {
        EditAction::Undo | EditAction::Redo => {
            if doc.read_only {
                return Err(EditError::ReadOnly);
            }
            let applied = if *action == EditAction::Undo {
                doc.undo()
            } else {
                doc.redo()
            };
            Ok(applied.and_then(|a| {
                let tx = a.tx?;
                let select = a.select.unwrap_or_else(|| sel.map(&tx));
                Some(Outcome { select, tx })
            }))
        }
        _ => {
            let Some(mut tx) = plan(&doc.text, sel, action, markdown) else {
                return Ok(None);
            };
            doc.apply_ref(&tx, Some(sel.clone()), now)?;
            let select = tx.select.take().unwrap_or_else(|| sel.map(&tx));
            Ok(Some(Outcome { select, tx }))
        }
    }
}

fn replace_all(sel: &Selections, s: &str, origin: Origin) -> Option<Transaction> {
    if s.is_empty() && sel.ranges().iter().all(Sel::is_empty) {
        return None;
    }
    let edits: Vec<Edit> = sel
        .ranges()
        .iter()
        .map(|r| Edit {
            range: r.range(),
            insert: s.to_owned(),
        })
        .collect();
    Some(with_carets(edits, sel.primary_index(), origin))
}

fn removing(
    sel: &Selections,
    origin: Origin,
    pick: impl Fn(&Sel) -> Option<Range<usize>>,
) -> Option<Transaction> {
    let mut ranges: Vec<(Range<usize>, bool)> = sel
        .ranges()
        .iter()
        .enumerate()
        .filter_map(|(i, s)| pick(s).map(|r| (r, i == sel.primary_index())))
        .collect();
    ranges.sort_by_key(|(r, _)| (r.start, r.end));
    let mut edits: Vec<Edit> = Vec::new();
    let mut primary = 0;
    for (r, p) in ranges {
        match edits.last_mut() {
            Some(last) if r.start < last.range.end => last.range.end = last.range.end.max(r.end),
            _ => edits.push(Edit {
                range: r,
                insert: String::new(),
            }),
        }
        if p {
            primary = edits.len() - 1;
        }
    }
    (!edits.is_empty()).then(|| with_carets(edits, primary, origin))
}

fn with_carets(edits: Vec<Edit>, primary: usize, origin: Origin) -> Transaction {
    let edits = edits.into_iter().map(|e| (e.insert.len(), e)).collect();
    carets_in(edits, primary, origin)
}

fn carets_in(edits: Vec<(usize, Edit)>, primary: usize, origin: Origin) -> Transaction {
    let mut shift = 0isize;
    let carets: Vec<Sel> = edits
        .iter()
        .map(|(off, e)| {
            let at = (e.range.start as isize + shift) as usize + off;
            shift += e.insert.len() as isize - e.range.len() as isize;
            Sel::new(at, at)
        })
        .collect();
    Transaction {
        edits: edits.into_iter().map(|(_, e)| e).collect(),
        select: Some(Selections::new(carets, primary)),
        origin,
    }
}

fn newline(text: &str, sel: &Selections, markdown: bool) -> Option<Transaction> {
    let mut edits: Vec<(usize, Edit)> = Vec::with_capacity(sel.ranges().len());
    for s in sel.ranges() {
        let r = s.range();
        let op = (markdown && r.is_empty())
            .then(|| iron_sheets_md::edit::on_enter(text, r.start))
            .flatten()
            .filter(|op| op.select.start >= op.range.start);
        let e = match op {
            Some(op) => (
                op.select.start - op.range.start,
                Edit {
                    range: op.range,
                    insert: op.insert,
                },
            ),
            None => {
                let ls = text[..r.start].rfind('\n').map_or(0, |i| i + 1);
                let indent = text[ls..r.start]
                    .find(|c| c != ' ' && c != '\t')
                    .unwrap_or(r.start - ls);
                let ins = format!("\n{}", &text[ls..ls + indent]);
                (
                    ins.len(),
                    Edit {
                        range: r,
                        insert: ins,
                    },
                )
            }
        };
        if edits
            .last()
            .is_some_and(|(_, last)| e.1.range.start < last.range.end)
        {
            return newline(text, sel, false);
        }
        edits.push(e);
    }
    Some(carets_in(edits, sel.primary_index(), Origin::Typing))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::docs::Doc;

    fn run(text: &str, sel: Range<usize>, a: EditAction, md: bool) -> (String, Selections) {
        let s = Selections::single(sel);
        let tx = plan(text, &s, &a, md).expect("a change");
        tx.validate(text).expect("valid");
        let mut out = text.to_owned();
        for e in tx.edits.iter().rev() {
            out.replace_range(e.range.clone(), &e.insert);
        }
        (out, tx.select.clone().unwrap_or_else(|| s.map(&tx)))
    }

    #[test]
    fn ready_edits_are_one_transaction_with_their_caret() {
        let e = iron_sheets_md::table::Edits {
            edits: vec![(0..0, "a".into()), (1..2, "bc".into())],
            caret: 4,
        };
        assert_eq!(
            run("xy", 0..0, EditAction::Edits(e, Origin::Command), false),
            ("axbc".into(), Selections::caret(4))
        );
        let none = iron_sheets_md::table::Edits {
            edits: Vec::new(),
            caret: 1,
        };
        assert!(
            plan(
                "xy",
                &Selections::caret(0),
                &EditAction::Edits(none, Origin::Command),
                false
            )
            .is_none(),
            "nothing to do"
        );
    }

    #[test]
    fn table_at_finds_tables_but_not_in_fences() {
        let text = "x\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```\n| c | d |\n|---|---|\n```\n";
        assert_eq!(
            table_at(text, text.find('1').unwrap_or(0)).map(|t| t.rows.len()),
            Some(3)
        );
        assert!(
            table_at(text, text.find('c').unwrap_or(0)).is_none(),
            "in a fence"
        );
        assert!(table_at(text, 0).is_none());
    }

    #[test]
    fn a_caret_that_is_out_of_date_finds_no_table_or_the_one_it_is_in() {
        let text = "é | b\n--- | ---\né | c";
        for at in 0..text.len() + 90 {
            let rows = |t: Option<iron_sheets_md::table::Table>| t.map(|t| t.rows.len());
            assert_eq!(
                rows(table_at(text, at)),
                rows(find_table(text, at)),
                "at {at}"
            );
        }
        assert!(table_at(text, text.len() + 90).is_none());
    }

    #[test]
    fn looking_at_the_lines_nearby_first_finds_the_same_tables() {
        const LINES: &[&str] = &[
            "| a | b |",
            "| - | - |",
            "|:-:|---|",
            "a | b",
            "--- | ---",
            "|-|",
            "| x \\| y | `|` |",
            "word",
            "",
            "```",
            "~~~",
            "---",
            "> | q | r |",
            "> | - | - |",
            "> ```",
            "- | l | m |",
            "  | - | - |",
            "  | n | o |",
            "    | a | b |",
            "    |---|---|",
            "1. a | b",
            "   --- | ---",
            "# h | i",
            "$$",
            "<div>",
            "\u{a0}| - |",
        ];
        let mut seed = 7u64;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let (mut found, mut skipped) = (0, 0);
        for _ in 0..4000 {
            let lines: Vec<_> = (0..2 + next(9)).map(|_| LINES[next(LINES.len())]).collect();
            let text = lines.join("\n");
            for at in (0..=text.len()).filter(|&i| text.is_char_boundary(i)) {
                let old = find_table(&text, at);
                let same = table_at(&text, at).map(|t| (t.rows.len(), t.rows[0].line.clone()))
                    == old.as_ref().map(|t| (t.rows.len(), t.rows[0].line.clone()));
                assert!(
                    same,
                    "at {at} in\n{text}\n(old finds one: {})",
                    old.is_some()
                );
                found += usize::from(old.is_some());
                skipped += usize::from(!near_delimiter_row(&text, at));
            }
        }
        assert!(found > 1000 && skipped > 1000, "{found} {skipped}");
        assert!(!near_delimiter_row("cat a | grep b\n", 3));
    }

    fn ins(s: &str) -> EditAction {
        EditAction::Insert(s.into())
    }

    fn del(motion: Motion, forward: bool) -> EditAction {
        EditAction::Delete { motion, forward }
    }

    #[test]
    fn insert_replaces_the_selection_and_puts_the_caret_behind() {
        assert_eq!(
            run("hello", 5..5, ins("!"), false),
            ("hello!".into(), Selections::caret(6))
        );
        assert_eq!(
            run("a字b", 1..4, ins("é"), false),
            ("aéb".into(), Selections::caret(3))
        );
        let backwards = Selections::new(vec![Sel::new(3, 0)], 0);
        assert_eq!(
            plan("abc", &backwards, &ins("x"), false).map(|t| (t.edits[0].range.clone(), t.select)),
            Some((0..3, Some(Selections::caret(1)))),
            "a backwards selection too"
        );
        assert!(
            plan("abc", &Selections::caret(1), &ins(""), false).is_none(),
            "nothing to insert"
        );
    }

    #[test]
    fn char_delete_goes_by_code_point_and_stops_at_the_ends() {
        assert_eq!(
            run("a字b", 4..4, del(Motion::Char, false), false),
            ("ab".into(), Selections::caret(1))
        );
        assert_eq!(
            run("a😀b", 1..1, del(Motion::Char, true), false),
            ("ab".into(), Selections::caret(1))
        );
        assert_eq!(
            run("ab", 1..2, del(Motion::Char, false), false).0,
            "a",
            "a selection goes whole, whichever key"
        );
        assert!(
            plan(
                "ab",
                &Selections::caret(0),
                &del(Motion::Char, false),
                false
            )
            .is_none()
        );
        assert!(plan("ab", &Selections::caret(2), &del(Motion::Char, true), false).is_none());
        assert_eq!(
            run("a\nb", 2..2, del(Motion::Char, false), false).0,
            "ab",
            "a line break is one char"
        );
    }

    #[test]
    fn word_delete_follows_eguis_rules() {
        assert_eq!(
            run("hello world", 11..11, del(Motion::Word, false), false).0,
            "hello "
        );
        assert_eq!(
            run("hello world", 0..0, del(Motion::Word, true), false).0,
            " world"
        );
        assert_eq!(
            run(
                "see www.example.com now",
                19..19,
                del(Motion::Word, false),
                false
            )
            .0,
            "see www.example. now",
            "`.` is a boundary"
        );
        assert_eq!(
            run("a_b c", 3..3, del(Motion::Word, false), false).0,
            " c",
            "`_` is a word char"
        );
        assert_eq!(
            run("one\ntwo", 4..4, del(Motion::Word, false), false).0,
            "two",
            "at a line start it reaches into the line before"
        );
        assert_eq!(
            run("one\ntwo", 3..3, del(Motion::Word, true), false).0,
            "one",
            "at a line end into the next line"
        );
        assert_eq!(
            run("日本語 text", 10..10, del(Motion::Word, false), false).0,
            "text"
        );
    }

    #[test]
    fn newline_keeps_indent_and_continues_lists_in_markdown_only() {
        assert_eq!(
            run("  code", 6..6, EditAction::Newline, false),
            ("  code\n  ".into(), Selections::caret(9))
        );
        assert_eq!(
            run("a b", 1..2, EditAction::Newline, false).0,
            "a\nb",
            "replaces the selection"
        );
        assert_eq!(
            run("x\n\tfoo", 5..5, EditAction::Newline, false).0,
            "x\n\tfo\n\to",
            "the indent up to the caret"
        );
        assert_eq!(
            run("  ab", 1..1, EditAction::Newline, false).0,
            " \n  ab",
            "inside the indent only what lies before the caret"
        );
        assert_eq!(
            run("- item", 6..6, EditAction::Newline, true),
            ("- item\n- ".into(), Selections::caret(9))
        );
        assert_eq!(
            run("- item", 6..6, EditAction::Newline, false).0,
            "- item\n",
            "not a list outside Markdown"
        );
        assert_eq!(
            run("3. [ ] x", 8..8, EditAction::Newline, true).0,
            "3. [ ] x\n4. [ ] "
        );
        assert_eq!(
            run("- a\n- ", 7..7, EditAction::Newline, true),
            ("- a\n".into(), Selections::caret(4))
        );
    }

    #[test]
    fn paste_normalises_line_breaks_and_cut_needs_a_selection() {
        assert_eq!(
            run("ab", 1..1, EditAction::Paste("x\r\ny\rz".into()), false).0,
            "ax\ny\nzb"
        );
        assert_eq!(normalize_paste("plain"), "plain");
        assert_eq!(
            run("abcd", 1..3, EditAction::Cut, false),
            ("ad".into(), Selections::caret(1))
        );
        assert!(plan("abcd", &Selections::caret(2), &EditAction::Cut, false).is_none());
        assert!(plan("abcd", &Selections::caret(2), &EditAction::Undo, false).is_none());
    }

    #[test]
    fn several_selections_edit_at_once_and_merge_overlapping_deletes() {
        let text = "one two three";
        let s = Selections::new(vec![Sel::new(3, 3), Sel::new(7, 7), Sel::new(13, 13)], 1);
        let tx = plan(text, &s, &ins("!"), false).expect("tx");
        let sel = tx.select.expect("select");
        assert_eq!(
            sel.ranges().iter().map(|r| r.head).collect::<Vec<_>>(),
            vec![4, 9, 16]
        );
        assert_eq!(sel.primary_index(), 1);
        let s = Selections::new(vec![Sel::new(1, 1), Sel::new(2, 2)], 0);
        let tx = plan("abc", &s, &del(Motion::Char, false), false).expect("tx");
        assert_eq!(tx.edits.len(), 2);
        let s = Selections::new(vec![Sel::new(0, 2), Sel::new(1, 3)], 0);
        assert_eq!(
            s.ranges().len(),
            1,
            "overlapping selections are one already"
        );
        let s = Selections::new(vec![Sel::new(2, 2), Sel::new(4, 4)], 0);
        let tx = plan("abcdef", &s, &del(Motion::Word, false), false).expect("tx");
        assert!(tx.validate("abcdef").is_ok(), "sorted and disjoint");
    }

    fn doc(text: &str) -> Doc {
        Doc::scratch(text)
    }

    #[test]
    fn perform_types_deletes_and_undoes_in_groups() {
        let mut d = doc("");
        let mut sel = Selections::caret(0);
        let go = |d: &mut Doc, sel: &mut Selections, a: EditAction| {
            let o = perform(d, sel, &a, true).expect("ok").expect("changed");
            *sel = o.select;
        };
        for c in ["h", "e", "l", "l", "o"] {
            go(&mut d, &mut sel, ins(c));
        }
        go(&mut d, &mut sel, del(Motion::Char, false));
        assert_eq!(
            (d.text.as_str(), sel.primary().head, d.history.undo_groups()),
            ("hell", 4, 2),
            "typing is one group, a backspace after it another"
        );
        go(&mut d, &mut sel, EditAction::Paste("\r\nX".into()));
        assert_eq!(d.text, "hell\nX");
        go(&mut d, &mut sel, EditAction::Undo);
        assert_eq!(
            (d.text.as_str(), sel.primary().head),
            ("hell", 4),
            "the paste alone"
        );
        go(&mut d, &mut sel, EditAction::Undo);
        assert_eq!(
            (d.text.as_str(), sel.primary().head),
            ("hello", 5),
            "then the backspace (the caret where it was before it)"
        );
        go(&mut d, &mut sel, EditAction::Undo);
        assert_eq!(
            (d.text.as_str(), sel.primary().head),
            ("", 0),
            "then the typing"
        );
        assert!(
            perform(&mut d, &sel, &EditAction::Undo, true)
                .expect("ok")
                .is_none(),
            "nothing left"
        );
        go(&mut d, &mut sel, EditAction::Redo);
        assert_eq!(d.text, "hello");
        d.read_only = true;
        assert_eq!(
            perform(&mut d, &sel, &ins("x"), true).err(),
            Some(EditError::ReadOnly)
        );
        assert_eq!(
            perform(&mut d, &sel, &EditAction::Undo, true).err(),
            Some(EditError::ReadOnly)
        );
    }

    #[test]
    fn typed_and_committed_text_is_normalised_like_a_paste() {
        assert_eq!(run("ab", 1..1, ins("x\r\ny\rz"), false).0, "ax\ny\nzb");
        assert_eq!(
            run("ab", 1..1, EditAction::Commit("日\r本".into()), false).0,
            "a日\n本b"
        );
        assert_eq!(
            run("ab", 1..1, EditAction::Paste("\r\n".into()), false).0,
            "a\nb"
        );
    }

    #[test]
    fn tab_indents_lists_types_a_tab_and_outdents_outside_markdown() {
        let tab = |outdent| EditAction::Tab {
            outdent,
            width: 2,
            spaces: false,
        };
        assert_eq!(
            run("- a", 3..3, tab(false), true),
            ("\t- a".into(), Selections::caret(4)),
            "a list item: one tab"
        );
        assert_eq!(
            run("text", 2..2, tab(false), true).0,
            "te\txt",
            "no list: a tab character"
        );
        assert_eq!(
            run("text", 1..3, tab(false), false).0,
            "t\tt",
            "over a selection, not in Markdown"
        );
        assert!(
            plan("text", &Selections::caret(2), &tab(true), true).is_none(),
            "nothing to outdent"
        );
        assert_eq!(
            run("\tcode", 3..3, tab(true), false),
            ("code".into(), Selections::caret(2)),
            "a tab off the line"
        );
        assert_eq!(
            run("    code", 6..8, tab(true), false),
            ("  code".into(), Selections::single(4..6)),
            "one width of spaces; the selection is kept, mapped"
        );
        assert_eq!(
            run("  code", 3..3, tab(true), false).0,
            "code",
            "fewer spaces than the width: what there is"
        );
        assert!(
            plan("code", &Selections::caret(3), &tab(true), false).is_none(),
            "nothing to outdent"
        );
    }

    #[test]
    fn tab_character_setting_reaches_lists_and_selections() {
        let t = |outdent| EditAction::Tab {
            outdent,
            width: 4,
            spaces: false,
        };
        assert_eq!(run("- a", 3..3, t(false), true).0, "\t- a");
        assert_eq!(run("1. a", 4..4, t(false), true).0, "\t1. a");
        assert_eq!(run("a\nb", 0..3, t(false), true).0, "\ta\n\tb");
        assert_eq!(run("\t- a", 4..4, t(true), true).0, "- a");
    }

    #[test]
    fn tab_inserts_width_spaces_by_default_setting() {
        let sp = |outdent, width| EditAction::Tab {
            outdent,
            width,
            spaces: true,
        };
        assert_eq!(run("text", 2..2, sp(false, 2), true).0, "te  xt");
        assert_eq!(run("text", 2..2, sp(false, 3), false).0, "te   xt");
        assert_eq!(
            run("- a", 3..3, sp(false, 4), true).0,
            "    - a",
            "a list item indents by the width"
        );
        assert_eq!(
            run("   code", 5..5, sp(true, 2), false).0,
            " code",
            "outdent takes the width"
        );
    }

    #[test]
    fn line_moves_copies_and_formatting() {
        let m = |up| EditAction::MoveLines { up };
        assert_eq!(
            run("a\nbc\nd", 3..3, m(true), false),
            ("bc\na\nd".into(), Selections::caret(1))
        );
        assert_eq!(run("a\nbc\nd", 3..3, m(false), false).0, "a\nd\nbc");
        assert!(plan("a\nb", &Selections::caret(0), &m(true), false).is_none());
        assert_eq!(
            run(
                "a\nb",
                0..0,
                EditAction::DuplicateLines { up: false },
                false
            ),
            ("a\na\nb".into(), Selections::caret(2))
        );
        assert_eq!(
            run("word", 0..4, EditAction::Format(Format::Bold), true),
            ("**word**".into(), Selections::single(2..6))
        );
        assert!(
            plan(
                "word",
                &Selections::caret(0),
                &EditAction::Format(Format::Bold),
                false
            )
            .is_none(),
            "Markdown only"
        );
        assert_eq!(
            run("x", 0..1, EditAction::Format(Format::Link), true).0,
            "[x]()"
        );
        let op = EditOp {
            range: 1..1,
            insert: "()".into(),
            select: 2..2,
        };
        assert_eq!(
            run("ab", 1..1, EditAction::Op(op, Origin::Typing), false),
            ("a()b".into(), Selections::caret(2))
        );
    }

    #[test]
    fn typing_groups_by_the_clock_it_is_given() {
        use std::time::{Duration, Instant};
        let mut d = doc("");
        let t0 = Instant::now();
        let mut sel = Selections::caret(0);
        for (i, ms) in [0u64, 200, 400, 1500, 1600].into_iter().enumerate() {
            let o = perform_at(
                &mut d,
                &sel,
                &ins("x"),
                false,
                t0 + Duration::from_millis(ms),
            )
            .expect("ok")
            .expect("changed");
            sel = o.select;
            assert_eq!(d.text.len(), i + 1);
        }
        assert_eq!(
            d.history.undo_groups(),
            2,
            "a pause of a second and more starts a new group"
        );
        d.close_history_group();
        perform_at(
            &mut d,
            &sel,
            &ins("y"),
            false,
            t0 + Duration::from_millis(1700),
        )
        .expect("ok");
        assert_eq!(
            d.history.undo_groups(),
            3,
            "a closed group takes no more typing, however quick"
        );
    }

    #[test]
    fn selected_text_joins_ranges() {
        let s = Selections::new(vec![Sel::new(0, 2), Sel::new(3, 3), Sel::new(4, 6)], 0);
        assert_eq!(selected_text("abcdefgh", &s), "ab\nef");
        assert_eq!(selected_text("abc", &Selections::caret(1)), "");
    }

    #[test]
    fn whole_lines_expands_carets_only_without_a_selection() {
        let t = "one\ntwo\nthree";
        let lines = |s: &Selections| {
            whole_lines(t, s).map(|l| {
                l.ranges()
                    .iter()
                    .map(|s| (s.anchor, s.head))
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(lines(&Selections::caret(5)), Some(vec![(4, 8)]));
        assert_eq!(lines(&Selections::caret(10)), Some(vec![(8, 13)]));
        let two = Selections::new(vec![Sel::new(1, 1), Sel::new(5, 5), Sel::new(6, 6)], 1);
        assert_eq!(lines(&two), Some(vec![(0, 4), (4, 8)]));
        assert_eq!(whole_lines(t, &two).map(|l| l.primary_range()), Some(4..8));
        let mixed = Selections::new(vec![Sel::new(0, 2), Sel::new(5, 5)], 0);
        assert_eq!(whole_lines(t, &mixed), None);
    }
}
