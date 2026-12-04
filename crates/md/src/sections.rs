use crate::model::*;
use crate::parse::{Pre, assign_slugs, fix_lines, parse_full, parse_inner};
use rustc_hash::{FxHashMap, FxHashSet, FxHasher};
use std::hash::{Hash, Hasher};

const MAX_MISSES: usize = 4;

#[derive(Default)]
pub struct IncrementalParser {
    sections: FxHashMap<u64, Section>,
    full: u64,
}

struct Section {
    blocks: Vec<Block>,
    plains: Vec<String>,
    frames: u32,
    clean: bool,
}

#[derive(Clone, Copy)]
struct Cut {
    line: u32,
    orig: usize,
    fenced: usize,
}

struct Slice<'t> {
    orig: &'t str,
    src: &'t str,
    fenced: &'t str,
    lines: std::ops::Range<u32>,
}

impl IncrementalParser {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn full_parses(&self) -> u64 {
        self.full
    }

    pub fn parse(&mut self, text: &str) -> Document {
        let pre = Pre::new(text);
        let cuts = cuts(text, &pre);
        if let Some(cuts) = &cuts
            && !self.sections.is_empty()
            && let Some(doc) = self.cached(text, &pre, cuts)
        {
            return doc;
        }
        self.full += 1;
        let (doc, plains) = parse_full(text, &pre);
        self.sections.clear();
        if let Some(cuts) = cuts {
            self.store(text, &pre, &cuts, &doc.blocks, &plains);
        }
        doc
    }

    fn cached(&mut self, text: &str, pre: &Pre, cuts: &[Cut]) -> Option<Document> {
        let mut fresh: FxHashMap<u64, Section> = FxHashMap::default();
        let mut keys = Vec::with_capacity(cuts.len());
        let mut misses = 0;
        for k in 0..cuts.len() {
            let sl = slice(text, pre, cuts, k);
            let last = k + 1 == cuts.len();
            let key = key(&sl, k == 0, last);
            if !self.sections.contains_key(&key) && !fresh.contains_key(&key) {
                misses += 1;
                if misses > MAX_MISSES {
                    return None;
                }
                let s = parse_section(&sl, pre, k == 0, last)?;
                fresh.insert(key, s);
            }
            let sec = self.sections.get(&key).or_else(|| fresh.get(&key))?;
            if !last && !sec.clean {
                return None;
            }
            keys.push(key);
        }
        self.sections.extend(fresh);
        let mut blocks = Vec::new();
        let mut id_off = 0;
        for (k, key) in keys.iter().enumerate() {
            let sec = &self.sections[key];
            let cut = cuts[k];
            let first = blocks.len();
            blocks.extend(sec.blocks.iter().cloned().map(|mut b| {
                shift(&mut b, cut.line as i64, id_off as i64, cut.orig as i64);
                b
            }));
            if k > 0
                && let Some(b) = blocks.get_mut(first)
            {
                b.spacing = if first > 0 {
                    Spacing::Loose
                } else {
                    Spacing::None
                };
            }
            id_off += sec.frames;
        }
        let sections = &self.sections;
        assign_slugs(
            &mut blocks,
            keys.iter()
                .flat_map(|k| sections[k].plains.iter().map(String::as_str)),
        );
        fix_lines(&mut blocks, pre.line_count);
        let used: FxHashSet<u64> = keys.into_iter().collect();
        self.sections.retain(|k, _| used.contains(k));
        Some(Document {
            blocks,
            line_count: pre.line_count,
        })
    }

    fn store(&mut self, text: &str, pre: &Pre, cuts: &[Cut], blocks: &[Block], plains: &[String]) {
        let starts: Vec<(Cut, usize)> = cuts
            .iter()
            .filter_map(|c| {
                let i = blocks.partition_point(|b| b.lines.start < c.line);
                let top = c.line == 0
                    || blocks.get(i).is_some_and(|b| {
                        b.lines.start == c.line
                            && b.containers.is_empty()
                            && matches!(b.kind, BlockKind::Heading { .. })
                    });
                top.then_some((*c, i))
            })
            .collect();
        if starts.len() < cuts.len() {
            return;
        }
        let cuts: Vec<Cut> = starts.iter().map(|s| s.0).collect();
        let (mut id_base, mut heads) = (0u32, 0usize);
        for (k, &(cut, i)) in starts.iter().enumerate() {
            let end = starts.get(k + 1).map_or(blocks.len(), |s| s.1);
            let last = k + 1 == starts.len();
            let key = key(&slice(text, pre, &cuts, k), k == 0, last);
            let own = &blocks[i..end];
            let max_id = own
                .iter()
                .flat_map(|b| b.containers.iter().map(|c| c.id))
                .fold(id_base, u32::max);
            let n_heads = own
                .iter()
                .filter(|b| matches!(b.kind, BlockKind::Heading { .. }))
                .count();
            let local: Vec<Block> = own
                .iter()
                .cloned()
                .map(|mut b| {
                    shift(
                        &mut b,
                        -(cut.line as i64),
                        -(id_base as i64),
                        -(cut.orig as i64),
                    );
                    b
                })
                .collect();
            let plains = plains
                .get(heads..heads + n_heads)
                .map(<[String]>::to_vec)
                .unwrap_or_default();
            self.sections.insert(
                key,
                Section {
                    blocks: local,
                    plains,
                    frames: max_id - id_base,
                    clean: !last,
                },
            );
            id_base = max_id;
            heads += n_heads;
        }
    }
}

fn shift(b: &mut Block, lines: i64, ids: i64, bytes: i64) {
    let add = |v: u32, d: i64| (v as i64 + d).max(0) as u32;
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

fn parse_section(sl: &Slice, pre: &Pre, first: bool, last: bool) -> Option<Section> {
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
    let out = std::panic::catch_unwind(|| parse_inner(&ftext, &otext, &display)).ok()?;
    let blocks: Vec<Block> = out
        .blocks
        .into_iter()
        .filter(|b| b.lines.start < n)
        .collect();
    let heads = blocks
        .iter()
        .filter(|b| matches!(b.kind, BlockKind::Heading { .. }))
        .count();
    let starts_with_heading = blocks.first().is_some_and(|b| {
        b.lines.start == 0 && b.containers.is_empty() && matches!(b.kind, BlockKind::Heading { .. })
    });
    if out.plains.len() != heads + usize::from(!last) || (!first && !starts_with_heading) {
        return None;
    }
    let mut plains = out.plains;
    plains.truncate(heads);
    Some(Section {
        blocks,
        plains,
        frames: out.frames,
        clean: !out.open_leaf,
    })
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

fn cuts(text: &str, pre: &Pre) -> Option<Vec<Cut>> {
    let b = text.as_bytes();
    if text.starts_with('\u{feff}')
        || memchr::memchr(b'\r', b).is_some()
        || memchr::memmem::find(b, b"%%").is_some()
        || memchr::memmem::find(b, b"[^").is_some()
        || has_link_def(b)
    {
        return None;
    }
    let mut out = vec![Cut {
        line: 0,
        orig: 0,
        fenced: 0,
    }];
    let mut fence: Option<(u8, usize)> = None;
    let mut front = text.starts_with("---\n");
    let mut prev_blank = false;
    let mut di = 0;
    let mut at = 0;
    for (n, line) in text.split('\n').enumerate() {
        let (start, n) = (at, n as u32);
        at += line.len() + 1;
        if front {
            front = !(n > 0 && line == "---");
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
