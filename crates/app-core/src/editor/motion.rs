use super::selection::Sel;
use std::ops::Range;
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    Left,
    Right,
    WordLeft,
    WordRight,
    LineStart,
    LineEnd,
    DocStart,
    DocEnd,
}

pub fn step(text: &str, sel: &Sel, mv: Move, extend: bool) -> Sel {
    let at = sel.head.min(text.len());
    if !extend && !sel.is_empty() && matches!(mv, Move::Left | Move::Right) {
        let r = sel.range();
        let to = if mv == Move::Left { r.start } else { r.end };
        return Sel::new(to, to);
    }
    let head = match mv {
        Move::Left => grapheme(text, at, false),
        Move::Right => grapheme(text, at, true),
        Move::WordLeft => prev_word(text, at),
        Move::WordRight => next_word(text, at),
        Move::LineStart => line_start(text, at),
        Move::LineEnd => line_end(text, at),
        Move::DocStart => 0,
        Move::DocEnd => text.len(),
    };
    Sel::new(if extend { sel.anchor } else { head }, head)
}

pub use iron_sheets_md::{line_end, line_start};

fn grapheme(text: &str, at: usize, forward: bool) -> usize {
    let mut c = GraphemeCursor::new(at, text.len(), true);
    let to = if forward {
        c.next_boundary(text, 0)
    } else {
        c.prev_boundary(text, 0)
    };
    to.ok().flatten().unwrap_or(at)
}

pub fn char_before(text: &str, at: usize) -> usize {
    text[..at].char_indices().next_back().map_or(at, |(i, _)| i)
}

pub fn char_after(text: &str, at: usize) -> usize {
    text[at..].chars().next().map_or(at, |c| at + c.len_utf8())
}

pub(crate) fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

pub fn word_at(text: &str, at: usize) -> Range<usize> {
    let whole = GraphemeCursor::new(at, text.len(), true).is_boundary(text, 0);
    let at = if whole == Ok(true) {
        at
    } else {
        grapheme(text, at, false)
    };
    let class = |i: usize, g: &str| {
        let joins = || {
            matches!(g, "'" | "\u{2019}")
                && text[..i].graphemes(true).next_back().is_some_and(wordy)
                && text[i + g.len()..].starts_with(is_word_char)
        };
        let number = || {
            g == ","
                && text[..i].ends_with(char::is_numeric)
                && text[i + 1..].starts_with(char::is_numeric)
        };
        match g {
            "\n" => 3,
            _ if wordy(g) || joins() || number() => 0,
            _ if g.starts_with(char::is_whitespace) => 1,
            _ => 2,
        }
    };
    let back = || {
        text[..at]
            .grapheme_indices(true)
            .rev()
            .map(|(i, g)| (i, class(i, g)))
    };
    let on = || {
        text[at..]
            .grapheme_indices(true)
            .map(|(i, g)| (at + i, class(at + i, g)))
    };
    let before = back().next().map(|b| b.1);
    let kind = before
        .filter(|&k| k == 0)
        .or(on().next().map(|n| n.1))
        .or(before);
    let Some(kind) = kind.filter(|&k| k != 3) else {
        return at..at;
    };
    let start = back().take_while(|b| b.1 == kind).last();
    let end = on().find(|n| n.1 != kind);
    start.map_or(at, |b| b.0)..end.map_or(text.len(), |n| n.0)
}

fn wordy(grapheme: &str) -> bool {
    grapheme.starts_with(is_word_char)
}

fn word_end(text: &str) -> usize {
    let mut at = 0;
    for word in text.split_word_bounds() {
        let mut n = 0;
        for c in word.chars() {
            if c == '.' && at + n > 0 {
                return at + n;
            }
            n += 1;
        }
        if at > 0 && !word.chars().all(is_word_char) {
            return at;
        }
        at += n;
    }
    at
}

fn byte_of(text: &str, c: usize) -> usize {
    text.char_indices().nth(c).map_or(text.len(), |(b, _)| b)
}

const WINDOW: usize = 4096;
const MAX_WINDOW: usize = 1 << 20;

pub fn next_word(text: &str, at: usize) -> usize {
    let le = line_end(text, at);
    let end = if at == le && le < text.len() {
        line_end(text, le + 1)
    } else {
        le
    };
    let mut win = WINDOW;
    loop {
        let e = super::floor_boundary(text, end.min(at.saturating_add(win)));
        let w = &text[at..e];
        let to = at + byte_of(w, word_end(w));
        if to < e || e >= end || win >= MAX_WINDOW {
            return to;
        }
        win *= 2;
    }
}

pub fn prev_word(text: &str, at: usize) -> usize {
    let ls = line_start(text, at);
    let start = if at == ls && ls > 0 {
        line_start(text, ls - 1)
    } else {
        ls
    };
    let mut win = WINDOW;
    loop {
        let s = text.ceil_char_boundary(start.max(at.saturating_sub(win)));
        let w = &text[s..at];
        let reversed: String = w.graphemes(true).rev().collect();
        let total = w.chars().count();
        let to = s + byte_of(w, total - word_end(&reversed).min(total));
        if to > s || s <= start || win >= MAX_WINDOW {
            return to;
        }
        win *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mv(text: &str, from: usize, m: Move) -> usize {
        step(text, &Sel::new(from, from), m, false).head
    }

    #[test]
    fn arrows_step_over_whole_graphemes_and_stop_at_the_ends() {
        assert_eq!(mv("a字b", 1, Move::Right), 4);
        assert_eq!(mv("a字b", 4, Move::Left), 1);
        assert_eq!(mv("é", 0, Move::Right), 2, "a precomposed char");
        assert_eq!(mv("e\u{301}x", 0, Move::Right), 3);
        let family = "👨\u{200d}👩\u{200d}👧x";
        assert_eq!(mv(family, 0, Move::Right), 18, "a ZWJ sequence is one step");
        assert_eq!(mv(family, 18, Move::Left), 0);
        assert_eq!(mv("☺\u{fe0f}x", 0, Move::Right), 6, "a variation selector");
        assert_eq!(mv("👍\u{1f3fd}x", 8, Move::Left), 0, "a skin tone");
        assert_eq!(
            mv("\u{1f1e9}\u{1f1ea}\u{1f1eb}\u{1f1f7}", 16, Move::Left),
            8,
            "flags pair up"
        );
        assert_eq!(
            char_before("e\u{301}", 3),
            1,
            "Backspace still takes one code point"
        );
        assert_eq!((mv("ab", 0, Move::Left), mv("ab", 2, Move::Right)), (0, 2));
    }

    #[test]
    fn a_selection_collapses_to_its_end_unless_shift_extends() {
        let s = Sel::new(3, 1);
        assert_eq!(step("abcdef", &s, Move::Left, false), Sel::new(1, 1));
        assert_eq!(step("abcdef", &s, Move::Right, false), Sel::new(3, 3));
        assert_eq!(
            step("abcdef", &s, Move::Right, true),
            Sel::new(3, 2),
            "the anchor stays"
        );
        assert_eq!(
            step("abcdef", &s, Move::WordRight, false).head,
            6,
            "a word motion moves the head instead"
        );
    }

    #[test]
    fn words_follow_eguis_rules_and_cross_one_line_break() {
        let t = "see www.example.com now";
        assert_eq!(mv(t, 0, Move::WordRight), 3);
        assert_eq!(mv(t, 4, Move::WordRight), 7, "`.` is a boundary");
        assert_eq!(mv(t, 19, Move::WordLeft), 16, "to the start of `com`");
        assert_eq!(mv("a_b c", 0, Move::WordRight), 3, "`_` is a word char");
        assert_eq!(
            mv("one\ntwo", 3, Move::WordRight),
            7,
            "from a line end into the next line"
        );
        assert_eq!(mv("one\ntwo", 4, Move::WordLeft), 0);
        assert_eq!(mv("日本語 text", 0, Move::WordRight), 9);
        assert_eq!(mv("x", 1, Move::WordRight), 1);
        assert_eq!(mv("x", 0, Move::WordLeft), 0);
    }

    #[test]
    fn the_word_at_a_place_is_one_word_from_its_first_to_its_last_side() {
        let t = "- first big_one (don't) z.B. **bold**";
        for w in ["first", "big_one", "don't", "bold"] {
            let start = t.find(w).expect("in the text");
            for at in start..=start + w.len() {
                assert_eq!(&t[word_at(t, at)], w, "{at}");
            }
        }
        assert_eq!(&t[word_at(t, 1)], " ");
        assert_eq!(&t[word_at(t, t.len())], "**");
        assert_eq!(word_at("", 0), 0..0);
        assert_eq!(word_at("1,000, a,b", 1), 0..5);
        assert_eq!(word_at("1,000, a,b", 8), 7..8);
        for at in [0, 1, 4, 6, 7] {
            assert_eq!(word_at("cafe\u{301}s x", at), 0..7, "an accent, at {at}");
        }
        assert_eq!(word_at("é\nb", 0), 0..2);
    }

    #[test]
    fn lines_and_document() {
        let t = "ab\ncd\n";
        assert_eq!((mv(t, 4, Move::LineStart), mv(t, 4, Move::LineEnd)), (3, 5));
        assert_eq!((mv(t, 2, Move::LineStart), mv(t, 6, Move::LineEnd)), (0, 6));
        assert_eq!((mv(t, 4, Move::DocStart), mv(t, 1, Move::DocEnd)), (0, 6));
        assert_eq!(
            step(t, &Sel::new(5, 5), Move::DocStart, true),
            Sel::new(5, 0)
        );
    }

    #[test]
    fn a_word_longer_than_the_window_is_crossed_whole() {
        let t = format!("a {} end", "x".repeat(100_000));
        assert_eq!(mv(&t, 2, Move::WordRight), 100_002);
        assert_eq!(mv(&t, 100_002, Move::WordLeft), 2);
        assert_eq!(mv(&t, t.len(), Move::WordLeft), t.len() - 3);
        assert_eq!(mv(&t, 0, Move::WordRight), 1);
        let w = "é".repeat(WINDOW);
        assert_eq!(mv(&w, 0, Move::WordRight), w.len(), "multibyte at the edge");
        assert_eq!(mv(&w, w.len(), Move::WordLeft), 0);
    }
}
