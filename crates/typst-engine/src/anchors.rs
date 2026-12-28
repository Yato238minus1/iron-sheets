use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::BTreeMap;
use std::ops::Range;
use typst::World;
use typst::introspection::{Location, Tag};
use typst::layout::{Abs, Frame, FrameItem, Point, Transform};
use typst::model::OutlineElem;
use typst::syntax::ast;
use typst::syntax::{
    DiagSpan, DiagSpanKind, FileId, Source, Span, SyntaxKind, SyntaxNode, VirtualRoot,
};
use typst_layout::PagedDocument;

use crate::Anchor;
use crate::world::DocWorld;

const NEAR_PT: f32 = 24.0;
const WEIGHT: u64 = 1 << 20;
const MAX_USES: usize = 1024;
const MAX_WORK: usize = 1 << 19;

type Spot = (u32, f32);

struct Seen {
    line: u32,
    last: u32,
    from: Spot,
    to: Spot,
    read: usize,
    listed: bool,
}

struct Lines {
    source: Option<Source>,
    nodes: Vec<(Span, Range<usize>)>,
    node: usize,
    row: (u32, Range<usize>),
    seen: Vec<Seen>,
    newest: FxHashMap<u32, usize>,
    lets: Vec<Range<usize>>,
    shows_itself: bool,
}

impl Lines {
    fn new(world: &DocWorld, id: FileId) -> Lines {
        let source = matches!(id.root(), VirtualRoot::Project)
            .then(|| world.source(id).ok())
            .flatten();
        Lines::of(source)
    }

    fn of(source: Option<Source>) -> Lines {
        let mut nodes = Vec::new();
        let mut lets = Vec::new();
        if let Some(source) = &source {
            let mut at = 0;
            for node in source.root().children() {
                let end = at + node.len();
                if node.kind() == SyntaxKind::LetBinding && !is_long_text(node) {
                    lets.push(at..end);
                }
                at = end;
            }
            list_nodes(source.root(), 0, &mut nodes);
            nodes.sort_unstable_by_key(|n| n.0.into_raw());
        }
        Lines {
            source,
            nodes,
            node: 0,
            row: (0, 0..0),
            seen: Vec::new(),
            newest: FxHashMap::default(),
            lets,
            shows_itself: false,
        }
    }

    fn find(&mut self, span: Span) -> Option<Range<usize>> {
        let near = (self.nodes[self.node..].iter().take(8)).position(|n| n.0 == span);
        self.node = match near {
            Some(i) => self.node + i,
            None => (self.nodes)
                .binary_search_by_key(&span.into_raw(), |n| n.0.into_raw())
                .ok()?,
        };
        Some(self.nodes[self.node].1.clone())
    }

    fn line(&mut self, byte: usize) -> Option<u32> {
        if !self.row.1.contains(&byte) {
            let lines = self.source.as_ref()?.lines();
            let line = lines.byte_to_line(byte)?;
            self.row = (line as u32, lines.line_to_range(line)?);
        }
        Some(self.row.0)
    }

    fn add(&mut self, new: Seen, start: usize) {
        if let Some(&i) = self.newest.get(&new.line) {
            let old = &mut self.seen[i];
            let page = new.from.0;
            let near = page == old.to.0
                && new.from.1 <= old.to.1 + NEAR_PT
                && (page > old.from.0 || new.to.1 >= old.from.1 - NEAR_PT);
            if old.listed == new.listed && (near || (start > old.read && new.from >= old.from)) {
                if new.from < old.from {
                    old.from = new.from;
                }
                if new.to > old.to {
                    old.to = new.to;
                }
                old.last = old.last.max(new.last);
                old.read = old.read.max(new.read);
                return;
            }
        }
        self.newest.insert(new.line, self.seen.len());
        self.seen.push(new);
    }

    fn drop_outlines(&mut self) {
        let shown = self.seen.iter().filter(|s| !s.listed);
        let shown: FxHashSet<u32> = shown.map(|s| s.line).collect();
        self.seen.retain(|s| !s.listed || !shown.contains(&s.line));
    }
}

fn is_long_text(node: &SyntaxNode) -> bool {
    let block = (node.children()).find(|n| n.kind() == SyntaxKind::ContentBlock);
    let text = block.map(SyntaxNode::full_text).unwrap_or_default();
    let inside = text.trim_start_matches('[').trim_end_matches(']');
    inside.trim().contains('\n')
}

struct Collector<'a> {
    world: &'a DocWorld,
    page: u32,
    outline: Option<Location>,
    files: FxHashMap<FileId, Lines>,
}

impl Collector<'_> {
    fn add(&mut self, span: Span, (first, last): (u16, u16), (top, bottom): (f32, f32)) {
        let DiagSpanKind::Number { id, .. } = DiagSpan::from_span(span, None).get() else {
            return;
        };
        let lines = (self.files.entry(id)).or_insert_with(|| Lines::new(self.world, id));
        let Some(range) = lines.find(span) else {
            return;
        };
        let (Some(from), Some(to)) = (lines.line(range.start), lines.line(range.end)) else {
            return;
        };
        if !lines.shows_itself {
            let i = lines.lets.partition_point(|l| l.end <= range.start);
            lines.shows_itself = lines.lets.get(i).is_none_or(|l| range.start < l.start);
        }
        let new = Seen {
            line: from,
            last: to,
            from: (self.page, top),
            to: (self.page, bottom),
            read: range.start + usize::from(last),
            listed: self.outline.is_some(),
        };
        lines.add(new, range.start + usize::from(first));
    }

    fn walk(&mut self, frame: &Frame, ts: Transform) {
        for (pos, item) in frame.items() {
            let here = ts.pre_concat(Transform::translate(pos.x, pos.y));
            let reach = |top: Abs, bottom: Abs| {
                let y = |at| Point::with_y(at).transform(here).y.to_pt().max(0.0) as f32;
                let (a, b) = (y(top), y(bottom));
                (a.min(b), a.max(b))
            };
            match item {
                FrameItem::Group(group) => {
                    self.walk(&group.frame, here.pre_concat(group.transform));
                }
                FrameItem::Text(text) => {
                    let m = text.font.metrics();
                    let rows = reach(-m.ascender.at(text.size), -m.descender.at(text.size));
                    for run in text.glyphs.chunk_by(|a, b| a.span.0 == b.span.0) {
                        let (a, b) = (run[0].span.1, run[run.len() - 1].span.1);
                        self.add(run[0].span.0, (a.min(b), a.max(b)), rows);
                    }
                }
                FrameItem::Shape(shape, span) => {
                    let bounds = shape.bbox(false);
                    self.add(*span, (0, 0), reach(bounds.min.y, bounds.max.y));
                }
                FrameItem::Image(_, size, span) => {
                    self.add(*span, (0, 0), reach(Abs::zero(), size.y));
                }
                FrameItem::Tag(Tag::Start(elem, _))
                    if self.outline.is_none() && elem.is::<OutlineElem>() =>
                {
                    self.outline = elem.location();
                }
                FrameItem::Tag(Tag::End(at, ..)) if self.outline == Some(*at) => {
                    self.outline = None;
                }
                FrameItem::Link(..) | FrameItem::Tag(_) => {}
            }
        }
    }
}

pub(crate) fn build(doc: &PagedDocument, world: &DocWorld) -> FxHashMap<FileId, Vec<Vec<Anchor>>> {
    let mut collector = Collector {
        world,
        page: 0,
        outline: None,
        files: FxHashMap::default(),
    };
    for (index, page) in doc.pages().iter().enumerate() {
        collector.page = index as u32;
        collector.walk(&page.frame, Transform::identity());
    }
    (collector.files.values_mut()).for_each(Lines::drop_outlines);
    let mut left: FxHashSet<FileId> = world.files_read().into_iter().collect();
    let main = world.main();
    left.insert(main);
    let mut uses = Uses {
        world,
        left,
        includes: FxHashMap::default(),
        count: FxHashMap::default(),
        list: Vec::new(),
        open: Vec::new(),
        order: Vec::new(),
    };
    uses.visit(main, &mut collector.files);
    let mut done: FxHashMap<FileId, Vec<Vec<Anchor>>> = FxHashMap::default();
    for &id in &uses.order {
        let Some(mut lines) = collector.files.remove(&id) else {
            continue;
        };
        for u in uses.list.iter().filter(|u| u.by == id) {
            let copies = done.get(&u.file).map_or(&[][..], Vec::as_slice);
            let mut flow = (copies.get(u.copy).into_iter().flatten()).filter(|a| a.flow);
            let Some(first) = flow.next() else { continue };
            let end = flow.next_back().unwrap_or(first);
            lines.seen.push(Seen {
                line: u.line,
                last: u.last,
                from: (first.page, first.y_pt),
                to: (end.end_page, end.end_y_pt),
                read: 0,
                listed: false,
            });
        }
        let calls = lines.source.as_ref().map(block_calls).unwrap_or_default();
        let count = uses.count.get(&id).copied().unwrap_or(1);
        done.insert(id, copies(lines.seen, &calls, count));
    }
    let project = |id: &FileId| matches!(id.root(), VirtualRoot::Project);
    for (id, lines) in collector.files.into_iter().filter(|f| project(&f.0)) {
        let calls = lines.source.as_ref().map(block_calls).unwrap_or_default();
        let part = lines.shows_itself.then(|| in_order(lines.seen, &calls));
        done.insert(id, part.into_iter().collect());
    }
    done
}

#[derive(Clone)]
struct Include {
    line: u32,
    last: u32,
    file: FileId,
}

struct Use {
    by: FileId,
    line: u32,
    last: u32,
    file: FileId,
    copy: usize,
}

struct Uses<'a> {
    world: &'a DocWorld,
    left: FxHashSet<FileId>,
    includes: FxHashMap<FileId, Vec<Include>>,
    count: FxHashMap<FileId, usize>,
    list: Vec<Use>,
    open: Vec<FileId>,
    order: Vec<FileId>,
}

impl Uses<'_> {
    fn visit(&mut self, id: FileId, files: &mut FxHashMap<FileId, Lines>) {
        if !matches!(id.root(), VirtualRoot::Project) {
            return;
        }
        let known = self.includes.contains_key(&id);
        if !known {
            let lines = (files.entry(id)).or_insert_with(|| Lines::new(self.world, id));
            let found = self.includes_of(id, lines.source.as_ref());
            self.includes.insert(id, found);
        }
        self.open.push(id);
        for i in self.includes[&id].clone() {
            if self.open.contains(&i.file) || self.list.len() >= MAX_USES {
                continue;
            }
            let count = self.count.entry(i.file).or_default();
            self.list.push(Use {
                by: id,
                line: i.line,
                last: i.last,
                file: i.file,
                copy: *count,
            });
            *count += 1;
            self.visit(i.file, files);
        }
        self.open.pop();
        if !known {
            self.order.push(id);
        }
    }

    fn includes_of(&self, id: FileId, source: Option<&Source>) -> Vec<Include> {
        let Some(source) = source.filter(|s| s.text().contains("include")) else {
            return Vec::new();
        };
        let mut includes = Vec::new();
        find_includes(source.root(), &mut includes);
        let at = |byte| source.lines().byte_to_line(byte).unwrap_or(0) as u32;
        let here = id.get().vpath();
        let mut out = Vec::new();
        for (span, path) in includes {
            let Ok(path) = here.parent().unwrap_or_else(|| here.clone()).join(&path) else {
                continue;
            };
            let file = id.get().map(|_| path).intern();
            let Some(range) = source.find(span).map(|n| n.range()) else {
                continue;
            };
            if self.left.contains(&file) {
                out.push(Include {
                    line: at(range.start),
                    last: at(range.end),
                    file,
                });
            }
        }
        out
    }
}

fn copies(mut seen: Vec<Seen>, calls: &[(u32, u32)], count: usize) -> Vec<Vec<Anchor>> {
    if count < 2 {
        return vec![in_order(seen, calls)];
    }
    let mut out = Vec::new();
    let mut whole = 0;
    let mut work = 0;
    let mut last = false;
    while !last {
        work += seen.len();
        last = out.len() + 1 == count || (!out.is_empty() && work > MAX_WORK);
        by_line(&mut seen);
        let (flow, sum) = chain(&seen, &weights(&seen, calls));
        whole = whole.max(sum);
        let Some(first) = flow.iter().position(|f| *f).filter(|_| sum * 2 > whole) else {
            break;
        };
        let start = seen[first].from;
        let (copy, before) = seen.into_iter().partition(|s| last || s.from >= start);
        if last {
            out.resize_with(count - 1, Vec::new);
        }
        out.push(in_order(copy, calls));
        seen = before;
    }
    out.reverse();
    out
}

fn block_calls(source: &Source) -> Vec<(u32, u32)> {
    let mut at = 0;
    let mut starts_line = true;
    let mut out = Vec::new();
    let line = |byte| source.lines().byte_to_line(byte).unwrap_or(0) as u32;
    for node in source.root().children() {
        let end = at + node.len();
        if node.kind() == SyntaxKind::FuncCall && starts_line {
            out.push((line(at), line(end)));
        }
        starts_line = match node.kind() {
            SyntaxKind::Hash => starts_line,
            SyntaxKind::Space => source.text().get(at..end).is_some_and(|t| t.contains('\n')),
            kind => kind == SyntaxKind::Parbreak,
        };
        at = end;
    }
    out
}

fn weights(seen: &[Seen], calls: &[(u32, u32)]) -> Vec<u64> {
    let call = |s: &Seen| {
        let i = calls.partition_point(|c| c.0 <= s.line).checked_sub(1)?;
        (s.line <= calls[i].1).then_some(i)
    };
    let mut lines = vec![0; calls.len()];
    for group in seen.chunk_by(|a, b| a.line == b.line) {
        if let Some(i) = call(&group[0]) {
            lines[i] += 1;
        }
    }
    let weight = |s| call(s).map_or(WEIGHT, |i| (WEIGHT / 2 / lines[i]).max(1));
    seen.iter().map(weight).collect()
}

fn order_key((page, y): Spot) -> u64 {
    (u64::from(page) << 32) | u64::from((y + 0.0).to_bits())
}

fn list_nodes(node: &SyntaxNode, start: usize, out: &mut Vec<(Span, Range<usize>)>) {
    out.push((node.span(), start..start + node.len()));
    let mut at = start;
    for child in node.children() {
        list_nodes(child, at, out);
        at += child.len();
    }
}

fn find_includes(node: &SyntaxNode, out: &mut Vec<(Span, String)>) {
    if node.kind() == SyntaxKind::ModuleInclude {
        if let Some(ast::Expr::Str(path)) = node
            .cast::<ast::ModuleInclude>()
            .map(ast::ModuleInclude::source)
        {
            out.push((node.span(), path.get().to_string()));
        }
        return;
    }
    for child in node.children() {
        find_includes(child, out);
    }
}

fn by_line(seen: &mut [Seen]) {
    seen.sort_by(|a, b| {
        (a.line.cmp(&b.line))
            .then(b.from.0.cmp(&a.from.0))
            .then(b.from.1.total_cmp(&a.from.1))
    });
}

fn chain(seen: &[Seen], weight: &[u64]) -> (Vec<bool>, u64) {
    let mut best: BTreeMap<u64, (u64, usize)> = BTreeMap::new();
    let mut next: Vec<Option<usize>> = vec![None; seen.len()];
    for i in (0..seen.len()).rev() {
        let key = order_key(seen[i].from);
        let after = best.range(key..).next().map(|(_, &b)| b);
        next[i] = after.map(|b| b.1);
        let sum = weight[i] + after.map_or(0, |b| b.0);
        best.insert(key, (sum, i));
        while let Some((&worse, _)) = best.range(..key).next_back().filter(|(_, b)| b.0 <= sum) {
            best.remove(&worse);
        }
    }
    let mut flow = vec![false; seen.len()];
    let first = best.first_key_value().map(|(_, b)| *b);
    let mut at = first.map(|b| b.1);
    while let Some(i) = at {
        flow[i] = true;
        at = next[i];
    }
    (flow, first.map_or(0, |b| b.0))
}

fn keep_the_end_out_of_lists(seen: &[Seen], flow: &mut [bool]) {
    let mut end = seen.len();
    let mut tail = Vec::new();
    for group in seen.chunk_by(|a, b| a.line == b.line).rev() {
        let rows = end - group.len()..end;
        end = rows.start;
        let Some(at) = rows.clone().find(|&i| flow[i]) else {
            continue;
        };
        if group.len() > 1 {
            tail.push((rows, at));
            continue;
        }
        let mut before = seen[at].from;
        for (rows, at) in tail.into_iter().rev() {
            let start = rows.start;
            let mut first = rows.rev().find(|&i| seen[i].from >= before).unwrap_or(at);
            while first > start && seen[first - 1].from.0 <= seen[first].to.0 + 1 {
                first -= 1;
            }
            flow[at] = false;
            flow[first] = true;
            before = seen[first].from;
        }
        return;
    }
}

fn in_order(mut seen: Vec<Seen>, calls: &[(u32, u32)]) -> Vec<Anchor> {
    by_line(&mut seen);
    let (mut flow, _) = chain(&seen, &weights(&seen, calls));
    keep_the_end_out_of_lists(&seen, &mut flow);
    let mut out: Vec<Anchor> = Vec::new();
    let mut before = (0, 0.0);
    let mut start = 0;
    for group in seen.chunk_by(|a, b| a.line == b.line) {
        let far = |s: &Seen| {
            let pages = f64::from(s.from.0.abs_diff(before.0));
            pages * 1.0e6 + f64::from((s.from.1 - before.1).abs())
        };
        let own = (0..group.len()).find(|&k| flow[start + k]);
        let pick = own.or_else(|| {
            (0..group.len()).min_by(|&a, &b| far(&group[a]).total_cmp(&far(&group[b])))
        });
        start += group.len();
        let Some(s) = pick.map(|k| &group[k]) else {
            continue;
        };
        if own.is_some() {
            before = s.from;
        }
        out.push(Anchor {
            line: s.line,
            last: s.last,
            page: s.from.0,
            y_pt: s.from.1,
            end_page: s.to.0,
            end_y_pt: s.to.1,
            flow: own.is_some(),
        });
    }
    let mut below: Option<(u32, Spot)> = None;
    for a in out.iter_mut().rev().filter(|a| a.flow) {
        if let Some((line, top)) = below {
            a.last = a.last.min(line - 1);
            if (a.end_page, a.end_y_pt) > top {
                (a.end_page, a.end_y_pt) = top;
            }
        }
        below = Some((a.line, (a.page, a.y_pt)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(line: u32, page: u32, y: f32) -> Seen {
        Seen {
            line,
            last: line,
            from: (page, y),
            to: (page, y + 10.0),
            read: 0,
            listed: false,
        }
    }

    fn picked(seen: Vec<Seen>) -> Vec<(u32, u32, f32, bool)> {
        let out = in_order(seen, &[]);
        out.iter()
            .map(|a| (a.line, a.page, a.y_pt, a.flow))
            .collect()
    }

    #[test]
    fn a_heading_is_taken_from_the_body_not_from_the_outline_or_a_running_header() {
        let all = vec![
            seen(1, 0, 50.0),
            seen(5, 0, 200.0),
            seen(5, 1, 70.0),
            seen(5, 2, 20.0),
            seen(7, 1, 100.0),
            seen(9, 2, 60.0),
        ];
        assert_eq!(
            picked(all),
            [
                (1, 0, 50.0, true),
                (5, 1, 70.0, true),
                (7, 1, 100.0, true),
                (9, 2, 60.0, true)
            ]
        );
    }

    #[test]
    fn a_float_of_many_lines_does_not_outweigh_the_text_it_floats_over() {
        let mut all = vec![seen(1, 0, 300.0), seen(3, 1, 200.0), seen(20, 1, 230.0)];
        all.extend((5..15).map(|l| seen(l, 1, 20.0 + l as f32)));
        let out = in_order(all, &[(5, 16)]);
        let flow: Vec<_> = out.iter().filter(|a| a.flow).map(|a| a.line).collect();
        assert_eq!(flow, [1, 3, 20]);
        assert_eq!(out.len(), 13, "the others keep their places");
    }

    #[test]
    fn a_float_keeps_its_place_but_stays_out_of_the_scroll_order() {
        let all = vec![
            seen(1, 0, 300.0),
            seen(3, 0, 20.0),
            seen(5, 0, 330.0),
            seen(7, 0, 360.0),
        ];
        assert_eq!(
            picked(all),
            [
                (1, 0, 300.0, true),
                (3, 0, 20.0, false),
                (5, 0, 330.0, true),
                (7, 0, 360.0, true)
            ]
        );
    }

    #[test]
    fn the_last_lines_are_not_taken_from_a_list_at_the_back() {
        let list = || {
            vec![
                seen(1, 1, 5.0),
                seen(1, 10, 5.0),
                seen(3, 10, 40.0),
                seen(5, 12, 5.0),
                seen(5, 480, 5.0),
            ]
        };
        let places = |v| -> Vec<_> { picked(v).iter().map(|a| (a.0, a.1)).collect() };
        assert_eq!(places(list()), [(1, 10), (3, 10), (5, 12)]);
        let mut two = list();
        two.extend([seen(6, 2, 20.0), seen(6, 12, 50.0), seen(6, 480, 20.0)]);
        assert_eq!(places(two), [(1, 10), (3, 10), (5, 12), (6, 12)]);
        assert_eq!(places(vec![seen(1, 1, 5.0), seen(1, 10, 5.0)]), [(1, 10)]);
    }

    #[test]
    fn output_that_runs_over_pages_ends_on_the_last_of_them() {
        let mut all = vec![seen(1, 9, 5.0)];
        all.extend((9..15).flat_map(|p| [seen(3, p, 20.0), seen(4, p, 40.0)]));
        all.extend([seen(3, 40, 20.0), seen(4, 40, 40.0)]);
        let places: Vec<_> = picked(all).iter().map(|a| (a.0, a.1)).collect();
        assert_eq!(places, [(1, 9), (3, 14), (4, 14)]);
    }

    #[test]
    fn a_file_included_a_thousand_times_costs_little() {
        for (count, lines) in [(1000, 1), (1000, 100), (100, 60), (20, 1500), (1000, 500)] {
            let rows = (0..count * lines).map(|i| (i % lines, i / 40, (i % 40) as f32 * 15.0));
            let all: Vec<_> = rows.map(|(l, p, y)| seen(l, p, y)).collect();
            let start = std::time::Instant::now();
            let count = count as usize;
            let list = copies(all, &[], count);
            println!("{lines} lines, {count} times: {:?}", start.elapsed());
            assert_eq!(list.len(), count);
            let apart = list.iter().filter(|c| !c.is_empty()).count();
            let first = count + 1 - apart;
            assert!(apart == count || count * lines as usize > 50_000 && apart >= 2);
            assert!(list[1..first].iter().all(Vec::is_empty));
            assert!(list[first..].iter().all(|c| c.len() == lines as usize));
            assert_eq!(list[0].len(), lines as usize);
            assert_eq!(list[count - 1][0].page, (count as u32 - 1) * lines / 40);
        }
    }

    #[test]
    fn every_copy_of_a_file_included_several_times_has_its_own_places() {
        let copy = |page: u32| (0..6).map(move |l| seen(l, page + l / 3, 50.0 + l as f32 * 10.0));
        let outline = || [seen(0, 0, 20.0), seen(4, 0, 30.0), seen(0, 0, 40.0)];
        let all = || outline().into_iter().chain(copy(1)).chain(copy(5));
        let pages = |n| -> Vec<_> {
            let list = copies(all().chain(copy(9)).collect(), &[], n);
            let ends = |c: &Vec<Anchor>| (c[0].page, c[c.len() - 1].page, c.len());
            list.iter().map(ends).collect()
        };
        assert_eq!(pages(3), [(1, 2, 6), (5, 6, 6), (9, 10, 6)]);
        assert_eq!(pages(4), pages(3), "an outline is no copy");
        assert_eq!(copies(Vec::new(), &[], 2).len(), 0);
    }

    #[test]
    fn a_span_is_found_where_typst_finds_it() {
        fn spans(node: &SyntaxNode, out: &mut Vec<Span>) {
            out.push(node.span());
            node.children().for_each(|c| spans(c, out));
        }
        let mut source = Source::detached(
            "= Tïtel 😀\n\n#let f(x) = { x + 1 }\nZeile *fett* „ü“ $sum_(i=1)^n x_i$\n\n"
                .repeat(20),
        );
        for edit in ["", "ö 😀 _neu_\n\n", "#f(2) \u{2028} ß"] {
            let text = source.text();
            let at = (text.len() / 2..)
                .find(|&i| text.is_char_boundary(i))
                .unwrap();
            source.edit(at..at, edit);
            let mut all = Vec::new();
            spans(source.root(), &mut all);
            assert!(all.len() > 300);
            let mut lines = Lines::of(Some(source.clone()));
            let back = all.iter().rev().step_by(7);
            for span in all.iter().chain(back) {
                let range = source.find(*span).map(|n| n.range());
                assert_eq!(lines.find(*span), range);
                let start = range.unwrap().start;
                let line = source.lines().byte_to_line(start).unwrap();
                assert_eq!(lines.line(start), Some(line as u32));
            }
        }
        assert_eq!(Lines::of(Some(source)).find(Span::detached()), None);
    }

    #[test]
    fn a_line_ends_where_the_next_one_starts() {
        let mut frame = seen(1, 0, 10.0);
        frame.last = 9;
        frame.to = (2, 700.0);
        let out = in_order(vec![frame, seen(3, 0, 40.0)], &[]);
        assert_eq!(
            (out[0].last, out[0].end_page, out[0].end_y_pt),
            (2, 0, 40.0)
        );
    }
}
