use super::layout::{BlockLayout, Body, OBJ, Slot, SlotContent};
use super::select::{glyph_rects, math_min, segs};
use crate::services::MathBitmap;
use egui::text::CCursor;
use egui::{Pos2, Rect, pos2, vec2};
use iron_sheets_md::model::{Block, BlockKind};
use std::ops::Range;

#[derive(Debug, Clone, PartialEq)]
pub enum Mark {
    Caret(Rect),
    Outline(Rect),
    Path(Vec<Pos2>),
}

fn align_seg(src: &str, shown: &str, slots: &[Slot]) -> usize {
    let mut shown_chars = shown.chars().peekable();
    let (mut k, mut si, mut o) = (0usize, 0usize, 0usize);
    while o < src.len() {
        while si < slots.len() && slots[si].ch < k {
            si += 1;
        }
        if let Some(pat) = slots
            .get(si)
            .filter(|s| s.ch == k && matches!(s.content, SlotContent::Text))
            .map(|s| s.text.as_str())
            && src[o..].starts_with(pat)
        {
            shown_chars.next();
            k += 1;
            o += pat.len();
            continue;
        }
        let Some(c) = src[o..].chars().next() else {
            break;
        };
        if let Some(&d) = shown_chars.peek()
            && (d == c || (d.is_whitespace() && c.is_whitespace() && d != '\n'))
        {
            shown_chars.next();
            k += 1;
        }
        o += c.len_utf8();
    }
    k
}

pub fn align(src: &str, shown: &str) -> usize {
    align_at(src, shown).0
}

fn align_at(src: &str, shown: &str) -> (usize, usize) {
    let mut it = shown.chars().peekable();
    let (mut k, mut end) = (0, 0);
    for (o, c) in src.char_indices() {
        match it.peek() {
            Some(&d) if d == c || (d.is_whitespace() && c.is_whitespace() && d != '\n') => {
                it.next();
                k += 1;
                end = o + c.len_utf8();
            }
            _ => {}
        }
    }
    (k, end)
}

pub fn locate(
    text: &str,
    b: &Block,
    src: Range<usize>,
    l: &BlockLayout,
    (bx, by, right): (f32, f32, f32),
    at: usize,
) -> Option<Mark> {
    let at = at.clamp(src.start, src.end);
    let caret_in = |seg: &super::select::Seg<'_>, k: usize| {
        let r = seg.galley.pos_from_cursor(CCursor::new(k));
        Mark::Caret(Rect::from_min_size(
            seg.pos + r.min.to_vec2(),
            vec2(1.5, r.height()),
        ))
    };
    match (&l.body, &b.kind) {
        (Body::Text { .. }, _) => {
            let s = segs(l, bx, by);
            let seg = s.first()?;
            if let Some(m) = in_inline(text, src.clone(), at, seg) {
                return Some(m);
            }
            let shown = with_formulas(seg);
            Some(caret_in(
                seg,
                align_seg(
                    &slotted(text, src.start..src.end, at, &shown)?,
                    &shown,
                    seg.slots,
                ),
            ))
        }
        (Body::Code { .. }, _) => {
            let body = text
                .get(src.clone())?
                .find('\n')
                .map_or(src.end, |n| src.start + n + 1);
            let s = segs(l, bx, by);
            let seg = s.first()?;
            Some(caret_in(
                seg,
                align(text.get(body.min(at)..at)?, seg.galley.text()),
            ))
        }
        (Body::Table(t), _) => {
            let tab = iron_sheets_md::table::parse(
                text,
                src.start..text.get(src.clone())?.trim_end_matches(['\n', '\r']).len() + src.start,
            )?;
            let (mut r, c) = iron_sheets_md::table::cell_at(&tab, at)?;
            let mut at = at;
            if r == tab.delim {
                (r, at) = (r - 1, usize::MAX);
            }
            let row = if r > tab.delim { r - 1 } else { r };
            let cell = tab.rows[r].cells.get(c)?.content.clone();
            let s = segs(l, bx, by);
            let seg = s.get(row * t.cols.len() + c)?;
            let at = at.clamp(cell.start, cell.end);
            if let Some(m) = in_inline(text, cell.clone(), at, seg) {
                return Some(m);
            }
            let shown = with_formulas(seg);
            Some(caret_in(
                seg,
                align_seg(
                    &slotted(text, cell.clone(), at.clamp(cell.start, cell.end), &shown)?,
                    &shown,
                    seg.slots,
                ),
            ))
        }
        (Body::Math { bm, w, .. }, BlockKind::Math { source }) => {
            let min = math_min(bx, by, right, *w);
            let base = text
                .get(src.clone())?
                .find(source.as_str())
                .map_or(src.start, |o| src.start + o);
            let before = text.get(base.min(at)..at)?;
            formula(bm, min, *w, source, before)
        }
        (Body::Diagram(d), _) => {
            let ls = text[..at].rfind('\n').map_or(0, |n| n + 1);
            let le = text[at..].find('\n').map_or(text.len(), |n| at + n);
            let line = &text[ls..le];
            let labels =
                d.texts.iter().enumerate().map(|(k, (_, tb))| {
                    (tb.galley.text(), d.nodes.get(k).and_then(|n| n.as_deref()))
                });
            let col = at - ls;
            let label = diagram_label(line, col, labels);
            if label.is_none_or(|(_, s, e)| col < s || col > e) {
                let body = text
                    .get(src.clone())?
                    .find('\n')
                    .map_or(src.end, |n| src.start + n + 1);
                let n = text.get(body.min(ls)..ls)?.matches('\n').count() as u32;
                let dist =
                    |r: &Range<usize>| r.start.saturating_sub(col) + col.saturating_sub(r.end);
                if let Some(edge) = d
                    .edges
                    .iter()
                    .filter(|e| ls >= body && e.line == n)
                    .min_by_key(|e| dist(&e.span))
                {
                    return Some(Mark::Path(
                        edge.points
                            .iter()
                            .map(|p| pos2(bx + p.x, by + p.y))
                            .collect(),
                    ));
                }
            }
            let Some((k, s, e)) = label else {
                return Some(Mark::Outline(Rect::from_min_size(pos2(bx, by), d.size)));
            };
            let (p, tb) = &d.texts[k];
            let r = tb.galley.pos_from_cursor(CCursor::new(align(
                &line[s..(at - ls).clamp(s, e)],
                tb.galley.text(),
            )));
            Some(Mark::Caret(Rect::from_min_size(
                pos2(bx + p.x, by + p.y) + r.min.to_vec2(),
                vec2(1.5, r.height()),
            )))
        }
        _ => Some(Mark::Caret(Rect::from_min_size(
            pos2(bx - 3.0, by),
            vec2(1.5, l.body_h.max(l.first_line_h)),
        ))),
    }
}

fn formula(bm: &MathBitmap, min: Pos2, w: f32, source: &str, before: &str) -> Option<Mark> {
    let whole = Rect::from_min_size(min, vec2(w, bm.size_pt[1] * w / bm.size_pt[0].max(1e-3)));
    let rects: Vec<Rect> = glyph_rects(bm, min, w).collect();
    let edge = |r: &Rect, x: f32| {
        Some(Mark::Caret(Rect::from_x_y_ranges(
            x..=x + 1.5,
            r.y_range().expand(2.0),
        )))
    };
    if before.len() >= source.len() {
        let r = rects.iter().max_by(|a, b| a.right().total_cmp(&b.right()));
        return r.map_or(Some(Mark::Outline(whole)), |r| edge(r, r.right()));
    }
    let (prev, next, tight) = if bm.glyph_text == source {
        let rel = before.len();
        let live = |n: &usize| !bm.glyphs[*n].range.is_empty();
        let prev = (0..bm.glyphs.len())
            .filter(live)
            .filter(|&n| bm.glyphs[n].range.end <= rel)
            .max_by_key(|&n| bm.glyphs[n].range.end);
        let next = (0..bm.glyphs.len())
            .filter(live)
            .filter(|&n| bm.glyphs[n].range.end > rel)
            .min_by_key(|&n| bm.glyphs[n].range.start);
        let tight = prev.is_some_and(|n| {
            before
                .get(bm.glyphs[n].range.end..)
                .is_some_and(|t| t.trim().is_empty())
        });
        (prev, next, tight)
    } else {
        let named = without_commands(source);
        let kept: Vec<usize> = bm
            .glyph_text
            .char_indices()
            .filter(|&(_, c)| named.contains(c))
            .map(|(o, _)| o)
            .collect();
        let shown: String = kept
            .iter()
            .filter_map(|&o| bm.glyph_text[o..].chars().next())
            .collect();
        let stripped = without_commands(before);
        let (k, end) = align_at(&stripped, &shown);
        let glyph = |k: usize| {
            let o = *kept.get(k)?;
            bm.glyphs.iter().position(|g| g.range.contains(&o))
        };
        let tight = k > 0 && stripped[end..].trim().is_empty();
        (k.checked_sub(1).and_then(glyph), glyph(k), tight)
    };
    let pick = match (prev, next) {
        (Some(p), _) if tight => Some((p, true)),
        (_, Some(n)) => Some((n, false)),
        (Some(p), None) => Some((p, true)),
        (None, None) => None,
    };
    match pick.and_then(|(n, right)| rects.get(n).map(|r| (r, right))) {
        Some((r, true)) => edge(r, r.right()),
        Some((r, false)) => edge(r, r.left() - 1.5),
        None => Some(Mark::Outline(whole)),
    }
}

fn in_inline(
    text: &str,
    src: Range<usize>,
    at: usize,
    seg: &super::select::Seg<'_>,
) -> Option<Mark> {
    let b = text.as_bytes();
    let (mut i, mut n) = (src.start, 0);
    while i < at {
        let m = (b[i] == b'$' && !iron_sheets_md::math::escaped(b, src.start, i))
            .then(|| iron_sheets_md::math::inline_end(b, i, src.end))
            .flatten();
        let Some(m) = m else {
            i += 1;
            continue;
        };
        if m.end > at {
            let inner = text.get(i + 1..m.end - 1)?;
            let base = i + 1 + (inner.len() - inner.trim_start().len());
            let slot = seg
                .slots
                .iter()
                .filter(|s| matches!(s.content, SlotContent::Math(..)))
                .nth(n)?;
            let SlotContent::Math(bm, _) = &slot.content else {
                return None;
            };
            let r = super::slot_rect(seg.galley, slot, seg.pos)?;
            return formula(
                bm,
                r.min,
                r.width(),
                inner.trim(),
                text.get(base.min(at)..at)?,
            );
        }
        (i, n) = (m.end, n + 1);
    }
    None
}

fn with_formulas(seg: &super::select::Seg<'_>) -> String {
    let mut t: Vec<char> = seg.galley.text().chars().collect();
    for s in seg.slots {
        if let (SlotContent::Math(..), Some(c)) = (&s.content, t.get_mut(s.ch)) {
            *c = OBJ;
        }
    }
    t.into_iter().collect()
}

fn slotted(text: &str, src: Range<usize>, at: usize, shown: &str) -> Option<String> {
    let before = text.get(src.start..at)?;
    if !shown.contains(OBJ) {
        return Some(before.to_owned());
    }
    let b = text.as_bytes();
    let (mut out, mut i, mut last) = (String::new(), src.start, src.start);
    while i < at {
        let m = (b[i] == b'$' && !iron_sheets_md::math::escaped(b, src.start, i))
            .then(|| iron_sheets_md::math::inline_end(b, i, src.end))
            .flatten();
        let Some(m) = m else {
            i += 1;
            continue;
        };
        out.push_str(&text[last..i]);
        if m.end > at {
            return Some(out);
        }
        out.push(OBJ);
        (i, last) = (m.end, m.end);
    }
    out.push_str(text.get(last..at)?);
    Some(out)
}

fn without_commands(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let mut name = String::new();
        while let Some(c) = it.next_if(|c| c.is_ascii_alphabetic()) {
            name.push(c);
        }
        let shown = if name.is_empty() {
            it.next().filter(|c| "{}|%$#&_".contains(*c))
        } else {
            symbol_char(&name)
        };
        out.push(shown.unwrap_or('\u{1}'));
    }
    out
}

#[cfg(feature = "typst")]
fn symbol_char(name: &str) -> Option<char> {
    iron_sheets_typst::latex_symbol_char(name)
}

#[cfg(not(feature = "typst"))]
fn symbol_char(_: &str) -> Option<char> {
    None
}

fn node_before(line: &str, at: usize) -> &str {
    let head = line[..at]
        .trim_end()
        .trim_end_matches(['[', '(', '{', '>', '/', '\\', '"']);
    let start = head
        .char_indices()
        .rev()
        .find(|&(_, c)| !(c.is_alphanumeric() || c == '_' || c == '-'))
        .map_or(0, |(i, c)| i + c.len_utf8());
    &head[start..]
}

fn diagram_label<'a>(
    line: &str,
    col: usize,
    labels: impl Iterator<Item = (&'a str, Option<&'a str>)>,
) -> Option<(usize, usize, usize)> {
    labels
        .enumerate()
        .flat_map(|(k, (t, node))| {
            let t = t.replace('\n', " ");
            let t = t.trim().to_owned();
            line.match_indices(t.as_str())
                .filter(|_| !t.is_empty())
                .map(|(s, m)| {
                    (
                        k,
                        s,
                        s + m.len(),
                        node.is_some_and(|n| n != node_before(line, s)),
                    )
                })
                .collect::<Vec<_>>()
        })
        .min_by_key(|&(_, s, e, other_node)| {
            (
                s.saturating_sub(col) + col.saturating_sub(e),
                std::cmp::Reverse(e - s),
                other_node,
            )
        })
        .map(|(k, s, e, _)| (k, s, e))
}

#[cfg(test)]
mod tests {
    #[test]
    fn markup_is_skipped_when_aligning() {
        let shown = "bold and code here";
        assert_eq!(
            super::align("**bold** and `co", shown),
            "bold and co".chars().count()
        );
        assert_eq!(super::align("# Ti", "Title"), 2);
        assert_eq!(
            super::align("- item one\n- it", "item one\nit"),
            "item one\nit".chars().count()
        );
        assert_eq!(super::align("", "x"), 0);
    }

    #[test]
    fn a_trailing_space_keeps_the_caret_on_its_line() {
        let shown = "foo\nbar";
        assert_eq!(super::align("foo ", shown), 3);
        assert_eq!(super::align("foo  ", shown), 3);
        assert_eq!(super::align("foo\\", shown), 3);
        assert_eq!(super::align("foo  \n", shown), 4);
        assert_eq!(super::align("foo \nb", shown), 5);
        assert_eq!(super::align("- foo \n  b", shown), 5);
        assert_eq!(super::align("foo  \n> b", shown), 5);
        assert_eq!(super::align("foo\t", shown), 3);
        assert_eq!(super::align("foo\t\nb", shown), 5);
        assert_eq!(super::align("foo ", "foo bar"), 4);
        assert_eq!(super::align("foo \nb", "foo bar"), 5);
    }

    #[test]
    fn an_inline_formula_is_its_picture() {
        let t = "test $NN$ t and";
        let shown = "test \u{FFFC} t and";
        let k = |at: usize| super::align(&super::slotted(t, 0..t.len(), at, shown).unwrap(), shown);
        assert_eq!(k(11), 8);
        assert_eq!(k(9), 6);
        assert_eq!(k(7), 5);
        assert_eq!(super::slotted(t, 0..t.len(), 11, t).unwrap(), "test $NN$ t");
    }

    #[test]
    fn latex_commands_are_no_shown_chars() {
        assert_eq!(
            super::without_commands(r"\frac{a}{b} + \\ c\{"),
            "\u{1}{a}{b} + \u{1} c{"
        );
        #[cfg(feature = "typst")]
        assert_eq!(super::without_commands(r"\alpha \leq \beta"), "α ≤ β");
        let s = super::without_commands(r"\pmatrix{a\\");
        assert_eq!(super::align_at(&s, "ab"), (1, s.len() - 1));
        assert_eq!(super::align(&super::without_commands(r"\frac{a"), "ab"), 1);
    }

    #[test]
    fn the_diagram_label_at_or_nearest_the_caret() {
        let line = "    A[Alpha] --> B[Beta]";
        let labels = || [("Beta", None), ("A", None), ("Alpha", None)].into_iter();
        assert_eq!(super::diagram_label(line, 8, labels()), Some((2, 6, 11)));
        assert_eq!(super::diagram_label(line, 20, labels()), Some((0, 19, 23)));
        assert_eq!(super::diagram_label(line, 17, labels()), Some((0, 19, 23)));
        assert_eq!(super::diagram_label("graph TD", 3, labels()), None);
    }

    #[test]
    fn same_text_labels_are_told_apart_by_their_node_id() {
        let line = "    A[Go] --> my-b([Go])";
        let labels = || [("Go", Some("A")), ("Go", Some("my-b"))].into_iter();
        assert_eq!(super::diagram_label(line, 7, labels()), Some((0, 6, 8)));
        assert_eq!(super::diagram_label(line, 21, labels()), Some((1, 20, 22)));
        assert_eq!(super::node_before(line, 20), "my-b");
        assert_eq!(super::node_before("A -->|Go| B", 6), "");
        assert_eq!(super::node_before("B[ Go ]", 3), "B");
    }

    #[test]
    fn ligature_arrows_do_not_trap_the_preview_caret() {
        let full = "- [x] also happens sometimes in source view ->\nwhen typing it \"jumps\" down a bit, but tries to";
        let shown = "also happens sometimes in source view → when typing it \"jumps\" down a bit, but tries to";
        let slots = [super::Slot::typed(38, "->")];
        let arrow = full.find("->").unwrap();
        assert_eq!(super::align_seg(&full[..arrow], shown, &slots), 38);
        assert_eq!(super::align_seg(&full[..arrow + 1], shown, &slots), 38);
        assert_eq!(super::align_seg(&full[..arrow + 2], shown, &slots), 39);
        assert_eq!(super::align_seg(full, shown, &slots), shown.chars().count());

        let bullet_arrow = "- [x] -> hello";
        let shown_bullet = "→ hello";
        assert_eq!(
            super::align_seg(bullet_arrow, shown_bullet, &[super::Slot::typed(0, "->")],),
            shown_bullet.chars().count()
        );

        let multi = "a != b <=> c -> d";
        let shown_multi = "a ≠ b ⇔ c → d";
        let multi_slots = [
            super::Slot::typed(2, "!="),
            super::Slot::typed(6, "<=>"),
            super::Slot::typed(10, "->"),
        ];
        assert_eq!(
            super::align_seg(multi, shown_multi, &multi_slots),
            shown_multi.chars().count()
        );

        let mixed = "x $NN$ y -> z";
        let shown_mixed = "x \u{FFFC} y → z";
        let mixed_slots = [super::Slot::typed(6, "->")];
        let slotted = super::slotted(mixed, 0..mixed.len(), mixed.len(), shown_mixed).unwrap();
        assert_eq!(
            super::align_seg(&slotted, shown_mixed, &mixed_slots),
            shown_mixed.chars().count()
        );
    }
}
