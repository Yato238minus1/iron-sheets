use super::text::{PageText, extract_page_text, has_text, search_text};
use egui::ColorImage;
use hayro::hayro_interpret::{InterpreterCache, InterpreterSettings};
use hayro::hayro_syntax::{LoadPdfError, Pdf};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{RenderCache, RenderSettings, render};
use parking_lot::{Condvar, Mutex};
use rustc_hash::{FxHashMap, FxHashSet};
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const MAX_PDF_BYTES: u64 = 256 * 1024 * 1024;
const MAX_RENDER_SIDE: f32 = 4096.0;
const MAX_RENDER_PIXELS: f32 = 16.0 * 1024.0 * 1024.0;
const WORKER_DOC_CACHE_CAP: usize = 4;
const SEARCH_BATCH_SIZE: usize = 4;
const MAX_SEARCH_TEXT: usize = 64 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PdfError {
    Encrypted,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct PdfMeta {
    pub page_sizes_pt: Vec<[f32; 2]>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct RenderKey {
    pub page_idx: usize,
    pub zoom_bucket: u16,
    pub invert: bool,
    pub is_thumb: bool,
}

#[derive(Clone, PartialEq)]
pub struct WantedRender {
    pub key: RenderKey,
    pub scale: f32,
    pub priority: u8,
}

pub struct SearchPageResult {
    pub page_idx: usize,
    pub matches: Vec<Range<usize>>,
    pub has_text: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub struct SearchJobSpec {
    pub path: PathBuf,
    pub generation: u64,
    pub search_id: u64,
    pub query: String,
    pub case_sensitive: bool,
    pub missing_pages: Vec<usize>,
    pub total_pages: usize,
}

pub enum WorkerMsg {
    Meta {
        path: PathBuf,
        generation: u64,
        res: Result<PdfMeta, PdfError>,
    },
    Page {
        path: PathBuf,
        generation: u64,
        key: RenderKey,
        res: Result<ColorImage, String>,
    },
    PageText {
        path: PathBuf,
        generation: u64,
        page_idx: usize,
        res: Result<Arc<PageText>, String>,
    },
    SearchChunk {
        tab_id: u64,
        path: PathBuf,
        generation: u64,
        search_id: u64,
        items: Vec<SearchPageResult>,
        failed: usize,
        scanned: usize,
        total: usize,
        done: bool,
    },
}

#[derive(Clone)]
struct MetaJob {
    path: PathBuf,
    generation: u64,
    ctx: egui::Context,
}

#[derive(Clone)]
struct TabWanted {
    path: PathBuf,
    generation: u64,
    max_side: u32,
    ctx: egui::Context,
    items: Vec<WantedRender>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct ActiveRenderId {
    path: PathBuf,
    generation: u64,
    key: RenderKey,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct ActiveTextId {
    path: PathBuf,
    generation: u64,
    page_idx: usize,
}

#[derive(Clone)]
struct TabWantedText {
    path: PathBuf,
    generation: u64,
    ctx: egui::Context,
    pages: Vec<(usize, u8)>,
}

#[derive(Clone)]
struct ActiveSearch {
    spec: SearchJobSpec,
    cursor: usize,
    ctx: egui::Context,
}

#[derive(Default)]
struct Queue {
    pending_meta: Vec<MetaJob>,
    in_flight_meta: Option<(PathBuf, u64)>,
    wanted_by_tab: FxHashMap<u64, TabWanted>,
    in_flight_render: Option<ActiveRenderId>,
    wanted_text_by_tab: FxHashMap<u64, TabWantedText>,
    in_flight_text: Option<ActiveTextId>,
    active_searches: FxHashMap<u64, ActiveSearch>,
    in_flight_search: Option<(u64, u64)>,
    invalidated: Vec<(PathBuf, u64)>,
    results: Vec<WorkerMsg>,
    memory: FxHashMap<PathBuf, Arc<Vec<u8>>>,
}

struct Shared {
    queue: Mutex<Queue>,
    wake: Condvar,
    busy: AtomicUsize,
    closed: AtomicBool,
}

pub struct PdfWorker {
    shared: Arc<Shared>,
}

impl Drop for PdfWorker {
    fn drop(&mut self) {
        self.shared.closed.store(true, Ordering::Release);
        self.shared.wake.notify_all();
    }
}

impl PdfWorker {
    pub fn spawn() -> Result<Self, std::io::Error> {
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue::default()),
            wake: Condvar::new(),
            busy: AtomicUsize::new(0),
            closed: AtomicBool::new(false),
        });
        let sh = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("iron-sheets-pdf".into())
            .spawn(move || worker_loop(sh))?;
        Ok(Self { shared })
    }

    pub fn set_bytes(&self, path: &Path, bytes: Option<Arc<Vec<u8>>>) {
        let mut q = self.shared.queue.lock();
        match bytes {
            Some(b) => q.memory.insert(path.to_path_buf(), b),
            None => q.memory.remove(path),
        };
    }

    pub fn forget(&self, path: &Path, next_generation: u64) {
        self.set_bytes(path, None);
        self.invalidate(path, next_generation);
    }

    pub fn request_meta(&self, path: &Path, generation: u64, ctx: &egui::Context) {
        let mut q = self.shared.queue.lock();
        if q.in_flight_meta
            .as_ref()
            .is_some_and(|(p, g)| p == path && *g == generation)
        {
            return;
        }
        if q.pending_meta
            .iter()
            .any(|m| m.path == path && m.generation == generation)
        {
            return;
        }
        q.pending_meta.push(MetaJob {
            path: path.to_path_buf(),
            generation,
            ctx: ctx.clone(),
        });
        self.shared.wake.notify_one();
    }

    pub fn sync_wanted(
        &self,
        tab_id: u64,
        path: &Path,
        generation: u64,
        items: Vec<WantedRender>,
        max_side: u32,
        ctx: &egui::Context,
    ) {
        let mut q = self.shared.queue.lock();
        let unchanged = q.wanted_by_tab.get(&tab_id).is_some_and(|cur| {
            cur.path == path && cur.generation == generation && cur.items == items
        });
        if unchanged {
            return;
        }
        let has_work = !items.is_empty();
        if has_work {
            q.wanted_by_tab.insert(
                tab_id,
                TabWanted {
                    path: path.to_path_buf(),
                    generation,
                    max_side,
                    ctx: ctx.clone(),
                    items,
                },
            );
            self.shared.wake.notify_one();
        } else {
            q.wanted_by_tab.remove(&tab_id);
        }
    }

    pub fn clear_tab(&self, tab_id: u64) {
        let mut q = self.shared.queue.lock();
        q.wanted_by_tab.remove(&tab_id);
        q.wanted_text_by_tab.remove(&tab_id);
        q.active_searches.remove(&tab_id);
    }

    pub fn sync_wanted_text(
        &self,
        tab_id: u64,
        path: &Path,
        generation: u64,
        pages: Vec<(usize, u8)>,
        ctx: &egui::Context,
    ) {
        let mut q = self.shared.queue.lock();
        let unchanged = q.wanted_text_by_tab.get(&tab_id).is_some_and(|cur| {
            cur.path == path && cur.generation == generation && cur.pages == pages
        });
        if unchanged {
            return;
        }
        if pages.is_empty() {
            q.wanted_text_by_tab.remove(&tab_id);
        } else {
            q.wanted_text_by_tab.insert(
                tab_id,
                TabWantedText {
                    path: path.to_path_buf(),
                    generation,
                    ctx: ctx.clone(),
                    pages,
                },
            );
            self.shared.wake.notify_one();
        }
    }

    pub fn sync_search(&self, tab_id: u64, spec: Option<SearchJobSpec>, ctx: &egui::Context) {
        let mut q = self.shared.queue.lock();
        match spec {
            None => {
                q.active_searches.remove(&tab_id);
            }
            Some(spec) => {
                let same = q.active_searches.get(&tab_id).is_some_and(|cur| {
                    cur.spec.path == spec.path
                        && cur.spec.generation == spec.generation
                        && cur.spec.search_id == spec.search_id
                });
                if same {
                    return;
                }
                if spec.missing_pages.is_empty() {
                    q.active_searches.remove(&tab_id);
                    return;
                }
                q.active_searches.insert(
                    tab_id,
                    ActiveSearch {
                        spec,
                        cursor: 0,
                        ctx: ctx.clone(),
                    },
                );
                self.shared.wake.notify_one();
            }
        }
    }

    pub fn invalidate(&self, path: &Path, generation: u64) {
        let mut q = self.shared.queue.lock();
        q.pending_meta.retain(|m| m.path != path);
        q.wanted_by_tab.retain(|_, w| w.path != path);
        q.wanted_text_by_tab.retain(|_, w| w.path != path);
        q.active_searches.retain(|_, s| s.spec.path != path);
        q.results.retain(|m| match m {
            WorkerMsg::Meta { path: p, .. }
            | WorkerMsg::Page { path: p, .. }
            | WorkerMsg::PageText { path: p, .. }
            | WorkerMsg::SearchChunk { path: p, .. } => p != path,
        });
        q.invalidated.push((path.to_path_buf(), generation));
        self.shared.wake.notify_one();
    }

    #[cfg(test)]
    pub fn answer(&self, msg: WorkerMsg) {
        self.shared.queue.lock().results.push(msg);
    }

    pub fn drain(&self) -> Vec<WorkerMsg> {
        let mut q = self.shared.queue.lock();
        std::mem::take(&mut q.results)
    }

    pub fn in_flight(&self) -> usize {
        let q = self.shared.queue.lock();
        let mut unique = FxHashSet::default();
        for w in q.wanted_by_tab.values() {
            for item in &w.items {
                let id = ActiveRenderId {
                    path: w.path.clone(),
                    generation: w.generation,
                    key: item.key,
                };
                if q.in_flight_render.as_ref() != Some(&id) {
                    unique.insert(id);
                }
            }
        }
        let mut unique_text = FxHashSet::default();
        for w in q.wanted_text_by_tab.values() {
            for &(page_idx, _) in &w.pages {
                let id = ActiveTextId {
                    path: w.path.clone(),
                    generation: w.generation,
                    page_idx,
                };
                if q.in_flight_text.as_ref() != Some(&id) {
                    unique_text.insert(id);
                }
            }
        }
        let active_search_count = q
            .active_searches
            .values()
            .filter(|s| s.cursor < s.spec.missing_pages.len())
            .count();
        self.shared.busy.load(Ordering::Acquire)
            + q.pending_meta.len()
            + unique.len()
            + unique_text.len()
            + active_search_count
            + usize::from(!q.results.is_empty())
    }
}

enum Work {
    Meta(MetaJob),
    Render {
        path: PathBuf,
        generation: u64,
        item: WantedRender,
        max_side: u32,
        ctx: egui::Context,
    },
    ExtractText {
        path: PathBuf,
        generation: u64,
        page_idx: usize,
        ctx: egui::Context,
    },
    SearchBatch {
        tab_id: u64,
        path: PathBuf,
        generation: u64,
        search_id: u64,
        query: String,
        case_sensitive: bool,
        pages: Vec<usize>,
        scanned: usize,
        total: usize,
        done: bool,
        ctx: egui::Context,
    },
}

struct CachedWorkerDoc {
    path: PathBuf,
    generation: u64,
    pdf: Arc<Pdf>,
    texts: FxHashMap<usize, Box<str>>,
    text_bytes: usize,
}

fn pop_next_work(shared: &Shared, doc_cache: &mut Vec<CachedWorkerDoc>) -> Option<Work> {
    let mut q = shared.queue.lock();
    loop {
        for (p, min_gen) in q.invalidated.drain(..) {
            doc_cache.retain(|d| d.path != p || d.generation >= min_gen);
        }
        if shared.closed.load(Ordering::Acquire) {
            return None;
        }
        if !q.pending_meta.is_empty() {
            let job = q.pending_meta.remove(0);
            q.in_flight_meta = Some((job.path.clone(), job.generation));
            shared.busy.fetch_add(1, Ordering::AcqRel);
            return Some(Work::Meta(job));
        }
        let mut best_render: Option<(u8, bool, usize, u64, usize)> = None;
        for (&tab_id, w) in &q.wanted_by_tab {
            for (idx, item) in w.items.iter().enumerate() {
                let id = ActiveRenderId {
                    path: w.path.clone(),
                    generation: w.generation,
                    key: item.key,
                };
                if q.in_flight_render.as_ref() == Some(&id) {
                    continue;
                }
                let score = (item.key.is_thumb, item.priority, item.key.page_idx);
                let replace = match best_render {
                    None => true,
                    Some((bp, bt, bpage, _, _)) => score < (bt, bp, bpage),
                };
                if replace {
                    best_render = Some((
                        item.priority,
                        item.key.is_thumb,
                        item.key.page_idx,
                        tab_id,
                        idx,
                    ));
                }
            }
        }
        let mut best_text: Option<(u8, usize, u64, usize)> = None;
        for (&tab_id, w) in &q.wanted_text_by_tab {
            for (idx, &(page_idx, prio)) in w.pages.iter().enumerate() {
                let id = ActiveTextId {
                    path: w.path.clone(),
                    generation: w.generation,
                    page_idx,
                };
                if q.in_flight_text.as_ref() == Some(&id) {
                    continue;
                }
                let replace = match best_text {
                    None => true,
                    Some((bp, bpage, _, _)) => (prio, page_idx) < (bp, bpage),
                };
                if replace {
                    best_text = Some((prio, page_idx, tab_id, idx));
                }
            }
        }

        let pick_vis_render =
            best_render.is_some_and(|(prio, is_thumb, _, _, _)| !is_thumb && prio == 0);
        let pick_vis_text = !pick_vis_render && best_text.is_some_and(|(prio, _, _, _)| prio == 0);

        if (pick_vis_render || (!pick_vis_text && best_render.is_some()))
            && let Some((_, _, _, tab_id, idx)) = best_render
        {
            if let Some(w) = q.wanted_by_tab.get_mut(&tab_id) {
                let item = w.items.remove(idx);
                let path = w.path.clone();
                let generation = w.generation;
                let max_side = w.max_side;
                let ctx = w.ctx.clone();
                if w.items.is_empty() {
                    q.wanted_by_tab.remove(&tab_id);
                }
                q.in_flight_render = Some(ActiveRenderId {
                    path: path.clone(),
                    generation,
                    key: item.key,
                });
                shared.busy.fetch_add(1, Ordering::AcqRel);
                return Some(Work::Render {
                    path,
                    generation,
                    item,
                    max_side,
                    ctx,
                });
            }
        }
        if let Some((_, page_idx, tab_id, idx)) = best_text
            && let Some(w) = q.wanted_text_by_tab.get_mut(&tab_id)
        {
            w.pages.remove(idx);
            let path = w.path.clone();
            let generation = w.generation;
            let ctx = w.ctx.clone();
            if w.pages.is_empty() {
                q.wanted_text_by_tab.remove(&tab_id);
            }
            q.in_flight_text = Some(ActiveTextId {
                path: path.clone(),
                generation,
                page_idx,
            });
            shared.busy.fetch_add(1, Ordering::AcqRel);
            return Some(Work::ExtractText {
                path,
                generation,
                page_idx,
                ctx,
            });
        }
        if q.in_flight_search.is_none()
            && let Some(&tab_id) = q
                .active_searches
                .iter()
                .filter(|(_, s)| s.cursor < s.spec.missing_pages.len())
                .map(|(id, _)| id)
                .min()
        {
            let mut remove_after = false;
            let work = q.active_searches.get_mut(&tab_id).map(|s| {
                let start = s.cursor;
                let read = doc_cache
                    .iter()
                    .find(|d| d.path == s.spec.path && d.generation == s.spec.generation);
                let mut unread = 0;
                let batch = s.spec.missing_pages[start..].iter().take_while(|p| {
                    unread += usize::from(read.is_none_or(|d| !d.texts.contains_key(p)));
                    unread <= SEARCH_BATCH_SIZE
                });
                let end = start + batch.count();
                s.cursor = end;
                let done = end >= s.spec.missing_pages.len();
                remove_after = done;
                let already_cached = s
                    .spec
                    .total_pages
                    .saturating_sub(s.spec.missing_pages.len());
                Work::SearchBatch {
                    tab_id,
                    path: s.spec.path.clone(),
                    generation: s.spec.generation,
                    search_id: s.spec.search_id,
                    query: s.spec.query.clone(),
                    case_sensitive: s.spec.case_sensitive,
                    pages: s.spec.missing_pages[start..end].to_vec(),
                    scanned: already_cached + end,
                    total: s.spec.total_pages,
                    done,
                    ctx: s.ctx.clone(),
                }
            });
            if remove_after {
                q.active_searches.remove(&tab_id);
            }
            if let Some(work) = work {
                if let Work::SearchBatch { search_id, .. } = &work {
                    q.in_flight_search = Some((tab_id, *search_id));
                }
                shared.busy.fetch_add(1, Ordering::AcqRel);
                return Some(work);
            }
        }
        shared.wake.wait(&mut q);
    }
}

fn worker_loop(shared: Arc<Shared>) {
    let mut doc_cache: Vec<CachedWorkerDoc> = Vec::new();
    while let Some(work) = pop_next_work(&shared, &mut doc_cache) {
        match work {
            Work::Meta(job) => {
                let (pdf_res, meta_res) = match load_and_parse_pdf(&shared, &job.path) {
                    Ok((pdf, meta)) => (Some(pdf), Ok(meta)),
                    Err(e) => (None, Err(e)),
                };
                if let Some(pdf) = pdf_res {
                    put_doc(
                        &mut doc_cache,
                        job.path.clone(),
                        job.generation,
                        Arc::new(pdf),
                    );
                }
                {
                    let mut q = shared.queue.lock();
                    q.in_flight_meta = None;
                    q.results.push(WorkerMsg::Meta {
                        path: job.path,
                        generation: job.generation,
                        res: meta_res,
                    });
                }
                shared.busy.fetch_sub(1, Ordering::AcqRel);
                crate::platform_egui::wake_root(&job.ctx);
            }
            Work::Render {
                path,
                generation,
                item,
                max_side,
                ctx,
            } => {
                let pdf = match get_or_load_doc(&mut doc_cache, &shared, &path, generation) {
                    Ok(p) => Ok(p),
                    Err(PdfError::Encrypted) => {
                        Err("Password-protected PDFs are not supported".into())
                    }
                    Err(PdfError::Failed(e)) => Err(e),
                };
                let res = match pdf {
                    Ok(pdf) => render_page_image(
                        &pdf,
                        item.key.page_idx,
                        item.scale,
                        item.key.invert,
                        max_side,
                    ),
                    Err(e) => Err(e),
                };
                {
                    let mut q = shared.queue.lock();
                    q.in_flight_render = None;
                    q.results.push(WorkerMsg::Page {
                        path,
                        generation,
                        key: item.key,
                        res,
                    });
                }
                shared.busy.fetch_sub(1, Ordering::AcqRel);
                crate::platform_egui::wake_root(&ctx);
            }
            Work::ExtractText {
                path,
                generation,
                page_idx,
                ctx,
            } => {
                let res = match get_or_load_doc(&mut doc_cache, &shared, &path, generation) {
                    Ok(pdf) => match pdf.pages().get(page_idx) {
                        Some(page) => {
                            let cache = InterpreterCache::new();
                            extract_page_text(page, &cache).map(Arc::new)
                        }
                        None => Err("Page index out of range".into()),
                    },
                    Err(PdfError::Encrypted) => {
                        Err("Password-protected PDFs are not supported".into())
                    }
                    Err(PdfError::Failed(e)) => Err(e),
                };
                {
                    let mut q = shared.queue.lock();
                    q.in_flight_text = None;
                    q.results.push(WorkerMsg::PageText {
                        path,
                        generation,
                        page_idx,
                        res,
                    });
                }
                shared.busy.fetch_sub(1, Ordering::AcqRel);
                crate::platform_egui::wake_root(&ctx);
            }
            Work::SearchBatch {
                tab_id,
                path,
                generation,
                search_id,
                query,
                case_sensitive,
                pages,
                scanned,
                total,
                done,
                ctx,
            } => {
                let asked = pages.len();
                let mut items = Vec::with_capacity(asked);
                if let Ok(pdf) = get_or_load_doc(&mut doc_cache, &shared, &path, generation)
                    && let Some(doc) = doc_cache.last_mut()
                {
                    let cache = InterpreterCache::new();
                    let doc_pages = pdf.pages();
                    for page_idx in pages {
                        let read;
                        let text = if let Some(t) = doc.texts.get(&page_idx) {
                            t
                        } else {
                            let page = doc_pages.get(page_idx);
                            let Some(Ok(pt)) = page.map(|p| extract_page_text(p, &cache)) else {
                                continue;
                            };
                            read = pt.text.into_boxed_str();
                            if doc.text_bytes + read.len() <= MAX_SEARCH_TEXT {
                                doc.text_bytes += read.len();
                                doc.texts.insert(page_idx, read.clone());
                            }
                            &read
                        };
                        items.push(SearchPageResult {
                            page_idx,
                            matches: search_text(text, &query, case_sensitive),
                            has_text: has_text(text),
                        });
                    }
                }
                {
                    let mut q = shared.queue.lock();
                    q.in_flight_search = None;
                    let failed = asked - items.len();
                    q.results.push(WorkerMsg::SearchChunk {
                        tab_id,
                        path,
                        generation,
                        search_id,
                        items,
                        failed,
                        scanned,
                        total,
                        done,
                    });
                }
                shared.busy.fetch_sub(1, Ordering::AcqRel);
                crate::platform_egui::wake_root(&ctx);
            }
        }
    }
}

fn put_doc(cache: &mut Vec<CachedWorkerDoc>, path: PathBuf, generation: u64, pdf: Arc<Pdf>) {
    cache.retain(|d| d.path != path);
    if cache.len() >= WORKER_DOC_CACHE_CAP {
        cache.remove(0);
    }
    cache.push(CachedWorkerDoc {
        path,
        generation,
        pdf,
        texts: FxHashMap::default(),
        text_bytes: 0,
    });
}

fn get_or_load_doc(
    cache: &mut Vec<CachedWorkerDoc>,
    shared: &Shared,
    path: &Path,
    generation: u64,
) -> Result<Arc<Pdf>, PdfError> {
    if let Some(pos) = cache
        .iter()
        .position(|d| d.path == path && d.generation == generation)
    {
        let entry = cache.remove(pos);
        let pdf = Arc::clone(&entry.pdf);
        cache.push(entry);
        return Ok(pdf);
    }
    let (pdf, _) = load_and_parse_pdf(shared, path)?;
    let arc = Arc::new(pdf);
    put_doc(cache, path.to_path_buf(), generation, Arc::clone(&arc));
    Ok(arc)
}

fn load_and_parse_pdf(shared: &Shared, path: &Path) -> Result<(Pdf, PdfMeta), PdfError> {
    if let Some(bytes) = shared.queue.lock().memory.get(path).cloned() {
        return parse_pdf_meta(bytes);
    }
    let meta = std::fs::metadata(path).map_err(|e| PdfError::Failed(e.to_string()))?;
    if !meta.is_file() {
        return Err(PdfError::Failed("Not a file".into()));
    }
    if meta.len() > MAX_PDF_BYTES {
        return Err(PdfError::Failed("PDF file is larger than 256 MB".into()));
    }
    let bytes = std::fs::read(path).map_err(|e| PdfError::Failed(e.to_string()))?;
    parse_pdf_meta(bytes)
}

pub fn parse_pdf_meta(
    bytes: impl Into<hayro::hayro_syntax::PdfData>,
) -> Result<(Pdf, PdfMeta), PdfError> {
    let parsed = catch_unwind(AssertUnwindSafe(|| Pdf::new(bytes)))
        .map_err(|_| PdfError::Failed("PDF parser failed unexpectedly".into()))?;
    match parsed {
        Ok(pdf) => {
            let page_sizes_pt: Vec<[f32; 2]> = pdf
                .pages()
                .iter()
                .map(|p| {
                    let (w, h) = p.render_dimensions();
                    [w.max(1.0), h.max(1.0)]
                })
                .collect();
            if page_sizes_pt.is_empty() {
                return Err(PdfError::Failed("PDF contains no pages".into()));
            }
            Ok((pdf, PdfMeta { page_sizes_pt }))
        }
        Err(LoadPdfError::Decryption(_)) => Err(PdfError::Encrypted),
        Err(LoadPdfError::Invalid) => Err(PdfError::Failed("Invalid or corrupted PDF file".into())),
    }
}

pub fn render_page_image(
    pdf: &Pdf,
    page_idx: usize,
    scale: f32,
    invert: bool,
    max_side: u32,
) -> Result<ColorImage, String> {
    let res = catch_unwind(AssertUnwindSafe(|| {
        let page = pdf
            .pages()
            .get(page_idx)
            .ok_or_else(|| "Page index out of range".to_string())?;
        let (pw_pt, ph_pt) = page.render_dimensions();
        let (pw_pt, ph_pt) = (pw_pt.max(1.0), ph_pt.max(1.0));
        let side_cap = (max_side.clamp(64, MAX_RENDER_SIDE as u32)) as f32;
        let eff_scale = scale
            .min(side_cap / pw_pt)
            .min(side_cap / ph_pt)
            .min((MAX_RENDER_PIXELS / (pw_pt * ph_pt)).sqrt())
            .max(0.05);
        let w = (pw_pt * eff_scale).round().clamp(1.0, side_cap) as u16;
        let h = (ph_pt * eff_scale).round().clamp(1.0, side_cap) as u16;
        let render_settings = RenderSettings {
            x_scale: f32::from(w) / pw_pt,
            y_scale: f32::from(h) / ph_pt,
            width: Some(w),
            height: Some(h),
            bg_color: WHITE,
        };
        let interpreter_settings = InterpreterSettings::default();
        let cache = RenderCache::new();
        let pixmap = render(page, &cache, &interpreter_settings, &render_settings);
        let pw = pixmap.width() as usize;
        let ph = pixmap.height() as usize;
        let mut rgba = pixmap.data_as_u8_slice().to_vec();
        if invert {
            for px in rgba.as_chunks_mut::<4>().0 {
                px[0] = 255 - px[0];
                px[1] = 255 - px[1];
                px[2] = 255 - px[2];
            }
        }
        Ok(ColorImage::from_rgba_unmultiplied([pw, ph], &rgba))
    }));
    match res {
        Ok(inner) => inner,
        Err(_) => Err("PDF page renderer failed unexpectedly".into()),
    }
}

#[cfg(test)]
pub(crate) fn test_pdf_bytes(pages: &[(&str, (f32, f32, f32))], size_pt: [f32; 2]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets = Vec::new();
    let w = size_pt[0];
    let h = size_pt[1];

    offsets.push(out.len());
    out.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");

    let kids: String = (0..pages.len())
        .map(|i| format!("{} 0 R", 4 + i * 2))
        .collect::<Vec<_>>()
        .join(" ");
    offsets.push(out.len());
    out.extend_from_slice(
        format!(
            "2 0 obj\n<< /Type /Pages /Kids [{kids}] /Count {} >>\nendobj\n",
            pages.len()
        )
        .as_bytes(),
    );

    offsets.push(out.len());
    out.extend_from_slice(
        b"3 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n",
    );

    for (i, (title, (r, g, b))) in pages.iter().enumerate() {
        let page_id = 4 + i * 2;
        let stream_id = page_id + 1;
        offsets.push(out.len());
        out.extend_from_slice(
            format!(
                "{page_id} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Resources << /Font << /F1 3 0 R >> >> /Contents {stream_id} 0 R >>\nendobj\n"
            )
            .as_bytes(),
        );
        let esc = title
            .replace('\\', "\\\\")
            .replace('(', "\\(")
            .replace(')', "\\)");
        let stream = format!(
            "{r:.2} {g:.2} {b:.2} rg 40 {y_box:.1} {box_w:.1} 90 re f \
             0.15 0.15 0.15 RG 2 w 30 30 {frame_w:.1} {frame_h:.1} re S \
             0 0 0 rg BT /F1 26 Tf 56 {y_title:.1} Td ({esc}) Tj ET \
             BT /F1 16 Tf 56 {y_sub:.1} Td (Page {} of {}) Tj ET",
            i + 1,
            pages.len(),
            y_box = h - 130.0,
            box_w = w - 80.0,
            frame_w = w - 60.0,
            frame_h = h - 60.0,
            y_title = h - 95.0,
            y_sub = h - 180.0,
        );
        offsets.push(out.len());
        out.extend_from_slice(
            format!(
                "{stream_id} 0 obj\n<< /Length {} >>\nstream\n{stream}\nendstream\nendobj\n",
                stream.len()
            )
            .as_bytes(),
        );
    }

    let xref_pos = out.len();
    let count = offsets.len() + 1;
    out.extend_from_slice(format!("xref\n0 {count}\n0000000000 65535 f \n").as_bytes());
    for off in offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n")
            .as_bytes(),
    );
    out
}

#[cfg(test)]
pub(crate) fn encrypted_test_pdf_bytes() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets = Vec::new();
    offsets.push(out.len());
    out.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    offsets.push(out.len());
    out.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");
    offsets.push(out.len());
    out.extend_from_slice(
        b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>\nendobj\n",
    );
    offsets.push(out.len());
    out.extend_from_slice(
        b"4 0 obj\n<< /Filter /Standard /V 1 /R 2 /O (00000000000000000000000000000000) /U (00000000000000000000000000000000) /P -4 >>\nendobj\n",
    );
    let xref_pos = out.len();
    out.extend_from_slice(b"xref\n0 5\n0000000000 65535 f \n");
    for off in offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size 5 /Root 1 0 R /Encrypt 4 0 R /ID [<0123456789ABCDEF><0123456789ABCDEF>] >>\nstartxref\n{xref_pos}\n%%EOF\n"
        )
        .as_bytes(),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multipage_pdf_and_renders_normal_and_inverted() {
        let bytes = test_pdf_bytes(
            &[
                ("First Page", (0.2, 0.5, 0.9)),
                ("Second Page", (0.9, 0.3, 0.2)),
                ("Third Page", (0.2, 0.8, 0.4)),
            ],
            [612.0, 792.0],
        );
        let (pdf, meta) = parse_pdf_meta(bytes).expect("valid test pdf");
        assert_eq!(meta.page_sizes_pt, vec![[612.0, 792.0]; 3]);

        let img = render_page_image(&pdf, 0, 1.0, false, 4096).expect("render page 0");
        assert_eq!(img.resolution(), [612, 792]);
        let bg = img.pixels()[0];
        assert_eq!(bg.r(), 255);
        assert_eq!(bg.g(), 255);
        assert_eq!(bg.b(), 255);
        assert!(
            img.pixels()
                .iter()
                .any(|p| p.b() > p.r().saturating_add(80))
        );

        let inv = render_page_image(&pdf, 0, 1.0, true, 4096).expect("render inverted page 0");
        let inv_bg = inv.pixels()[0];
        assert_eq!(inv_bg.r(), 0);
        assert_eq!(inv_bg.g(), 0);
        assert_eq!(inv_bg.b(), 0);
    }

    #[test]
    fn detects_encrypted_and_corrupt_pdfs() {
        assert_eq!(
            parse_pdf_meta(encrypted_test_pdf_bytes()).err(),
            Some(PdfError::Encrypted)
        );
        assert!(matches!(
            parse_pdf_meta(b"not a pdf at all".to_vec()),
            Err(PdfError::Failed(_))
        ));
    }

    #[test]
    fn a_second_search_reads_no_page_again() {
        let pages: Vec<(String, _)> = (0..30)
            .map(|i| (format!("Title {i}"), (0.5, 0.5, 0.5)))
            .collect();
        let pages: Vec<_> = pages.iter().map(|(t, c)| (t.as_str(), *c)).collect();
        let worker = PdfWorker::spawn().expect("worker");
        let path = Path::new("book.pdf");
        let bytes = Arc::new(test_pdf_bytes(&pages, [612.0, 792.0]));
        worker.set_bytes(path, Some(bytes));
        let ctx = egui::Context::default();
        let chunks = |search_id, query: &str| {
            let spec = SearchJobSpec {
                path: path.into(),
                generation: 1,
                search_id,
                query: query.into(),
                case_sensitive: false,
                missing_pages: (0..30).collect(),
                total_pages: 30,
            };
            worker.sync_search(7, Some(spec), &ctx);
            let begun = std::time::Instant::now();
            let (mut found, mut chunks) = (0, 0);
            loop {
                assert!(begun.elapsed().as_secs() < 60, "search did not finish");
                for m in worker.drain() {
                    if let WorkerMsg::SearchChunk { items, done, .. } = m {
                        found += items.iter().map(|i| i.matches.len()).sum::<usize>();
                        chunks += 1;
                        if done {
                            return (found, chunks);
                        }
                    }
                }
                std::thread::yield_now();
            }
        };
        assert_eq!(chunks(1, "title"), (30, 8), "four pages at a time");
        assert_eq!(chunks(2, "title 2"), (11, 1), "from the text read before");
    }
}
