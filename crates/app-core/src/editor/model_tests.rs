use super::buffer::LineIndex;
use super::history::History;
use super::selection::{Sel, Selections};
use super::transaction::{Assoc, Edit, EditError, Origin, Transaction};
use crate::docs::{Doc, count_text};
use std::ops::Range;
use std::time::{Duration, Instant};

struct Lcg(u64);
impl Lcg {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % n
    }
}

fn piece(r: &mut Lcg) -> String {
    const BITS: [&str; 12] = [
        "a", "word", " ", "\n", "\n\n", "é", "字", "😀", "\u{301}", "\t", "x y", "ab\ncd",
    ];
    (0..r.next(5)).map(|_| BITS[r.next(BITS.len())]).collect()
}

fn offsets(chars: &[char]) -> Vec<usize> {
    let mut v = vec![0];
    for c in chars {
        v.push(v.last().copied().unwrap_or(0) + c.len_utf8());
    }
    v
}

fn random_edits(r: &mut Lcg, len: usize) -> Vec<(Range<usize>, String)> {
    let k = if r.next(10) == 0 {
        5 + r.next(8)
    } else {
        r.next(4)
    };
    let mut cuts: Vec<usize> = (0..2 * k).map(|_| r.next(len + 1)).collect();
    cuts.sort_unstable();
    cuts.chunks(2).map(|c| (c[0]..c[1], piece(r))).collect()
}

fn to_tx(edits: &[(Range<usize>, String)], offs: &[usize], origin: Origin) -> Transaction {
    Transaction {
        edits: edits
            .iter()
            .map(|(r, s)| Edit {
                range: offs[r.start]..offs[r.end],
                insert: s.clone(),
            })
            .collect(),
        select: None,
        origin,
    }
}

fn ref_apply(chars: &mut Vec<char>, edits: &[(Range<usize>, String)]) {
    for (r, s) in edits.iter().rev() {
        chars.splice(r.clone(), s.chars());
    }
}

fn ref_map(edits: &[(Range<usize>, String)], p: usize, assoc: Assoc) -> usize {
    let mut shift = 0isize;
    for (r, s) in edits {
        let l = s.chars().count();
        if p < r.start {
            break;
        }
        if p > r.end {
            shift += l as isize - r.len() as isize;
            continue;
        }
        let after = if r.is_empty() {
            assoc == Assoc::After
        } else if p == r.start {
            false
        } else if p == r.end {
            true
        } else {
            assoc == Assoc::After
        };
        return (r.start as isize + shift) as usize + if after { l } else { 0 };
    }
    (p as isize + shift) as usize
}

fn check_index(doc: &mut Doc, ctx: &str) {
    let fresh = LineIndex::new(&doc.text);
    assert_eq!(doc.line_index(), &fresh, "{ctx}");
}

fn naive_apply(text: &str, tx: &Transaction) -> String {
    let mut t = text.to_string();
    for e in tx.edits.iter().rev() {
        t.replace_range(e.range.clone(), &e.insert);
    }
    t
}

#[test]
fn transactions_agree_with_the_reference_model() {
    for seed in 0..80 {
        let mut r = Lcg(seed + 1);
        let init: String = (0..r.next(30)).map(|_| piece(&mut r)).collect();
        let mut doc = Doc::scratch(&init);
        let mut chars: Vec<char> = init.chars().collect();
        assert_eq!(doc.line_index(), &LineIndex::new(&init));
        for step in 0..120 {
            let offs = offsets(&chars);
            let edits = random_edits(&mut r, chars.len());
            let tx = to_tx(&edits, &offs, Origin::Command);
            let old = doc.text.clone();
            let ctx = format!("seed {seed} step {step}");

            let mut new_chars = chars.clone();
            ref_apply(&mut new_chars, &edits);
            let new_offs = offsets(&new_chars);
            for assoc in [Assoc::Before, Assoc::After] {
                let mut last = 0;
                for p in 0..=chars.len() {
                    let m = tx.map(offs[p], assoc);
                    assert_eq!(
                        m,
                        new_offs[ref_map(&edits, p, assoc)],
                        "{ctx}: map of char {p} {assoc:?}"
                    );
                    assert!(m >= last, "{ctx}: map not monotone");
                    last = m;
                }
            }

            let sels: Vec<Sel> = (0..=r.next(4))
                .map(|_| Sel::new(offs[r.next(chars.len() + 1)], offs[r.next(chars.len() + 1)]))
                .collect();
            let mapped = Selections::new(sels.clone(), 0).map(&tx);
            let mut expect: Vec<(usize, usize)> = Selections::new(sels, 0)
                .ranges()
                .iter()
                .map(|s| {
                    let rg = s.range();
                    let (a, b) = if rg.is_empty() {
                        (Assoc::After, Assoc::After)
                    } else {
                        (Assoc::Before, Assoc::After)
                    };
                    (tx.map(rg.start, a), tx.map(rg.end, b))
                })
                .collect();
            expect.sort_unstable();
            let mut merged: Vec<(usize, usize)> = Vec::new();
            for (s, e) in expect {
                match merged.last_mut() {
                    Some(l) if s < l.1 || (s == e && l.0 == l.1 && s == l.0) => l.1 = l.1.max(e),
                    _ => merged.push((s, e)),
                }
            }
            let got: Vec<(usize, usize)> = mapped
                .ranges()
                .iter()
                .map(|s| (s.range().start, s.range().end))
                .collect();
            assert_eq!(got, merged, "{ctx}: selections");
            assert!(
                got.contains(&(mapped.primary_range().start, mapped.primary_range().end)),
                "{ctx}: primary kept"
            );

            doc.apply(tx.clone()).expect("valid transaction");
            let inverse = tx.invert(&old);
            chars = new_chars;
            assert_eq!(doc.text, chars.iter().collect::<String>(), "{ctx}: text");
            assert_eq!(doc.text, naive_apply(&old, &tx), "{ctx}: text (naive)");
            check_index(&mut doc, &format!("{ctx}: line index"));
            assert_eq!(doc.counts(), count_text(&doc.text), "{ctx}: counts");
            assert_eq!(
                naive_apply(&doc.text, &inverse),
                old,
                "{ctx}: invert round trip"
            );
            assert_eq!(
                inverse.invert(&doc.text).edits,
                tx.edits,
                "{ctx}: invert of invert"
            );
        }
    }
}

#[test]
fn invalid_transactions_change_nothing() {
    let mut doc = Doc::scratch("aé\nb");
    let v = doc.version;
    for edits in [
        vec![Edit {
            range: 2..2,
            insert: "x".into(),
        }],
        vec![Edit {
            range: 0..9,
            insert: "x".into(),
        }],
        vec![
            Edit {
                range: 3..4,
                insert: String::new(),
            },
            Edit {
                range: 1..2,
                insert: String::new(),
            },
        ],
        vec![
            Edit {
                range: 0..2,
                insert: String::new(),
            },
            Edit {
                range: 1..3,
                insert: String::new(),
            },
        ],
    ] {
        assert!(
            doc.apply(Transaction {
                edits,
                select: None,
                origin: Origin::Command
            })
            .is_err()
        );
    }
    assert!(matches!(
        doc.apply(Transaction::one(2..2, "x", Origin::Command)),
        Err(EditError::NotCharBoundary)
    ));
    assert_eq!((doc.text.as_str(), doc.version), ("aé\nb", v));
    assert_eq!(doc.undo().map(|_| ()), None);
}

#[test]
fn undo_then_redo_is_identity_and_the_bound_holds() {
    for seed in 0..40 {
        let mut r = Lcg(seed + 100);
        let init: String = (0..r.next(20)).map(|_| piece(&mut r)).collect();
        let mut doc = Doc::scratch(&init);
        doc.history = History::with_limits(3000, 40);
        let mut chars: Vec<char> = init.chars().collect();
        let n = 30 + r.next(60);
        for _ in 0..n {
            let offs = offsets(&chars);
            let edits = random_edits(&mut r, chars.len());
            let origin = if r.next(2) == 0 {
                Origin::Typing
            } else {
                Origin::Paste
            };
            ref_apply(&mut chars, &edits);
            doc.apply(to_tx(&edits, &offs, origin)).expect("valid");
            assert!(
                doc.history.undo_groups() <= 1
                    || doc.history.undo_bytes() - doc.history.oldest_bytes() <= 3000,
                "seed {seed}: bytes {}",
                doc.history.undo_bytes()
            );
            assert!(doc.history.undo_groups() <= 40);
        }
        let end = doc.text.clone();
        let mut down = vec![end.clone()];
        while doc.undo().is_some() {
            check_index(&mut doc, "");
            assert_eq!(doc.counts(), count_text(&doc.text));
            down.push(doc.text.clone());
        }
        assert_eq!(doc.history.redo_groups(), down.len() - 1, "seed {seed}");
        let mut up = vec![doc.text.clone()];
        while doc.redo().is_some() {
            up.push(doc.text.clone());
        }
        up.reverse();
        assert_eq!(up, down, "seed {seed}: redo walks the same states back");
        assert_eq!(doc.text, end);
        check_index(&mut doc, "");
    }
    let mut doc = Doc::scratch("start");
    for i in 0..50 {
        doc.apply(Transaction::one(
            i % 5..i % 5,
            format!("{i}"),
            Origin::Command,
        ))
        .expect("valid");
    }
    while doc.undo().is_some() {}
    assert_eq!(doc.text, "start");
    assert!(!doc.is_dirty());
    while doc.redo().is_some() {}
    assert!(doc.is_dirty());
}

#[test]
fn an_edit_larger_than_the_bound_stays_undoable_while_typing_goes_on() {
    let mut doc = Doc::scratch("ab");
    doc.history = History::with_limits(4000, 10);
    doc.apply(Transaction::one(0..0, "x".repeat(5000), Origin::Command))
        .expect("valid");
    let before = doc.text.clone();
    doc.apply(Transaction::one(0..5000, "z".repeat(5000), Origin::Replace))
        .expect("valid");
    assert_eq!(doc.history.undo_groups(), 1, "older steps make room");
    for i in 0..3 {
        doc.apply(Transaction::one(i..i, "a ", Origin::Command))
            .expect("valid");
    }
    for _ in 0..3 {
        assert!(doc.undo().is_some());
    }
    assert!(doc.undo().is_some(), "the replace-all itself");
    assert_eq!(doc.text, before);
    while doc.redo().is_some() {}
    assert_eq!(doc.text.len(), 5008);
}

#[test]
#[ignore = "measurement, run in release"]
fn edit_cost_in_a_20mb_note() {
    let line = "some words of a long note\n";
    let text = line.repeat((20 << 20) / line.len());
    for (name, carets, gap) in [
        ("1 caret", 1usize, 0usize),
        ("4 carets", 4, 26),
        ("5 carets", 5, 26),
        ("40 carets", 40, 26),
        ("40 carets all over", 40, 500_000),
    ] {
        let mut doc = Doc::scratch(&text);
        let mut t: Vec<_> = (0..41)
            .map(|k| {
                let edits = (0..carets)
                    .map(|c| Edit {
                        range: k + c * (gap + k)..k + c * (gap + k),
                        insert: "x".into(),
                    })
                    .collect();
                let tx = Transaction {
                    edits,
                    select: None,
                    origin: Origin::Command,
                };
                let t = std::time::Instant::now();
                doc.apply(tx).expect("valid");
                t.elapsed()
            })
            .collect();
        t.sort();
        eprintln!(
            "EDIT 20 MB, {name}: median {:.2?}, max {:.2?}",
            t[20], t[40]
        );
    }
}

#[test]
fn no_op_transactions_leave_no_history_and_keep_it_valid() {
    let mut doc = Doc::scratch("ab");
    doc.apply(Transaction::one(1..1, "x", Origin::Command))
        .expect("valid");
    doc.apply(Transaction::one(0..0, "", Origin::Command))
        .expect("valid");
    doc.apply(Transaction {
        edits: vec![
            Edit {
                range: 0..0,
                insert: String::new(),
            },
            Edit {
                range: 2..2,
                insert: String::new(),
            },
        ],
        select: None,
        origin: Origin::Command,
    })
    .expect("valid");
    assert_eq!(doc.history.undo_groups(), 1);
    assert!(doc.undo().is_some());
    assert_eq!(doc.text, "ab");
}

#[test]
fn read_only_documents_refuse_edits_and_undo() {
    let mut doc = Doc::scratch("ab");
    doc.apply(Transaction::one(0..0, "x", Origin::Command))
        .expect("valid");
    doc.read_only = true;
    assert_eq!(
        doc.apply(Transaction::one(0..0, "y", Origin::Command))
            .err(),
        Some(EditError::ReadOnly)
    );
    assert!(!doc.apply_edit(0..0, "y") && doc.undo().is_none());
    assert_eq!(doc.text, "xab");
}

#[test]
fn undoing_back_to_the_saved_text_is_clean() {
    let mut doc = Doc::scratch("hello");
    assert!(!doc.is_dirty());
    doc.apply(Transaction::one(5..5, "!", Origin::Command))
        .expect("valid");
    doc.apply(Transaction::one(0..1, "J", Origin::Command))
        .expect("valid");
    assert!(doc.is_dirty());
    doc.undo();
    assert!(doc.is_dirty());
    doc.undo();
    assert!(!doc.is_dirty(), "the saved text is back");
    doc.redo();
    assert!(doc.is_dirty());
}

#[test]
fn map_of_two_inserts_at_one_position_is_pinned() {
    let tx = Transaction {
        edits: vec![
            Edit {
                range: 1..1,
                insert: "XX".into(),
            },
            Edit {
                range: 1..1,
                insert: "Y".into(),
            },
        ],
        select: None,
        origin: Origin::Command,
    };
    assert_eq!(tx.map(1, Assoc::Before), 1);
    assert_eq!(tx.map(1, Assoc::After), 3);
    assert_eq!(tx.map(0, Assoc::After), 0);
    assert_eq!(tx.map(2, Assoc::Before), 5);
}

#[test]
fn text_changed_behind_the_history_is_not_undone_into_garbage() {
    let mut doc = Doc::scratch("abc");
    doc.apply(Transaction::one(0..0, "x", Origin::Command))
        .expect("valid");
    doc.text.push_str("zzz");
    doc.touch();
    assert!(doc.undo().is_none());
    assert_eq!(doc.text, "xabczzz");
    doc.apply(Transaction::one(0..0, "\n", Origin::Command))
        .expect("valid");
    check_index(&mut doc, "");
}

enum Op {
    Type(usize, &'static str),
    Del(Range<usize>),
    Paste(usize, &'static str),
    Cmd(usize, &'static str),
    Break,
}
use Op::*;

#[test]
fn grouping_rules() {
    type Row = (&'static str, Vec<(Op, u64)>, usize);
    let table: Vec<Row> = vec![
        (
            "typing a word is one group",
            vec![(Type(0, "a"), 0), (Type(1, "b"), 100), (Type(2, "c"), 100)],
            1,
        ),
        (
            "a pause over 1 s splits",
            vec![(Type(0, "a"), 0), (Type(1, "b"), 100), (Type(2, "c"), 1500)],
            2,
        ),
        (
            "a space joins, then closes the group",
            vec![
                (Type(0, "a"), 0),
                (Type(1, " "), 10),
                (Type(2, "b"), 10),
                (Type(3, "c"), 10),
            ],
            2,
        ),
        (
            "a newline closes it too",
            vec![(Type(0, "a"), 0), (Type(1, "\n"), 10), (Type(2, "b"), 10)],
            2,
        ),
        (
            "a caret jump splits",
            vec![(Type(0, "a"), 0), (Type(1, "b"), 10), (Type(0, "c"), 10)],
            2,
        ),
        (
            "explicit break splits",
            vec![(Type(0, "a"), 0), (Break, 0), (Type(1, "b"), 10)],
            2,
        ),
        (
            "pastes never join",
            vec![(Paste(0, "a"), 0), (Paste(1, "b"), 10)],
            2,
        ),
        (
            "commands never join",
            vec![(Cmd(0, "a"), 0), (Cmd(1, "b"), 10)],
            2,
        ),
        (
            "a paste ends a typing group",
            vec![(Type(0, "a"), 0), (Paste(1, "b"), 10), (Type(2, "c"), 10)],
            3,
        ),
        (
            "backspaces join",
            vec![
                (Type(0, "abcd"), 0),
                (Break, 0),
                (Del(3..4), 10),
                (Del(2..3), 10),
                (Del(1..2), 10),
            ],
            2,
        ),
        (
            "delete key joins",
            vec![
                (Type(0, "abcd"), 0),
                (Break, 0),
                (Del(1..2), 10),
                (Del(1..2), 10),
            ],
            2,
        ),
        (
            "typing then backspace are two groups",
            vec![(Type(0, "ab"), 0), (Del(1..2), 10)],
            2,
        ),
        (
            "deleting away from the last deletion splits",
            vec![
                (Type(0, "abcdef"), 0),
                (Break, 0),
                (Del(5..6), 10),
                (Del(1..2), 10),
            ],
            3,
        ),
    ];
    for (name, ops, groups) in table {
        let mut doc = Doc::scratch("");
        let mut now = Instant::now();
        for (op, ms) in ops {
            now += Duration::from_millis(ms);
            let tx = match op {
                Type(at, s) => Transaction::one(at..at, s, Origin::Typing),
                Del(r) => Transaction::one(r, "", Origin::Typing),
                Paste(at, s) => Transaction::one(at..at, s, Origin::Paste),
                Cmd(at, s) => Transaction::one(at..at, s, Origin::Command),
                Break => {
                    doc.close_history_group();
                    continue;
                }
            };
            doc.apply_at(tx, None, now).expect("valid");
        }
        assert_eq!(doc.history.undo_groups(), groups, "{name}");
        while doc.undo().is_some() {}
        assert_eq!(doc.text, "", "{name}: all the way back");
    }
}

#[test]
fn undo_restores_the_selection_stored_with_the_edit() {
    let mut doc = Doc::scratch("hello");
    let mut tx = Transaction::one(5..5, "!", Origin::Command);
    tx.select = Some(Selections::caret(6));
    doc.apply_at(tx, Some(Selections::single(1..3)), Instant::now())
        .expect("valid");
    assert_eq!(
        doc.undo().and_then(|a| a.select).map(|s| s.primary_range()),
        Some(1..3)
    );
    assert_eq!(
        doc.redo().and_then(|a| a.select).map(|s| s.primary_range()),
        Some(6..6)
    );
}

#[test]
#[ignore = "timing probe: cargo test -p iron-sheets-app-core --release -- --ignored --nocapture apply_at_20mb"]
fn apply_at_20mb() {
    let text = "lorem ipsum dolor sit amet, consectetur\n".repeat(20 * 1024 * 1024 / 40);
    let mut doc = Doc::scratch(&text);
    let t = Instant::now();
    doc.line_index();
    eprintln!("first line index: {:?}", t.elapsed());
    let mut r = Lcg(7);
    let mut times: Vec<Duration> = (0..400)
        .map(|i| {
            let at = r.next(doc.text.len());
            let t = Instant::now();
            doc.apply(Transaction::one(
                at..at,
                if i % 7 == 0 { "\n" } else { "a" },
                Origin::Typing,
            ))
            .expect("valid");
            t.elapsed()
        })
        .collect();
    times.sort();
    eprintln!(
        "Doc::apply 1 char at {} bytes: median {:?}, p90 {:?}, max {:?}",
        doc.text.len(),
        times[200],
        times[360],
        times[399]
    );
    check_index(&mut doc, "");
    assert!(times[200] < Duration::from_micros(1500), "gate: 1.5 ms");
}

struct Tomb {
    c: char,
    ins: usize,
    del: Option<usize>,
}

fn tomb_apply(v: &mut Vec<Tomb>, edits: &[(Range<usize>, String)], step: usize) {
    let vis: Vec<usize> = (0..v.len()).filter(|&i| v[i].del.is_none()).collect();
    let end = v.len();
    for (r, s) in edits.iter().rev() {
        for &i in &vis[r.clone()] {
            v[i].del = Some(step);
        }
        let at = vis.get(r.start).copied().unwrap_or(end);
        v.splice(
            at..at,
            s.chars().map(|c| Tomb {
                c,
                ins: step,
                del: None,
            }),
        );
    }
}

fn tomb_text(v: &[Tomb], undone: &[usize]) -> String {
    v.iter()
        .filter(|t| !undone.contains(&t.ins) && t.del.is_none_or(|d| undone.contains(&d)))
        .map(|t| t.c)
        .collect()
}

fn run_plan(text: &str, plan: &super::history::UndoPlan) -> String {
    let mut t = text.to_owned();
    for tx in &plan.txs {
        assert!(super::history::apply_to(&mut t, tx), "plan applies");
    }
    t
}

#[test]
fn selective_undo_of_independent_steps_in_any_order() {
    let mut doc = Doc::scratch("one\ntwo\nthree\n");
    doc.apply(Transaction::one(0..3, "ONE", Origin::Command))
        .expect("valid");
    doc.apply(Transaction::one(8..13, "THREE", Origin::Command))
        .expect("valid");
    doc.apply(Transaction::one(4..4, "2:", Origin::Command))
        .expect("valid");
    assert_eq!(doc.text, "ONE\n2:two\nTHREE\n");
    let p = doc.history.plan_undo(0).expect("plan");
    assert_eq!(p.steps, [0]);
    assert_eq!(run_plan(&doc.text, &p), "one\n2:two\nTHREE\n");
    let p = doc.history.plan_undo(1).expect("plan");
    assert_eq!(
        (p.steps.as_slice(), run_plan(&doc.text, &p).as_str()),
        (&[1][..], "ONE\n2:two\nthree\n")
    );
    let p = doc.history.plan_undo(2).expect("plan");
    assert_eq!(run_plan(&doc.text, &p), "ONE\ntwo\nTHREE\n");
    assert!(doc.history.plan_undo(3).is_none());
}

#[test]
fn overlapping_later_steps_are_a_conflict_and_join_the_closure() {
    let mut doc = Doc::scratch("abc");
    doc.apply(Transaction::one(3..3, " hello", Origin::Command))
        .expect("valid");
    doc.apply(Transaction::one(4..9, "HELLO", Origin::Command))
        .expect("valid");
    doc.apply(Transaction::one(0..0, ">", Origin::Command))
        .expect("valid");
    assert_eq!(doc.text, ">abc HELLO");
    let p = doc.history.plan_undo(0).expect("plan");
    assert_eq!(p.steps, [0, 1], "step 1 rewrote what step 0 typed");
    assert_eq!(run_plan(&doc.text, &p), ">abc");
    let p = doc.history.plan_undo(1).expect("plan");
    assert_eq!(
        (p.steps.as_slice(), run_plan(&doc.text, &p).as_str()),
        (&[1][..], ">abc hello")
    );
    let mut doc = Doc::scratch("ab");
    doc.apply(Transaction::one(1..1, "X", Origin::Command))
        .expect("valid");
    doc.apply(Transaction::one(2..2, "Y", Origin::Command))
        .expect("valid");
    assert_eq!(
        doc.history.plan_undo(0).expect("plan").steps,
        [0, 1],
        "adjacent counts as touching"
    );
}

#[test]
fn selective_undo_matches_a_tombstone_model_for_random_scripts() {
    let mut single = 0;
    let mut closures = 0;
    for seed in 0..120 {
        let mut r = Lcg(seed * 7 + 3);
        let init: String = (0..r.next(12)).map(|_| piece(&mut r)).collect();
        let mut doc = Doc::scratch(&init);
        doc.history = History::with_limits(usize::MAX / 2, 10_000);
        let mut tomb: Vec<Tomb> = init
            .chars()
            .map(|c| Tomb {
                c,
                ins: usize::MAX,
                del: None,
            })
            .collect();
        let mut chars: Vec<char> = init.chars().collect();
        let n = 2 + r.next(12);
        let mut step = 0;
        for _ in 0..n {
            let offs = offsets(&chars);
            let edits = random_edits(&mut r, chars.len());
            let groups = doc.history.undo_groups();
            if doc.apply(to_tx(&edits, &offs, Origin::Command)).is_err() {
                continue;
            }
            ref_apply(&mut chars, &edits);
            if doc.history.undo_groups() > groups {
                tomb_apply(&mut tomb, &edits, step);
                step += 1;
            }
        }
        assert_eq!(doc.text, tomb_text(&tomb, &[]), "seed {seed}: model");
        for k in 0..step {
            let p = doc.history.plan_undo(k).expect("plan");
            assert!(p.steps.contains(&k) && p.steps[0] == k, "seed {seed} k {k}");
            if p.steps.len() == 1 {
                single += 1;
            } else {
                closures += 1;
            }
            assert_eq!(
                run_plan(&doc.text, &p),
                tomb_text(&tomb, &p.steps),
                "seed {seed} k {k} steps {:?}",
                p.steps
            );
        }
    }
    assert!(single > 50 && closures > 20, "{single} {closures}");
}

#[test]
fn doc_selective_undo_is_one_recorded_step() {
    let mut doc = Doc::scratch("one two");
    doc.apply(Transaction::one(0..3, "1", Origin::Command))
        .expect("valid");
    doc.apply(Transaction::one(2..5, "2", Origin::Command))
        .expect("valid");
    let p = doc.undo_plan(0).expect("plan");
    let tx = doc.apply_undo_plan(&p).expect("applies").expect("changed");
    assert_eq!(tx.origin, Origin::SelectiveUndo);
    assert_eq!(doc.text, "one 2");
    assert_eq!(doc.history.undo_groups(), 3);
    doc.undo();
    assert_eq!(doc.text, "1 2", "Ctrl+Z takes the selective undo back");
}

#[test]
fn reconstruct_gives_the_text_around_a_step() {
    let mut doc = Doc::scratch("a");
    doc.apply(Transaction::one(1..1, "b", Origin::Command))
        .expect("valid");
    doc.apply(Transaction::one(2..2, "c", Origin::Command))
        .expect("valid");
    doc.apply(Transaction::one(0..1, "A", Origin::Command))
        .expect("valid");
    assert_eq!(
        doc.history.reconstruct(&doc.text, 1),
        Some(("ab".into(), "abc".into()))
    );
    assert_eq!(
        doc.history.reconstruct(&doc.text, 2),
        Some(("abc".into(), "Abc".into()))
    );
}

#[test]
fn export_and_import_round_trip_through_postcard_and_respect_limits() {
    use super::history::{Limits, Saved};
    let mut doc = Doc::scratch("x");
    for i in 0..20 {
        doc.apply(Transaction::one(0..0, format!("{i},"), Origin::Command))
            .expect("valid");
    }
    doc.undo();
    doc.undo();
    let all = Limits {
        groups: 1000,
        bytes: 1 << 22,
        since_ms: 0,
    };
    let saved = doc.history.export(all).to_saved();
    assert_eq!((saved.undo.len(), saved.redo.len()), (18, 2));
    let bytes = postcard::to_stdvec(&saved).expect("encode");
    let back: Saved = postcard::from_bytes(&bytes).expect("decode");
    assert_eq!(back, saved);
    let mut fresh = Doc::scratch(&doc.text);
    fresh.history.import(back, Instant::now());
    let mut a = doc.text.clone();
    while fresh.undo().is_some() {
        doc.undo();
        assert_eq!(fresh.text, doc.text);
        a.clone_from(&fresh.text);
    }
    assert_eq!(a, "x");
    while fresh.redo().is_some() {}
    assert_eq!(fresh.history.redo_groups(), 0);
    let few = doc.history.export(Limits { groups: 3, ..all }).to_saved();
    assert_eq!(few.redo.len(), 3);
    let none = doc
        .history
        .export(Limits {
            since_ms: u64::MAX,
            ..all
        })
        .to_saved();
    assert!(none.is_empty());
}

fn spread(len: usize, n: usize, from: usize, salt: usize) -> Transaction {
    let step = (len - from) / n;
    Transaction {
        edits: (0..n)
            .map(|i| {
                let at = from + i * step + (salt % 7);
                Edit {
                    range: at..at + 1,
                    insert: "yz".into(),
                }
            })
            .collect(),
        select: None,
        origin: Origin::Command,
    }
}

#[test]
fn plan_undo_cost_in_bad_cases() {
    let base = "word ".repeat(20_000);
    let time = |doc: &Doc, k: usize| {
        let t = Instant::now();
        let p = doc.history.plan_undo(k).expect("plan");
        (t.elapsed().as_secs_f64() * 1e3, p.steps.len())
    };
    let mut doc = Doc::scratch(&base);
    doc.history = History::with_limits(usize::MAX / 2, 10_000);
    let all = doc.text.len();
    doc.apply(Transaction::one(
        0..all,
        base.to_uppercase(),
        Origin::Replace,
    ))
    .expect("valid");
    for i in 0..1000 {
        let tx = spread(doc.text.len(), 50, 10, i);
        doc.apply(tx).expect("valid");
    }
    let (a, na) = time(&doc, 0);
    let mut doc = Doc::scratch(&base);
    doc.history = History::with_limits(usize::MAX / 2, 10_000);
    for i in 0..1000 {
        if i % 2 == 0 {
            doc.apply(Transaction::one(0..0, "x", Origin::Command))
                .expect("valid");
        } else {
            let tx = spread(doc.text.len(), 50, 2000, i);
            doc.apply(tx).expect("valid");
        }
    }
    let (b, nb) = time(&doc, 0);
    let (c, nc) = time(&doc, 1);
    eprintln!(
        "PLAN_UNDO replace-all step + 1000 later 50-edit steps: {a:.2} ms ({na} steps); \
         500-step chain between 500 50-edit steps: {b:.2} ms ({nb} steps); one independent step there: {c:.2} ms ({nc})"
    );
    assert_eq!((na, nb), (1001, 500));
    assert!(nc < 10);
}
