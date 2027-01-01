use super::surfaces;
use crate::latest::Latest;
use crate::palette_model::fold as fold_char;
use crate::platform::Waker;
use crate::state::AppState;
use iron_sheets_core::FileKind;
use iron_sheets_core::fuzzy::{fuzzy_match, fuzzy_rank_scores};
use iron_sheets_core::index::{Index, Indexer, fold, lexical_join};
use iron_sheets_core::typst_paths;
use iron_sheets_md::edit::{EditOp, in_math, md_link_context, tag_context_with, wikilink_context};
use parking_lot::RwLock;
use rustc_hash::FxHashSet;
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant};

pub const LIMIT: usize = 50;

const SYNC_MAX: usize = 512;
const SYNC_POOL_MAX: usize = 4096;
const POOL_STACK_MAX: usize = 16;

const REBUILD_EVERY: Duration = Duration::from_secs(1);
const PAR_MIN: usize = 50_000;

const FLAG_NOTE: u8 = 1;
const FLAG_DUP: u8 = 2;
const FLAG_HAS_FILE: u8 = 4;
const FLAG_DIR: u8 = 8;
const FLAG_TWIN: u8 = 16;
const FLAG_ALIAS: u8 = 32;

const ALL_HEADINGS: &str = "##";

struct Cand {
    label: String,
    label_folded: String,
    rel: Arc<str>,
    root: u16,
    flags: u8,
}

impl Cand {
    fn is_dir(&self) -> bool {
        self.flags & FLAG_DIR != 0
    }

    fn is_alias(&self) -> bool {
        self.flags & FLAG_ALIAS != 0
    }

    fn insert_target(&self) -> String {
        if self.is_dir() {
            return format!("{}/", self.rel.replace('\\', "/"));
        }
        let note = self.flags & FLAG_NOTE != 0;
        let dup = self.flags & FLAG_DUP != 0;
        let has_file = self.flags & FLAG_HAS_FILE != 0;
        match (dup, note, has_file) {
            (true, true, true) => self.rel.replace('\\', "/"),
            (true, true, false) => strip_rel_note_ext(&self.rel),
            (true, false, _) => self.rel.replace('\\', "/"),
            _ if self.is_alias() => FileKind::note_stem(Path::new(&*self.rel))
                .unwrap_or_default()
                .into_owned(),
            _ => self.label.clone(),
        }
    }

    fn to_item(&self) -> Item {
        let dir = self
            .rel
            .rfind(['/', '\\'])
            .map_or("", |i| &self.rel[..i])
            .replace('\\', "/");
        Item {
            label: self.label.clone(),
            dim: if self.is_alias() {
                strip_rel_note_ext(&self.rel)
            } else {
                dir
            },
            insert: self.insert_target(),
            rel: Some((self.root, self.rel.clone())),
            dir: self.is_dir(),
            twin: self.flags & FLAG_TWIN != 0,
            alias: self.is_alias(),
        }
    }
}

#[derive(Default)]
struct CandIndex {
    masks: Vec<u64>,
    cands: Vec<Cand>,
}

impl CandIndex {
    fn len(&self) -> usize {
        self.cands.len()
    }

    fn is_empty(&self) -> bool {
        self.cands.is_empty()
    }
}

#[inline]
fn char_bit(c: char) -> u64 {
    let u = c as u32;
    let b = match u {
        97..=122 => u - 97,
        48..=57 => 26 + (u - 48),
        45 => 36,
        95 => 37,
        32 => 38,
        46 => 39,
        47 => 40,
        92 => 41,
        0..=127 => 42 + (u % 21),
        _ => 63,
    };
    1u64 << b
}

fn char_mask(folded: &str) -> u64 {
    let mut m = 0u64;
    if folded.is_ascii() {
        for &b in folded.as_bytes() {
            m |= char_bit(b as char);
        }
    } else {
        for c in folded.chars() {
            m |= char_bit(c);
        }
    }
    m
}

fn query_mask(ql: &[char]) -> u64 {
    let mut m = 0u64;
    for &c in ql {
        m |= char_bit(c);
    }
    m
}

fn fold_label(s: &str) -> String {
    if s.is_ascii() {
        s.to_ascii_lowercase()
    } else {
        s.chars().map(fold_char).collect()
    }
}

type Raw = (Arc<str>, Option<String>, u16);

type RawAlias = (String, u16, String);

fn alias_snapshot(ix: &Index) -> Vec<RawAlias> {
    let bad = |a: &str| a.trim().is_empty() || a.contains(['|', '[', ']', '\n']);
    ix.notes()
        .filter(|n| !n.aliases.is_empty())
        .flat_map(|n| {
            let writable = n.aliases.iter().filter(move |a| !bad(a));
            writable.map(|a| (n.rel.clone(), n.root, a.clone()))
        })
        .collect()
}

fn with_aliases(mut out: CandIndex, aliases: Vec<RawAlias>) -> CandIndex {
    if aliases.is_empty() {
        return out;
    }
    let wanted: FxHashSet<(u16, &str)> = aliases.iter().map(|a| (a.1, a.0.as_str())).collect();
    let notes: rustc_hash::FxHashMap<(u16, Arc<str>), u8> = out
        .cands
        .iter()
        .filter(|c| c.flags & FLAG_NOTE != 0 && wanted.contains(&(c.root, &*c.rel)))
        .map(|c| ((c.root, c.rel.clone()), c.flags & !FLAG_TWIN))
        .collect();
    for (rel, root, label) in aliases {
        let Some(((_, rel), flags)) = notes.get_key_value(&(root, Arc::from(rel))) else {
            continue;
        };
        let label_folded = fold_label(&label);
        out.masks.push(char_mask(&label_folded));
        out.cands.push(Cand {
            label,
            label_folded,
            rel: rel.clone(),
            root,
            flags: flags | FLAG_ALIAS,
        });
    }
    out
}

fn snapshot(ix: &Index) -> Vec<Raw> {
    let mut out = Vec::with_capacity(ix.file_count() + ix.len());
    out.extend(
        ix.notes()
            .map(|n| (n.rel.as_str().into(), Some(n.stem.clone()), n.root)),
    );
    out.extend(ix.file_rels().map(|(r, root)| (r, None, root)));
    out
}

fn dir_set(raw: &[Raw]) -> FxHashSet<(u16, &str)> {
    let mut seen: FxHashSet<(u16, &str)> = FxHashSet::default();
    for (rel, _, root) in raw {
        let mut dir = &**rel;
        while let Some(i) = dir.rfind(['/', '\\']) {
            dir = &dir[..i];
            if !seen.insert((*root, dir)) {
                break;
            }
        }
    }
    seen
}

fn dirs_of(raw: &[Raw], chunk: usize) -> Vec<Entry> {
    let seen: FxHashSet<(u16, &str)> = if raw.len() <= chunk {
        dir_set(raw)
    } else {
        std::thread::scope(|s| {
            let jobs: Vec<_> = raw.chunks(chunk).map(|c| s.spawn(|| dir_set(c))).collect();
            jobs.into_iter()
                .filter_map(|j| j.join().ok())
                .flatten()
                .collect()
        })
    };
    seen.into_iter()
        .map(|(root, dir)| {
            let name = dir.rsplit(['/', '\\']).next().unwrap_or(dir);
            let label = format!("{name}/");
            let key = fold(label.trim());
            Entry {
                head: head(&key),
                key,
                label,
                rel: dir.into(),
                root,
                note: false,
                dir: true,
            }
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Folder {
    at: Vec<(u16, String)>,
    named: Option<String>,
}

impl Folder {
    fn new(typed: &str, from: &Path, roots: &[PathBuf], md: bool) -> Folder {
        let typed = typed.replace('\\', "/");
        let dotted =
            typed == "." || typed == ".." || typed.starts_with("./") || typed.starts_with("../");
        let mut at = Vec::new();
        if (md || dotted)
            && let Some(base) = from.parent()
        {
            let dir = lexical_join(base, &typed);
            at.extend(roots.iter().zip(0u16..).filter_map(|(r, i)| {
                let rel = dir.strip_prefix(r).ok()?.to_str()?;
                Some((i, rel.to_string()))
            }));
        }
        let named = (!dotted).then(|| typed.trim_matches('/').to_string());
        if let Some(n) = named.as_ref().filter(|_| !md) {
            at.extend(roots.iter().zip(0u16..).map(|(_, i)| (i, n.clone())));
        }
        Folder { at, named }
    }

    fn children<'a>(&self, ix: &'a CandIndex) -> Vec<&'a Cand> {
        let pick = |hit: &dyn Fn(&Cand, &str) -> bool| -> Vec<&'a Cand> {
            ix.cands
                .iter()
                .filter(|c| {
                    !c.is_alias() && hit(c, c.rel.rfind(['/', '\\']).map_or("", |i| &c.rel[..i]))
                })
                .collect()
        };
        let direct = pick(&|c, dir| {
            self.at
                .iter()
                .any(|(r, d)| *r == c.root && same_path(d, dir))
        });
        match &self.named {
            Some(n) if direct.is_empty() && !n.is_empty() => pick(&|_, dir| {
                dir.len().checked_sub(n.len()).is_some_and(|i| {
                    dir.is_char_boundary(i)
                        && same_path(n, &dir[i..])
                        && (i == 0 || dir[..i].ends_with(['/', '\\']))
                })
            }),
            _ => direct,
        }
    }

    fn items(&self, ix: &CandIndex, query: &str) -> Vec<Item> {
        let mut found = self.children(ix);
        if is_empty_query(query) {
            found.sort_by_key(|c| !c.is_dir());
            return found.into_iter().take(LIMIT).map(Cand::to_item).collect();
        }
        rank_items(found.into_iter(), query)
    }
}

fn same_path(a: &str, b: &str) -> bool {
    let norm = |c: u8| {
        if c == b'\\' {
            b'/'
        } else {
            c.to_ascii_lowercase()
        }
    };
    a.len() == b.len() && a.bytes().zip(b.bytes()).all(|(x, y)| norm(x) == norm(y))
}

struct Entry {
    head: u128,
    label: String,
    rel: Arc<str>,
    root: u16,
    key: String,
    note: bool,
    dir: bool,
}

fn head(key: &str) -> u128 {
    let mut b = [0u8; 16];
    let n = key.len().min(16);
    b[..n].copy_from_slice(&key.as_bytes()[..n]);
    u128::from_be_bytes(b)
}

fn entry((rel, stem, root): Raw) -> Option<Entry> {
    match stem {
        Some(s) => Some(Entry {
            key: fold(s.trim()),
            head: 0,
            label: s,
            rel,
            root,
            note: true,
            dir: false,
        }),
        None if FileKind::from_path(Path::new(&*rel)).is_note() => None,
        None => {
            let label = rel.rsplit(['/', '\\']).next().unwrap_or(&rel).to_string();
            Some(Entry {
                key: fold(label.trim()),
                head: 0,
                label,
                rel,
                root,
                note: false,
                dir: false,
            })
        }
    }
}

fn entry_cmp(a: &Entry, b: &Entry) -> std::cmp::Ordering {
    a.head
        .cmp(&b.head)
        .then_with(|| a.key.cmp(&b.key))
        .then_with(|| a.rel.cmp(&b.rel))
}

fn sorted_entries(mut raw: Vec<Raw>) -> Vec<Entry> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
    let chunk = raw.len().div_ceil(threads).max(PAR_MIN);
    let dirs = dirs_of(&raw, chunk);
    let mut parts: Vec<Vec<Raw>> = Vec::new();
    while raw.len() > chunk {
        parts.push(raw.split_off(raw.len() - chunk));
    }
    parts.push(raw);
    let sort = |part: Vec<Raw>| {
        let mut v: Vec<Entry> = part
            .into_iter()
            .filter_map(entry)
            .map(|mut e| {
                e.head = head(&e.key);
                e
            })
            .collect();
        v.sort_unstable_by(entry_cmp);
        v
    };
    let runs: Vec<Vec<Entry>> = if parts.len() == 1 {
        parts.into_iter().map(sort).collect()
    } else {
        std::thread::scope(|sc| {
            let hs: Vec<_> = parts
                .into_iter()
                .map(|p| sc.spawn(move || sort(p)))
                .collect();
            hs.into_iter()
                .map(|h| h.join().unwrap_or_default())
                .collect()
        })
    };
    let mut all: Vec<Entry> = runs.into_iter().flatten().chain(dirs).collect();
    all.sort_by(entry_cmp);
    all
}

fn cands_of(all: &mut [Entry]) -> CandIndex {
    let mut cands = Vec::with_capacity(all.len());
    let mut masks = Vec::with_capacity(all.len());
    let bad = |s: &str| s.contains(['#', '|', '^', '[', ']']);
    let mut i = 0;
    while i < all.len() {
        let mut j = i + 1;
        let mut has_file = !all[i].note;
        while j < all.len() && all[j].key == all[i].key {
            has_file |= !all[j].note;
            j += 1;
        }
        let dup = j - i > 1;
        for k in i..j {
            let twin = (k + 1 < j && all[k + 1].rel == all[k].rel)
                || cands.last().is_some_and(|c: &Cand| c.rel == all[k].rel);
            let e = &mut all[k];
            if bad(if dup || e.dir { &e.rel } else { &e.label }) {
                continue;
            }
            let flags = (u8::from(e.note) * FLAG_NOTE)
                | (u8::from(dup) * FLAG_DUP)
                | (u8::from(has_file) * FLAG_HAS_FILE)
                | (u8::from(e.dir) * FLAG_DIR)
                | (u8::from(twin) * FLAG_TWIN);
            let label = std::mem::take(&mut e.label);
            let key = std::mem::take(&mut e.key);
            let ascii_exact = label.is_ascii() && label.trim().len() == label.len();
            let label_folded = if ascii_exact { key } else { fold_label(&label) };
            masks.push(char_mask(&label_folded));
            cands.push(Cand {
                label,
                label_folded,
                rel: std::mem::take(&mut e.rel),
                root: e.root,
                flags,
            });
        }
        i = j;
    }
    CandIndex { masks, cands }
}

fn build_cands(raw: Vec<Raw>) -> CandIndex {
    let mut all = sorted_entries(raw);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
    let chunk = all.len().div_ceil(threads).max(PAR_MIN);
    let mut parts: Vec<&mut [Entry]> = Vec::new();
    let mut rest: &mut [Entry] = &mut all;
    while rest.len() > chunk {
        let mut at = chunk;
        while at < rest.len() && rest[at].key == rest[at - 1].key {
            at += 1;
        }
        let (a, b) = rest.split_at_mut(at);
        parts.push(a);
        rest = b;
    }
    parts.push(rest);
    if parts.len() == 1 {
        return parts.pop().map(cands_of).unwrap_or_default();
    }
    let done: Vec<CandIndex> = std::thread::scope(|sc| {
        let hs: Vec<_> = parts
            .into_iter()
            .map(|p| sc.spawn(move || cands_of(p)))
            .collect();
        hs.into_iter()
            .map(|h| h.join().unwrap_or_default())
            .collect()
    });
    let mut out = CandIndex::default();
    for d in done {
        out.masks.extend(d.masks);
        out.cands.extend(d.cands);
    }
    out
}

type Pool = (Vec<char>, Vec<u32>);

fn fold_query(query: &str) -> Vec<char> {
    query
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(fold_char)
        .collect()
}

fn best_pool<'a>(stack: &'a [Arc<Pool>], ql: &[char]) -> Option<&'a Arc<Pool>> {
    stack
        .iter()
        .filter(|p| !p.0.is_empty() && ql.starts_with(&p.0))
        .max_by_key(|p| p.0.len())
}

fn push_pool(stack: &mut Vec<Arc<Pool>>, pool: Arc<Pool>) {
    if pool.0.is_empty() {
        return;
    }
    if let Some(pos) = stack.iter().position(|p| p.0 == pool.0) {
        stack.remove(pos);
    }
    if stack.len() >= POOL_STACK_MAX {
        stack.remove(0);
    }
    stack.push(pool);
}

fn is_empty_query(query: &str) -> bool {
    query.chars().all(char::is_whitespace)
}

fn same_folded(a: &str, b: &str) -> bool {
    a.chars()
        .flat_map(char::to_lowercase)
        .eq(b.chars().flat_map(char::to_lowercase))
}

fn top_items(ix: &CandIndex) -> Vec<Item> {
    ix.cands
        .iter()
        .filter(|c| !c.is_dir() && !c.is_alias())
        .take(LIMIT)
        .map(Cand::to_item)
        .collect()
}

fn sort_key_cmp(c: &Cand, q_key: &str) -> std::cmp::Ordering {
    if c.label_folded.is_ascii() && c.label.trim().len() == c.label.len() {
        c.label_folded.as_str().cmp(q_key)
    } else {
        fold(c.label.trim()).as_str().cmp(q_key)
    }
}

fn prefix_items(ix: &CandIndex, query: &str) -> Vec<Item> {
    let q_key = fold(query.trim());
    if q_key.is_empty() {
        return Vec::new();
    }
    let sorted = &ix.cands[..ix.cands.partition_point(|c| !c.is_alias())];
    let start = sorted.partition_point(|c| sort_key_cmp(c, &q_key).is_lt());
    sorted[start..]
        .iter()
        .take_while(|c| {
            if c.label_folded.is_ascii() && c.label.trim().len() == c.label.len() {
                c.label_folded.starts_with(&q_key)
            } else {
                fold(c.label.trim()).starts_with(&q_key)
            }
        })
        .take(LIMIT)
        .map(Cand::to_item)
        .collect()
}

fn narrow(ix: &CandIndex, base: Option<&Pool>, ql: &[char]) -> Pool {
    if ql.is_empty() {
        return (Vec::new(), Vec::new());
    }
    if let Some(p) = base
        && p.0 == ql
    {
        return (ql.to_vec(), p.1.clone());
    }
    let q_mask = query_mask(ql);
    let q_ascii: Option<Vec<u8>> = ql
        .iter()
        .all(char::is_ascii)
        .then(|| ql.iter().map(|&c| c as u8).collect());
    let masks = ix.masks.as_slice();
    let cands = ix.cands.as_slice();
    let hit = |i: &u32| {
        let idx = *i as usize;
        if (masks[idx] & q_mask) != q_mask {
            return false;
        }
        let lf = &cands[idx].label_folded;
        if let Some(qb) = q_ascii.as_deref()
            && lf.is_ascii()
        {
            let mut hay = lf.as_bytes().iter();
            return qb.iter().all(|q| hay.any(|h| h == q));
        }
        let mut hay = lf.chars();
        ql.iter().all(|q| hay.any(|h| h == *q))
    };
    let ids = if let Some(p) = base
        && !p.0.is_empty()
        && ql.starts_with(&p.0)
    {
        p.1.iter().copied().filter(hit).collect()
    } else {
        (0..cands.len() as u32).filter(hit).collect()
    };
    (ql.to_vec(), ids)
}

fn rank_items<'a>(cands: impl Iterator<Item = &'a Cand>, query: &str) -> Vec<Item> {
    let q = fold_label(query.trim());
    let shown = cands.filter(|c| !c.is_dir() || c.label_folded.contains(&q));
    let mut found = fuzzy_rank_scores(query, shown.map(|c| (c, c.label.as_str())), LIMIT);
    if found.iter().any(|(c, _)| c.is_alias()) {
        found.sort_by_key(|(c, _)| c.is_alias() || c.label_folded != q);
        let mut listed = FxHashSet::default();
        found.retain(|(c, _)| listed.insert((c.root, &*c.rel)));
    }
    found.into_iter().map(|(c, _)| c.to_item()).collect()
}

struct Request {
    seq: u64,
    idx: Arc<RwLock<Index>>,
    want_key: (u64, usize),
    rebuild: bool,
    want_tags: bool,
    prefetch: bool,
    cands: Arc<CandIndex>,
    pool: Arc<Pool>,
    folder: Option<Folder>,
    query: String,
    headings_from: Option<PathBuf>,
}

type TagList = Arc<[(String, u32)]>;

struct Done {
    seq: u64,
    prefetch: bool,
    cands: Arc<CandIndex>,
    top_items: Option<Vec<Item>>,
    tags: Option<(u64, TagList)>,
    key: Option<(u64, usize)>,
    folder: Option<Folder>,
    query: String,
    items: Vec<Item>,
    pool: Arc<Pool>,
    headings: bool,
}

type Worker = Latest<Request, Done>;

fn spawn_worker() -> Option<Worker> {
    let mut cached_key: Option<(u64, usize)> = None;
    let mut cached_cands: Arc<CandIndex> = Arc::default();
    let mut cached_top: Vec<Item> = Vec::new();
    let mut cached_pools: Vec<Arc<Pool>> = Vec::new();
    let mut cached_tags_gen: Option<u64> = None;
    let mut cached_tags: TagList = Arc::default();
    Latest::spawn("wiki-complete", move |req: Request| {
        if let Some(from) = &req.headings_from {
            let items = all_headings(&req.idx.read(), &req.query, from);
            return Done {
                seq: req.seq,
                prefetch: false,
                cands: req.cands,
                top_items: None,
                tags: None,
                key: None,
                folder: None,
                query: req.query,
                items,
                pool: req.pool,
                headings: true,
            };
        }
        let mut tags_out: Option<(u64, TagList)> = None;
        let (cands, top_out, key, req_pool, from_cache) =
            if req.rebuild && cached_key != Some(req.want_key) {
                let (raw, key, tags) = {
                    let g = req.idx.read();
                    let key = (g.generation(), g.file_count());
                    let tags = (req.want_tags && cached_tags_gen != Some(key.0))
                        .then(|| (key.0, g.all_tags()));
                    ((snapshot(&g), alias_snapshot(&g)), key, tags)
                };
                if let Some((tg, t)) = tags {
                    cached_tags_gen = Some(tg);
                    cached_tags = t;
                }
                if req.want_tags
                    && let Some(tg) = cached_tags_gen
                {
                    tags_out = Some((tg, cached_tags.clone()));
                }
                let built = Arc::new(with_aliases(build_cands(raw.0), raw.1));
                let top = top_items(&built);
                cached_key = Some(key);
                cached_cands = built.clone();
                cached_top = top.clone();
                cached_pools.clear();
                (built, Some(top), Some(key), Arc::default(), true)
            } else {
                if req.want_tags && cached_tags_gen != Some(req.want_key.0) {
                    let (tg, t) = {
                        let g = req.idx.read();
                        (g.generation(), g.all_tags())
                    };
                    cached_tags_gen = Some(tg);
                    cached_tags = t;
                }
                if req.want_tags
                    && let Some(tg) = cached_tags_gen
                {
                    tags_out = Some((tg, cached_tags.clone()));
                }
                if cached_key == Some(req.want_key) {
                    let key = req.rebuild.then_some(req.want_key);
                    let top = req.rebuild.then(|| cached_top.clone());
                    (cached_cands.clone(), top, key, req.pool, true)
                } else {
                    (req.cands, None, None, req.pool, false)
                }
            };
        let (items, pool) = if req.prefetch {
            (Vec::new(), Arc::default())
        } else if let Some(f) = &req.folder {
            (f.items(&cands, &req.query), Arc::default())
        } else if is_empty_query(&req.query) {
            let top = if let Some(t) = top_out.as_ref() {
                t.clone()
            } else if from_cache {
                cached_top.clone()
            } else {
                top_items(&cands)
            };
            (top, Arc::default())
        } else {
            let ql = fold_query(&req.query);
            let worker_base = from_cache.then(|| best_pool(&cached_pools, &ql)).flatten();
            let req_base =
                (!req_pool.0.is_empty() && ql.starts_with(&req_pool.0)).then_some(&req_pool);
            let base = match (worker_base, req_base) {
                (Some(a), Some(b)) => Some(if a.0.len() >= b.0.len() { a } else { b }),
                (a, b) => a.or(b),
            }
            .map(std::convert::AsRef::as_ref);
            let next_pool = Arc::new(narrow(&cands, base, &ql));
            let items = rank_items(
                next_pool.1.iter().map(|&i| &cands.cands[i as usize]),
                &req.query,
            );
            if from_cache {
                push_pool(&mut cached_pools, next_pool.clone());
            }
            (items, next_pool)
        };
        Done {
            seq: req.seq,
            prefetch: req.prefetch,
            cands,
            top_items: top_out,
            tags: tags_out,
            key,
            folder: req.folder,
            query: req.query,
            items,
            pool,
            headings: false,
        }
    })
}

fn all_headings(ix: &Index, query: &str, from: &Path) -> Vec<Item> {
    const BAD: [char; 4] = ['|', '^', '[', ']'];
    let heads = ix
        .notes()
        .flat_map(|m| (m.headings.iter().enumerate()).map(move |(i, h)| ((m, i), h.text.as_str())))
        .filter(|(_, t)| !t.is_empty() && !t.contains(BAD));
    fuzzy_rank_scores(query, heads, LIMIT)
        .into_iter()
        .filter_map(|((m, i), _)| {
            let target = ix.wiki_target(&m.path);
            let target = way_around(ix, &target, &m.path, from).unwrap_or(target);
            if target.contains(BAD) || target.contains('#') {
                return None;
            }
            let text = &m.headings[i].text;
            let link = surfaces::heading_link(&m.headings, i);
            let mut dim = strip_rel_note_ext(&m.rel);
            if let Some(up) = link.strip_suffix(text.as_str()).filter(|up| !up.is_empty()) {
                dim = format!("{dim}#{}", up.trim_end_matches('#'));
            }
            Some(Item::fixed(text.clone(), dim, format!("{target}#{link}")))
        })
        .collect()
}

pub fn dropped_link(ix: &Index, path: &Path, from: &Path) -> Option<String> {
    if FileKind::from_path(from) == FileKind::Typst {
        return Some(typst_paths::reference(path, from, ix.roots()));
    }
    let kind = FileKind::from_path(path);
    let target = ix.wiki_target(path);
    let target = way_around(ix, &target, path, from).unwrap_or(target);
    if target.contains(['#', '|', '^', '[', ']']) {
        return None;
    }
    Some(format!(
        "{}[[{target}]]",
        if matches!(
            kind,
            FileKind::Image | FileKind::Excalidraw | FileKind::Svg | FileKind::D2
        ) {
            "!"
        } else {
            ""
        }
    ))
}

fn way_around(ix: &Index, target: &str, path: &Path, from: &Path) -> Option<String> {
    ix.resolve_file(target, Some(from)).filter(|p| p != path)?;
    let rel = iron_sheets_core::relink::rel_path(from.parent()?, path)?;
    let kind = FileKind::from_path(path);
    let short = kind.is_note() && FileKind::from_path(Path::new(target)) != kind;
    let rel = if short { strip_rel_note_ext(&rel) } else { rel };
    Some(if rel.starts_with("../") {
        rel
    } else {
        format!("./{rel}")
    })
}

fn strip_rel_note_ext(rel: &str) -> String {
    let p = Path::new(rel);
    if FileKind::is_excalidraw_md(p) && rel.len() > 14 {
        return rel[..rel.len() - 14].replace('\\', "/");
    }
    p.with_extension("").to_string_lossy().replace('\\', "/")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub label: String,
    pub dim: String,
    pub insert: String,
    rel: Option<(u16, Arc<str>)>,
    dir: bool,
    twin: bool,
    alias: bool,
}

impl Item {
    pub(super) fn fixed(label: String, dim: String, insert: String) -> Item {
        Item {
            label,
            dim,
            insert,
            rel: None,
            dir: false,
            twin: false,
            alias: false,
        }
    }
}

#[derive(Clone, Copy)]
struct Ctx {
    start: usize,
    end: usize,
    tag: bool,
    soft: bool,
    suffix: &'static str,
    rest_follows: bool,
    md: Option<(bool, usize)>,
}

fn md_end(text: &str, start: usize, cursor: usize, angle: bool) -> (usize, usize) {
    if let Some(end) = iron_sheets_md::spaced_dest(&text[start..])
        .map(|n| start + n)
        .filter(|&end| !angle && end >= cursor && text[end..].starts_with(')'))
    {
        return (end, 1);
    }
    let rest = &text[cursor..];
    let close = if angle { '>' } else { ')' };
    let i = rest
        .find(|c: char| c == close || c == '\n' || (!angle && c.is_whitespace()))
        .unwrap_or(rest.len());
    let skip = if rest[i..].starts_with(close) {
        1 + usize::from(angle && rest[i + 1..].starts_with(')'))
    } else {
        0
    };
    (cursor + i, skip)
}

fn md_dest(path: &str, angle: bool) -> String {
    if angle {
        return path.to_string();
    }
    path.replace('%', "%25")
        .replace(' ', "%20")
        .replace('(', "%28")
        .replace(')', "%29")
        .replace('#', "%23")
        .replace('?', "%3F")
        .replace('<', "%3C")
        .replace('>', "%3E")
}

fn target_end(text: &str, cursor: usize) -> Option<(usize, bool)> {
    let rest = &text[cursor..];
    let rest = &rest[..rest.find('\n').unwrap_or(rest.len())];
    if rest.starts_with(']') && !rest.starts_with("]]") {
        return Some((cursor + 1, false));
    }
    let close = rest.find("]]")?;
    let target = &rest[..close];
    if target.contains('[') {
        return None;
    }
    Some(match target.find(['|', '#']) {
        Some(i) => (cursor + i, true),
        None => (cursor + close + 2, false),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    Move,
    Edit { on_type: bool },
    Manual,
}

pub(super) const TAG_KEY: &str = "#";

type RankKey = (u64, usize);

struct Pending {
    seq: u64,
    key: RankKey,
    folder: Option<Folder>,
    query: String,
    rebuild: bool,
    headings: bool,
}

#[derive(Default)]
pub struct WikiModel {
    pub no_mermaid: bool,
    gen_key: Option<(u64, usize)>,
    index_partial: bool,
    cands_at: Option<Instant>,
    cands: Arc<CandIndex>,
    top_items: Vec<Item>,
    pool_stack: Vec<Arc<Pool>>,
    worker: Option<Worker>,
    next_seq: u64,
    pending: Option<Pending>,
    prefetch_pending: Option<(u64, RankKey)>,
    ranked_for: Option<RankKey>,
    ranked_query: String,
    ranked_note: Option<String>,
    ranked_md: bool,
    ranked_folder: Option<Folder>,
    ranked_here: Option<(PathBuf, usize, usize)>,
    tags: TagList,
    tags_gen: Option<u64>,
    items: Vec<Item>,
    sel: usize,
    ctx: Option<Ctx>,
    dismissed: Option<usize>,
    chosen: bool,
    inner_hits: bool,
    index: Option<Arc<RwLock<Index>>>,
    fences: crate::editor::autoclose::Fences,
    fences_synced: bool,
    md_from: PathBuf,
    md_roots: Vec<PathBuf>,
}

pub fn heading_ctx(text: &str, cursor: usize) -> Option<(usize, &str, &str)> {
    let ls = text[..cursor].rfind('\n').map_or(0, |i| i + 1);
    let seg = &text[ls..cursor];
    let idx = seg.rfind("[[")?;
    let inner = &seg[idx + 2..];
    if inner.contains(['|', ']', '[']) {
        return None;
    }
    if let Some(q) = inner.strip_prefix(ALL_HEADINGS) {
        return Some((ls + idx + 2, ALL_HEADINGS, q));
    }
    let h = inner.rfind('#')?;
    Some((ls + idx + 2 + h + 1, &inner[..h], &inner[h + 1..]))
}

impl WikiModel {
    pub fn active(&self) -> bool {
        self.ctx.is_some() && !self.items.is_empty()
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn takes_accept_keys(&self) -> bool {
        !self.ctx.is_some_and(|c| c.soft) || self.chosen
    }

    pub fn selected(&self) -> usize {
        self.sel
    }

    pub fn move_sel(&mut self, delta: isize) {
        let n = self.items.len();
        self.chosen = true;
        if n > 0 {
            self.sel = (self.sel as isize + delta).rem_euclid(n as isize) as usize;
        }
    }

    pub fn dismiss(&mut self) {
        self.dismissed = self.ctx.map(|c| c.start);
        self.ctx = None;
        self.pending = None;
    }

    pub fn close(&mut self) {
        self.ctx = None;
        self.pending = None;
    }

    fn adopt_cands(&mut self, key: (u64, usize), next: Arc<CandIndex>, top: Option<Vec<Item>>) {
        if Arc::ptr_eq(&self.cands, &next) {
            self.gen_key = Some(key);
            if let Some(t) = top {
                self.top_items = t;
            }
            return;
        }
        self.pool_stack.clear();
        self.top_items = top.unwrap_or_else(|| top_items(&next));
        let old = std::mem::replace(&mut self.cands, next);
        if !old.is_empty()
            && let Some(w) = &self.worker
        {
            w.discard(old);
        }
        self.gen_key = Some(key);
    }

    fn refresh_cands(&mut self, ix: &Index) {
        let key = (ix.generation(), ix.file_count());
        if self.gen_key == Some(key) {
            return;
        }
        if self.index_partial
            && !self.cands.is_empty()
            && self
                .cands_at
                .is_some_and(|t| t.elapsed() < Duration::from_millis(500))
        {
            return;
        }
        self.cands_at = Some(Instant::now());
        self.gen_key = Some(key);
        self.ranked_for = None;
        self.pool_stack.clear();
        self.cands = Arc::new(with_aliases(build_cands(snapshot(ix)), alias_snapshot(ix)));
        self.top_items = top_items(&self.cands);
    }

    pub fn is_warm(&self, indexer: &Indexer) -> bool {
        let idx = indexer.index();
        let Some(g) = idx.try_read() else {
            return false;
        };
        let key = (g.generation(), g.file_count());
        self.gen_key == Some(key) && self.tags_gen == Some(key.0)
    }

    pub fn prefetch<U>(&mut self, state: &AppState<U>) {
        self.prefetch_parts(&state.indexer, false);
    }

    pub fn prefetch_now<U>(&mut self, state: &AppState<U>) {
        self.prefetch_parts(&state.indexer, true);
    }

    fn prefetch_parts(&mut self, indexer: &Indexer, force: bool) {
        self.poll();
        if self.pending.is_some() {
            return;
        }
        let partial = indexer.partial();
        if partial && !force {
            return;
        }
        let idx = indexer.index();
        let Some(g) = idx.try_read() else {
            return;
        };
        let key = (g.generation(), g.file_count());
        drop(g);
        if key.1 == 0 {
            return;
        }
        let need_cands = self.gen_key != Some(key);
        let need_tags = self.tags_gen != Some(key.0);
        if !need_cands && !need_tags {
            return;
        }
        if self
            .prefetch_pending
            .is_some_and(|(_, pk)| !force || pk == key)
        {
            return;
        }
        if need_cands
            && !force
            && !self.cands.is_empty()
            && self.cands_at.is_some_and(|t| t.elapsed() < REBUILD_EVERY)
        {
            return;
        }
        if self.worker.is_none() {
            self.worker = spawn_worker();
        }
        let Some(w) = &self.worker else {
            return;
        };
        if need_cands {
            self.cands_at = Some(Instant::now());
        }
        self.next_seq += 1;
        let seq = self.next_seq;
        let req = Request {
            seq,
            idx,
            want_key: key,
            rebuild: need_cands,
            want_tags: need_tags,
            prefetch: true,
            cands: self.cands.clone(),
            pool: Arc::default(),
            folder: None,
            query: String::new(),
            headings_from: None,
        };
        w.request(req, None);
        self.prefetch_pending = Some((seq, key));
    }

    pub fn update<U>(&mut self, state: &AppState<U>, text: &str, cursor: usize, from: &Path) {
        self.update_for(state, text, cursor, from, Trigger::Edit { on_type: true });
    }

    pub fn update_for<U>(
        &mut self,
        state: &AppState<U>,
        text: &str,
        cursor: usize,
        from: &Path,
        trigger: Trigger,
    ) {
        self.fences_synced = state.docs.get(from).is_some_and(|doc| {
            if doc.text.len() == text.len() && std::ptr::eq(doc.text.as_ptr(), text.as_ptr()) {
                self.fences.sync(doc);
                true
            } else {
                false
            }
        });
        self.update_parts(&state.indexer, &state.waker, text, cursor, from, trigger);
    }

    fn in_code(&self, text: &str, at: usize) -> bool {
        let ls = text[..at].rfind('\n').map_or(0, |i| i + 1);
        let code = if self.fences_synced {
            self.fences.in_code(text, at)
        } else {
            iron_sheets_md::edit::in_fence(text, ls) || text[ls..at].matches('`').count() % 2 == 1
        };
        code || in_math(text, at)
    }

    fn update_parts(
        &mut self,
        indexer: &Indexer,
        waker: &Arc<dyn Waker>,
        text: &str,
        cursor: usize,
        from: &Path,
        trigger: Trigger,
    ) {
        self.poll();
        let Some((note, query)) = self.enter(text, cursor, trigger) else {
            if matches!(trigger, Trigger::Edit { .. })
                && cursor <= text.len()
                && text.is_char_boundary(cursor)
                && (text[..cursor].ends_with('[') || text[..cursor].ends_with('#'))
            {
                self.prefetch_parts(indexer, true);
            }
            return;
        };
        if self.rank_fixed(note, query, text, from) {
            return;
        }
        let idx = indexer.index();
        self.index_partial = indexer.partial();
        self.md_from = from.to_path_buf();
        self.index = Some(idx.clone());
        let Some(g) = idx.try_read() else {
            let (folder, query) = self.split_folder(note, query);
            self.keep_matching(note, folder.as_ref(), &query);
            return;
        };
        self.note_md_roots(&g);
        let (folder, query) = self.split_folder(note, query);
        let key = (g.generation(), g.file_count());
        let all = note == Some(ALL_HEADINGS);
        if (note.is_some() && !all) || key.1 <= SYNC_MAX {
            self.pending = None;
            self.rank(&g, note, folder, &query, from);
            return;
        }
        drop(g);
        if all {
            self.rank_headings_bg(idx, key, &query, waker);
        } else {
            self.rank_bg(idx, key, folder, &query, waker);
        }
    }

    fn rank_headings_bg(
        &mut self,
        idx: Arc<RwLock<Index>>,
        key: RankKey,
        query: &str,
        waker: &Arc<dyn Waker>,
    ) {
        let note = Some(ALL_HEADINGS);
        if self.ranked_for == Some(key) && self.same_note(note, None) && self.ranked_query == query
        {
            self.pending = None;
            return;
        }
        let sent =
            (self.pending.as_ref()).is_some_and(|p| p.headings && p.key == key && p.query == query);
        if !sent {
            if self.worker.is_none() {
                self.worker = spawn_worker();
            }
            if let Some(w) = &self.worker {
                self.next_seq += 1;
                let req = Request {
                    seq: self.next_seq,
                    idx,
                    want_key: key,
                    rebuild: false,
                    want_tags: false,
                    prefetch: false,
                    cands: self.cands.clone(),
                    pool: Arc::default(),
                    folder: None,
                    query: query.to_string(),
                    headings_from: Some(self.md_from.clone()),
                };
                w.request(req, Some(waker.clone()));
                self.pending = Some(Pending {
                    seq: self.next_seq,
                    key,
                    folder: None,
                    query: query.to_string(),
                    rebuild: false,
                    headings: true,
                });
            }
        }
        self.keep_matching(note, None, query);
    }

    fn split_folder<'a>(
        &self,
        note: Option<&str>,
        query: &'a str,
    ) -> (Option<Folder>, Cow<'a, str>) {
        if note.is_some() {
            return (None, Cow::Borrowed(query));
        }
        let md = self.ctx.is_some_and(|c| c.md.is_some());
        let query = match md {
            true => Cow::Owned(iron_sheets_md::embed::percent_decode(query)),
            false => Cow::Borrowed(query),
        };
        let Some(i) = query.rfind(['/', '\\']) else {
            return (None, query);
        };
        let folder = Folder::new(&query[..i], &self.md_from, &self.md_roots, md);
        (Some(folder), Cow::Owned(query[i + 1..].to_string()))
    }

    fn same_note(&self, note: Option<&str>, folder: Option<&Folder>) -> bool {
        self.ranked_note.as_deref() == note
            && self.ranked_folder.as_ref() == folder
            && (note.is_none() || self.ranked_md == self.ctx.is_some_and(|c| c.md.is_some()))
    }

    fn keep_matching(&mut self, note: Option<&str>, folder: Option<&Folder>, query: &str) {
        if !self.same_note(note, folder) {
            self.items.clear();
            self.ranked_for = None;
        } else if self.ranked_query != query {
            self.items
                .retain(|i| fuzzy_match(query, &i.label).is_some());
            self.ranked_for = None;
        }
        self.sel = self.sel.min(self.items.len().saturating_sub(1));
    }

    pub fn listing(&self) -> bool {
        self.ctx.is_some_and(|c| !c.tag) && self.items.is_empty() && self.pending.is_some()
    }

    pub fn listing_headings(&self) -> bool {
        self.pending.as_ref().is_some_and(|p| p.headings)
    }

    fn poll(&mut self) {
        let Some(w) = &self.worker else {
            return;
        };
        let mut received = Vec::new();
        let mut disconnected = false;
        loop {
            match w.try_recv() {
                Ok(d) => received.push(d),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }
        if disconnected {
            self.worker = None;
            self.pending = None;
            self.prefetch_pending = None;
        }
        let mut latest: Option<Done> = None;
        for d in received {
            if self.prefetch_pending.is_some_and(|(pseq, _)| d.seq >= pseq) {
                self.prefetch_pending = None;
            }
            if let Some(key) = d.key
                && self.gen_key != Some(key)
                && self.gen_key.is_none_or(|have| key.0 >= have.0)
            {
                self.adopt_cands(key, d.cands.clone(), d.top_items.clone());
            }
            if let Some((tgen, tags)) = d.tags.clone()
                && self.tags_gen.is_none_or(|have| tgen > have)
            {
                self.tags = tags;
                self.tags_gen = Some(tgen);
            }
            if !d.prefetch {
                latest = Some(d);
            }
        }
        let Some(done) = latest else {
            return;
        };
        let is_current = self.pending.as_ref().is_some_and(|p| done.seq == p.seq);
        let headings_key = self.pending.as_ref().filter(|p| p.headings).map(|p| p.key);
        if is_current {
            self.pending = None;
        } else if done.headings
            || headings_key.is_some()
            || self.pending.is_none()
            || !self.items.is_empty()
        {
            return;
        }
        if let (Some(key), Some(have)) = (done.key, self.gen_key)
            && key.0 < have.0
        {
            self.ranked_for = None;
            return;
        }
        let picked = self
            .items
            .get(self.sel)
            .filter(|_| self.chosen)
            .map(|i| i.insert.clone());
        let key = (self.gen_key.map_or(0, |k| k.0), self.cands.len());
        if let Some(key) = headings_key {
            self.apply_items(key, None, &done.query, done.items, picked);
            self.ranked_note = Some(ALL_HEADINGS.to_string());
            self.ranked_md = false;
            return;
        }
        self.apply_items(key, done.folder, &done.query, done.items, picked);
        if Arc::ptr_eq(&self.cands, &done.cands) {
            push_pool(&mut self.pool_stack, done.pool);
        }
    }

    fn drop_md_aliases(&mut self) {
        if self.ctx.is_some_and(|c| c.md.is_some()) {
            self.items.retain(|i| !i.alias);
        }
    }

    fn apply_items(
        &mut self,
        key: RankKey,
        folder: Option<Folder>,
        query: &str,
        items: Vec<Item>,
        picked: Option<String>,
    ) {
        self.ranked_for = Some(key);
        self.ranked_note = None;
        self.ranked_folder = folder;
        self.ranked_query.clear();
        self.ranked_query.push_str(query);
        self.items = items;
        self.drop_md_aliases();
        let kept = picked.and_then(|p| self.items.iter().position(|i| i.insert == p));
        self.chosen = kept.is_some();
        self.sel = kept.unwrap_or(0);
    }

    fn rank_bg(
        &mut self,
        idx: Arc<RwLock<Index>>,
        key: (u64, usize),
        folder: Option<Folder>,
        query: &str,
        waker: &Arc<dyn Waker>,
    ) {
        let rebuild = self.gen_key != Some(key)
            && (self.cands.is_empty()
                || self.cands_at.is_none_or(|t| t.elapsed() >= REBUILD_EVERY));
        if !rebuild
            && folder.is_none()
            && is_empty_query(query)
            && (self.gen_key == Some(key) || !self.cands.is_empty())
        {
            self.pending = None;
            let cur_key = (self.gen_key.map_or(0, |k| k.0), self.cands.len());
            if self.ranked_for != Some(cur_key)
                || !self.same_note(None, None)
                || self.ranked_query != query
            {
                self.ranked_for = Some(cur_key);
                self.ranked_note = None;
                self.ranked_folder = None;
                self.ranked_query.clear();
                self.ranked_query.push_str(query);
                self.sel = 0;
                self.chosen = false;
                self.items = self.top_items.clone();
            }
            return;
        }
        let rebuilding = self.pending.as_ref().is_some_and(|p| p.rebuild);
        let picked = |m: &WikiModel| {
            m.items
                .get(m.sel)
                .filter(|_| m.chosen)
                .map(|i| i.insert.clone())
        };
        if let Some(f) = &folder
            && !rebuild
            && !rebuilding
            && (1..=SYNC_POOL_MAX).contains(&self.cands.len())
        {
            self.pending = None;
            let cur_key = (self.gen_key.map_or(0, |k| k.0), self.cands.len());
            if self.ranked_for != Some(cur_key)
                || !self.same_note(None, Some(f))
                || self.ranked_query != query
            {
                let items = f.items(&self.cands, query);
                let picked = picked(self);
                self.apply_items(cur_key, folder, query, items, picked);
            }
            return;
        }
        let ql = (folder.is_none() && !is_empty_query(query)).then(|| fold_query(query));
        let base = ql
            .as_deref()
            .filter(|_| !rebuild)
            .and_then(|ql| best_pool(&self.pool_stack, ql));
        if !rebuild
            && !rebuilding
            && !self.cands.is_empty()
            && let Some(ql) = ql.as_deref()
        {
            let scan_len = base.map_or(self.cands.len(), |p| p.1.len());
            if scan_len <= SYNC_POOL_MAX {
                self.pending = None;
                let cur_key = (self.gen_key.map_or(0, |k| k.0), self.cands.len());
                if self.ranked_for == Some(cur_key)
                    && self.same_note(None, None)
                    && self.ranked_query == query
                {
                    return;
                }
                let next_pool = Arc::new(narrow(
                    &self.cands,
                    base.map(std::convert::AsRef::as_ref),
                    ql,
                ));
                let next_items = rank_items(
                    next_pool.1.iter().map(|&i| &self.cands.cands[i as usize]),
                    query,
                );
                let picked = picked(self);
                self.apply_items(cur_key, None, query, next_items, picked);
                push_pool(&mut self.pool_stack, next_pool);
                return;
            }
        }
        let stale = self.ranked_for.is_none()
            || !self.same_note(None, folder.as_ref())
            || self.ranked_query != query;
        let already_dispatched = self.pending.as_ref().is_some_and(|p| {
            !p.headings
                && p.key == key
                && p.query == query
                && p.folder == folder
                && (!rebuild || p.rebuild)
        });
        if (rebuild || stale) && !already_dispatched {
            if rebuild {
                self.cands_at = Some(Instant::now());
            }
            if self.worker.is_none() {
                self.worker = spawn_worker();
            }
            if let Some(w) = &self.worker {
                self.next_seq += 1;
                let seq = self.next_seq;
                let req = Request {
                    seq,
                    idx,
                    want_key: key,
                    rebuild,
                    want_tags: self.tags_gen != Some(key.0),
                    prefetch: false,
                    cands: self.cands.clone(),
                    pool: base.cloned().unwrap_or_default(),
                    folder: folder.clone(),
                    query: query.to_string(),
                    headings_from: None,
                };
                w.request(req, Some(waker.clone()));
                self.pending = Some(Pending {
                    seq,
                    key,
                    folder: folder.clone(),
                    query: query.to_string(),
                    rebuild,
                    headings: false,
                });
            }
        }
        self.keep_matching(None, folder.as_ref(), query);
        if folder.is_none()
            && (self.items.is_empty() || self.ranked_query.is_empty())
            && !self.cands.is_empty()
            && !is_empty_query(query)
        {
            let pref = prefix_items(&self.cands, query);
            if !pref.is_empty() {
                self.items = pref;
                self.sel = 0;
                self.chosen = false;
            }
        }
    }

    pub fn update_with(&mut self, ix: &Index, text: &str, cursor: usize, from: &Path) {
        self.update_with_for(ix, text, cursor, from, Trigger::Edit { on_type: true });
    }

    pub fn update_with_for(
        &mut self,
        ix: &Index,
        text: &str,
        cursor: usize,
        from: &Path,
        trigger: Trigger,
    ) {
        self.fences_synced = false;
        if let Some((note, query)) = self.enter(text, cursor, trigger)
            && !self.rank_fixed(note, query, text, from)
        {
            self.md_from = from.to_path_buf();
            self.note_md_roots(ix);
            let (folder, query) = self.split_folder(note, query);
            self.rank(ix, note, folder, &query, from);
        }
    }

    fn enter<'a>(
        &mut self,
        text: &'a str,
        cursor: usize,
        trigger: Trigger,
    ) -> Option<(Option<&'a str>, &'a str)> {
        let cursor = cursor.min(text.len());
        if !text.is_char_boundary(cursor) {
            self.ctx = None;
            return None;
        }
        let (mut ctx, note, query): (Ctx, Option<&str>, &str) = if let Some((start, note, q)) =
            heading_ctx(text, cursor).filter(|_| !self.in_code(text, cursor))
        {
            (
                Ctx {
                    start,
                    end: cursor,
                    tag: false,
                    soft: false,
                    suffix: "",
                    rest_follows: false,
                    md: None,
                },
                Some(note.trim()),
                q,
            )
        } else if let Some(c) =
            wikilink_context(text, cursor).filter(|_| !self.in_code(text, cursor))
        {
            let line = &text[text[..cursor].rfind('\n').map_or(0, |i| i + 1)..];
            let row = line.trim_start().starts_with('|');
            (
                Ctx {
                    start: c.start,
                    end: cursor,
                    tag: false,
                    soft: false,
                    suffix: if row { "\\|" } else { "|" },
                    rest_follows: false,
                    md: None,
                },
                None,
                c.query,
            )
        } else if let Some(c) =
            md_link_context(text, cursor).filter(|_| !self.in_code(text, cursor))
        {
            let (start, note, query) = match c.heading {
                Some((h, q)) => (h, Some(c.path), q),
                None => (c.start, None, c.path),
            };
            let (end, skip) = md_end(text, c.start, cursor, c.angle);
            (
                Ctx {
                    start,
                    end,
                    tag: false,
                    soft: false,
                    suffix: "",
                    rest_follows: skip > 0,
                    md: Some((c.angle, skip)),
                },
                note,
                query,
            )
        } else if let Some(c) = tag_context_with(text, cursor, |text, _, at| self.in_code(text, at))
            .filter(|_| !text[cursor..].starts_with(|c: char| c.is_alphanumeric()))
        {
            (
                Ctx {
                    start: c.start,
                    end: cursor,
                    tag: true,
                    soft: true,
                    suffix: "",
                    rest_follows: false,
                    md: None,
                },
                Some(TAG_KEY),
                c.query,
            )
        } else if let Some(f) = surfaces::find(text, cursor, |text, at| self.in_code(text, at)) {
            (
                Ctx {
                    start: f.start,
                    end: f.end,
                    tag: true,
                    soft: f.soft,
                    suffix: f.suffix,
                    rest_follows: false,
                    md: None,
                },
                Some(f.list),
                f.query,
            )
        } else {
            self.ctx = None;
            self.dismissed = None;
            return None;
        };
        if let Some((end, rest)) = target_end(text, cursor).filter(|_| !ctx.tag && ctx.md.is_none())
        {
            (ctx.end, ctx.rest_follows) = (end, rest);
        }
        match trigger {
            Trigger::Manual => {
                self.dismissed = None;
            }
            Trigger::Edit { on_type } => {
                if self.dismissed == Some(ctx.start) {
                    self.ctx = None;
                    return None;
                }
                self.dismissed = None;
                if self.ctx.is_none() && !on_type {
                    return None;
                }
            }
            Trigger::Move => {
                if self.dismissed == Some(ctx.start) {
                    self.ctx = None;
                    return None;
                }
                self.dismissed = None;
                let same = self
                    .ctx
                    .is_some_and(|prev| prev.start == ctx.start && prev.tag == ctx.tag);
                if !same {
                    self.ctx = None;
                    return None;
                }
            }
        }
        self.ctx = Some(ctx);
        Some((note, query))
    }

    fn rank_fixed(&mut self, list: Option<&str>, query: &str, text: &str, from: &Path) -> bool {
        let Some(list) = list else {
            return false;
        };
        let tag = self.ctx.is_some_and(|c| c.tag);
        let (name, above) = match list.split_once('#') {
            Some(parts) if !tag && list != ALL_HEADINGS => parts,
            _ => (list, ""),
        };
        if !(name == surfaces::HERE || tag && name.starts_with('#') && name != TAG_KEY) {
            return false;
        }
        self.pending = None;
        let at = self.ctx.map_or(0, |c| c.start);
        let md = self.ctx.is_some_and(|c| c.md.is_some());
        let here = matches!(name, surfaces::HERE | surfaces::FOOTNOTE)
            .then(|| (from.to_path_buf(), at, text.len()));
        if self.ranked_note.as_deref() != Some(list)
            || self.ranked_query != query
            || self.ranked_here != here
        {
            self.ranked_here = here;
            self.items = surfaces::in_note(name, above, text, query, md, LIMIT)
                .unwrap_or_else(|| surfaces::items(name, query, at, LIMIT));
            if self.no_mermaid && name == surfaces::SNIPPET {
                self.items.retain(|i| i.label != "/mermaid");
            }
            self.inner_hits = name == surfaces::EMOJI
                && (self.items.first()).is_some_and(|i| {
                    let name = i.insert.trim_start_matches(':');
                    !name.starts_with(&query.to_ascii_lowercase())
                });
            self.ranked_note = Some(list.to_string());
            self.ranked_query = query.to_string();
            self.ranked_for = None;
            self.ranked_folder = None;
            self.sel = 0;
            self.chosen = false;
        }
        if let Some(c) = &mut self.ctx {
            c.soft |= self.inner_hits;
        }
        true
    }

    fn rank(
        &mut self,
        ix: &Index,
        note: Option<&str>,
        folder: Option<Folder>,
        query: &str,
        from: &Path,
    ) {
        let tag = note == Some(TAG_KEY);
        if note.is_none() {
            self.refresh_cands(ix);
        }
        if tag && self.tags_gen != Some(ix.generation()) {
            self.tags = ix.all_tags();
            self.tags_gen = Some(ix.generation());
            self.ranked_for = None;
        }
        let key = (ix.generation(), self.cands.len());
        let same = self.ranked_query == query && self.same_note(note, folder.as_ref());
        if self.ranked_for == Some(key) && same {
            return;
        }
        let picked = same
            .then(|| self.items.get(self.sel).filter(|_| self.chosen))
            .flatten()
            .map(|i| i.insert.clone());
        self.ranked_for = Some(key);
        self.ranked_query.clear();
        self.ranked_query.push_str(query);
        self.ranked_note = note.map(str::to_string);
        self.ranked_md = self.ctx.is_some_and(|c| c.md.is_some());
        self.sel = 0;
        self.chosen = false;
        self.items.clear();
        match &folder {
            Some(f) => self.items = f.items(&self.cands, query),
            None => self.rank_items(ix, note, tag, query, from),
        }
        self.ranked_folder = folder;
        self.drop_md_aliases();
        if let Some(i) = picked.and_then(|p| self.items.iter().position(|i| i.insert == p)) {
            self.sel = i;
            self.chosen = true;
        }
    }

    fn rank_items(&mut self, ix: &Index, note: Option<&str>, tag: bool, query: &str, from: &Path) {
        match note {
            Some(_) if tag => {
                let all = self.tags.iter().filter(|(t, _)| !same_folded(t, query));
                for ((t, n), _) in fuzzy_rank_scores(query, all.map(|e| (e, e.0.as_str())), LIMIT) {
                    self.items.push(Item {
                        label: format!("#{t}"),
                        dim: format!("{n} {}", if *n == 1 { "note" } else { "notes" }),
                        insert: t.clone(),
                        rel: None,
                        dir: false,
                        twin: false,
                        alias: false,
                    });
                }
            }
            None => {
                self.items = if is_empty_query(query) {
                    self.top_items.clone()
                } else {
                    rank_items(self.cands.cands.iter(), query)
                };
            }
            Some(ALL_HEADINGS) => self.items = all_headings(ix, query, from),
            Some(n) => {
                let (n, above) = n.split_once('#').unwrap_or((n, ""));
                let md = self.ctx.is_some_and(|c| c.md.is_some());
                let target = if n.is_empty() {
                    None
                } else if md {
                    ix.resolve_file(&iron_sheets_md::embed::percent_decode(n), Some(from))
                        .and_then(|p| ix.by_path(&p))
                } else {
                    ix.resolve(n, Some(from))
                };
                let id = if md && !n.is_empty() {
                    target
                } else {
                    target.or_else(|| ix.by_path(from))
                };
                if let Some(meta) = id.and_then(|i| ix.get(i)) {
                    self.items = surfaces::headings(&meta.headings, above, query, md, LIMIT);
                }
            }
        }
    }

    fn note_md_roots(&mut self, ix: &Index) {
        if self.md_roots.as_slice() != ix.roots() {
            self.md_roots = ix.roots().to_vec();
        }
    }

    fn md_target(&self, root: u16, rel: &str, angle: bool) -> String {
        let path = self
            .md_roots
            .get(root as usize)
            .and_then(|r| iron_sheets_core::relink::rel_path(self.md_from.parent()?, &r.join(rel)))
            .unwrap_or_else(|| rel.replace('\\', "/"));
        md_dest(&path, angle)
    }

    pub fn dim<'a>(&self, item: &'a Item) -> Cow<'a, str> {
        let root = item.rel.as_ref().filter(|_| item.twin);
        match root.and_then(|(r, _)| self.md_roots.get(*r as usize)?.file_name()) {
            Some(r) => Cow::Owned(format!("{}/{}", r.to_string_lossy(), item.dim)),
            None => Cow::Borrowed(&item.dim),
        }
    }

    fn wiki_insert(&self, item: &Item) -> String {
        let around = || {
            let (root, rel) = item.rel.as_ref()?;
            let path = self.md_roots.get(*root as usize)?.join(rel.as_ref());
            let ix = self.index.as_ref()?.read();
            way_around(&ix, &item.insert, &path, &self.md_from)
        };
        around().unwrap_or_else(|| item.insert.clone())
    }

    pub fn accept(&mut self, i: usize) -> Option<EditOp> {
        let ctx = self.ctx?;
        let item = self.items.get(i)?;
        if item.dir {
            let mut insert = match (&ctx.md, &item.rel) {
                (Some((angle, _)), Some((root, rel))) => {
                    match self.md_target(*root, rel, *angle).as_str() {
                        "" | "." => "./".to_string(),
                        p => format!("{p}/"),
                    }
                }
                _ => item.insert.clone(),
            };
            let at = ctx.start + insert.len();
            if ctx.md.is_none() && !ctx.rest_follows {
                insert.push_str("]]");
            }
            self.dismissed = None;
            return Some(EditOp {
                range: ctx.start..ctx.end,
                insert,
                select: at..at,
            });
        }
        if let Some((angle, skip)) = ctx.md {
            let mut insert = match &item.rel {
                Some((root, rel)) => self.md_target(*root, rel, angle),
                None => item.insert.clone(),
            };
            let (end, skip) = if angle && skip == 1 {
                (ctx.end + 1, 0)
            } else {
                (ctx.end, skip)
            };
            if skip == 0 {
                insert.push_str(if angle { ">)" } else { ")" });
            }
            let at = ctx.start + insert.len() + skip;
            self.ctx = None;
            self.dismissed = None;
            return Some(EditOp {
                range: ctx.start..end,
                insert,
                select: at..at,
            });
        }
        if ctx.tag {
            let (mut insert, stops) = match self.ranked_note.as_deref() {
                Some(surfaces::SNIPPET) => super::math_complete::expand(&item.insert),
                _ => (item.insert.clone(), Vec::new()),
            };
            insert.push_str(ctx.suffix);
            let at = ctx.start + stops.first().map_or(insert.len(), |s| *s);
            self.ctx = None;
            return Some(EditOp {
                range: ctx.start..ctx.end,
                insert,
                select: at..at,
            });
        }
        let mut insert = self.wiki_insert(item);
        if !ctx.rest_follows {
            if item.alias {
                insert.push_str(ctx.suffix);
                insert.push_str(&item.label);
            }
            insert.push_str("]]");
        }
        let at = ctx.start + insert.len();
        self.ctx = None;
        self.dismissed = None;
        Some(EditOp {
            range: ctx.start..ctx.end,
            insert,
            select: at..at,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{state_with, state_with_many};

    #[test]
    #[ignore = "perf measurement"]
    fn tag_trigger_cost_in_big_notes() {
        let (_d, mut state) = state_with(&[("hub.md", "# Hub\n\n#table\n")]);
        let from = state.vault_path("hub.md");
        for mb in [1usize, 5] {
            let mut text = String::new();
            while text.len() < mb << 20 {
                text.push_str(
                    "A paragraph with some words in it and a little more text to fill the line.\n\n",
                );
            }
            text.push_str("see #ta");
            std::fs::write(&from, &text).expect("write");
            if state.docs.get(&from).is_some() {
                let _ = state.docs.reload(&from);
            } else {
                let _ = state.docs.open(&from);
            }
            let text = state.docs.get(&from).expect("doc").text.as_str();
            let mut m = WikiModel::default();
            for _ in 0..20 {
                m.update(&state, text, text.len(), &from);
            }
            assert!(
                m.items.iter().any(|i| i.label == "#table"),
                "the tag popup is open"
            );
            let t = std::time::Instant::now();
            for _ in 0..100 {
                m.update(&state, text, text.len(), &from);
            }
            println!(
                "PERF tag trigger, wiki model update in a {mb} MB note: {:.3} ms per call",
                t.elapsed().as_secs_f64() * 1e3 / 100.0
            );
        }
    }

    #[test]
    #[ignore = "perf measurement"]
    fn fixed_list_cost_in_a_5mb_note() {
        let (_d, mut state) = state_with(&[("hub.md", "x\n")]);
        let from = state.vault_path("hub.md");
        let note = "A paragraph with some words in it.\n\n".repeat((5 << 20) / 36);
        for typed in ["so :smil", "> [!war", "/tab", "[[#tes", "so plain"] {
            let text = format!("---\ntags: [a]\n---\n# test\n\n[^long]: x\n\n{note}{typed}");
            std::fs::write(&from, &text).expect("write");
            let _ = state.docs.open(&from);
            let _ = state.docs.reload(&from);
            let text = state.docs.get(&from).expect("doc").text.as_str();
            let mut m = WikiModel::default();
            m.update(&state, text, text.len(), &from);
            let t = std::time::Instant::now();
            for i in 0..100 {
                m.update(&state, text, text.len() - i % 2, &from);
            }
            let us = t.elapsed().as_secs_f64() * 1e4;
            assert_eq!(m.items().is_empty(), typed == "so plain");
            println!("PERF completion after {typed:?} in a 5 MB note: {us:.0} us per key");
        }
        let text = format!("{note}so[^lon]\n\n[^long]: x\n");
        let t = std::time::Instant::now();
        for _ in 0..20 {
            assert_eq!(iron_sheets_md::model::footnote_defs(&text).len(), 1);
        }
        let us = t.elapsed().as_secs_f64() * 5e4;
        println!("PERF footnotes of a 5 MB note: {us:.0} us");
    }

    #[test]
    #[ignore = "perf measurement"]
    fn wiki_cands_sort_time_at_50k_notes() {
        let (_d, state) = state_with_many(50_000);
        let idx = state.indexer.index();
        let ix = idx.read();
        let mut m = WikiModel::default();
        let t = std::time::Instant::now();
        m.refresh_cands(&ix);
        let new_ms = t.elapsed().as_secs_f64() * 1000.0;
        let mut v: Vec<(String, String)> = m
            .cands
            .cands
            .iter()
            .map(|c| (c.label.clone(), c.insert_target()))
            .collect();
        v.sort_by_key(|(a, _)| {
            use std::hash::BuildHasher;
            rustc_hash::FxBuildHasher.hash_one(a)
        });
        let mut w = v.clone();
        let t = std::time::Instant::now();
        v.sort_by(|a, b| {
            a.0.to_lowercase()
                .cmp(&b.0.to_lowercase())
                .then_with(|| a.1.cmp(&b.1))
        });
        let old_ms = t.elapsed().as_secs_f64() * 1000.0;
        let t = std::time::Instant::now();
        w.sort_by_cached_key(|c| (c.0.to_lowercase(), c.1.clone()));
        let key_ms = t.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(v, w);
        println!(
            "PERF wiki refresh_cands 50k total {new_ms:.1} ms; shuffled sort alone: old comparator {old_ms:.1} ms, cached key {key_ms:.1} ms"
        );
    }

    #[test]
    #[ignore = "perf measurement"]
    fn wiki_rank_time_at_5k_candidates() {
        let (_d, state) = state_with_many(5000);
        let idx = state.indexer.index();
        let ix = idx.read();
        let from = state.vault_path("x.md");
        let mut m = WikiModel::default();
        let t = Instant::now();
        m.update_with(&ix, "[[", 2, &from);
        let first = t.elapsed();
        let qs = [
            "[[N",
            "[[No",
            "[[Not",
            "[[Note 1",
            "[[Note 12",
            "[[Pasted i",
        ];
        let t = Instant::now();
        for _ in 0..20 {
            for q in qs {
                m.update_with(&ix, q, q.len(), &from);
            }
        }
        let per = t.elapsed() / (20 * qs.len() as u32);
        let t = Instant::now();
        for _ in 0..1000 {
            m.update_with(&ix, "[[Note 1", 8, &from);
        }
        let idle = t.elapsed() / 1000;
        println!(
            "PERF wiki 5k: first open (cands+rank) {first:?}, rank per query {per:?}, unchanged query {idle:?}"
        );
    }

    fn add_files(state: &AppState, rels: impl Iterator<Item = String>) {
        let root = state.workspace.roots[0].clone();
        let idx = state.indexer.index();
        let mut ix = idx.write();
        for rel in rels {
            ix.insert_plain_file(root.join(&rel), 0, rel);
        }
    }

    #[test]
    #[ignore = "perf measurement"]
    fn wiki_frame_time_at_1m_files() {
        let (_d, state) = state_with_many(5000);
        add_files(
            &state,
            (0..1_000_000u64)
                .map(|i| {
                    format!(
                        "target/debug/deps/d{:03}/libcrate_{i}-{:016x}.rlib",
                        i % 1000,
                        i.wrapping_mul(0x9e37_79b9_7f4a_7c15)
                    )
                })
                .chain(["assets/Pasted image 1.png".to_string()]),
        );
        let from = state.vault_path("x.md");
        let t = Instant::now();
        let raw = snapshot(&state.indexer.index().read());
        let locked = t.elapsed();
        let t = Instant::now();
        drop(build_cands(raw));
        println!(
            "PERF wiki 1M build: under the index lock {locked:?}, after it {:?}",
            t.elapsed()
        );
        let mut want = WikiModel::default();
        let mut m = WikiModel::default();
        let mut run = |m: &mut WikiModel, text: &str| {
            {
                let idx = state.indexer.index();
                let ix = idx.read();
                want.update_with(&ix, text, text.len(), &from);
            }
            let t = Instant::now();
            let mut worst = Duration::ZERO;
            let mut frames = 0;
            loop {
                let f = Instant::now();
                m.update(&state, text, text.len(), &from);
                worst = worst.max(f.elapsed());
                frames += 1;
                if (m.pending.is_none() && m.items() == want.items())
                    || t.elapsed() > Duration::from_secs(60)
                {
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(m.items(), want.items(), "{text}");
            println!(
                "PERF wiki 1M {text:?}: worst frame {worst:?}, ready after {:?} ({frames} frames)",
                t.elapsed()
            );
        };
        run(&mut m, "[[");
        for q in ["[[P", "[[Pa", "[[Pas", "[[Past", "[[Paste", "[[Pasted"] {
            run(&mut m, q);
        }
        add_files(
            &state,
            std::iter::once("assets/Pasted image 2.png".to_string()),
        );
        run(&mut m, "[[Pasted");
        assert!(labels(&m).contains(&"Pasted image 2.png"));
    }

    const VAULT: &[(&str, &str)] = &[
        ("Welcome.md", "# Welcome\n"),
        (
            "Reading.md",
            "# Reading\n\n## Books\n\n## Papers\n\n## Podcasts\n",
        ),
        ("Projects/Plan.md", "# Plan\n"),
        ("Archive/Plan.md", "# Old\n"),
        ("Projects/Tasks.md", "# Tasks\n"),
    ];

    fn update<U>(m: &mut WikiModel, state: &AppState<U>, text: &str, cursor: usize) {
        let from = state.vault_path("Welcome.md");
        m.update(state, text, cursor, &from);
    }

    fn labels(m: &WikiModel) -> Vec<&str> {
        m.items().iter().map(|i| i.label.as_str()).collect()
    }

    #[test]
    fn note_candidates_are_ranked_and_disambiguated() {
        let (_d, state) = state_with(VAULT);
        let mut m = WikiModel::default();
        let text = "see [[ta";
        update(&mut m, &state, text, text.len());
        assert!(m.active());
        assert_eq!(labels(&m)[0], "Tasks");
        assert_eq!(m.items()[0].dim, "Projects");
        assert_eq!(m.items()[0].insert, "Tasks");
        let text = "[[";
        update(&mut m, &state, text, 2);
        assert_eq!(labels(&m), ["Plan", "Plan", "Reading", "Tasks", "Welcome"]);
        let plans: Vec<&str> = m
            .items()
            .iter()
            .filter(|i| i.label == "Plan")
            .map(|i| i.insert.as_str())
            .collect();
        assert_eq!(plans, ["Archive/Plan", "Projects/Plan"]);
        assert_eq!(m.selected(), 0);
    }

    #[test]
    fn dropped_files_get_the_shortest_unambiguous_link() {
        let extra = [
            ("img/pic.png", ""),
            ("a/doc.pdf", ""),
            ("b/doc.pdf", ""),
            ("a/Mix.md", ""),
            ("b/mix.md", ""),
            ("C# basics.md", ""),
        ];
        let files: Vec<(&str, &str)> = VAULT.iter().copied().chain(extra).collect();
        let (_d, state) = state_with(&files);
        let idx = state.indexer.index();
        let ix = idx.read();
        let from = state.vault_path("Reading.md");
        let link = |rel: &str| dropped_link(&ix, &state.vault_path(rel), &from).unwrap_or_default();
        assert_eq!(link("Reading.md"), "[[Reading]]");
        assert_eq!(link("Projects/Plan.md"), "[[Projects/Plan]]");
        assert_eq!(link("img/pic.png"), "![[pic.png]]");
        assert_eq!(link("a/doc.pdf"), "[[a/doc.pdf]]");
        assert_eq!(link("nowhere/x.txt"), "[[x.txt]]");
        assert_eq!(link("a/Mix.md"), "[[a/Mix]]");
        assert_eq!(
            dropped_link(&ix, &state.vault_path("C# basics.md"), &from),
            None
        );
    }

    #[test]
    fn a_busy_index_never_leaves_items_of_another_query() {
        let (_d, state) = state_with(VAULT);
        let mut m = WikiModel::default();
        update(&mut m, &state, "[[ta", 4);
        assert_eq!(labels(&m)[0], "Tasks");
        let idx = state.indexer.index();
        let guard = idx.write();
        update(&mut m, &state, "[[ta", 4);
        assert_eq!(labels(&m)[0], "Tasks");
        let text = "[[Tasks]] and [[re";
        update(&mut m, &state, text, text.len());
        assert!(!m.active() && m.accept(0).is_none());
        drop(guard);
        update(&mut m, &state, text, text.len());
        assert_eq!(labels(&m), ["Reading"]);
    }

    #[test]
    fn heading_candidates() {
        let (_d, state) = state_with(VAULT);
        let mut m = WikiModel::default();
        let text = "[[Reading#Po";
        update(&mut m, &state, text, text.len());
        assert_eq!(labels(&m), ["Podcasts"]);
        assert_eq!(m.items()[0].dim, "H2");
        let text = "[[#We\n# Welcome";
        update(&mut m, &state, text, 5);
        assert_eq!(labels(&m), ["Welcome"]);
        let text = "[[Reading|al";
        update(&mut m, &state, text, text.len());
        assert!(!m.active());
    }

    #[test]
    fn tag_candidates_are_ranked_and_accepted() {
        let (_d, state) = state_with(&[
            ("a.md", "#project #pro/x\n"),
            ("b.md", "#project #prose\n"),
            ("c.md", "#plan\n"),
        ]);
        let mut m = WikiModel::default();
        let text = "see #pr";
        update(&mut m, &state, text, text.len());
        assert!(m.active());
        assert_eq!(labels(&m)[0], "#project", "prefix match, most used first");
        assert_eq!(m.items()[0].dim, "2 notes");
        assert!(labels(&m).contains(&"#pro/x") && !labels(&m).contains(&"#plan"));
        assert!(
            !m.takes_accept_keys(),
            "Enter stays a newline until an arrow key chose"
        );
        m.move_sel(0);
        assert!(m.takes_accept_keys());
        let op = m.accept(0).unwrap();
        assert_eq!((op.range, op.insert.as_str()), (5..7, "project"));
        for t in ["# pr", "#project", "`#pr", "```\n#pr", "x#pr"] {
            update(&mut m, &state, t, t.len());
            assert!(!m.active(), "{t:?}");
        }
        let t = "[[Reading#Po";
        update(&mut m, &state, t, t.len());
        assert!(!m.active() || m.items().iter().all(|i| !i.label.starts_with('#')));
    }

    #[test]
    fn index_update_keeps_the_chosen_tag() {
        let (_d, state) = state_with(&[("a.md", "#meetings\n"), ("b.md", "#meetup\n")]);
        let mut m = WikiModel::default();
        let from = state.vault_path("Welcome.md");
        let text = "#meet";
        update(&mut m, &state, text, text.len());
        assert_eq!(labels(&m).len(), 2);
        m.move_sel(1);
        let chosen = m.items()[m.selected()].insert.clone();
        add_files(&state, std::iter::once("pic.png".to_string()));
        m.update_for(&state, text, text.len(), &from, Trigger::Move);
        assert!(
            m.takes_accept_keys(),
            "arrow choice survives an index update"
        );
        assert_eq!(m.items()[m.selected()].insert, chosen);
    }

    #[test]
    fn selection_wraps_and_resets_with_the_query() {
        let (_d, state) = state_with(VAULT);
        let mut m = WikiModel::default();
        update(&mut m, &state, "[[", 2);
        m.move_sel(-1);
        assert_eq!(m.selected(), 4);
        m.move_sel(1);
        assert_eq!(m.selected(), 0);
        m.move_sel(2);
        assert_eq!(m.selected(), 2);
        update(&mut m, &state, "[[", 2);
        assert_eq!(m.selected(), 2);
        update(&mut m, &state, "[[R", 3);
        assert_eq!(m.selected(), 0, "new query resets the selection");
    }

    #[test]
    fn an_alias_is_offered_and_inserts_the_note_with_it() {
        let (_d, state) = state_with(&[
            ("a/Real.md", "---\naliases: [Nick, Twin, 'bad]one']\n---\n"),
            ("b/Real.md", "x\n"),
            ("Solo.md", "---\naliases: [Other, Solo too]\n---\n"),
            ("Twin.md", "x\n"),
        ]);
        let mut m = WikiModel::default();
        let accepted = |m: &mut WikiModel, text: &str| {
            update(m, &state, text, text.len());
            m.accept(0).expect("edit").apply(text)
        };
        assert_eq!(accepted(&mut m, "[[nick"), "[[a/Real|Nick]]");
        assert_eq!(accepted(&mut m, "[[other"), "[[Solo|Other]]");
        assert_eq!(accepted(&mut m, "| [[other"), "| [[Solo\\|Other]]");
        assert_eq!(accepted(&mut m, "[[twin"), "[[Twin]]", "the name first");
        update(&mut m, &state, "[[solo", 6);
        assert_eq!(labels(&m), ["Solo"], "name and alias match: one row");
        update(&mut m, &state, "[[nick", 6);
        assert_eq!(m.items()[0].dim, "a/Real");
        update(&mut m, &state, "[[bad", 5);
        assert!(!labels(&m).contains(&"bad]one"));
        update(&mut m, &state, "[x](nick", 8);
        assert!(!labels(&m).contains(&"Nick"), "a path has no alias");
        update(&mut m, &state, "[[", 2);
        assert!(!labels(&m).contains(&"Nick"), "{:?}", labels(&m));
    }

    #[test]
    fn accept_builds_the_edit() {
        let (_d, state) = state_with(VAULT);
        let mut m = WikiModel::default();
        let text = "see [[Rea more";
        update(&mut m, &state, text, "see [[Rea".len());
        let op = m.accept(0).expect("edit");
        assert_eq!(op.range, 6..9);
        assert_eq!(op.insert, "Reading]]");
        assert_eq!(op.select, 15..15);
        assert_eq!(op.apply(text), "see [[Reading]] more");
        assert!(!m.active(), "context consumed");
        assert!(m.accept(0).is_none());
        let text = "[[Rea]]";
        update(&mut m, &state, text, 5);
        let op = m.accept(0).expect("edit");
        assert_eq!(op.apply(text), "[[Reading]]");
        let text = "[[Pl";
        update(&mut m, &state, text, 4);
        let op = m.accept(0).expect("edit");
        assert!(op.insert == "Archive/Plan]]", "{}", op.insert);
    }

    const PASTED: &str = "Pasted image 20261202232834.png";

    fn vault_with_files() -> (tempfile::TempDir, AppState) {
        let extra = [
            ("assets/Pasted image 20261202232834.png", ""),
            ("app-tests-native-paths-untested.md", ""),
            ("a/doc.pdf", ""),
            ("b/doc.pdf", ""),
            ("a/Mix.md", ""),
            ("b/mix.md", ""),
            ("My Note 2.md", "# My Note 2\n\n## Sec 1\n"),
            ("C# x.pdf", ""),
        ];
        state_with(&VAULT.iter().copied().chain(extra).collect::<Vec<_>>())
    }

    #[test]
    fn files_are_offered_with_their_extension() {
        let (_d, state) = vault_with_files();
        let mut m = WikiModel::default();
        for text in ["- ![[Pasted", "- ![[Pasted i", "[[pasted image 2026"] {
            update(&mut m, &state, text, text.len());
            assert!(m.active(), "{text:?}");
            let first = &m.items()[0];
            assert_eq!(
                (
                    first.label.as_str(),
                    first.dim.as_str(),
                    first.insert.as_str()
                ),
                (PASTED, "assets", PASTED),
                "{text:?}"
            );
        }
        let text = "[[C";
        update(&mut m, &state, text, text.len());
        assert!(!labels(&m).contains(&"C# x.pdf"), "not linkable by name");
        let text = "[[My Note 2#Se";
        update(&mut m, &state, text, text.len());
        assert_eq!(labels(&m), ["Sec 1"]);
    }

    #[test]
    fn markdown_link_targets_complete_relative_paths_and_headings() {
        let (_d, state) = vault_with_files();
        let from = state.vault_path("Projects/Tasks.md");
        let mut m = WikiModel::default();
        let run = |m: &mut WikiModel, text: &str| {
            m.update(&state, text, text.len(), &from);
            assert!(m.active(), "{text:?}");
            m.accept(0).expect("edit").apply(text)
        };
        assert_eq!(run(&mut m, "see [it](../Readi"), "see [it](../Reading.md)");
        assert_eq!(run(&mut m, "[it](Tas"), "[it](Tasks.md)");
        assert_eq!(
            run(&mut m, "![p](Pasted"),
            "![p](../assets/Pasted%20image%2020261202232834.png)"
        );
        assert_eq!(
            run(&mut m, "![p](<Pasted im"),
            "![p](<../assets/Pasted image 20261202232834.png>)"
        );
        assert_eq!(
            run(&mut m, "[s](../My%20Note%202.md#se"),
            "[s](../My%20Note%202.md#sec-1)"
        );
        assert_eq!(run(&mut m, "# Tasks\n[t](#ta"), "# Tasks\n[t](#tasks)");
        let text = "[it](Readi) more";
        m.update(&state, text, "[it](Readi".len(), &from);
        let op = m.accept(0).expect("edit");
        assert_eq!(op.apply(text), "[it](../Reading.md) more");
        assert_eq!(op.select, 19..19);
        let text = "`[a](Rea`";
        m.update(&state, text, text.len() - 1, &from);
        assert!(!m.active(), "no popup inside code");
        let text = "[it](Readi more";
        m.update(&state, text, "[it](Rea".len(), &from);
        let op = m.accept(0).expect("edit");
        assert_eq!(op.apply(text), "[it](../Reading.md) more", "whole target");
        m.update(&state, "# Tasks\n[[#Ta", 13, &from);
        assert_eq!(m.items()[0].insert, "Tasks", "wiki heading");
        assert_eq!(
            run(&mut m, "# Tasks\n[t](#Ta"),
            "# Tasks\n[t](#tasks)",
            "md headings are not the cached wiki list"
        );
        let text = "[a](<Rea> more";
        m.update(&state, text, "[a](<Rea".len(), &from);
        let op = m.accept(0).expect("edit");
        assert_eq!(op.apply(text), "[a](<../Reading.md>) more");
        assert_eq!(op.select, 20..20);
        let text = "[t](My No 2.md) more";
        m.update(&state, text, "[t](My No".len(), &from);
        let op = m.accept(0).expect("edit");
        assert_eq!(op.apply(text), "[t](../My%20Note%202.md) more");
        let text = "[t](Missing.md#ta";
        m.update(&state, text, text.len(), &from);
        assert!(labels(&m).is_empty(), "{:?}", labels(&m));
    }

    #[test]
    fn a_typed_folder_lists_only_that_folder_and_a_folder_row_opens_it() {
        let (_d, state) = state_with(&[
            ("Welcome.md", ""),
            ("Projects/Tasks.md", ""),
            ("assets/pic.png", ""),
            ("assets/My shots/a (1).png", ""),
            ("assets/My shots/deep/z.png", ""),
            ("other/pic2.png", ""),
            ("Projects/assets/near.png", ""),
        ]);
        let from = state.vault_path("Projects/Tasks.md");
        let top = state.vault_path("Welcome.md");
        let mut m = WikiModel::default();
        let list = |m: &mut WikiModel, text: &str, from: &Path| {
            m.update(&state, text, text.len(), from);
            m.items()
                .iter()
                .map(|i| i.label.clone())
                .collect::<Vec<_>>()
        };
        for t in [
            "![](./assets/",
            "![](assets/",
            "![[assets/",
            "![[./assets/",
            "![](<assets/",
        ] {
            assert_eq!(list(&mut m, t, &top), ["My shots/", "pic.png"], "{t}");
        }
        assert_eq!(list(&mut m, "![](assets/", &from), ["near.png"]);
        assert_eq!(
            list(&mut m, "![](../assets/", &from),
            ["My shots/", "pic.png"]
        );
        assert_eq!(list(&mut m, "![](../", &from).len(), 4, "the root");
        assert_eq!(list(&mut m, "![](./assets/pi", &top), ["pic.png"]);
        assert_eq!(
            list(&mut m, "![](other/pic", &from),
            ["pic2.png"],
            "by name"
        );
        assert_eq!(list(&mut m, "![[My shots/", &top), ["deep/", "a (1).png"]);
        assert!(list(&mut m, "![](./nope/", &top).is_empty());

        let step = |m: &mut WikiModel, text: &str, at: usize, row: &str| {
            m.update_for(&state, text, at, &from, Trigger::Edit { on_type: false });
            let i = m.items().iter().position(|i| i.label == row);
            let op = m
                .accept(i.unwrap_or_else(|| panic!("{row} in {:?}", labels(m))))
                .expect("op");
            (op.apply(text), op.select.start)
        };
        for (start, folder, inner, file) in [
            (
                "![](ass)",
                "![](../assets/)",
                "![](../assets/My%20shots/)",
                "![](../assets/My%20shots/a%20%281%29.png)",
            ),
            (
                "![](<ass>)",
                "![](<../assets/>)",
                "![](<../assets/My shots/>)",
                "![](<../assets/My shots/a (1).png>)",
            ),
            (
                "![[ass]]",
                "![[assets/]]",
                "![[assets/My shots/]]",
                "![[a (1).png]]",
            ),
        ] {
            let at = start.find("ass").expect("ass") + 3;
            m.update(&state, start, at, &from);
            let i = m
                .items()
                .iter()
                .position(|i| i.insert == "assets/")
                .expect("the folder row");
            let op = m.accept(i).expect("op");
            let (t, at) = (op.apply(start), op.select.start);
            assert_eq!(t, folder);
            assert!(t[..at].ends_with("assets/"));
            let (t, at) = step(&mut m, &t, at, "My shots/");
            assert_eq!(t, inner);
            assert_eq!(step(&mut m, &t, at, "a (1).png").0, file);
        }
    }

    #[test]
    fn a_big_workspace_lists_a_typed_folder_in_the_background() {
        let (_d, state) = state_with(&[("Welcome.md", "")]);
        add_files(
            &state,
            (0..6000)
                .map(|i| format!("bulk/f{i}.txt"))
                .chain(["assets/pic.png".to_string()]),
        );
        let from = state.vault_path("Welcome.md");
        let mut m = WikiModel::default();
        let mut wait = |text: &str| {
            for _ in 0..2000 {
                m.update(&state, text, text.len(), &from);
                if m.pending.is_none() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            labels(&m)
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
        };
        assert_eq!(wait("![](./assets/"), ["pic.png"]);
        assert_eq!(wait("![](./bulk/").len(), LIMIT);
        assert_eq!(wait("![](./bulk/f5999"), ["f5999.txt"]);
        assert_eq!(wait("![](ass")[0], "assets/");
    }

    #[test]
    fn markdown_link_targets_join_the_root_of_the_picked_file() {
        let (_d, state) = crate::test_support::state_with_roots(
            &["a", "b"],
            &[("a/README.md", ""), ("b/README.md", ""), ("b/sub/N.md", "")],
        );
        let from = state.workspace.roots[1].join("sub").join("N.md");
        let mut m = WikiModel::default();
        let text = "[x](READ";
        let mut got = Vec::new();
        for root in [0, 1] {
            m.update(&state, text, text.len(), &from);
            let i = m
                .items()
                .iter()
                .position(|it| it.rel.as_ref().is_some_and(|(r, _)| *r == root))
                .expect("README of that root");
            got.push(m.accept(i).expect("edit").apply(text));
        }
        assert_eq!(got, ["[x](../../a/README.md)", "[x](../README.md)"]);
    }

    #[test]
    fn duplicate_names_insert_a_path_that_resolves_to_the_chosen_file() {
        let (_d, state) = vault_with_files();
        let mut m = WikiModel::default();
        let idx = state.indexer.index();
        let ix = idx.read();
        let from = state.vault_path("Welcome.md");
        for (q, want) in [
            ("[[doc", vec!["a/doc.pdf", "b/doc.pdf"]),
            ("[[mix", vec!["a/Mix", "b/mix"]),
        ] {
            m.update_with(&ix, q, q.len(), &from);
            let inserts: Vec<&str> = m.items().iter().map(|i| i.insert.as_str()).collect();
            assert_eq!(inserts, want, "{q}");
            for it in m.items() {
                let got = ix.resolve_file(&it.insert, Some(&from));
                let dir = state.vault_path(&it.dim);
                let want = [dir.join(&it.label), dir.join(format!("{}.md", it.label))];
                assert!(
                    got.as_ref().is_some_and(|g| want.contains(g)),
                    "{} -> {got:?}",
                    it.insert
                );
            }
        }
    }

    #[test]
    fn a_file_of_the_same_path_in_another_root_gets_a_link_that_finds_it() {
        let (_d, state) = crate::test_support::state_with_roots(
            &["a", "b"],
            &[
                ("a/assets/x.png", "x"),
                ("b/assets/x.png", "x"),
                ("a/sub/Plan.md", "# P\n"),
                ("b/sub/Plan.md", "# P\n"),
                ("a/Here.md", "x\n"),
            ],
        );
        let root = |n: &str| {
            state
                .workspace
                .roots
                .iter()
                .find(|r| r.ends_with(n))
                .cloned()
        };
        let (a, b) = (root("a").expect("a"), root("b").expect("b"));
        let from = a.join("Here.md");
        for (typed, rel) in [("![[x.pn", "assets/x.png"), ("[[Pla", "sub/Plan.md")] {
            let mut m = WikiModel::default();
            m.update(&state, typed, typed.len(), &from);
            let dims: Vec<_> = m.items().iter().map(|i| m.dim(i)).collect();
            assert!(
                dims.len() == 2 && dims[0] != dims[1],
                "told apart: {dims:?}"
            );
            let mut found: Vec<PathBuf> = (0..2)
                .map(|i| {
                    m.update(&state, typed, typed.len(), &from);
                    let op = m.accept(i).expect("item");
                    let target = op.insert.trim_end_matches("]]").to_string();
                    let ix = state.indexer.index();
                    let ix = ix.read();
                    let hit = ix.resolve_file(&target, Some(&from));
                    hit.unwrap_or_else(|| panic!("{target} finds nothing"))
                })
                .collect();
            found.sort();
            assert_eq!(found, [a.join(rel), b.join(rel)]);
        }
        let ix = state.indexer.index();
        let ix = ix.read();
        for p in [a.join("sub/Plan.md"), b.join("sub/Plan.md")] {
            let link = dropped_link(&ix, &p, &from).expect("link");
            let target = link.trim_matches(['[', ']']);
            assert_eq!(ix.resolve_file(target, Some(&from)), Some(p), "{link}");
        }
    }

    #[test]
    fn a_large_index_ranks_in_the_background_like_inline() {
        let (_d, state) = vault_with_files();
        add_files(
            &state,
            (0..SYNC_POOL_MAX + 10).map(|i| format!("build/f{i}.o")),
        );
        let from = state.vault_path("Welcome.md");
        let (mut m, mut want) = (WikiModel::default(), WikiModel::default());
        for q in ["[[", "[[Pas", "[[Pasted i", "[[f12", "[[doc"] {
            m.update(&state, q, q.len(), &from);
            if q == "[[Pasted i" {
                assert!(m.pending.is_none(), "{q}: narrowed pool ranks inline");
                assert_eq!(labels(&m), [PASTED], "narrowed immediately");
            } else {
                assert!(m.pending.is_some(), "{q}: ranked off the UI thread");
            }
            let t = Instant::now();
            while m.pending.is_some() && t.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(1));
                m.update(&state, q, q.len(), &from);
            }
            want.update_with(&state.indexer.index().read(), q, q.len(), &from);
            assert!(!m.items().is_empty(), "{q}");
            assert_eq!(m.items(), want.items(), "{q}");
        }
        m.move_sel(1);
        let q = "[[doc.";
        m.update(&state, q, q.len(), &from);
        assert!(m.pending.is_none(), "narrowed pool ranks inline");
        assert_eq!(m.items()[m.selected()].insert, "b/doc.pdf", "choice kept");
    }

    #[test]
    fn accept_inside_an_existing_link_replaces_the_whole_target() {
        let (_d, state) = vault_with_files();
        let mut m = WikiModel::default();
        for (text, at, want) in [
            (
                "- ![[Pasted image 20261202232834.png]] x",
                "- ![[Pasted".len(),
                "- ![[Pasted image 20261202232834.png]] x",
            ),
            (
                "![[Pas old.png]] x",
                6,
                "![[Pasted image 20261202232834.png]] x",
            ),
            ("[[Rea|alias]]", 5, "[[Reading|alias]]"),
            ("[[Rea old#Books]]", 5, "[[Reading#Books]]"),
            ("[[Reading#Po old]]", 12, "[[Reading#Podcasts]]"),
            (
                "see [[Rea and [[Tasks]]",
                9,
                "see [[Reading]] and [[Tasks]]",
            ),
            ("| [[Rea | col2 |", 7, "| [[Reading]] | col2 |"),
            ("[[Rea about C# x", 5, "[[Reading]] about C# x"),
        ] {
            update(&mut m, &state, text, at);
            let op = m.accept(0).expect("edit");
            let out = op.apply(text);
            assert_eq!(out, want, "{text:?}");
            let caret = op.select.start;
            assert!(
                out[..caret].ends_with("]]") || out[caret..].starts_with(['|', '#']),
                "{text:?}: caret at {caret} in {out:?}"
            );
        }
    }

    #[test]
    fn an_unsaved_note_completes_its_own_headings_blocks_and_footnotes() {
        let (_d, state) = state_with(VAULT);
        let new = std::path::Path::new("nowhere/Untitled-1.md");
        let note = "Text[^lo]\n\n[[#te]]\n[x](#te)\n\n## test2\n\n```\n# test no\n[^lo-no]: x\n```\nLine ^te-id\n\n[^longnote]: First\n[^other]: Second\n";
        let go = |text: &str, before: &str| {
            let mut m = WikiModel::default();
            let cursor = text.find(before).expect("place") + before.len();
            m.update(&state, text, cursor, new);
            let shown: Vec<String> = labels(&m).into_iter().map(String::from).collect();
            let done = m.accept(0).map(|op| {
                let mut t = text.to_string();
                t.replace_range(op.range, &op.insert);
                assert!(t.is_char_boundary(op.select.end));
                t.lines()
                    .find(|l| l.contains('['))
                    .map(str::to_string)
                    .unwrap_or_default()
            });
            (shown, done.unwrap_or_default())
        };
        assert_eq!(
            go(note, "[^lo"),
            (vec!["longnote".into()], "Text[^longnote]".into())
        );
        assert_eq!(go(note, "[[#te").0, ["test2"]);
        assert_eq!(go(note, "](#te").0, ["test2"]);
        let open = "[[#te\n\n## test2\n";
        assert_eq!(go(open, "[[#te").1, "[[#test2]]");
        assert_eq!(go("a[^\n\n[^b]: x\n", "a[^").1, "a[^b]");
        assert_eq!(go("[[#^\n\nLine ^te-id\n", "[[#^").1, "[[#^te-id]]");
        assert!(go("`a[^`\n\n[^b]: x\n", "a[^").0.is_empty(), "in code");
        assert!(go("[^b]: x\n", "[^b").0.is_empty(), "the definition itself");
    }

    #[test]
    fn headings_follow_the_text_while_the_popup_is_open() {
        let (_d, state) = state_with(VAULT);
        let mut m = WikiModel::default();
        for (text, want) in [
            ("[[#\n\n# One\n", vec!["One"]),
            ("[[#\n\n# One\n# Two\n", vec!["One", "Two"]),
        ] {
            m.update(&state, text, 3, std::path::Path::new("nowhere/New.md"));
            assert_eq!(labels(&m), want);
        }
    }

    const NESTED: &[(&str, &str)] = &[
        ("Welcome.md", "# Welcome\n"),
        (
            "N.md",
            "# A\n## Tasks\n### Done\n# B\n## Tasks\n### Open\n# C\n",
        ),
    ];

    fn inserts(m: &WikiModel) -> Vec<&str> {
        m.items().iter().map(|i| i.insert.as_str()).collect()
    }

    #[test]
    fn a_second_hash_offers_only_the_subheadings_below() {
        let (_d, state) = state_with(NESTED);
        let mut m = WikiModel::default();
        for (text, want) in [
            ("[[N#A#", vec!["Tasks", "Done"]),
            ("[[N#B#", vec!["Tasks", "Open"]),
            ("[[N#B#Tasks#", vec!["Open"]),
            ("[[N#B#op", vec!["Open"]),
            ("[[N#C#", vec![]),
            ("[[N#Nope#", vec![]),
        ] {
            update(&mut m, &state, text, text.len());
            assert_eq!(labels(&m), want, "{text}");
        }
        let text = "[[N#B#ta";
        update(&mut m, &state, text, text.len());
        let op = m.accept(0).expect("accept");
        assert_eq!((op.range, op.insert.as_str()), (6..8, "Tasks]]"));
    }

    #[test]
    fn a_repeated_heading_is_inserted_with_its_parent() {
        let (_d, state) = state_with(NESTED);
        let mut m = WikiModel::default();
        update(&mut m, &state, "[[N#tasks", 9);
        assert_eq!(inserts(&m), ["Tasks", "B#Tasks"]);
    }

    #[test]
    fn subheadings_of_this_note_follow_the_text() {
        let (_d, state) = state_with(NESTED);
        let mut m = WikiModel::default();
        let text = "[[#B#\n\n# A\n## One\n# B\n## Two\n";
        m.update(&state, text, 5, std::path::Path::new("nowhere/New.md"));
        assert_eq!(labels(&m), ["Two"]);
    }

    #[test]
    fn two_hashes_search_the_headings_of_all_notes() {
        let (_d, state) = state_with(VAULT);
        let mut m = WikiModel::default();
        let text = "see [[## pod";
        update(&mut m, &state, text, text.len());
        assert_eq!(labels(&m), ["Podcasts"]);
        assert_eq!(m.items()[0].dim, "Reading");
        let op = m.accept(0).expect("accept");
        assert_eq!(
            (op.range, op.insert.as_str()),
            (6..12, "Reading#Podcasts]]")
        );
        update(&mut m, &state, "[[##old", 7);
        assert_eq!(inserts(&m), ["Archive/Plan#Old"]);
        update(&mut m, &state, "[[##", 4);
        assert_eq!(m.items().len(), 8);
        let (_d, state) = state_with(NESTED);
        update(&mut m, &state, "[[##tasks", 9);
        let dims: Vec<&str> = m.items().iter().map(|i| i.dim.as_str()).collect();
        assert_eq!(dims, ["N", "N#B"]);
        assert_eq!(inserts(&m), ["N#Tasks", "N#B#Tasks"]);
    }

    #[test]
    fn heading_search_in_a_big_workspace_runs_off_the_ui_thread() {
        let (_d, state) = state_with_many(SYNC_MAX + 1);
        let mut m = WikiModel::default();
        let text = "[[##N7";
        update(&mut m, &state, text, text.len());
        assert!(
            m.listing() && m.listing_headings(),
            "answered by the worker"
        );
        let t = Instant::now();
        while m.listing() && t.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(2));
            update(&mut m, &state, text, text.len());
        }
        assert!(!m.items().is_empty());
        assert!(m.items()[0].insert.contains('#'));
        update(&mut m, &state, "[[note", 6);
        let t = Instant::now();
        while m.items().iter().any(|i| i.insert.contains('#')) || m.items().is_empty() {
            assert!(t.elapsed() < Duration::from_secs(30), "files again");
            std::thread::sleep(Duration::from_millis(2));
            update(&mut m, &state, "[[note", 6);
        }
    }

    #[test]
    #[ignore = "timing probe: cargo test -p iron-sheets-app-core --profile perf --features pdf-view --lib heading_search_time -- --ignored --nocapture"]
    fn heading_search_time_at_50k_notes() {
        let (_d, state) = state_with(&[]);
        for i in 0..50_000 {
            let dir = state.vault_path(&format!("f{:03}", i % 500));
            std::fs::create_dir_all(&dir).expect("mkdir");
            let text = format!("# N{i}\n## Tasks\n# More {i}\n## Chores\n");
            std::fs::write(dir.join(format!("Note {i:05}.md")), text).expect("write note");
        }
        state.indexer.rescan();
        std::thread::sleep(Duration::from_millis(200));
        assert!(state.indexer.wait_idle(Duration::from_secs(600)), "indexed");
        assert!(state.indexer.index().read().file_count() >= 50_000);
        let mut m = WikiModel::default();
        for text in ["[[##N4999", "[[##N49999", "[[##zzz", "[[##"] {
            let t = Instant::now();
            update(&mut m, &state, text, text.len());
            let first = t.elapsed();
            let mut worst = first;
            while m.listing_headings() && t.elapsed() < Duration::from_secs(30) {
                std::thread::sleep(Duration::from_millis(1));
                let f = Instant::now();
                update(&mut m, &state, text, text.len());
                worst = worst.max(f.elapsed());
            }
            println!(
                "PERF wiki headings 50k {text:?}: ready {:?}, key update {first:?}, worst UI call {worst:?}, {} items",
                t.elapsed(),
                m.items().len()
            );
        }
    }

    #[test]
    fn dismiss_hides_until_the_cursor_leaves_the_link() {
        let (_d, state) = state_with(VAULT);
        let mut m = WikiModel::default();
        update(&mut m, &state, "[[Re", 4);
        assert!(m.active());
        m.dismiss();
        assert!(!m.active());
        update(&mut m, &state, "[[Rea", 5);
        assert!(!m.active(), "still the same link");
        update(&mut m, &state, "plain text", 5);
        update(&mut m, &state, "[[Rea", 5);
        assert!(m.active(), "dismissal ended when the cursor left");
    }

    #[test]
    fn invalid_cursor_and_heading_ctx_parsing() {
        let (_d, state) = state_with(VAULT);
        let mut m = WikiModel::default();
        update(&mut m, &state, "[[\u{e9}", 3);
        assert!(!m.active(), "cursor inside a char");
        assert_eq!(heading_ctx("a [[Note#he", 11), Some((9, "Note", "he")));
        assert_eq!(heading_ctx("a [[Note#he#x", 13), Some((12, "Note#he", "x")));
        assert_eq!(heading_ctx("a [[##he", 8), Some((4, "##", "he")));
        assert_eq!(heading_ctx("[[##C# x", 8), Some((2, "##", "C# x")));
        assert_eq!(heading_ctx("[[Note]]#x", 10), None);
        assert_eq!(heading_ctx("no link", 7), None);
    }

    #[test]
    fn empty_query_fast_path_and_prefolded_narrow() {
        let raw = vec![
            ("Alpha.md".into(), Some("Alpha".into()), 0),
            ("beta.md".into(), Some("beta".into()), 0),
            ("assets/Café.png".into(), None, 0),
            ("Gamma.md".into(), Some("Gamma".into()), 0),
        ];
        let cands = build_cands(raw);
        assert_eq!(cands.cands[1].insert_target(), "assets/");
        assert_eq!(cands.cands[3].label_folded, "cafe.png");
        let empty = top_items(&cands);
        assert_eq!(
            empty.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(),
            ["Alpha", "beta", "Café.png", "Gamma"]
        );
        let p1 = narrow(&cands, None, &fold_query("cá"));
        assert_eq!(p1.1, vec![3], "accents are ignored");
        let p2 = narrow(&cands, None, &fold_query("ca"));
        assert_eq!(p2.1, vec![3]);
        let p3 = narrow(&cands, Some(&p2), &fold_query("café"));
        assert_eq!(p3.1, vec![3]);
        let p4 = narrow(&cands, None, &fold_query("ga"));
        assert_eq!(p4.1, vec![4]);
    }

    #[test]
    fn note_colliding_with_plain_file_inserts_with_extension() {
        let (_d, state) = state_with(&[("LICENSE.md", "# License\n"), ("LICENSE", "MIT")]);
        let idx = state.indexer.index();
        let ix = idx.read();
        let from = state.vault_path("LICENSE.md");
        let mut m = WikiModel::default();
        m.update_with(&ix, "[[lic", 5, &from);
        let inserts: Vec<&str> = m.items().iter().map(|i| i.insert.as_str()).collect();
        assert!(
            inserts.contains(&"LICENSE.md") && inserts.contains(&"LICENSE"),
            "{inserts:?}"
        );
        assert_eq!(
            ix.resolve_file("LICENSE.md", Some(&from)),
            Some(state.vault_path("LICENSE.md"))
        );
        assert_eq!(
            ix.resolve_file("LICENSE", Some(&from)),
            Some(state.vault_path("LICENSE"))
        );
    }

    #[test]
    fn links_and_tags_inside_code_get_no_popup() {
        let (_d, mut state) = state_with(VAULT);
        let from = state.vault_path("Reading.md");
        let original = std::fs::read_to_string(&from).expect("read");
        let mut show = |text: &str, at: usize| {
            std::fs::write(&from, text).expect("write");
            if state.docs.get(&from).is_some() {
                let _ = state.docs.reload(&from);
            } else {
                let _ = state.docs.open(&from);
            }
            let doc_text = state.docs.get(&from).expect("doc").text.as_str();
            let mut tracked = WikiModel::default();
            tracked.update(&state, doc_text, at, &from);
            let mut scanned = WikiModel::default();
            let ix = state.indexer.index();
            let g = ix.read();
            scanned.update_with(&g, doc_text, at, &from);
            drop(g);
            std::fs::write(&from, &original).expect("restore");
            let _ = state.docs.reload(&from);
            (tracked.ctx.is_some(), scanned.ctx.is_some())
        };
        for (text, at) in [
            ("```rust\nlet a = [[Rea", 20),
            ("$$\n[[Rea", 8),
            ("`[[Rea` x", 5),
            ("```\n#tag", 9),
            ("inline $x + [[Rea$", 17),
            ("a `code #tag` span", 14),
        ] {
            assert_eq!(show(text, at), (false, false), "{text:?}");
        }
        assert_eq!(show("see [[Rea and #tag", 8), (true, true));
        assert_eq!(show("see [[Rea and #tag", 17), (true, true));
        assert_eq!(show("# Reading\n\n[[#Bo", 16), (true, true));
    }

    #[test]
    fn fence_tracker_resets_when_switching_documents() {
        let (_d, mut state) = state_with(&[
            ("Fenced.md", "```rust\nlet x = [[Pl"),
            ("Plain.md", "see [[Pl\nand #to"),
            ("Topic.md", "#topic\n"),
        ]);
        let fenced = state.vault_path("Fenced.md");
        let plain = state.vault_path("Plain.md");
        let _ = state.docs.open(&fenced);
        let _ = state.docs.open(&plain);
        let fenced_text = state.docs.get(&fenced).expect("fenced").text.as_str();
        let plain_text = state.docs.get(&plain).expect("plain").text.as_str();

        let mut m = WikiModel::default();
        m.update(&state, fenced_text, fenced_text.len(), &fenced);
        assert!(m.ctx.is_none());
        assert!(!m.active());

        m.update(&state, plain_text, 8, &plain);
        assert!(m.ctx.is_some());
        assert!(m.active());

        m.update(&state, plain_text, plain_text.len(), &plain);
        assert!(m.ctx.is_some());
        assert!(m.active());

        m.update(&state, fenced_text, fenced_text.len(), &fenced);
        assert!(m.ctx.is_none());
        assert!(!m.active());
    }

    #[test]
    fn lone_closing_bracket_is_consumed_on_accept() {
        let (_d, state) = state_with(VAULT);
        let mut m = WikiModel::default();
        for (text, at, want) in [
            ("[[Rea]", 5, "[[Reading]]"),
            ("see [[Rea] more", 9, "see [[Reading]] more"),
            ("[[Rea] and [[Tasks]]", 5, "[[Reading]] and [[Tasks]]"),
            ("[[Reading#Po]", 12, "[[Reading#Podcasts]]"),
        ] {
            update(&mut m, &state, text, at);
            let op = m.accept(0).expect("edit");
            assert_eq!(op.apply(text), want, "{text:?}");
        }
    }

    #[test]
    fn trigger_opens_only_on_edit_or_manual_and_tracks_open_context() {
        let (_d, state) = state_with(VAULT);
        let from = state.vault_path("Welcome.md");
        let mut m = WikiModel::default();
        m.update_for(&state, "[[Rea]]", 5, &from, Trigger::Move);
        assert!(!m.active(), "pure caret movement must not open");

        m.update_for(
            &state,
            "[[Rea]]",
            5,
            &from,
            Trigger::Edit { on_type: false },
        );
        assert!(
            !m.active(),
            "edit with completion_on_type=false must not open"
        );

        m.update_for(&state, "[[Rea]]", 5, &from, Trigger::Manual);
        assert!(m.active(), "manual trigger opens inside existing link");
        assert_eq!(labels(&m), ["Reading"]);

        m.update_for(&state, "[[Re]]", 4, &from, Trigger::Edit { on_type: false });
        assert!(
            m.active(),
            "already-open popup continues updating even when completion_on_type=false"
        );

        m.update_for(&state, "[[Re]]", 3, &from, Trigger::Move);
        assert!(m.active(), "moving inside the same open link keeps it open");

        m.update_for(&state, "[[Re]] [[Tasks]]", 12, &from, Trigger::Move);
        assert!(!m.active(), "jumping to another link on move closes it");

        m.update_for(&state, "[[Re]]", 4, &from, Trigger::Edit { on_type: true });
        assert!(m.active(), "edit with completion_on_type=true opens");
        m.update_for(&state, "[[Re]] ", 7, &from, Trigger::Move);
        assert!(!m.active(), "leaving link closes it");
    }

    #[test]
    fn persistent_worker_coalesces_and_returns_latest_query() {
        let (_d, state) = vault_with_files();
        add_files(&state, (0..SYNC_MAX + 50).map(|i| format!("build/f{i}.o")));
        let from = state.vault_path("Welcome.md");
        let mut m = WikiModel::default();
        m.update(&state, "[[", 2, &from);
        let t = Instant::now();
        while m.pending.is_some() && t.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(1));
            m.update(&state, "[[", 2, &from);
        }
        assert!(m.gen_key.is_some());

        m.update(&state, "[[", 2, &from);
        assert!(
            m.pending.is_none(),
            "empty query with built cands runs O(1) without worker"
        );
        assert_eq!(m.items().len(), LIMIT);

        for q in ["[[f", "[[f1", "[[f12", "[[Pasted i"] {
            m.update(&state, q, q.len(), &from);
        }
        let t = Instant::now();
        while m.pending.is_some() && t.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(1));
            m.update(&state, "[[Pasted i", 10, &from);
        }
        assert_eq!(labels(&m), [PASTED]);
    }

    #[test]
    #[ignore = "perf measurement"]
    fn wiki_query_time_at_50k_candidates() {
        let raw: Vec<Raw> = (0..50_000)
            .map(|i| {
                if i == 25_000 {
                    ("assets/Pasted image 1.png".into(), None, 0)
                } else {
                    (
                        format!("notes/d{:03}/Note_{i}.md", i % 100).into(),
                        Some(format!("Note_{i}")),
                        0,
                    )
                }
            })
            .collect();
        let t = Instant::now();
        let cands = build_cands(raw);
        let build_ms = t.elapsed().as_secs_f64() * 1000.0;

        let t = Instant::now();
        for _ in 0..1000 {
            std::hint::black_box(top_items(&cands));
        }
        let empty_us = t.elapsed().as_secs_f64() * 1e6 / 1000.0;

        let t = Instant::now();
        let mut p = Pool::default();
        for q in ["p", "pa", "pas", "past", "paste", "pasted"] {
            let base = (!p.0.is_empty()).then_some(&p);
            p = narrow(&cands, base, &fold_query(q));
            std::hint::black_box(rank_items(p.1.iter().map(|&i| &cands.cands[i as usize]), q));
        }
        let narrow_ms = t.elapsed().as_secs_f64() * 1000.0;

        let t = Instant::now();
        let p_first = narrow(&cands, None, &fold_query("no"));
        let r_first = rank_items(p_first.1.iter().map(|&i| &cands.cands[i as usize]), "no");
        std::hint::black_box(r_first);
        let cold_no_ms = t.elapsed().as_secs_f64() * 1000.0;

        let t = Instant::now();
        let p_sub = narrow(&cands, Some(&p_first), &fold_query("note_42"));
        let r_sub = rank_items(p_sub.1.iter().map(|&i| &cands.cands[i as usize]), "note_42");
        std::hint::black_box(r_sub);
        let narrowed_sub_ms = t.elapsed().as_secs_f64() * 1000.0;

        println!(
            "PERF wiki 50k candidates: build {build_ms:.1} ms, empty_query {empty_us:.2} us, cold 'no' {cold_no_ms:.2} ms, pooled 'note_42' {narrowed_sub_ms:.2} ms, 6-step 'pasted' {narrow_ms:.2} ms"
        );
    }

    #[test]
    #[ignore = "perf measurement"]
    fn wiki_prefetch_1m_files() {
        let (_d, state) = state_with_many(5000);
        add_files(
            &state,
            (0..1_000_000u64).map(|i| {
                format!(
                    "target/debug/deps/d{:03}/libcrate_{i}-{:016x}.rlib",
                    i % 1000,
                    i.wrapping_mul(0x9e37_79b9_7f4a_7c15)
                )
            }),
        );
        let from = state.vault_path("x.md");

        let mut cold = WikiModel::default();
        let t_cold = Instant::now();
        cold.update(&state, "[[", 2, &from);
        let cold_first_frame = t_cold.elapsed();
        while cold.pending.is_some() && t_cold.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(1));
            cold.update(&state, "[[", 2, &from);
        }
        let cold_ready = t_cold.elapsed();
        assert_eq!(cold.items().len(), LIMIT);

        let mut warm = WikiModel::default();
        warm.prefetch(&state);
        let t_bg = Instant::now();
        while !warm.is_warm(&state.indexer) && t_bg.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(1));
            warm.prefetch(&state);
        }
        assert!(warm.is_warm(&state.indexer));
        let bg_elapsed = t_bg.elapsed();

        let t_warm = Instant::now();
        warm.update(&state, "[[", 2, &from);
        let warm_open = t_warm.elapsed();
        assert!(warm.pending.is_none());
        assert!(!warm.listing());
        assert_eq!(warm.items(), cold.items());

        println!(
            "PERF wiki 1M cold vs prefetched: cold first_frame {cold_first_frame:?} ready {cold_ready:?}; prefetch bg {bg_elapsed:?}, warm first_[[ {warm_open:?}"
        );
    }

    #[test]
    fn prefetch_warms_cands_top_items_and_tags_without_waking_or_opening() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        struct CountingWaker(Arc<AtomicUsize>);
        impl Waker for CountingWaker {
            fn wake(&self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        let (_d, mut state) = state_with(&[
            ("a.md", "#project #pro/x\n"),
            ("b.md", "#project #prose\n"),
            ("c.md", "#plan\n"),
        ]);
        add_files(&state, (0..SYNC_MAX + 50).map(|i| format!("build/f{i}.o")));
        let wakes = Arc::new(AtomicUsize::new(0));
        state.waker = Arc::new(CountingWaker(wakes.clone()));
        let from = state.vault_path("a.md");

        let mut m = WikiModel::default();
        m.prefetch(&state);
        let t = Instant::now();
        while !m.is_warm(&state.indexer) && t.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(1));
            m.prefetch(&state);
        }
        assert!(m.is_warm(&state.indexer), "prefetch warmed cache");
        assert_eq!(wakes.load(Ordering::SeqCst), 0, "prefetch never wakes UI");
        assert!(!m.active(), "prefetch never opens popup");
        assert!(m.ctx.is_none());
        assert!(m.items().is_empty());
        assert!(!m.listing());
        assert!(m.cands.len() > SYNC_MAX);
        assert_eq!(m.top_items.len(), LIMIT);
        assert!(m.tags.iter().any(|(tag, _)| tag == "project"));

        m.update(&state, "[[", 2, &from);
        assert!(m.pending.is_none(), "0-frame warm open spawns no job");
        assert!(!m.listing(), "never flashes Listing files...");
        assert!(m.active(), "popup active immediately on frame 0");
        assert_eq!(m.items(), m.top_items.as_slice());
        assert_eq!(m.items().len(), LIMIT);
        assert_eq!(wakes.load(Ordering::SeqCst), 0);

        m.dismiss();
        m.update(&state, "#pr", 3, &from);
        assert!(m.active());
        assert_eq!(labels(&m)[0], "#project");
    }

    #[test]
    fn single_bracket_and_hash_trigger_prefetch_silently() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        struct CountingWaker(Arc<AtomicUsize>);
        impl Waker for CountingWaker {
            fn wake(&self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        let (_d, mut state) = state_with(&[("a.md", "#project\n"), ("b.md", "text\n")]);
        add_files(&state, (0..SYNC_MAX + 50).map(|i| format!("build/f{i}.o")));
        let wakes = Arc::new(AtomicUsize::new(0));
        state.waker = Arc::new(CountingWaker(wakes.clone()));
        let from = state.vault_path("a.md");

        for hint in ["[", "#"] {
            let mut m = WikiModel::default();
            m.update(&state, hint, 1, &from);
            assert!(!m.active(), "{hint:?} must not open popup");
            assert!(m.prefetch_pending.is_some(), "{hint:?} kicks off prefetch");
            let t = Instant::now();
            while !m.is_warm(&state.indexer) && t.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(1));
                m.prefetch(&state);
            }
            assert!(m.is_warm(&state.indexer));
            assert_eq!(wakes.load(Ordering::SeqCst), 0);
        }
    }

    #[test]
    fn bitmask_narrow_matches_linear_scan() {
        let raw = vec![
            ("Alpha-01_beta.md".into(), Some("Alpha-01_beta".into()), 0),
            ("ÄÖÜ/Café_résumé.md".into(), Some("Café_résumé".into()), 0),
            ("path/file with spaces.png".into(), None, 0),
            ("UPPER_123/Zed-Note.md".into(), Some("Zed-Note".into()), 0),
            ("emoji/🦀_crab.md".into(), Some("🦀_crab".into()), 0),
        ];
        let cands = build_cands(raw);
        for q in ["a1b", "AB", "café", "éé", "  w s ", "zn9", "🦀c", "zzz"] {
            let ql = fold_query(q);
            let got = narrow(&cands, None, &ql);
            let want: Vec<u32> = (0..cands.len() as u32)
                .filter(|&i| {
                    let mut hay = cands.cands[i as usize].label_folded.chars();
                    ql.iter().all(|qc| hay.any(|hc| hc == *qc))
                })
                .collect();
            assert_eq!(got.1, want, "query={q:?}");
        }
    }

    #[test]
    fn pool_stack_reuses_prefix_on_backspace() {
        let (_d, state) = vault_with_files();
        add_files(
            &state,
            (0..SYNC_POOL_MAX + 500)
                .map(|i| format!("build/f{i}.o"))
                .chain(["notes/Pasted.png".into(), "notes/Pascal.png".into()]),
        );
        let from = state.vault_path("Welcome.md");
        let mut m = WikiModel::default();
        m.prefetch_now(&state);
        let t = Instant::now();
        while !m.is_warm(&state.indexer) && t.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(1));
            m.prefetch(&state);
        }
        assert!(m.is_warm(&state.indexer));

        m.update(&state, "[[pa", 4, &from);
        let t = Instant::now();
        while m.pending.is_some() && t.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(1));
            m.update(&state, "[[pa", 4, &from);
        }
        assert!(m.pool_stack.iter().any(|p| p.0 == fold_query("pa")));

        m.update(&state, "[[pas", 5, &from);
        assert!(
            m.pending.is_none(),
            "narrowed pool after 'pa' runs synchronously on 'pas'"
        );
        assert!(labels(&m).contains(&"Pasted.png"));
        assert!(labels(&m).contains(&"Pascal.png"));

        m.update(&state, "[[pa", 4, &from);
        assert!(
            m.pending.is_none(),
            "backspace to 'pa' hits pool_stack synchronously"
        );
        assert!(labels(&m).contains(&"Pasted.png"));
    }

    #[test]
    fn warm_narrowed_pool_ranks_synchronously_in_zero_frames() {
        let (_d, state) = vault_with_files();
        add_files(&state, (0..SYNC_MAX + 500).map(|i| format!("build/f{i}.o")));
        let from = state.vault_path("Welcome.md");
        let mut m = WikiModel::default();
        m.prefetch_now(&state);
        let t = Instant::now();
        while !m.is_warm(&state.indexer) && t.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(1));
            m.prefetch(&state);
        }
        assert!(m.is_warm(&state.indexer));

        m.update(&state, "[[Pasted i", 10, &from);
        assert!(m.pending.is_none());
        assert!(m.active());
        assert_eq!(labels(&m), [PASTED]);
    }

    #[test]
    fn large_workspace_shows_prefix_matches_on_frame_zero_before_worker_finishes() {
        let (_d, state) = vault_with_files();
        add_files(
            &state,
            (0..SYNC_POOL_MAX + 500)
                .map(|i| format!("build/f{i}.o"))
                .chain(["notes/Zebra.png".into(), "notes/Zenith.png".into()]),
        );
        let from = state.vault_path("Welcome.md");
        let mut m = WikiModel::default();
        m.prefetch_now(&state);
        let t = Instant::now();
        while !m.is_warm(&state.indexer) && t.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(1));
            m.prefetch(&state);
        }
        assert!(m.is_warm(&state.indexer));

        m.update(&state, "[[", 2, &from);
        assert!(m.pending.is_none());
        m.update(&state, "[[z", 3, &from);
        let shown = labels(&m);
        assert!(
            shown.contains(&"Zebra.png") && shown.contains(&"Zenith.png"),
            "frame 0 must show prefix matches immediately: {shown:?}"
        );
    }

    #[test]
    fn the_parser_and_the_index_agree_on_hand_written_paths() {
        const DEST: &[&str] = &[
            "a", "b c", " ", " ", ".md", ".PNG", ".5mm", ".txt", "/", "./", "../", "(", ")", "[",
            "]", "#H i", "?q", "\"t\"", " \"t u\"", " 'x'", "<", ">", "\\(", "\\)", "http://",
            "ä · é", "%20", ":", "\n", "|300",
        ];
        const LABEL: &[&str] = &["foo", "^1", "Foo  Bar", "x [y]", "^", "ß a"];
        const DEFS: &[&str] = &[
            "",
            "\n\n[foo]: /x",
            "\n\n[^1]: note",
            "\n\n[foo bar]: /x",
            "\n\n> [FOO]: /x",
            "\n\n- [foo]: /x",
            "\n\ntext [foo]: /x",
        ];
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut pick = |l: &[&'static str]| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            l[(seed % l.len() as u64) as usize]
        };
        let (mut links, mut none) = (0, 0);
        for _ in 0..200_000 {
            let n = pick(&["11", "111", "1111", "11111"]).len();
            let dest: String = (0..n).map(|_| pick(DEST)).collect();
            let rest = format!("{dest})");
            let end = iron_sheets_md::spaced_dest(&rest);
            assert_eq!(end, iron_sheets_core::links::spaced_dest(&rest), "{rest:?}");
            let Some(end) = end.filter(|_| !dest.contains(['[', ']', '\\', '%', '?'])) else {
                continue;
            };
            let path = rest[..end].split('#').next().unwrap_or_default();
            if path.contains(':') || path.starts_with("//") {
                continue;
            }
            let text = format!("[{}]({rest}{}", pick(LABEL), pick(DEFS));
            let doc = iron_sheets_md::parse(&text);
            let shown = doc.blocks.iter().any(|b| {
                match &b.kind {
                iron_sheets_md::BlockKind::Paragraph(i) => i.links.iter().any(|l| {
                    matches!(&l.target, iron_sheets_md::LinkTarget::Url(u) if *u == rest[..end])
                }),
                _ => false,
            }
            });
            let scan = iron_sheets_core::links::scan_markdown(&text);
            let indexed = scan.links.iter().any(|l| l.target == path);
            assert_eq!(shown, indexed, "{text:?}");
            *(if shown { &mut links } else { &mut none }) += 1;
        }
        assert!(links > 500 && none > 300, "{links} links, {none} not");
    }

    fn offered(text: &str) -> (WikiModel, AppState, tempfile::TempDir) {
        let (d, state) = state_with(&[("Welcome.md", "# W\n#project/a #person\n")]);
        let mut m = WikiModel::default();
        let at = text.find('|').expect("caret mark");
        update(&mut m, &state, &text.replacen('|', "", 1), at);
        (m, state, d)
    }

    fn accepted(text: &str) -> String {
        let (mut m, _s, _d) = offered(text);
        let mut t = text.replacen('|', "", 1);
        let op = m
            .accept(0)
            .unwrap_or_else(|| panic!("nothing offered for {text:?}"));
        t.replace_range(op.range, &op.insert);
        t.insert(op.select.start, '|');
        t
    }

    #[test]
    fn a_caret_at_every_boundary_of_multi_byte_text_is_safe() {
        let (_d, state) = state_with(&[(
            "Gr\u{fc}\u{df}e \u{1f600}.md",
            "# \u{dc}\n#\u{e4}\u{1f600}/b\n",
        )]);
        let odd = "\u{1f600}\u{a0}\u{201e}e\u{301}\u{4e16}-\u{fc}";
        let mut texts = Vec::new();
        for (a, b) in [
            ("tags: ", "\n"),
            ("tags:\n  - ", "\n"),
            ("tags: [", ", x]\n"),
            ("publish: ", "\n"),
            ("kanban-plugin: ", "\n"),
            ("", ": x\n"),
        ] {
            texts.push(format!("---\n{a}{odd}{b}---\n"));
            texts.push(format!("---\n{a}{odd}{b}"));
        }
        for (a, b) in [
            ("> [!", "]"),
            (":", ":"),
            ("/", ""),
            ("[[", "]]"),
            ("![[", "|x]]"),
            ("[[a#", "]]"),
            ("[a](", ")"),
            ("[a](<", ">)"),
            ("#", ""),
        ] {
            texts.push(format!("{odd} {a}{odd}{b} {odd}"));
            texts.push(format!("{a}{odd}{b}"));
        }
        for text in &texts {
            for at in (0..=text.len()).filter(|&i| text.is_char_boundary(i)) {
                let mut m = WikiModel::default();
                update(&mut m, &state, text, at);
                for i in 0..m.items().len() {
                    let mut m = WikiModel::default();
                    update(&mut m, &state, text, at);
                    let op = m.accept(i).expect("item");
                    let mut t = text.clone();
                    t.replace_range(op.range, &op.insert);
                    assert!(t.is_char_boundary(op.select.start), "{text:?} {at}");
                }
            }
        }
    }

    #[test]
    fn a_picked_note_is_the_one_the_link_opens() {
        let (_d, state) = crate::test_support::state_with_roots(
            &["a", "b"],
            &[
                ("a/sub/Plan.md", "# P\n"),
                ("b/Plan.md", "# P\n"),
                ("b/Alone.md", "# P\n"),
                ("a/Here.md", "x\n"),
            ],
        );
        let roots = state.workspace.roots.clone();
        let root = |n: &str| {
            roots
                .iter()
                .find(|r| r.ends_with(n))
                .cloned()
                .expect("root")
        };
        let (a, b) = (root("a"), root("b"));
        let from = a.join("Here.md");
        let mut got = Vec::new();
        for typed in ["[[Pla", "[[Alon"] {
            let mut m = WikiModel::default();
            m.update(&state, typed, typed.len(), &from);
            for i in 0..m.items().len() {
                m.update(&state, typed, typed.len(), &from);
                let op = m.accept(i).expect("item");
                let target = op.insert.trim_end_matches("]]").to_string();
                let hit = state
                    .indexer
                    .index()
                    .read()
                    .resolve_file(&target, Some(&from));
                got.push((target, hit.expect("found")));
            }
        }
        got.sort();
        let want = [
            ("../b/Plan", b.join("Plan.md")),
            ("Alone", b.join("Alone.md")),
            ("sub/Plan", a.join("sub/Plan.md")),
        ];
        assert_eq!(got, want.map(|(t, p)| (t.to_string(), p)));
    }

    #[test]
    fn a_markdown_target_is_right_after_a_locked_index_and_without_a_common_start() {
        let (_d, state) = crate::test_support::state_with_roots(
            &["a", "b"],
            &[("a/n/Here.md", "x\n"), ("b/sub/Plan.md", "# P\n")],
        );
        let roots = state.workspace.roots.clone();
        let root = |n: &str| {
            roots
                .iter()
                .find(|r| r.ends_with(n))
                .cloned()
                .expect("root")
        };
        let from = root("a").join("n/Here.md");
        let ix = state.indexer.index();
        let typed = "[t](Pla";
        let mut m = WikiModel::default();
        {
            let _busy = ix.write();
            m.update(&state, typed, typed.len(), &from);
            assert!(m.accept(0).is_none(), "nothing to pick without the roots");
        }
        m.update(&state, typed, typed.len(), &from);
        assert_eq!(m.accept(0).expect("item").insert, "../../b/sub/Plan.md)");

        let apart = WikiModel {
            md_roots: vec!["other".into()],
            md_from: "drive/n/Here.md".into(),
            ..WikiModel::default()
        };
        let target = apart.md_target(0, "sub/Plan.md", false);
        assert_eq!(target, "sub/Plan.md", "no relative path between them");
        let hit = ix.read().resolve_file(&target, Some(&from));
        assert_eq!(
            hit,
            Some(root("b").join("sub/Plan.md")),
            "the name finds it"
        );
    }

    #[test]
    fn prose_after_an_unclosed_rule_is_no_front_matter() {
        for t in [
            "---\nprose\nal|",
            "---\na: b\n\nal|",
            "---\n# Title\nal|",
            "---\n- item\nal|",
            "---\n\nal|",
        ] {
            assert!(!offered(t).0.active(), "{t:?}");
        }
        assert_eq!(accepted("---\nprose\n\n:smil|"), "---\nprose\n\n:smile:|");
        assert_eq!(accepted("---\n:smil|"), "---\n:smile:|");
        assert_eq!(accepted("---\na: b\nal|"), "---\na: b\naliases: |");
        assert_eq!(accepted("---\ntags:\n  - per|"), "---\ntags:\n  - person|");
    }

    #[test]
    fn callout_types_complete_after_the_quote_marker() {
        assert_eq!(accepted("> [!no|te]"), "> [!note]|");
        assert_eq!(accepted("> [!|warning] x"), "> [!note]| x");
        assert!(!offered("> [!no|te").0.active());
        assert_eq!(accepted("> [!no|"), "> [!note]|");
        assert_eq!(accepted("> [!WAR|]"), "> [!warning]|");
        assert_eq!(accepted("> > [!ti|"), "> > [!tip]|");
        assert_eq!(accepted("> [!|"), "> [!note]|");
        for t in ["[!no|", "```\n> [!no|\n```", "> [!note] x|", "a > [!no|"] {
            assert!(!offered(t).0.active(), "{t:?}");
        }
        assert!(offered("> [!no|").0.takes_accept_keys());
    }

    #[test]
    fn front_matter_keys_and_known_values_complete() {
        assert_eq!(accepted("---\nal|\n---\n"), "---\naliases: |\n---\n");
        assert_eq!(accepted("---\nal|: x\n---\n"), "---\naliases|: x\n---\n");
        assert_eq!(
            accepted("---\nkanban-plugin: |\n---\n"),
            "---\nkanban-plugin: board|\n---\n"
        );
        assert_eq!(
            accepted("---\npublish: f|\n---\n"),
            "---\npublish: false|\n---\n"
        );
        assert_eq!(
            accepted("---\ntags: [x, per|]\n---\n"),
            "---\ntags: [x, person|]\n---\n"
        );
        assert_eq!(
            accepted("---\ntags:\n  - x\n  - proj|\n---\n"),
            "---\ntags:\n  - x\n  - project/a|\n---\n"
        );
        for t in [
            "---\ntitle: al|\n---\n",
            "---\na: 1\n---\nal|",
            "al|",
            "---\ntags|: x\n---\n",
            "---\naliases:\n  - per|\n---\n",
        ] {
            assert!(!offered(t).0.active(), "{t:?}");
        }
    }

    #[test]
    fn enter_stays_a_line_break_where_the_text_may_be_meant_as_typed() {
        for t in [
            "---\nal|",
            "---\ntags: per|\n---\n",
            "---\npublish: |\n---\n",
            "/|",
        ] {
            let (mut m, _s, _d) = offered(t);
            assert!(m.active() && !m.takes_accept_keys(), "{t:?}");
            m.move_sel(1);
            assert!(m.takes_accept_keys(), "{t:?}");
        }
        assert!(offered("---\nal|\n---\n").0.takes_accept_keys());
        assert!(offered("/tab|").0.takes_accept_keys());
    }

    #[test]
    fn emoji_shortcodes_complete_and_show_the_emoji() {
        let (m, _s, _d) = offered("so :smil|");
        assert_eq!(m.items()[0].label, "\u{1f604} :smile:");
        assert_eq!(accepted("so :smil|"), "so :smile:|");
        assert_eq!(accepted("(:tad|:)"), "(:tada:|)");
        assert_eq!(accepted("so :+1|"), "so :+1:|");
        assert!(offered("so :smil|").0.takes_accept_keys());
        let part = offered("so :eur|").0;
        assert!(part.active() && part.takes_accept_keys());
        let inner = offered("so :leur|").0;
        assert!(
            inner.active() && !inner.takes_accept_keys(),
            "only inside a name"
        );
        for t in [
            "at 12:30|",
            "ha :-D|",
            "ha :-|",
            "ha :_a|",
            "Kolleg:in|",
            "a :s|",
            "x :10|",
            "`:smil|",
            "$a :smil|$",
            "std::smil|",
            "---\nx: :smil|\n---\n",
        ] {
            assert!(!offered(t).0.active(), "{t:?}");
        }
    }

    #[test]
    fn snippets_open_with_a_slash_at_the_line_start() {
        assert_eq!(
            accepted("a\n/tabl|\nb"),
            "a\n| | |  |\n| --- | --- |\n|  |  |\nb"
        );
        assert_eq!(accepted("/math|"), "$$\n|\n$$");
        assert_eq!(accepted("/front|"), "---\ntags: |\n---\n");
        for t in [
            "a /tab|",
            "/etc/tab|",
            "```\n/tab|\n```",
            "x\n/front|",
            "/tab|x",
        ] {
            assert!(!offered(t).0.active(), "{t:?}");
        }
    }

    #[test]
    fn a_fixed_list_does_not_leave_its_items_to_the_next_popup() {
        let (d, state) = state_with(VAULT);
        let mut m = WikiModel::default();
        update(&mut m, &state, "> [!no", 6);
        assert!(m.active());
        update(&mut m, &state, "[[Wel", 5);
        assert!(labels(&m).contains(&"Welcome"), "{:?}", labels(&m));
        update(&mut m, &state, "> [!no", 6);
        assert_eq!(labels(&m)[0], "note");
        drop(d);
    }
}
