use super::layout::*;
use crate::services::MathBitmap;
use egui::epaint::text::Galley;
use egui::{Color32, PointerButton, Pos2, Rect, Response, Ui, pos2, vec2};
use iron_sheets_md::model::*;
use std::ops::Range;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    pub blk: usize,
    pub seg: usize,
    pub ch: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sel {
    pub anchor: Pos,
    pub cursor: Pos,
}

impl Sel {
    pub fn ordered(&self) -> (Pos, Pos) {
        if self.anchor <= self.cursor {
            (self.anchor, self.cursor)
        } else {
            (self.cursor, self.anchor)
        }
    }
}

pub struct Seg<'a> {
    pub galley: &'a Galley,
    pub slots: &'a [Slot],
    pub pos: Pos2,
    pub sep: &'static str,
}

pub fn segs(l: &BlockLayout, bx: f32, by: f32) -> Vec<Seg<'_>> {
    match &l.body {
        Body::Text { tb, .. } => vec![Seg {
            galley: &tb.galley,
            slots: &tb.slots,
            pos: pos2(bx, by),
            sep: "\n",
        }],
        Body::Code { galley, .. } => vec![Seg {
            galley,
            slots: &[],
            pos: pos2(bx + CODE_PAD, by + CODE_PAD),
            sep: "\n",
        }],
        Body::Table(t) if t.cells.is_empty() => Vec::new(),
        Body::Table(t) => {
            let n = t.cols.len();
            let mut v = Vec::with_capacity(t.cells.len());
            let mut y = by;
            for (r, rh) in t.rows_h.iter().enumerate() {
                let mut x = bx;
                for c in 0..n {
                    let tb = &t.cells[r * n + c];
                    let pos = pos2(x + TABLE_PAD_X + cell_dx(t, r * n + c, tb), y + TABLE_PAD_Y);
                    v.push(Seg {
                        galley: &tb.galley,
                        slots: &tb.slots,
                        pos,
                        sep: if c + 1 == n { "\n" } else { "\t" },
                    });
                    x += t.cols[c];
                }
                y += rh;
            }
            v
        }
        Body::Diagram(d) => d
            .texts
            .iter()
            .map(|(p, tb)| Seg {
                galley: &tb.galley,
                slots: &tb.slots,
                pos: pos2(bx + p.x, by + p.y),
                sep: "\n",
            })
            .collect(),
        Body::Embed(e) => {
            let x = bx + EMBED_PAD;
            let y0 = by + EMBED_PAD + e.title.size().y + 4.0;
            e.items
                .iter()
                .flat_map(|(_, y, il)| segs(il, x + il.indent, y0 + y + il.head_h))
                .collect()
        }
        _ => vec![],
    }
}

fn no_header(l: &BlockLayout, k: usize) -> bool {
    matches!(&l.body, Body::Table(t) if k < t.cols.len() && t.rows_h[0] == 0.0)
}

pub fn seg_hidden(l: &BlockLayout, k: usize) -> bool {
    no_header(l, k) || matches!(&l.body, Body::Table(t) if t.span(k) == (0, 0))
}

pub type EmbedOffs = rustc_hash::FxHashMap<(usize, usize), (f32, usize)>;

pub fn seg_count(l: &BlockLayout) -> usize {
    match &l.body {
        Body::Text { .. } | Body::Code { .. } => 1,
        Body::Table(t) => t.cells.len(),
        Body::Diagram(d) => d.texts.len(),
        Body::Embed(e) => e.items.iter().map(|(_, _, il)| seg_count(il)).sum(),
        _ => 0,
    }
}

pub fn seg_range(lo: Pos, hi: Pos, blk: usize, seg: usize) -> Option<Range<usize>> {
    let k = (blk, seg);
    if k < (lo.blk, lo.seg) || k > (hi.blk, hi.seg) {
        return None;
    }
    let a = if k == (lo.blk, lo.seg) { lo.ch } else { 0 };
    let b = if k == (hi.blk, hi.seg) {
        hi.ch
    } else {
        usize::MAX
    };
    (a < b).then_some(a..b)
}

pub fn sel_rects<'a>(
    g: &'a Galley,
    r: &'a Range<usize>,
) -> impl Iterator<Item = (usize, Rect)> + 'a {
    let mut base = 0usize;
    g.rows.iter().enumerate().filter_map(move |(i, row)| {
        let start = base;
        let n = row.char_count_including_newline().0;
        base += n;
        let (a, b) = (r.start.max(start), r.end.min(start + n));
        if a >= b {
            return None;
        }
        let x = |c: usize| row.pos.x + row.glyphs.get(c - start).map_or(row.size.x, |gl| gl.pos.x);
        let min = pos2(x(a), row.pos.y);
        let max = pos2(x(b), row.pos.y + row.size.y);
        Some((i, Rect::from_min_max(min, max)))
    })
}

pub fn selected(g: &Arc<Galley>, r: &Range<usize>, color: Color32) -> Arc<Galley> {
    let mut out = g.clone();
    let galley = Arc::make_mut(&mut out);
    for (i, rect) in sel_rects(g, r) {
        let row = &mut galley.rows[i];
        let rect = rect.translate(-row.pos.to_vec2());
        let visuals = &mut Arc::make_mut(&mut row.row).visuals;
        let v = visuals.mesh.vertices.len() as u32;
        visuals.mesh.add_colored_rect(rect, color);
        let quad = visuals.mesh.indices.len() - 6;
        visuals.mesh.indices.truncate(quad);
        let at = visuals.glyph_index_start;
        let corners = [v, v + 1, v + 2, v + 2, v + 1, v + 3];
        visuals.mesh.indices.splice(at..at, corners);
        visuals.glyph_index_start += corners.len();
        visuals.mesh_bounds |= rect;
    }
    out
}

pub fn math_min(bx: f32, by: f32) -> Pos2 {
    pos2(bx, by + 4.0)
}

pub fn math_of(l: &BlockLayout) -> Option<(&MathBitmap, f32)> {
    match &l.body {
        Body::Math { bm, w, .. } if !bm.glyphs.is_empty() => Some((bm, *w)),
        _ => None,
    }
}

pub fn glyph_rects(bm: &MathBitmap, min: Pos2, w: f32) -> impl Iterator<Item = Rect> + '_ {
    let k = w / bm.size_pt[0].max(1e-3);
    bm.glyphs.iter().map(move |g| {
        Rect::from_min_max(
            min + vec2(g.rect[0], g.rect[1]) * k,
            min + vec2(g.rect[2], g.rect[3]) * k,
        )
    })
}

pub fn glyph_cursor(bm: &MathBitmap, min: Pos2, w: f32, p: Pos2) -> usize {
    let dist = |r: &Rect| r.distance_sq_to_pos(p);
    glyph_rects(bm, min, w)
        .enumerate()
        .min_by(|a, b| dist(&a.1).total_cmp(&dist(&b.1)))
        .map_or(0, |(k, r)| k + usize::from(p.x > r.center().x))
}

pub fn glyph_text<'a>(bm: &'a MathBitmap, r: &Range<usize>) -> Option<&'a str> {
    let gs = bm.glyphs.get(r.start..r.end.min(bm.glyphs.len()))?;
    let end = gs.iter().map(|g| g.range.end).max()?;
    bm.glyph_text.get(gs[0].range.start..end)
}

pub fn word_range(text: &str, ch: usize) -> Range<usize> {
    let at = (text.char_indices().nth(ch)).map_or(text.len(), |(i, _)| i);
    let w = iron_sheets_app_core::editor::motion::word_at(text, at);
    let start = text[..w.start].chars().count();
    start..start + text[w].chars().count()
}

pub fn slice_text(text: &str, slots: &[Slot], r: &Range<usize>) -> String {
    let mut out = String::new();
    for (i, c) in text
        .chars()
        .enumerate()
        .skip(r.start)
        .take(r.end.saturating_sub(r.start))
    {
        match slots.iter().find(|s| s.ch == i) {
            Some(s) => out.push_str(&s.text),
            None => out.push(c),
        }
    }
    out
}

fn inl_text(inl: &Inlines) -> String {
    let mut out = String::new();
    let mut objs = inl.objects.iter();
    for (k, part) in inl.text.split(OBJ).enumerate() {
        if let Some(o) = if k > 0 { objs.next() } else { None } {
            out.push_str(&obj_text(&o.kind));
        }
        out.push_str(part);
    }
    out
}

pub fn find_text(doc: &Document) -> (String, Vec<usize>) {
    let mut s = String::new();
    let mut starts = Vec::with_capacity(doc.blocks.len());
    for (k, b) in doc.blocks.iter().enumerate() {
        starts.push(s.len());
        match &b.kind {
            BlockKind::Paragraph(i) | BlockKind::Heading { content: i, .. } => s.push_str(&i.text),
            BlockKind::Code { text, .. } => s.push_str(text.trim_end_matches('\n')),
            BlockKind::Table { header, rows, .. } => {
                for (k, c) in header.iter().chain(rows.iter().flatten()).enumerate() {
                    if k > 0 {
                        s.push('\t');
                    }
                    s.push_str(&c.text);
                }
            }
            _ => {}
        }
        if !doc
            .blocks
            .get(k + 1)
            .is_some_and(|n| n.continues_line_of(b))
        {
            s.push('\n');
        }
    }
    (s, starts)
}

pub fn match_block(
    starts: &[usize],
    matches: &[iron_sheets_app_core::editor::find_model::Match],
    cur: usize,
) -> Option<(usize, usize)> {
    let m = matches.get(cur)?;
    let blk = starts.partition_point(|&s| s <= m.b.start).checked_sub(1)?;
    let first = matches.partition_point(|x| x.b.start < starts[blk]);
    Some((blk, cur - first))
}

pub fn block_text(b: &Block) -> String {
    match &b.kind {
        BlockKind::Paragraph(i) | BlockKind::Heading { content: i, .. } => inl_text(i),
        BlockKind::Code { text, .. }
        | BlockKind::Html { text }
        | BlockKind::FrontMatter { text } => text.trim_end_matches('\n').to_string(),
        BlockKind::Typst { source } => source.clone(),
        BlockKind::Math { source } => format!("$${source}$$"),
        BlockKind::Table {
            aligns,
            header,
            rows,
            ..
        } => {
            let row = |r: &Vec<Inlines>| {
                let left_out = "\t".repeat(aligns.len().saturating_sub(r.len().max(1)));
                r.iter().map(inl_text).collect::<Vec<_>>().join("\t") + &left_out
            };
            std::iter::once(header)
                .filter(|h| !h.is_empty())
                .chain(rows.iter())
                .map(row)
                .collect::<Vec<_>>()
                .join("\n")
        }
        BlockKind::Rule => "---".into(),
        BlockKind::Image { alt, src, .. } => (if alt.is_empty() { src } else { alt }).clone(),
        BlockKind::Embed { target } => format!("![[{target}]]"),
    }
}

pub fn selected_text(
    doc: &Document,
    sel: &Sel,
    mut layout: impl FnMut(usize) -> Option<Arc<BlockLayout>>,
) -> String {
    let (lo, hi) = sel.ordered();
    let mut out = String::new();
    let last = hi.blk.min(doc.blocks.len().saturating_sub(1));
    let depths = (doc.blocks.get(lo.blk..=last).unwrap_or_default().iter())
        .map(|b| b.containers.iter().filter(|c| is_item(c)).count());
    let level = depths.filter(|&n| n > 0).min().filter(|_| lo.blk < last);
    for i in lo.blk..=hi.blk.min(doc.blocks.len().saturating_sub(1)) {
        let Some(b) = doc.blocks.get(i) else { break };
        let l = if i == lo.blk || i == hi.blk || matches!(b.kind, BlockKind::Embed { .. }) {
            layout(i)
        } else {
            None
        };
        let segs = l.as_ref().map(|l| segs(l, 0.0, 0.0)).unwrap_or_default();
        let math = l.as_deref().and_then(math_of).map(|(bm, _)| bm);
        let t = if let Some(bm) = math {
            match seg_range(lo, hi, i, 0) {
                Some(r) if r.start == 0 && r.end >= bm.glyphs.len() => block_text(b),
                Some(r) => glyph_text(bm, &r)
                    .filter(|t| !t.is_empty())
                    .map_or_else(|| block_text(b), str::to_string),
                None => String::new(),
            }
        } else if segs.is_empty() {
            block_text(b)
        } else {
            let (mut s, mut sep) = (String::new(), "");
            for (k, sg) in segs.iter().enumerate() {
                let Some(r) = seg_range(lo, hi, i, k)
                    .filter(|_| !l.as_deref().is_some_and(|l| no_header(l, k)))
                else {
                    continue;
                };
                s.push_str(sep);
                s.push_str(&slice_text(sg.galley.text(), sg.slots, &r));
                sep = sg.sep;
            }
            s
        };
        if !t.is_empty() {
            let goes_on = i > lo.blk && b.continues_line_of(&doc.blocks[i - 1]);
            let (marker, indent) = level.map(|n| item_lead(b, n - 1)).unwrap_or_default();
            if !out.is_empty() {
                out.push_str(if goes_on {
                    ""
                } else if matches!(b.spacing, Spacing::None | Spacing::Tight) {
                    "\n"
                } else {
                    "\n\n"
                });
            }
            if !goes_on {
                out.push_str(if out.is_empty() {
                    marker.trim_start()
                } else {
                    &marker
                });
            }
            out.push_str(&t.replace('\n', &format!("\n{indent}")));
        }
    }
    out
}

fn is_item(c: &Container) -> bool {
    matches!(c.kind, ContainerKind::ListItem { .. })
}

fn item_lead(b: &Block, skip: usize) -> (String, String) {
    let (mut lead, mut indent) = (String::new(), String::new());
    for c in b.containers.iter().filter(|c| is_item(c)).skip(skip) {
        let ContainerKind::ListItem {
            ordered,
            bullet,
            task,
            ..
        } = &c.kind
        else {
            continue;
        };
        let marker = match ordered {
            Some(n) => format!("{n}. "),
            None => format!("{} ", *bullet as char),
        };
        let blank = " ".repeat(marker.len());
        indent.push_str(&blank);
        lead.push_str(if c.first { &marker } else { &blank });
        if let Some(t) = task.as_ref().filter(|_| c.first) {
            lead.push_str(if t.checked { "[x] " } else { "[ ] " });
        }
    }
    (lead, indent)
}

pub struct Geo<'a> {
    pub doc: &'a Document,
    pub tops: &'a [f32],
    pub origin: Pos2,
    pub x0: f32,
    pub hoff: &'a rustc_hash::FxHashMap<usize, f32>,
    pub embed_hoff: &'a EmbedOffs,
    pub stuck: Option<(usize, Rect)>,
}

type Layouts<'a> = &'a mut dyn FnMut(usize) -> Option<Arc<BlockLayout>>;

fn block_at(g: &Geo, y: f32) -> usize {
    g.tops
        .partition_point(|t| g.origin.y + *t <= y)
        .saturating_sub(1)
        .min(g.doc.blocks.len().saturating_sub(1))
}

fn hit(g: &Geo, layout: Layouts, mut p: Pos2, header: bool) -> Option<Pos> {
    if g.doc.blocks.is_empty() {
        return None;
    }
    let stuck = g.stuck.filter(|(_, bar)| header && bar.contains(p));
    let i = stuck.map_or_else(|| block_at(g, p.y), |(i, _)| i);
    let top = g.origin.y + *g.tops.get(i)?;
    let l = layout(i)?;
    let (bx, by) = (g.x0 + l.indent, top + l.head_h);
    if let Some((_, bar)) = stuck {
        p.y = by + (p.y - bar.min.y);
    }
    if let Some((bm, w)) = math_of(&l) {
        return Some(Pos {
            blk: i,
            seg: 0,
            ch: glyph_cursor(bm, math_min(bx, by), w, p),
        });
    }
    let mut segs = segs(&l, bx - g.hoff.get(&i).copied().unwrap_or(0.0), by);
    for (&(_, first), &(dx, n)) in g.embed_hoff.iter().filter(|(k, _)| k.0 == i) {
        segs.iter_mut()
            .skip(first)
            .take(n)
            .for_each(|s| s.pos.x -= dx);
    }
    let dist = |s: &Seg| {
        let r = Rect::from_min_size(s.pos, s.galley.size());
        let (dx, dy) = (
            (r.min.x - p.x).max(p.x - r.max.x).max(0.0),
            (r.min.y - p.y).max(p.y - r.max.y).max(0.0),
        );
        dx * dx + dy * dy
    };
    let Some((k, s)) = segs
        .iter()
        .enumerate()
        .filter(|(k, _)| !seg_hidden(&l, *k))
        .min_by(|a, b| dist(a.1).total_cmp(&dist(b.1)))
    else {
        return Some(Pos {
            blk: i,
            seg: 0,
            ch: usize::from(p.y > top + l.height / 2.0),
        });
    };
    Some(Pos {
        blk: i,
        seg: k,
        ch: s.galley.cursor_from_pos(p - s.pos).index.0,
    })
}

#[derive(Default)]
pub struct Out {
    pub line: Option<u32>,
    pub scroll: Option<f32>,
    pub ctx_line: Option<u32>,
}

pub fn handle(
    ui: &Ui,
    bg: &Response,
    sel: &mut Option<Sel>,
    g: &Geo,
    layout: Layouts,
    off: f32,
) -> Out {
    let mut out = Out::default();
    let (shift, alt, origin) =
        ui.input(|i| (i.modifiers.shift, i.modifiers.alt, i.pointer.press_origin()));
    let ptr = bg.interact_pointer_pos();
    let line_at = |p: Pos2| g.doc.blocks.get(block_at(g, p.y)).map(|b| b.lines.start);
    if bg.secondary_clicked() {
        out.ctx_line = ptr.and_then(line_at);
    }
    if bg.drag_started_by(PointerButton::Primary) {
        if let Some(p) = origin.and_then(|o| hit(g, layout, o, true)) {
            match sel {
                Some(s) if shift => s.cursor = p,
                _ => {
                    *sel = Some(Sel {
                        anchor: p,
                        cursor: p,
                    });
                }
            }
        }
    } else if bg.dragged_by(PointerButton::Primary) {
        let (Some(p), Some(s)) = (ptr, sel.as_mut()) else {
            return out;
        };
        let clip = ui.clip_rect();
        let in_header = g.stuck.is_some_and(|(i, _)| {
            s.anchor.blk == i
                && layout(i).is_some_and(
                    |l| matches!(&l.body, Body::Table(t) if s.anchor.seg < t.cols.len()),
                )
        });
        if let Some(h) = hit(
            g,
            layout,
            pos2(p.x, p.y.clamp(clip.min.y + 1.0, clip.max.y - 1.0)),
            in_header,
        ) {
            s.cursor = h;
        }
        let over = if p.y < clip.min.y {
            p.y - clip.min.y
        } else {
            (p.y - clip.max.y).max(0.0)
        };
        if over != 0.0 {
            out.scroll = Some((off + over.signum() * (over.abs() * 0.5).clamp(4.0, 40.0)).max(0.0));
            ui.ctx().request_repaint();
        }
    } else if bg.triple_clicked() || bg.double_clicked() {
        let Some(h) = ptr.and_then(|p| hit(g, layout, p, true)) else {
            return out;
        };
        let n = |s: &Seg| s.galley.text().chars().count();
        let range = layout(h.blk).and_then(|l| {
            if let Some((bm, _)) = math_of(&l) {
                return Some(0..bm.glyphs.len());
            }
            let segs = segs(&l, 0.0, 0.0);
            let s = segs.get(h.seg)?;
            Some(if bg.triple_clicked() {
                0..n(s)
            } else {
                word_range(s.galley.text(), h.ch)
            })
        });
        let r = range.unwrap_or(0..1);
        *sel = Some(Sel {
            anchor: Pos { ch: r.start, ..h },
            cursor: Pos { ch: r.end, ..h },
        });
    } else if bg.clicked() {
        match (ptr, sel.as_mut()) {
            (Some(p), _) if alt => out.line = line_at(p),
            (Some(p), Some(s)) if shift => {
                if let Some(h) = hit(g, layout, p, true) {
                    s.cursor = h;
                }
            }
            _ => *sel = None,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_text_holds_the_rendered_text_of_each_block() {
        let doc = iron_sheets_md::parse(
            "# Head *x*\n\nSome **bold** text\n\n```rs\nfn a()\n```\n\n| a | b |\n|-|-|\n| c | d |\n\n$$x$$\n",
        );
        let (t, starts) = find_text(&doc);
        assert_eq!(t, "Head x\nSome bold text\nfn a()\na\tb\tc\td\n\n");
        assert_eq!(starts, [0, 7, 22, 29, 37]);
        let m = |a: usize| iron_sheets_app_core::editor::find_model::Match {
            b: a..a + 1,
            c: a..a + 1,
        };
        let ms = [m(1), m(8), m(12), m(31), m(35)];
        assert_eq!(match_block(&starts, &ms, 0), Some((0, 0)));
        assert_eq!(match_block(&starts, &ms, 2), Some((1, 1)));
        assert_eq!(match_block(&starts, &ms, 4), Some((3, 1)));
        assert_eq!(match_block(&starts, &ms, 5), None);
    }

    #[test]
    fn a_copied_table_keeps_the_cells_nobody_wrote() {
        let doc = iron_sheets_md::parse(
            "| a | b | c |\n|-|-|-|\n| 1 |\n|  | 2 | |\n| | | |\n| | | 3 |\n",
        );
        let want = "a\tb\tc\n1\t\t\n\t2\t\n\t\t\n\t\t3";
        assert_eq!(block_text(&doc.blocks[0]), want);
    }

    #[test]
    fn a_copied_list_stays_the_list_it_was() {
        let copied = |text: &str| {
            let doc = iron_sheets_md::parse(text);
            let sel = Sel {
                anchor: p(0, 0, 0),
                cursor: p(doc.blocks.len() - 1, 0, usize::MAX),
            };
            selected_text(&doc, &sel, |_| None)
        };
        for text in [
            "para\n\n- first\n- second\n  - third\n\nend",
            "- first\n\n- second",
            "1. one\n2. two\n   - [x] three\n   - [ ] four",
        ] {
            assert_eq!(copied(text), text);
        }
        let part = |text: &str, a: usize| {
            let doc = iron_sheets_md::parse(text);
            let sel = Sel {
                anchor: p(a, 0, 0),
                cursor: p(doc.blocks.len() - 1, 0, usize::MAX),
            };
            selected_text(&doc, &sel, |_| None)
        };
        let nested = "- a\n  - b\n  - c";
        assert_eq!(part(nested, 1), "- b\n- c", "from the inner list only");
        assert_eq!(part(nested, 2), "c", "one item is its text");
        let wide = "10. a\n\n    more\n\n11. b";
        assert_eq!(part(wide, 1), "more\n\n11. b", "no indented code");
    }

    fn p(blk: usize, seg: usize, ch: usize) -> Pos {
        Pos { blk, seg, ch }
    }

    #[test]
    fn ranges_inside_selection() {
        let (lo, hi) = Sel {
            anchor: p(3, 0, 5),
            cursor: p(1, 2, 4),
        }
        .ordered();
        assert_eq!((lo, hi), (p(1, 2, 4), p(3, 0, 5)));
        assert_eq!(seg_range(lo, hi, 1, 2), Some(4..usize::MAX));
        assert_eq!(seg_range(lo, hi, 1, 1), None);
        assert_eq!(seg_range(lo, hi, 2, 0), Some(0..usize::MAX));
        assert_eq!(seg_range(lo, hi, 3, 0), Some(0..5));
        assert_eq!(seg_range(lo, hi, 3, 1), None);
        assert_eq!(seg_range(p(2, 0, 3), p(2, 0, 3), 2, 0), None);
    }

    #[test]
    fn words() {
        assert_eq!(word_range("hello big_world!", 7), 6..15);
        assert_eq!(word_range("hello big", 5), 0..5, "its right side");
        assert_eq!(word_range("é, x", 3), 3..4);
        assert_eq!(word_range("ab", 99), 0..2);
        assert_eq!(word_range("", 0), 0..0);
    }

    #[test]
    fn slots_give_their_source() {
        let slot = Slot {
            ch: 2,
            w: 1.0,
            h: 1.0,
            baseline: 1.0,
            row_l: 1.0,
            row_a: 1.0,
            content: SlotContent::Image("a.png".into()),
            text: "$x^2$".into(),
        };
        assert_eq!(slice_text("a \u{A0}b", &[slot], &(1..4)), " $x^2$b");
    }

    fn formula() -> crate::services::MathBitmap {
        let src = "A + B = C";
        let glyphs = [0, 2, 4, 6, 8]
            .iter()
            .enumerate()
            .map(|(k, &at)| crate::services::MathGlyph {
                rect: [k as f32 * 10.0, 2.0, k as f32 * 10.0 + 8.0, 12.0],
                range: at..at + 1,
            })
            .collect();
        crate::services::MathBitmap {
            key: 1,
            width: 1,
            height: 1,
            rgba_premul: vec![],
            size_pt: [48.0, 14.0],
            baseline_pt: 10.0,
            latex: false,
            glyphs,
            glyph_text: src.into(),
        }
    }

    #[test]
    fn glyphs_map_back_to_their_source() {
        let bm = formula();
        assert_eq!(glyph_text(&bm, &(0..1)), Some("A"));
        assert_eq!(glyph_text(&bm, &(1..2)), Some("+"));
        assert_eq!(glyph_text(&bm, &(0..3)), Some("A + B"));
        assert_eq!(glyph_text(&bm, &(3..usize::MAX)), Some("= C"));
        assert_eq!(glyph_text(&bm, &(5..9)), None);
    }

    #[test]
    fn pointer_picks_the_nearest_glyph_boundary() {
        let bm = formula();
        let (min, w) = (pos2(100.0, 50.0), 96.0);
        assert_eq!(glyph_cursor(&bm, min, w, pos2(101.0, 60.0)), 0);
        assert_eq!(glyph_cursor(&bm, min, w, pos2(114.0, 60.0)), 1);
        assert_eq!(glyph_cursor(&bm, min, w, pos2(150.0, 60.0)), 3);
        assert_eq!(glyph_cursor(&bm, min, w, pos2(400.0, 0.0)), 5);
        let r: Vec<Rect> = glyph_rects(&bm, min, w).collect();
        assert_eq!(
            r[1],
            Rect::from_min_max(pos2(120.0, 54.0), pos2(136.0, 74.0))
        );
    }

    #[test]
    fn block_text_from_model() {
        let d = iron_sheets_md::parse(
            "# Title\n\nSome $x$ and **bold** ![pic](a.png)\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n$$\ny\n$$\n",
        );
        let t: Vec<String> = d.blocks.iter().map(block_text).collect();
        assert_eq!(t[0], "Title");
        assert_eq!(t[1], "Some $x$ and bold pic");
        assert_eq!(t[2], "a\tb\n1\t2");
        assert_eq!(t[3], "$$y$$");
        let all = Sel {
            anchor: p(0, 0, 0),
            cursor: p(3, 0, 1),
        };
        assert_eq!(selected_text(&d, &all, |_| None), t.join("\n\n"));
    }
}
