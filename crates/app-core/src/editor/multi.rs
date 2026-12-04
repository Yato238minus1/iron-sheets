use super::motion::{is_word_char, line_end, line_start};
use super::selection::{Sel, Selections};
use std::ops::Range;

fn column(text: &str, at: usize) -> usize {
    text[line_start(text, at)..at].chars().count()
}

pub fn line_move(text: &str, at: usize, up: bool) -> Option<usize> {
    line_move_to(text, at, up, column(text, at))
}

fn line_move_to(text: &str, at: usize, up: bool, col: usize) -> Option<usize> {
    let ls = line_start(text, at);
    let to = if up {
        line_start(text, ls.checked_sub(1)?)
    } else {
        let le = line_end(text, at);
        (le < text.len()).then_some(le + 1)?
    };
    let le = line_end(text, to);
    Some(
        text[to..le]
            .char_indices()
            .nth(col)
            .map_or(le, |(b, _)| to + b),
    )
}

pub fn add_caret(text: &str, sel: &Selections, below: bool) -> Selections {
    let r = sel.ranges();
    let (src, from) = if below {
        (&r[r.len() - 1], r[r.len() - 1].range().end)
    } else {
        (&r[0], r[0].range().start)
    };
    let col = src.goal_col.unwrap_or_else(|| column(text, from));
    let Some(at) = line_move_to(text, from, !below, col) else {
        return sel.clone();
    };
    let mut v = r.to_vec();
    v.push(Sel {
        goal_col: Some(col),
        ..Sel::new(at, at)
    });
    Selections::new(v, r.len())
}

fn word_around(text: &str, at: usize) -> Range<usize> {
    let start = text[..at]
        .char_indices()
        .rev()
        .take_while(|&(_, c)| is_word_char(c))
        .last()
        .map_or(at, |(i, _)| i);
    let end = text[at..]
        .char_indices()
        .find(|&(_, c)| !is_word_char(c))
        .map_or(text.len(), |(i, _)| at + i);
    start..end
}

fn is_word(text: &str, r: &Range<usize>) -> bool {
    !r.is_empty()
        && text[r.clone()].chars().all(is_word_char)
        && !text[..r.start]
            .chars()
            .next_back()
            .is_some_and(is_word_char)
        && !text[r.end..].chars().next().is_some_and(is_word_char)
}

pub fn select_next(text: &str, sel: &Selections, bounds: Range<usize>) -> Selections {
    let p = sel.primary().range();
    if p.is_empty() {
        let ranges = sel
            .ranges()
            .iter()
            .map(|s| {
                if s.is_empty() {
                    word_around(text, s.head)
                } else {
                    s.range()
                }
            })
            .map(|r| Sel::new(r.start, r.end))
            .collect();
        return Selections::new(ranges, sel.primary_index());
    }
    let needle = &text[p.clone()];
    let whole = is_word(text, &p);
    let r = sel.ranges();
    let find = |mut at: usize, to: usize| {
        while let Some(i) = text.get(at..to)?.find(needle) {
            let m = at + i..at + i + needle.len();
            let k = r.partition_point(|s| s.range().end <= m.start);
            match r.get(k).filter(|s| s.range().start < m.end) {
                Some(taken) => at = taken.range().end,
                None if whole && !is_word(text, &m) => at = m.end,
                None => return Some(m),
            }
        }
        None
    };
    let (lo, hi) = (
        bounds.start.min(p.start),
        bounds.end.clamp(p.end, text.len()),
    );
    let Some(m) = find(p.end, hi).or_else(|| find(lo, p.end)) else {
        return sel.clone();
    };
    let mut v = r.to_vec();
    v.push(Sel::new(m.start, m.end));
    Selections::new(v, r.len())
}

pub fn select_all(text: &str, sel: &Selections, bounds: Range<usize>) -> Selections {
    let p = match sel.primary().range() {
        r if r.is_empty() => word_around(text, r.start),
        r => r,
    };
    if p.is_empty() {
        return sel.clone();
    }
    let (needle, whole) = (&text[p.clone()], is_word(text, &p));
    let (lo, hi) = (
        bounds.start.min(p.start),
        bounds.end.clamp(p.end, text.len()),
    );
    let mut v: Vec<Sel> = text[lo..hi]
        .match_indices(needle)
        .map(|(i, _)| lo + i..lo + i + needle.len())
        .filter(|m| !whole || is_word(text, m))
        .map(|m| Sel::new(m.start, m.end))
        .collect();
    let primary = v.iter().position(|s| s.range() == p).unwrap_or(0);
    if v.is_empty() {
        v.push(Sel::new(p.start, p.end));
    }
    Selections::new(v, primary)
}

pub fn collapse(sel: &Selections) -> Selections {
    Selections::new(vec![*sel.primary()], 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::docs::Doc;
    use crate::editor::action::{EditAction, Motion, perform, selected_text};

    fn heads(s: &Selections) -> Vec<usize> {
        s.ranges().iter().map(|s| s.head).collect()
    }

    fn ranges(s: &Selections) -> Vec<Range<usize>> {
        s.ranges().iter().map(Sel::range).collect()
    }

    #[test]
    fn select_all_takes_every_whole_word_occurrence() {
        let text = "cat catalog cat. Cat cat";
        let s = select_all(text, &Selections::caret(13), 0..text.len());
        assert_eq!(ranges(&s), vec![0..3, 12..15, 21..24]);
        assert_eq!(
            s.primary().range(),
            12..15,
            "the caret's own word stays primary"
        );
        let s = select_all(text, &Selections::single(0..2), 0..text.len());
        assert_eq!(ranges(&s), vec![0..2, 4..6, 12..14, 21..23]);
        let t = "a  b";
        assert_eq!(
            ranges(&select_all(t, &Selections::caret(2), 0..t.len())),
            vec![2..2]
        );
    }

    #[test]
    fn carets_go_to_the_same_char_column_clamped_to_the_line() {
        let t = "abcdef\nab\nabcdéf\n";
        assert_eq!(line_move(t, 4, false), Some(9), "a short line: its end");
        assert_eq!(line_move(t, 8, false), Some(11));
        assert_eq!(line_move(t, 14, true), Some(9));
        assert_eq!(
            line_move("aéb\nxyz", 3, false),
            Some(7),
            "char columns, not bytes (é is two bytes)"
        );
        assert_eq!(line_move(t, 2, true), None, "the first line");
        assert_eq!(line_move(t, 18, false), None, "the last (empty) line");
        assert_eq!(
            line_move(t, 13, false),
            Some(18),
            "onto the empty last line"
        );
        let s = add_caret(t, &Selections::caret(3), true);
        assert_eq!(
            (heads(&s), s.primary_index()),
            (vec![3, 9], 1),
            "the new caret is the primary"
        );
        let s = add_caret(t, &s, true);
        assert_eq!(
            heads(&s),
            vec![3, 9, 13],
            "below the bottommost, at the column the chain started from"
        );
        let s = add_caret(t, &s, false);
        assert_eq!(heads(&s), vec![3, 9, 13], "nothing above the first line");
        assert_eq!(
            add_caret("one", &Selections::caret(1), true),
            Selections::caret(1)
        );
        assert_eq!(
            heads(&add_caret(
                t,
                &Selections::new(vec![Sel::new(8, 2)], 0),
                true
            )),
            vec![2, 11]
        );
        assert_eq!(
            add_caret(t, &Selections::new(vec![Sel::new(8, 12)], 0), false)
                .primary()
                .head,
            1
        );
    }

    #[test]
    fn added_carets_keep_their_column_across_a_short_line() {
        let t = "abcdef\nab\nabcdef\n\nabcdef";
        let mut s = Selections::caret(5);
        for _ in 0..4 {
            s = add_caret(t, &s, true);
        }
        assert_eq!(heads(&s), vec![5, 9, 15, 17, 23]);
        let mut s = Selections::caret(22);
        for _ in 0..4 {
            s = add_caret(t, &s, false);
        }
        assert_eq!(heads(&s), vec![4, 9, 14, 17, 22]);
        let typed = s.map(&crate::editor::transaction::Transaction::one(
            0..0,
            "x",
            crate::editor::transaction::Origin::Typing,
        ));
        assert!(
            typed.ranges().iter().all(|s| s.goal_col.is_none()),
            "an edit forgets the goal"
        );
    }

    #[test]
    fn next_occurrence_selects_the_word_then_adds_matches_wrapping_around() {
        let t = "foo bar foo foobar foo";
        let s = next(t, &Selections::caret(9));
        assert_eq!(
            s,
            Selections::single(8..11),
            "first press: the word under the caret"
        );
        let s = next(t, &s);
        assert_eq!(
            ranges(&s),
            vec![8..11, 19..22],
            "a whole word skips `foobar`"
        );
        assert_eq!(s.primary().range(), 19..22, "the new one is the primary");
        let s = next(t, &s);
        assert_eq!(
            (ranges(&s), s.primary().range()),
            (vec![0..3, 8..11, 19..22], 0..3),
            "wraps to the start"
        );
        assert_eq!(next(t, &s), s, "all selected: unchanged");
        let s = next(t, &Selections::single(1..3));
        assert_eq!(s.primary().range(), 9..11);
        assert_eq!(
            next("a  b", &Selections::caret(2)),
            Selections::caret(2),
            "no word at the caret"
        );
        assert_eq!(
            next("x", &Selections::single(0..1)),
            Selections::single(0..1),
            "no other occurrence"
        );
        assert_eq!(collapse(&s), Selections::single(9..11));
    }

    fn next(t: &str, s: &Selections) -> Selections {
        select_next(t, s, 0..t.len())
    }

    #[test]
    #[ignore = "perf measurement"]
    fn select_next_time_on_a_5mb_note() {
        let t = format!("needle {}", "lorem ipsum dolor sit amet\n".repeat(200_000));
        let s = Selections::single(0..6);
        let mut best = f64::MAX;
        for _ in 0..5 {
            let at = std::time::Instant::now();
            assert_eq!(next(&t, &s), s);
            best = best.min(at.elapsed().as_secs_f64() * 1000.0);
        }
        println!(
            "PERF select_next {} MB, no other occurrence: best of 5 {best:.2} ms",
            t.len() >> 20
        );
    }

    #[test]
    fn next_occurrence_may_overlap_one_that_is_taken() {
        let t = "xaba xababa";
        let s = Selections::new(vec![Sel::new(1, 4), Sel::new(5, 7)], 0);
        let s = next(t, &s);
        assert_eq!(
            (ranges(&s), s.primary().range()),
            (vec![1..4, 5..7, 8..11], 8..11)
        );
    }

    #[test]
    fn next_occurrence_stays_in_and_wraps_within_its_bounds() {
        let t = "# A\nfoo\n# B\nfoo foo\n# C\nfoo\n";
        let b = 8..20;
        let s = select_next(t, &Selections::single(16..19), b.clone());
        assert_eq!(
            (ranges(&s), s.primary().range()),
            (vec![12..15, 16..19], 12..15)
        );
        assert_eq!(
            select_next(t, &s, b),
            s,
            "the section's two are selected: nothing more"
        );
    }

    #[test]
    fn touching_and_overlapping_selections_merge() {
        let s = Selections::new(vec![Sel::new(2, 2), Sel::new(5, 5), Sel::new(2, 2)], 2);
        assert_eq!((heads(&s), s.primary_index()), (vec![2, 5], 0));
        let mut d = Doc::scratch("ab");
        let s = Selections::new(vec![Sel::new(1, 1), Sel::new(2, 2)], 1);
        let o = perform(
            &mut d,
            &s,
            &EditAction::Delete {
                motion: Motion::Char,
                forward: false,
            },
            false,
        )
        .expect("ok")
        .expect("changed");
        assert_eq!((d.text.as_str(), heads(&o.select)), ("", vec![0]));
        let mut d = Doc::scratch("aabb");
        let s = Selections::new(vec![Sel::new(0, 2), Sel::new(2, 4)], 0);
        let o = perform(&mut d, &s, &EditAction::Insert("x".into()), false)
            .expect("ok")
            .expect("changed");
        assert_eq!((d.text.as_str(), heads(&o.select)), ("xx", vec![1, 2]));
    }

    #[test]
    fn every_caret_edits_in_one_undoable_transaction() {
        let mut d = Doc::scratch("- a\n- b\n- c");
        let mut sel = add_caret(
            &d.text,
            &add_caret(&d.text, &Selections::caret(3), true),
            true,
        );
        assert_eq!(heads(&sel), vec![3, 7, 11]);
        let before = sel.clone();
        let t0 = std::time::Instant::now();
        let go = |d: &mut Doc, sel: &mut Selections, a: EditAction| {
            let o = crate::editor::action::perform_at(d, sel, &a, true, t0)
                .expect("ok")
                .expect("changed");
            *sel = o.select;
        };
        for c in ["x", "y"] {
            go(&mut d, &mut sel, EditAction::Insert(c.into()));
        }
        assert_eq!(d.text, "- axy\n- bxy\n- cxy");
        assert_eq!(
            d.history.undo_groups(),
            1,
            "typing at three carets is one undo group"
        );
        go(
            &mut d,
            &mut sel,
            EditAction::Delete {
                motion: Motion::Char,
                forward: false,
            },
        );
        assert_eq!(d.text, "- ax\n- bx\n- cx");
        go(&mut d, &mut sel, EditAction::Newline);
        assert_eq!(
            d.text, "- ax\n- \n- bx\n- \n- cx\n- ",
            "every caret continues its list"
        );
        assert_eq!(heads(&sel), vec![7, 15, 23]);
        go(&mut d, &mut sel, EditAction::Paste("p".into()));
        assert_eq!(d.text, "- ax\n- p\n- bx\n- p\n- cx\n- p");
        sel = Selections::new(
            sel.ranges()
                .iter()
                .map(|s| Sel::new(s.head - 1, s.head))
                .collect(),
            0,
        );
        assert_eq!(
            selected_text(&d.text, &sel),
            "p\np\np",
            "copy joins the selections with line breaks"
        );
        go(&mut d, &mut sel, EditAction::Cut);
        assert_eq!(d.text, "- ax\n- \n- bx\n- \n- cx\n- ");
        for _ in 0..5 {
            go(&mut d, &mut sel, EditAction::Undo);
        }
        assert_eq!(d.text, "- a\n- b\n- c");
        assert_eq!(sel, before, "undo brings every caret back");
    }

    #[test]
    fn a_newline_whose_list_edits_would_overlap_falls_back_to_plain_breaks() {
        let s = Selections::new(vec![Sel::new(1, 1), Sel::new(2, 2)], 0);
        let mut d = Doc::scratch("- ");
        let o = perform(&mut d, &s, &EditAction::Newline, true)
            .expect("ok")
            .expect("changed");
        assert_eq!((d.text.as_str(), heads(&o.select)), ("-\n \n", vec![2, 4]));
    }

    #[test]
    fn multiple_selections_survive_a_foreign_edit() {
        let mut d = Doc::scratch("one two one");
        let v = d.version;
        let s = next(&d.text, &next(&d.text, &Selections::caret(1)));
        assert_eq!(ranges(&s), vec![0..3, 8..11]);
        d.apply(crate::editor::transaction::Transaction::one(
            4..4,
            "NEW ",
            crate::editor::transaction::Origin::Remote(7),
        ))
        .expect("applied");
        let m = d.map_selections(v, &s).expect("mapped");
        assert_eq!((ranges(&m), m.primary_index()), (vec![0..3, 12..15], 1));
    }
}
