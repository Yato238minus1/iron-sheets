use crate::palette_model::fold as fold_char;
use crate::platform::Waker;
use crate::state::AppState;
use iron_sheets_core::FileKind;
use iron_sheets_core::fuzzy::{fuzzy_match, fuzzy_rank_scores};
use iron_sheets_core::index::{Index, Indexer, fold};
use iron_sheets_md::edit::{EditOp, in_math, tag_context_with, wikilink_context};
use parking_lot::RwLock;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

pub const LIMIT: usize = 50;

const SYNC_MAX: usize = 512;
const SYNC_POOL_MAX: usize = 4096;
const POOL_STACK_MAX: usize = 16;

const REBUILD_EVERY: Duration = Duration::from_secs(1);

const FLAG_NOTE: u8 = 1;
const FLAG_DUP: u8 = 2;
const FLAG_HAS_FILE: u8 = 4;

struct Cand {
    label: String,
    label_folded: String,
    rel: String,
    flags: u8,
}

impl Cand {
    fn insert_target(&self) -> String {
        let note = self.flags & FLAG_NOTE != 0;
        let dup = self.flags & FLAG_DUP != 0;
        let has_file = self.flags & FLAG_HAS_FILE != 0;
        match (dup, note, has_file) {
            (true, true, true) => self.rel.replace('\\', "/"),
            (true, true, false) => strip_rel_note_ext(&self.rel),
            (true, false, _) => self.rel.replace('\\', "/"),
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
            dim: dir,
            insert: self.insert_target(),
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

fn snapshot(ix: &Index) -> Vec<(String, Option<String>)> {
    let mut out = Vec::with_capacity(ix.file_count() + ix.len());
    out.extend(ix.notes().map(|n| (n.rel.clone(), Some(n.stem.clone()))));
    out.extend(ix.files().map(|f| (f.rel.to_string(), None)));
    out
}

fn build_cands(raw: Vec<(String, Option<String>)>) -> CandIndex {
    struct Entry {
        label: String,
        rel: String,
        key: String,
        note: bool,
    }
    let mut all: Vec<Entry> = raw
        .into_iter()
        .filter_map(|(rel, stem)| match stem {
            Some(s) => {
                let key = fold(s.trim());
                Some(Entry {
                    label: s,
                    rel,
                    key,
                    note: true,
                })
            }
            None if FileKind::from_path(Path::new(&rel)).is_note() => None,
            None => {
                let label = rel.rsplit(['/', '\\']).next().unwrap_or(&rel).to_string();
                let key = fold(label.trim());
                Some(Entry {
                    label,
                    rel,
                    key,
                    note: false,
                })
            }
        })
        .collect();
    all.sort_by(|a, b| a.key.cmp(&b.key).then_with(|| a.rel.cmp(&b.rel)));
    let mut cands = Vec::with_capacity(all.len());
    let mut masks = Vec::with_capacity(all.len());
    let mut i = 0;
    while i < all.len() {
        let mut j = i + 1;
        let mut has_file = !all[i].note;
        while j < all.len() && all[j].key == all[i].key {
            has_file |= !all[j].note;
            j += 1;
        }
        let dup = j - i > 1;
        for e in &mut all[i..j] {
            let flags = (u8::from(e.note) * FLAG_NOTE)
                | (u8::from(dup) * FLAG_DUP)
                | (u8::from(has_file) * FLAG_HAS_FILE);
            let label = std::mem::take(&mut e.label);
            let rel = std::mem::take(&mut e.rel);
            let key = std::mem::take(&mut e.key);
            let ascii_exact = label.is_ascii() && label.trim().len() == label.len();
            let label_folded = if ascii_exact { key } else { fold_label(&label) };
            let cand = Cand {
                label,
                label_folded,
                rel,
                flags,
            };
            if !cand.insert_target().contains(['#', '|', '^', '[', ']']) {
                masks.push(char_mask(&cand.label_folded));
                cands.push(cand);
            }
        }
        i = j;
    }
    CandIndex { masks, cands }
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
    ix.cands.iter().take(LIMIT).map(Cand::to_item).collect()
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
    let start = ix
        .cands
        .partition_point(|c| sort_key_cmp(c, &q_key).is_lt());
    ix.cands[start..]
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
        .all(|c| c.is_ascii())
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
    fuzzy_rank_scores(query, cands.map(|c| (c, c.label.as_str())), LIMIT)
        .into_iter()
        .map(|(c, _)| c.to_item())
        .collect()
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
    query: String,
    waker: Arc<dyn Waker>,
}

type TagList = Arc<[(String, u32)]>;

struct Done {
    seq: u64,
    prefetch: bool,
    cands: Arc<CandIndex>,
    top_items: Option<Vec<Item>>,
    tags: Option<(u64, TagList)>,
    key: Option<(u64, usize)>,
    query: String,
    items: Vec<Item>,
    pool: Arc<Pool>,
}

#[derive(Default)]
struct Mailbox {
    req: Option<Request>,
    garbage: Vec<Arc<CandIndex>>,
    closed: bool,
}

struct Worker {
    shared: Arc<(Mutex<Mailbox>, Condvar)>,
    rx: Receiver<Done>,
    _handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.shared;
        if let Ok(mut mb) = lock.lock() {
            mb.closed = true;
            mb.req = None;
            mb.garbage.clear();
        }
        cvar.notify_all();
    }
}

fn spawn_worker() -> Option<Worker> {
    let (tx, rx) = channel();
    let shared = Arc::new((Mutex::new(Mailbox::default()), Condvar::new()));
    let bg = shared.clone();
    let handle = std::thread::Builder::new()
        .name("wiki-complete".into())
        .spawn(move || {
            let (lock, cvar) = &*bg;
            let mut cached_key: Option<(u64, usize)> = None;
            let mut cached_cands: Arc<CandIndex> = Arc::default();
            let mut cached_top: Vec<Item> = Vec::new();
            let mut cached_pools: Vec<Arc<Pool>> = Vec::new();
            let mut cached_tags_gen: Option<u64> = None;
            let mut cached_tags: TagList = Arc::default();
            loop {
                let (req, garbage) = {
                    let mut mb = match lock.lock() {
                        Ok(g) => g,
                        Err(e) => e.into_inner(),
                    };
                    loop {
                        if mb.closed {
                            return;
                        }
                        if let Some(r) = mb.req.take() {
                            break (r, std::mem::take(&mut mb.garbage));
                        }
                        if !mb.garbage.is_empty() {
                            let g = std::mem::take(&mut mb.garbage);
                            drop(mb);
                            drop(g);
                            mb = match lock.lock() {
                                Ok(g) => g,
                                Err(e) => e.into_inner(),
                            };
                            continue;
                        }
                        mb = match cvar.wait(mb) {
                            Ok(g) => g,
                            Err(e) => e.into_inner(),
                        };
                    }
                };
                drop(garbage);
                let mut tags_out: Option<(u64, TagList)> = None;
                let (cands, top_out, key, req_pool, from_cache) =
                    if req.rebuild && cached_key != Some(req.want_key) {
                        let (raw, key, tags) = {
                            let g = req.idx.read();
                            let key = (g.generation(), g.file_count());
                            let tags = (req.want_tags && cached_tags_gen != Some(key.0))
                                .then(|| (key.0, g.all_tags()));
                            (snapshot(&g), key, tags)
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
                        let built = Arc::new(build_cands(raw));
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
                    let req_base = (!req_pool.0.is_empty() && ql.starts_with(&req_pool.0))
                        .then_some(&req_pool);
                    let base = match (worker_base, req_base) {
                        (Some(a), Some(b)) => Some(if a.0.len() >= b.0.len() { a } else { b }),
                        (a, b) => a.or(b),
                    }
                    .map(|p| p.as_ref());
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
                let prefetch = req.prefetch;
                let _ = tx.send(Done {
                    seq: req.seq,
                    prefetch,
                    cands,
                    top_items: top_out,
                    tags: tags_out,
                    key,
                    query: req.query,
                    items,
                    pool,
                });
                if !prefetch {
                    req.waker.wake();
                }
            }
        })
        .ok()?;
    Some(Worker {
        shared,
        rx,
        _handle: Some(handle),
    })
}

pub fn dropped_link(ix: &Index, path: &Path) -> Option<String> {
    let kind = FileKind::from_path(path);
    let target = ix.wiki_target(path);
    if target.contains(['#', '|', '^', '[', ']']) {
        return None;
    }
    Some(format!(
        "{}[[{target}]]",
        if matches!(kind, FileKind::Image | FileKind::Excalidraw) {
            "!"
        } else {
            ""
        }
    ))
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
}

#[derive(Clone, Copy)]
struct Ctx {
    start: usize,
    end: usize,
    tag: bool,
    rest_follows: bool,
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

const TAG_KEY: &str = "#";

type RankKey = (u64, usize);

#[derive(Default)]
pub struct WikiModel {
    gen_key: Option<(u64, usize)>,
    index_partial: bool,
    cands_at: Option<Instant>,
    cands: Arc<CandIndex>,
    top_items: Vec<Item>,
    pool_stack: Vec<Arc<Pool>>,
    worker: Option<Worker>,
    next_seq: u64,
    pending: Option<(u64, RankKey, String, bool)>,
    prefetch_pending: Option<(u64, RankKey)>,
    ranked_for: Option<RankKey>,
    ranked_query: String,
    ranked_note: Option<String>,
    tags: TagList,
    tags_gen: Option<u64>,
    items: Vec<Item>,
    sel: usize,
    ctx: Option<Ctx>,
    dismissed: Option<usize>,
    chosen: bool,
    fences: crate::editor::autoclose::Fences,
    fences_synced: bool,
}

pub fn heading_ctx(text: &str, cursor: usize) -> Option<(usize, &str, &str)> {
    let ls = text[..cursor].rfind('\n').map_or(0, |i| i + 1);
    let seg = &text[ls..cursor];
    let idx = seg.rfind("[[")?;
    let inner = &seg[idx + 2..];
    if inner.contains(['|', ']', '[']) {
        return None;
    }
    let h = inner.find('#')?;
    let q = &inner[h + 1..];
    if q.contains('#') {
        return None;
    }
    Some((ls + idx + 2 + h + 1, &inner[..h], q))
}

impl WikiModel {
    pub fn active(&self) -> bool {
        self.ctx.is_some() && !self.items.is_empty()
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn takes_accept_keys(&self) -> bool {
        !self.ctx.is_some_and(|c| c.tag) || self.chosen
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
            let (lock, _) = &*w.shared;
            if let Ok(mut mb) = lock.lock() {
                mb.garbage.push(old);
            }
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
        self.cands = Arc::new(build_cands(snapshot(ix)));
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
        self.prefetch_parts(&state.indexer, &state.waker, false);
    }

    pub fn prefetch_now<U>(&mut self, state: &AppState<U>) {
        self.prefetch_parts(&state.indexer, &state.waker, true);
    }

    fn prefetch_parts(&mut self, indexer: &Indexer, waker: &Arc<dyn Waker>, force: bool) {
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
            query: String::new(),
            waker: waker.clone(),
        };
        let (lock, cvar) = &*w.shared;
        if let Ok(mut mb) = lock.lock() {
            mb.req = Some(req);
            cvar.notify_one();
            self.prefetch_pending = Some((seq, key));
        }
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
                self.prefetch_parts(indexer, waker, true);
            }
            return;
        };
        let idx = indexer.index();
        self.index_partial = indexer.partial();
        let Some(g) = idx.try_read() else {
            self.keep_matching(note, query);
            return;
        };
        let key = (g.generation(), g.file_count());
        if note.is_some() || key.1 <= SYNC_MAX {
            self.pending = None;
            self.rank(&g, note, query, from);
            return;
        }
        drop(g);
        self.rank_bg(idx, key, query, waker);
    }

    fn keep_matching(&mut self, note: Option<&str>, query: &str) {
        if self.ranked_note.as_deref() != note {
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

    fn poll(&mut self) {
        let Some(w) = &self.worker else {
            return;
        };
        let mut received = Vec::new();
        let mut disconnected = false;
        loop {
            match w.rx.try_recv() {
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
        let is_current = self
            .pending
            .as_ref()
            .is_some_and(|(seq, ..)| done.seq == *seq);
        if is_current {
            self.pending = None;
        } else if self.pending.is_none() || !self.items.is_empty() {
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
        self.apply_items(key, &done.query, done.items, picked);
        if Arc::ptr_eq(&self.cands, &done.cands) {
            push_pool(&mut self.pool_stack, done.pool);
        }
    }

    fn apply_items(&mut self, key: RankKey, query: &str, items: Vec<Item>, picked: Option<String>) {
        self.ranked_for = Some(key);
        self.ranked_note = None;
        self.ranked_query.clear();
        self.ranked_query.push_str(query);
        self.items = items;
        let kept = picked.and_then(|p| self.items.iter().position(|i| i.insert == p));
        self.chosen = kept.is_some();
        self.sel = kept.unwrap_or(0);
    }

    fn rank_bg(
        &mut self,
        idx: Arc<RwLock<Index>>,
        key: (u64, usize),
        query: &str,
        waker: &Arc<dyn Waker>,
    ) {
        let rebuild = self.gen_key != Some(key)
            && (self.cands.is_empty()
                || self.cands_at.is_none_or(|t| t.elapsed() >= REBUILD_EVERY));
        if !rebuild
            && is_empty_query(query)
            && (self.gen_key == Some(key) || !self.cands.is_empty())
        {
            self.pending = None;
            let cur_key = (self.gen_key.map_or(0, |k| k.0), self.cands.len());
            if self.ranked_for != Some(cur_key)
                || self.ranked_note.is_some()
                || self.ranked_query != query
            {
                self.ranked_for = Some(cur_key);
                self.ranked_note = None;
                self.ranked_query.clear();
                self.ranked_query.push_str(query);
                self.sel = 0;
                self.chosen = false;
                self.items = self.top_items.clone();
            }
            return;
        }
        let ql = (!is_empty_query(query)).then(|| fold_query(query));
        let base = ql
            .as_deref()
            .filter(|_| !rebuild)
            .and_then(|ql| best_pool(&self.pool_stack, ql));
        if !rebuild
            && !self.pending.as_ref().is_some_and(|(_, _, _, pr)| *pr)
            && !self.cands.is_empty()
            && let Some(ql) = ql.as_deref()
        {
            let scan_len = base.map_or(self.cands.len(), |p| p.1.len());
            if scan_len <= SYNC_POOL_MAX {
                self.pending = None;
                let cur_key = (self.gen_key.map_or(0, |k| k.0), self.cands.len());
                if self.ranked_for == Some(cur_key)
                    && self.ranked_note.is_none()
                    && self.ranked_query == query
                {
                    return;
                }
                let next_pool = Arc::new(narrow(&self.cands, base.map(|p| p.as_ref()), ql));
                let next_items = rank_items(
                    next_pool.1.iter().map(|&i| &self.cands.cands[i as usize]),
                    query,
                );
                let picked = self
                    .items
                    .get(self.sel)
                    .filter(|_| self.chosen)
                    .map(|i| i.insert.clone());
                self.apply_items(cur_key, query, next_items, picked);
                push_pool(&mut self.pool_stack, next_pool);
                return;
            }
        }
        let stale =
            self.ranked_for.is_none() || self.ranked_note.is_some() || self.ranked_query != query;
        let already_dispatched = self
            .pending
            .as_ref()
            .is_some_and(|(_, pk, pq, pr)| *pk == key && pq == query && (!rebuild || *pr));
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
                    query: query.to_string(),
                    waker: waker.clone(),
                };
                let (lock, cvar) = &*w.shared;
                if let Ok(mut mb) = lock.lock() {
                    mb.req = Some(req);
                    cvar.notify_one();
                    self.pending = Some((seq, key, query.to_string(), rebuild));
                }
            }
        }
        self.keep_matching(None, query);
        if (self.items.is_empty() || self.ranked_query.is_empty())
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
        if let Some((note, query)) = self.enter(text, cursor, trigger) {
            self.rank(ix, note, query, from);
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
                    rest_follows: false,
                },
                Some(note.trim()),
                q,
            )
        } else if let Some(c) =
            wikilink_context(text, cursor).filter(|_| !self.in_code(text, cursor))
        {
            (
                Ctx {
                    start: c.start,
                    end: cursor,
                    tag: false,
                    rest_follows: false,
                },
                None,
                c.query,
            )
        } else if let Some(c) = tag_context_with(text, cursor, |text, _, at| self.in_code(text, at))
            .filter(|_| !text[cursor..].starts_with(|c: char| c.is_alphanumeric()))
        {
            (
                Ctx {
                    start: c.start,
                    end: cursor,
                    tag: true,
                    rest_follows: false,
                },
                Some(TAG_KEY),
                c.query,
            )
        } else {
            self.ctx = None;
            self.dismissed = None;
            return None;
        };
        if let Some((end, rest)) = target_end(text, cursor).filter(|_| !ctx.tag) {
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

    fn rank(&mut self, ix: &Index, note: Option<&str>, query: &str, from: &Path) {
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
        if self.ranked_for == Some(key)
            && self.ranked_query == query
            && self.ranked_note.as_deref() == note
        {
            return;
        }
        let picked = (self.ranked_query == query && self.ranked_note.as_deref() == note)
            .then(|| self.items.get(self.sel).filter(|_| self.chosen))
            .flatten()
            .map(|i| i.insert.clone());
        self.ranked_for = Some(key);
        self.ranked_query.clear();
        self.ranked_query.push_str(query);
        self.ranked_note = note.map(str::to_string);
        self.sel = 0;
        self.chosen = false;
        self.items.clear();
        self.rank_items(ix, note, tag, query, from);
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
            Some(n) => {
                let target = if n.is_empty() {
                    None
                } else {
                    ix.resolve(n, Some(from))
                };
                let id = target.or_else(|| ix.by_path(from));
                if let Some(meta) = id.and_then(|i| ix.get(i)) {
                    let ranked = fuzzy_rank_scores(
                        query,
                        meta.headings.iter().map(|h| (h, h.text.as_str())),
                        LIMIT,
                    );
                    for (h, _) in ranked {
                        self.items.push(Item {
                            label: h.text.clone(),
                            dim: format!("H{}", h.level),
                            insert: h.text.clone(),
                        });
                    }
                }
            }
        }
    }

    pub fn accept(&mut self, i: usize) -> Option<EditOp> {
        let ctx = self.ctx?;
        let item = self.items.get(i)?;
        if ctx.tag {
            let at = ctx.start + item.insert.len();
            self.ctx = None;
            return Some(EditOp {
                range: ctx.start..ctx.end,
                insert: item.insert.clone(),
                select: at..at,
            });
        }
        let insert = if ctx.rest_follows {
            item.insert.clone()
        } else {
            format!("{}]]", item.insert)
        };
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
        let link = |rel: &str| dropped_link(&ix, &state.vault_path(rel)).unwrap_or_default();
        assert_eq!(link("Reading.md"), "[[Reading]]");
        assert_eq!(link("Projects/Plan.md"), "[[Projects/Plan]]");
        assert_eq!(link("img/pic.png"), "![[pic.png]]");
        assert_eq!(link("a/doc.pdf"), "[[a/doc.pdf]]");
        assert_eq!(link("nowhere/x.txt"), "[[x.txt]]");
        assert_eq!(link("a/Mix.md"), "[[a/Mix]]");
        assert_eq!(dropped_link(&ix, &state.vault_path("C# basics.md")), None);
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
        let text = "[[#We";
        update(&mut m, &state, text, text.len());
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
        assert_eq!(heading_ctx("a [[Note#he#x", 13), None);
        assert_eq!(heading_ctx("[[Note]]#x", 10), None);
        assert_eq!(heading_ctx("no link", 7), None);
    }

    #[test]
    fn empty_query_fast_path_and_prefolded_narrow() {
        let raw = vec![
            ("Alpha.md".into(), Some("Alpha".into())),
            ("beta.md".into(), Some("beta".into())),
            ("assets/Café.png".into(), None),
            ("Gamma.md".into(), Some("Gamma".into())),
        ];
        let cands = build_cands(raw);
        assert_eq!(cands.cands[2].label_folded, "cafe.png");
        let empty = top_items(&cands);
        assert_eq!(
            empty.iter().map(|i| i.label.as_str()).collect::<Vec<_>>(),
            ["Alpha", "beta", "Café.png", "Gamma"]
        );
        let p1 = narrow(&cands, None, &fold_query("cá"));
        assert_eq!(p1.1, vec![2], "accents are ignored");
        let p2 = narrow(&cands, None, &fold_query("ca"));
        assert_eq!(p2.1, vec![2]);
        let p3 = narrow(&cands, Some(&p2), &fold_query("café"));
        assert_eq!(p3.1, vec![2]);
        let p4 = narrow(&cands, None, &fold_query("ga"));
        assert_eq!(p4.1, vec![3]);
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
        let raw: Vec<(String, Option<String>)> = (0..50_000)
            .map(|i| {
                if i == 25_000 {
                    ("assets/Pasted image 1.png".into(), None)
                } else {
                    (
                        format!("notes/d{:03}/Note_{i}.md", i % 100),
                        Some(format!("Note_{i}")),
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
            ("Alpha-01_beta.md".into(), Some("Alpha-01_beta".into())),
            ("ÄÖÜ/Café_résumé.md".into(), Some("Café_résumé".into())),
            ("path/file with spaces.png".into(), None),
            ("UPPER_123/Zed-Note.md".into(), Some("Zed-Note".into())),
            ("emoji/🦀_crab.md".into(), Some("🦀_crab".into())),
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
}
