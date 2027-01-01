use crate::model::*;
use crate::parse::{Pre, assign_slugs, fix_lines, parse_full, parse_inner};
use rustc_hash::{FxHashMap, FxHasher};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

const MAX_MISSES: usize = 4;

#[derive(Default)]
pub struct IncrementalParser {
    last: Arc<Document>,
    sections: FxHashMap<u64, Section>,
    full: u64,
}

#[derive(Clone)]
struct Section {
    blocks: Range<usize>,
    at: Cut,
    ids: u32,
    plains: Arc<[String]>,
    frames: u32,
    clean: bool,
}

#[derive(Clone, Copy, Default)]
struct Cut {
    line: u32,
    orig: usize,
    fenced: usize,
}

struct Slice<'t> {
    orig: &'t str,
    src: &'t str,
    fenced: &'t str,
    lines: Range<u32>,
}

impl IncrementalParser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn full_parses(&self) -> u64 {
        self.full
    }

    pub fn parse(&mut self, text: &str) -> Arc<Document> {
        let whole = std::panic::AssertUnwindSafe(|| self.parse_sections(text));
        std::panic::catch_unwind(whole).unwrap_or_else(|_| {
            *self = Self::default();
            Arc::new(crate::parse(text))
        })
    }

    fn parse_sections(&mut self, text: &str) -> Arc<Document> {
        let pre = Pre::new(text);
        let cuts = cuts(text, &pre);
        if let Some(cuts) = &cuts
            && !self.sections.is_empty()
            && let Some(doc) = self.cached(text, &pre, cuts)
        {
            return doc;
        }
        self.full += 1;
        self.sections.clear();
        self.last = Arc::default();
        let (doc, plains, html_open) = parse_full(text, &pre, true);
        let doc = Arc::new(doc);
        if let Some(cuts) = cuts
            && !cuts
                .iter()
                .any(|c| html_open.binary_search(&c.line).is_ok())
        {
            self.store(text, &pre, &cuts, &doc, plains);
        }
        doc
    }

    fn cached(&mut self, text: &str, pre: &Pre, cuts: &[Cut]) -> Option<Arc<Document>> {
        let mut fresh: FxHashMap<u64, (Section, Vec<Block>)> = FxHashMap::default();
        let mut keys = Vec::with_capacity(cuts.len());
        for k in 0..cuts.len() {
            let sl = slice(text, pre, cuts, k);
            let last = k + 1 == cuts.len();
            let key = key(&sl, k == 0, last);
            if !self.sections.contains_key(&key) && !fresh.contains_key(&key) {
                if fresh.len() == MAX_MISSES {
                    return None;
                }
                fresh.insert(key, parse_section(&sl, pre, k == 0, last)?);
            }
            let fresh = fresh.get(&key).map(|f| &f.0);
            if !last && !self.sections.get(&key).or(fresh)?.clean {
                return None;
            }
            keys.push(key);
        }
        let mut blocks = Vec::with_capacity(self.last.blocks.len());
        let mut sections = FxHashMap::default();
        let mut plains = Vec::with_capacity(keys.len());
        let mut id_off = 0;
        for (key, &cut) in keys.into_iter().zip(cuts) {
            let (sec, from) = match self.sections.get(&key) {
                Some(s) => (s, &self.last.blocks),
                None => fresh.get(&key).map(|(s, b)| (s, b))?,
            };
            let first = blocks.len();
            blocks.extend(from[sec.blocks.clone()].iter().cloned().map(|mut b| {
                shift(
                    &mut b,
                    i64::from(cut.line) - i64::from(sec.at.line),
                    i64::from(id_off) - i64::from(sec.ids),
                    cut.orig as i64 - sec.at.orig as i64,
                );
                b
            }));
            if cut.line > 0
                && let Some(b) = blocks.get_mut(first)
            {
                b.spacing = if first > 0 {
                    Spacing::Loose
                } else {
                    Spacing::None
                };
            }
            let sec = Section {
                blocks: first..blocks.len(),
                at: cut,
                ids: id_off,
                ..sec.clone()
            };
            id_off += sec.frames;
            plains.push(sec.plains.clone());
            sections.insert(key, sec);
        }
        assign_slugs(
            &mut blocks,
            plains.iter().flat_map(|p| p.iter().map(String::as_str)),
        );
        fix_lines(&mut blocks, pre.line_count);
        self.sections = sections;
        self.last = Arc::new(Document {
            blocks,
            line_count: pre.line_count,
        });
        Some(self.last.clone())
    }

    fn store(
        &mut self,
        text: &str,
        pre: &Pre,
        cuts: &[Cut],
        doc: &Arc<Document>,
        plains: Vec<String>,
    ) {
        let blocks = &doc.blocks;
        let Some(starts) = cuts
            .iter()
            .map(|c| section_start(blocks, c))
            .collect::<Option<Vec<usize>>>()
        else {
            return;
        };
        let mut plains = plains.into_iter();
        let mut ids = 0u32;
        for (k, &i) in starts.iter().enumerate() {
            let last = k + 1 == starts.len();
            let end = starts.get(k + 1).map_or(blocks.len(), |s| *s);
            let key = key(&slice(text, pre, cuts, k), k == 0, last);
            let own = &blocks[i..end];
            let max_id = own
                .iter()
                .flat_map(|b| b.containers.iter().map(|c| c.id))
                .fold(ids, u32::max);
            let section = Section {
                blocks: i..end,
                at: cuts[k],
                ids,
                plains: plains.by_ref().take(headings(own)).collect(),
                frames: max_id - ids,
                clean: !last,
            };
            self.sections.insert(key, section);
            ids = max_id;
        }
        self.last = doc.clone();
    }
}

pub fn parse_head(text: &str, max: usize) -> Option<Document> {
    std::panic::catch_unwind(|| head(text, max)).ok()?
}

fn head(text: &str, max: usize) -> Option<Document> {
    let b = text.as_bytes();
    let end = memchr::memrchr(b'\n', &b[..max.min(b.len())])? + 1;
    if whole_only(text) {
        return None;
    }
    let head = &text[..end];
    let pre = Pre::new(head);
    let cut = *cuts(head, &pre)?.last()?;
    let opens = |(n, line): (u32, &str)| {
        let math = line.trim_start().strip_prefix("$$");
        math.is_some_and(|l| !l.contains("$$")) && !pre.display.iter().any(|d| d.lines.contains(&n))
    };
    if pre.masked.is_some() || (0..).zip(text[..cut.orig].lines()).any(opens) {
        return None;
    }
    let long = head[cut.orig..].find('\n')? + 1;
    let head = &head[..cut.orig + long];
    let pre = Pre::new(head);
    if pre.masked.is_some() {
        return None;
    }
    let (mut doc, _, html_open) = parse_full(head, &pre, true);
    if html_open.binary_search(&cut.line).is_ok() {
        return None;
    }
    doc.blocks.truncate(section_start(&doc.blocks, &cut)?);
    doc.line_count = memchr::memchr_iter(b'\n', b).count() as u32 + 1;
    Some(doc)
}

fn section_start(blocks: &[Block], c: &Cut) -> Option<usize> {
    let i = blocks.partition_point(|b| b.lines.start < c.line);
    let heading = |b: &Block| {
        b.lines.start == c.line
            && b.containers.is_empty()
            && matches!(b.kind, BlockKind::Heading { .. })
    };
    (c.line == 0 || blocks.get(i).is_some_and(heading)).then_some(i)
}

fn headings(blocks: &[Block]) -> usize {
    let heading = |b: &&Block| matches!(b.kind, BlockKind::Heading { .. });
    blocks.iter().filter(heading).count()
}

fn shift(b: &mut Block, lines: i64, ids: i64, bytes: i64) {
    let add = |v: u32, d: i64| (i64::from(v) + d).max(0) as u32;
    b.lines = add(b.lines.start, lines)..add(b.lines.end, lines);
    for c in &mut b.containers {
        c.id = add(c.id, ids);
        if let ContainerKind::ListItem { task: Some(t), .. } = &mut c.kind
            && t.offset != 0
        {
            t.offset = add(t.offset, bytes);
        }
    }
}

fn slice<'t>(text: &'t str, pre: &'t Pre, cuts: &[Cut], k: usize) -> Slice<'t> {
    let a = cuts[k];
    let src = pre.masked.as_deref().unwrap_or(text);
    let fenced = pre.fenced.as_deref().unwrap_or(src);
    let (oe, fe, le) = cuts
        .get(k + 1)
        .map_or((text.len(), fenced.len(), pre.line_count), |z| {
            (z.orig, z.fenced, z.line)
        });
    let orig = &text[a.orig..oe];
    Slice {
        orig,
        src: &src[a.orig..oe],
        fenced: &fenced[a.fenced..fe],
        lines: a.line..le,
    }
}

fn key(sl: &Slice, first: bool, last: bool) -> u64 {
    let mut h = FxHasher::default();
    sl.orig.hash(&mut h);
    sl.fenced.hash(&mut h);
    (first, last).hash(&mut h);
    crate::math::lenient().hash(&mut h);
    crate::html::inline_html().hash(&mut h);
    h.finish()
}

fn parse_section(sl: &Slice, pre: &Pre, first: bool, last: bool) -> Option<(Section, Vec<Block>)> {
    let n = sl.lines.end - sl.lines.start;
    let display: Vec<_> = pre
        .display
        .iter()
        .filter(|d| sl.lines.contains(&d.lines.start))
        .map(|d| {
            let mut d = d.clone();
            d.lines = d.lines.start - sl.lines.start..d.lines.end - sl.lines.start;
            d
        })
        .collect();
    let tail = if last { "" } else { "# z\n\n" };
    let ftext = format!("{}{tail}", sl.fenced);
    let otext = format!("{}{tail}", sl.src);
    let out = std::panic::catch_unwind(|| parse_inner(&ftext, &otext, &display, true)).ok()?;
    let blocks: Vec<Block> = out
        .blocks
        .into_iter()
        .filter(|b| b.lines.start < n)
        .collect();
    let heads = headings(&blocks);
    let starts_with_heading = blocks.first().is_some_and(|b| {
        b.lines.start == 0 && b.containers.is_empty() && matches!(b.kind, BlockKind::Heading { .. })
    });
    if out.plains.len() != heads + usize::from(!last) || (!first && !starts_with_heading) {
        return None;
    }
    let mut plains = out.plains;
    plains.truncate(heads);
    let section = Section {
        blocks: 0..blocks.len(),
        at: Cut::default(),
        ids: 0,
        plains: plains.into(),
        frames: out.frames,
        clean: !out.open_leaf,
    };
    Some((section, blocks))
}

fn is_atx(line: &str) -> bool {
    let h = line.bytes().take_while(|&b| b == b'#').count();
    (1..=6).contains(&h) && matches!(line.as_bytes().get(h), None | Some(b' ' | b'\t'))
}

fn has_link_def(b: &[u8]) -> bool {
    memchr::memmem::find_iter(b, b"]:").any(|i| {
        let wiki = i > 0 && b[i - 1] == b']' && (i < 2 || b[i - 2] != b'\\');
        !wiki
    })
}

fn whole_only(text: &str) -> bool {
    let b = text.as_bytes();
    text.starts_with('\u{feff}')
        || memchr::memchr(b'\r', b).is_some()
        || memchr::memmem::find(b, b"%%").is_some()
        || memchr::memmem::find(b, b"[^").is_some()
        || memchr::memmem::find(b, b"^[").is_some()
        || has_link_def(b)
}

fn cuts(text: &str, pre: &Pre) -> Option<Vec<Cut>> {
    if whole_only(text) {
        return None;
    }
    let mut out = vec![Cut {
        line: 0,
        orig: 0,
        fenced: 0,
    }];
    let mut fence: Option<(u8, usize)> = None;
    let rule = |line: &str| line.trim_end() == "---";
    let mut front = text.lines().next().is_some_and(rule);
    let display = pre.display.first().map(|d| d.lines.start);
    let mut prev_blank = false;
    let mut di = 0;
    let mut at = 0;
    for (n, line) in text.split('\n').enumerate() {
        let (start, n) = (at, n as u32);
        at += line.len() + 1;
        if front {
            if display.is_some_and(|d| d <= n) {
                return None;
            }
            front = !(n > 0 && rule(line));
            continue;
        }
        let t = line.trim_start();
        let run = |c: u8| t.bytes().take_while(|&x| x == c).count();
        if let Some((c, len)) = fence {
            if run(c) >= len && t[run(c)..].trim().is_empty() {
                fence = None;
            }
            prev_blank = false;
            continue;
        }
        if let Some(c) = b"`~".iter().copied().find(|&c| run(c) >= 3) {
            fence = Some((c, run(c)));
            prev_blank = false;
            continue;
        }
        while pre.display.get(di).is_some_and(|d| d.lines.end <= n) {
            di += 1;
        }
        let in_display = pre.display.get(di).is_some_and(|d| d.lines.start <= n);
        if prev_blank && !in_display && is_atx(line) {
            out.push(Cut {
                line: n,
                orig: start,
                fenced: 0,
            });
        }
        prev_blank = t.is_empty();
    }
    if out.len() < 2 {
        return None;
    }
    if let Some(f) = &pre.fenced {
        let mut nl = memchr::memchr_iter(b'\n', f.as_bytes());
        let mut line = 0;
        for c in out.iter_mut().skip(1) {
            while line < c.line {
                c.fenced = nl.next()? + 1;
                line += 1;
            }
        }
    } else {
        for c in &mut out {
            c.fenced = c.orig;
        }
    }
    Some(out)
}
