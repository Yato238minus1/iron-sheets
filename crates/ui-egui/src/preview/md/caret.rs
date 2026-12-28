use super::layout::{BlockLayout, Body, Slot, SlotContent, TextBox};
use super::select::{glyph_rects, math_min, segs};
use crate::services::MathBitmap;
use egui::text::CCursor;
use egui::{Pos2, Rect, pos2, vec2};
use iron_sheets_md::model::{Block, BlockKind, InlineObject, Inlines, ObjectKind};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

#[derive(Debug, Clone, PartialEq, Eq)]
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
    (bx, by): (f32, f32),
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
        (
            Body::Text { tb, .. },
            BlockKind::Paragraph(inl) | BlockKind::Heading { content: inl, .. },
        ) => in_text(
            text.get(src.clone())?,
            inl,
            false,
            at - src.start,
            (tb, pos2(bx, by)),
        ),
        (Body::Text { tb, .. }, _) => {
            let k = align_seg(text.get(src.start..at)?, tb.galley.text(), &tb.slots);
            Some(caret_in(segs(l, bx, by).first()?, k))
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
            if c >= t.cols.len() {
                return None;
            }
            let mut at = at;
            if r == tab.delim {
                (r, at) = (r - 1, usize::MAX);
            }
            let row = if r > tab.delim { r - 1 } else { r };
            let cell = tab.rows[r].cells.get(c)?.content.clone();
            let k = row * t.cols.len() + c;
            let pos = segs(l, bx, by).get(k)?.pos;
            let BlockKind::Table { header, rows, .. } = &b.kind else {
                return None;
            };
            let empty = Inlines::default();
            let inl = match row.checked_sub(1) {
                Some(r) => rows.get(r)?.get(c).unwrap_or(&empty),
                None => header.get(c)?,
            };
            let at = at.clamp(cell.start, cell.end) - cell.start;
            in_text(text.get(cell)?, inl, true, at, (t.cells.get(k)?, pos))
        }
        (Body::Math { bm, w, .. }, BlockKind::Math { source }) => {
            let min = math_min(bx, by);
            let base = text
                .get(src.clone())?
                .find(source.as_str())
                .map_or(src.start, |o| src.start + o);
            let before = text.get(base.min(at)..at)?;
            formula(bm, min, *w, source, before)
        }
        (Body::Diagram(d), _) => {
            let ls = text.get(..at)?.rfind('\n').map_or(0, |n| n + 1);
            let le = text.get(at..)?.find('\n').map_or(text.len(), |n| at + n);
            let line = text.get(ls..le)?;
            let labels = d.texts.iter().enumerate().map(|(k, (_, tb))| {
                (
                    tb.galley.text(),
                    d.nodes.get(k).and_then(|n| n.as_deref()),
                    d.label_edges.get(k).copied().flatten(),
                )
            });
            let col = at - ls;
            let body = text
                .get(src.clone())?
                .find('\n')
                .map_or(src.end, |n| src.start + n + 1);
            let n = text.get(body.min(ls)..ls)?.matches('\n').count() as u32;
            let label = diagram_label((line, n), col, labels);
            if label.is_none_or(|(_, s, e, _)| col < s || col > e) {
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
                            .map(|p| pos2(bx + d.dx + p.x, by + p.y))
                            .collect(),
                    ));
                }
            }
            let shape = |s: &&super::mermaid::Spot| s.line == Some(n) && ls >= body;
            if label.is_none_or(|(k, s, e, _)| {
                (col < s || col > e) && d.label_edges.get(k).copied().flatten() != Some(n)
            }) && let Some(s) = d.spots.iter().find(shape)
            {
                return Some(Mark::Outline(s.rect.translate(vec2(bx + d.dx, by))));
            }
            let Some((k, s, e, off)) = label else {
                return Some(Mark::Outline(Rect::from_min_size(
                    pos2(bx + d.dx, by + d.bar),
                    d.size,
                )));
            };
            let (p, tb) = &d.texts[k];
            let shown: String = tb.galley.text().chars().skip(off).collect();
            let r = tb.galley.pos_from_cursor(CCursor::new(
                off + align(&line[s..(at - ls).clamp(s, e)], &shown),
            ));
            Some(Mark::Caret(Rect::from_min_size(
                pos2(bx + d.dx + p.x, by + p.y) + r.min.to_vec2(),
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

thread_local! {
    static LAST: RefCell<Vec<SourceMap>> = const { RefCell::new(Vec::new()) };
}

const SOURCE_MAPS: usize = 16;

struct SourceMap {
    src: String,
    shown: String,
    cell: bool,
    ranges: Option<Rc<Vec<Range<usize>>>>,
}

fn sources(src: &str, inl: &Inlines, cell: bool) -> Option<Rc<Vec<Range<usize>>>> {
    LAST.with_borrow_mut(|last| {
        let key = (cell, src, inl.text.as_str());
        let same = |m: &SourceMap| (m.cell, m.src.as_str(), m.shown.as_str()) == key;
        if let Some(i) = last.iter().position(same) {
            last[..=i].rotate_right(1);
            return last[0].ranges.clone();
        }
        let ranges = iron_sheets_md::shown_sources(src, inl, cell).map(Rc::new);
        last.truncate(SOURCE_MAPS - 1);
        last.insert(
            0,
            SourceMap {
                src: src.to_owned(),
                shown: inl.text.clone(),
                cell,
                ranges: ranges.clone(),
            },
        );
        ranges
    })
}

fn in_text(
    src: &str,
    inl: &Inlines,
    cell: bool,
    at: usize,
    (tb, pos): (&TextBox, Pos2),
) -> Option<Mark> {
    let caret = |k: usize| {
        let r = tb.galley.pos_from_cursor(CCursor::new(k));
        Some(Mark::Caret(Rect::from_min_size(
            pos + r.min.to_vec2(),
            vec2(1.5, r.height()),
        )))
    };
    let Some(ranges) = sources(src, inl, cell) else {
        return caret(align_seg(src.get(..at)?, tb.galley.text(), &tb.slots));
    };
    let (mut k, mut g, mut best, mut oi) = (0, 0, 0, 0);
    let mut chars = inl.text.char_indices();
    let mut typed = tb
        .slots
        .iter()
        .filter(|s| matches!(s.content, SlotContent::Text))
        .peekable();
    while let (Some(r), Some((byte, _))) = (ranges.get(k), chars.next()) {
        if r.start >= at {
            break;
        }
        let object = inl.objects.get(oi).zip(tb.objs.get(oi));
        let (mut end, mut width) = (r.end, 1);
        if let Some((ob, shown)) = object.filter(|(ob, _)| ob.at as usize == byte) {
            if at < r.end {
                return in_object(src, r, ob, shown, at, (tb, pos)).or_else(|| caret(g));
            }
            (oi, width) = (oi + 1, shown.len());
        } else if let Some(s) = typed.next_if(|s| s.ch == g) {
            let more = s.text.chars().count().saturating_sub(1);
            if more > 0 {
                chars.nth(more - 1);
            }
            k += more;
            end = ranges.get(k)?.end;
        }
        (k, g) = (k + 1, g + width);
        if end <= at {
            best = g;
        }
    }
    caret(best)
}

fn in_object(
    src: &str,
    r: &Range<usize>,
    ob: &InlineObject,
    shown: &Range<usize>,
    at: usize,
    (tb, pos): (&TextBox, Pos2),
) -> Option<Mark> {
    let ObjectKind::Math { source } = &ob.kind else {
        return None;
    };
    let base = r.start + src.get(r.clone())?.find(source.as_str())?;
    let before = src.get(base.min(at)..at)?;
    let slot = tb.slots.iter().find(|s| s.ch == shown.start);
    if let Some((slot, SlotContent::Math(bm, _))) = slot.map(|s| (s, &s.content)) {
        let r = super::slot_rect(&tb.galley, slot, pos)?;
        return formula(bm, r.min, r.width(), source, before);
    }
    let k = (shown.start + before.chars().count()).min(shown.end);
    let r = tb.galley.pos_from_cursor(CCursor::new(k));
    Some(Mark::Caret(Rect::from_min_size(
        pos + r.min.to_vec2(),
        vec2(1.5, r.height()),
    )))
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
        while let Some(c) = it.next_if(char::is_ascii_alphabetic) {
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
    (line, n): (&str, u32),
    col: usize,
    labels: impl Iterator<Item = (&'a str, Option<&'a str>, Option<u32>)>,
) -> Option<(usize, usize, usize, usize)> {
    labels
        .enumerate()
        .flat_map(|(k, (t, node, edge))| {
            let mut parts = vec![(0, t.replace('\n', " ").trim().to_owned())];
            if t.contains('\n') {
                let mut off = 0;
                for p in t.split('\n') {
                    parts.push((
                        off + p.chars().count() - p.trim_start().chars().count(),
                        p.trim().to_owned(),
                    ));
                    off += p.chars().count() + 1;
                }
            }
            parts
                .into_iter()
                .filter(|(_, p)| !p.is_empty())
                .flat_map(|(off, p)| {
                    line.match_indices(p.as_str())
                        .map(|(s, m)| {
                            (
                                (k, s, s + m.len(), off),
                                edge.is_some_and(|e| e != n),
                                node.is_some_and(|nd| nd != node_before(line, s)),
                            )
                        })
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        })
        .min_by_key(|&((_, s, e, _), other_edge, other_node)| {
            (
                other_edge,
                s.saturating_sub(col) + col.saturating_sub(e),
                std::cmp::Reverse(e - s),
                other_node,
            )
        })
        .map(|(m, _, _)| m)
}

#[cfg(test)]
mod tests {
    #[test]
    fn two_carets_in_two_blocks_keep_both_maps() {
        let inl = |s: &str| match iron_sheets_md::parse(s).blocks.remove(0).kind {
            super::BlockKind::Paragraph(i) => i,
            _ => panic!("a paragraph"),
        };
        let (a, b) = ("**ü** a", "*b* c");
        let (ia, ib) = (inl(a), inl(b));
        let first = super::sources(a, &ia, false).expect("map");
        let other = super::sources(b, &ib, false).expect("map");
        assert!(std::rc::Rc::ptr_eq(
            &first,
            &super::sources(a, &ia, false).expect("map")
        ));
        assert!(std::rc::Rc::ptr_eq(
            &other,
            &super::sources(b, &ib, false).expect("map")
        ));
    }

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
        let line = ("    A[Alpha] --> B[Beta]", 0);
        let labels = || {
            [
                ("Beta", None, None),
                ("A", None, None),
                ("Alpha", None, None),
            ]
            .into_iter()
        };
        assert_eq!(super::diagram_label(line, 8, labels()), Some((2, 6, 11, 0)));
        assert_eq!(
            super::diagram_label(line, 20, labels()),
            Some((0, 19, 23, 0))
        );
        assert_eq!(
            super::diagram_label(line, 17, labels()),
            Some((0, 19, 23, 0))
        );
        assert_eq!(super::diagram_label(("graph TD", 0), 3, labels()), None);
    }

    #[test]
    fn same_text_edge_labels_are_told_apart_by_their_edge_line() {
        let line = "  C -->|yes| D[End]";
        let labels = || [("yes", None, Some(1)), ("yes", None, Some(3))].into_iter();
        assert_eq!(
            super::diagram_label((line, 3), 9, labels()),
            Some((1, 8, 11, 0))
        );
        assert_eq!(
            super::diagram_label((line, 1), 9, labels()),
            Some((0, 8, 11, 0))
        );
    }

    #[test]
    fn one_line_of_a_multi_line_label_is_found() {
        let labels = || {
            [
                ("Animal", Some("Animal"), None),
                ("+int age\n+isMammal()", Some("Animal"), None),
            ]
            .into_iter()
        };
        assert_eq!(
            super::diagram_label(("  Animal: +isMammal()", 0), 14, labels()),
            Some((1, 10, 21, 9))
        );
    }

    #[test]
    fn same_text_labels_are_told_apart_by_their_node_id() {
        let line = "    A[Go] --> my-b([Go])";
        let labels = || [("Go", Some("A"), None), ("Go", Some("my-b"), None)].into_iter();
        assert_eq!(
            super::diagram_label((line, 0), 7, labels()),
            Some((0, 6, 8, 0))
        );
        assert_eq!(
            super::diagram_label((line, 0), 21, labels()),
            Some((1, 20, 22, 0))
        );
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
        assert_eq!(super::align_seg(&full[..=arrow], shown, &slots), 38);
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
    }
}
