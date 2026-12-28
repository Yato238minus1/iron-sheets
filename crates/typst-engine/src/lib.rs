#![cfg_attr(
    not(test),
    warn(
        clippy::dbg_macro,
        clippy::expect_used,
        clippy::todo,
        clippy::unchecked_time_subtraction,
        clippy::undocumented_unsafe_blocks,
        clippy::unwrap_used
    )
)]

mod anchors;
mod complete;
mod doc;
mod export;
mod highlight;
mod ide;
mod latex;
mod lru;
mod math;
mod math_hl;
mod shared;
mod symbols;
mod tolatex;
mod worker;
mod world;

use std::any::Any;
use std::collections::VecDeque;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex, Once, OnceLock};
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::doc::{Good, Input};
use crate::lru::Lru;
use crate::math::MathJob;
use crate::shared::Shared;
use crate::world::DocFiles;

pub use crate::complete::{MathCompletion, math_completions};
pub use crate::highlight::{IncrementalTypstHighlighter, highlight, in_math};
pub use crate::ide::{FOLDER, IdeAnswer, IdeAsk, IdeItem, IdeReply, IdeRequest};
pub use crate::latex::{latex_command, latex_for, latex_symbol_char, latex_to_typst};
pub use crate::math_hl::math_tokens;
pub use crate::shared::EMBEDDED_FONTS;
pub use crate::symbols::symbols;
pub use crate::tolatex::typst_math_to_latex;
pub use crate::world::{Stamp, file_stamp};

#[doc(hidden)]
pub mod internals {
    pub use crate::math::{MathJob, render_batch, render_one};
    pub use crate::shared::Shared;
}

pub struct EngineConfig {
    pub system_fonts: bool,
    pub notify: Arc<dyn Fn() + Send + Sync>,
}

#[derive(Clone, Debug)]
pub struct MathRequest<'a> {
    pub source: &'a str,
    pub display: bool,
    pub font_size_pt: f32,
    pub color: [u8; 4],
    pub pixels_per_pt: f32,
    pub latex: bool,
}

#[derive(Clone, Debug)]
pub enum MathState {
    Pending,
    Ready(Arc<MathImage>),
    Error(Arc<str>),
}

#[derive(Clone)]
pub struct MathImage {
    pub key: u64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub size_pt: [f32; 2],
    pub baseline_pt: f32,
    pub glyphs: Vec<MathGlyph>,
    pub glyph_text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MathGlyph {
    pub rect: [f32; 4],
    pub range: std::ops::Range<usize>,
}

impl fmt::Debug for MathImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MathImage")
            .field("key", &self.key)
            .field("size_px", &(self.width, self.height))
            .field("size_pt", &self.size_pt)
            .field("baseline_pt", &self.baseline_pt)
            .finish_non_exhaustive()
    }
}

pub type DocId = u64;

#[derive(Clone, Debug, PartialEq)]
pub enum ExportFormat {
    Pdf {
        standard: Option<PdfStandardChoice>,
        pages: Option<(u32, u32)>,
    },
    Png {
        ppi: f32,
        pages: Option<(u32, u32)>,
    },
    Svg {
        merged: bool,
        pages: Option<(u32, u32)>,
    },
    Html,
    Markdown,
    Text,
}

pub type WriteFile = Arc<dyn Fn(&Path, &[u8]) -> std::io::Result<()> + Send + Sync>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportError {
    pub reason: Option<String>,
    pub written: usize,
    pub files: usize,
}

impl ExportFormat {
    pub fn extension(&self) -> &'static str {
        match self {
            ExportFormat::Pdf { .. } => "pdf",
            ExportFormat::Png { .. } => "png",
            ExportFormat::Svg { .. } => "svg",
            ExportFormat::Html => "html",
            ExportFormat::Markdown => "md",
            ExportFormat::Text => "txt",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PdfStandardChoice {
    A1b,
    A2b,
    A2u,
    A3b,
    A3u,
    A4,
    Ua1,
}

#[derive(Clone, Debug)]
pub struct DocSnapshot {
    pub version: u64,
    pub ok: bool,
    pub pages: Vec<[f32; 2]>,
    pub diagnostics: Vec<Diagnostic>,
    pub anchors: Vec<Anchor>,
    pub anchors_version: u64,
    pub layout: u64,
    pub anchors_ms: f32,
    pub files: Arc<FxHashMap<PathBuf, Vec<Vec<Anchor>>>>,
    pub stamps: Arc<FxHashMap<PathBuf, Option<Stamp>>>,
    pub no_main: bool,
    pub compile_ms: f32,
}

#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub error: bool,
    pub message: String,
    pub hints: Vec<String>,
    pub file: Option<PathBuf>,
    pub line: u32,
    pub column: u32,
}

impl Diagnostic {
    fn plain(message: String) -> Diagnostic {
        Diagnostic {
            error: true,
            message,
            hints: Vec::new(),
            file: None,
            line: 0,
            column: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Anchor {
    pub line: u32,
    pub last: u32,
    pub page: u32,
    pub y_pt: f32,
    pub end_page: u32,
    pub end_y_pt: f32,
    pub flow: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceTarget {
    Main {
        line: u32,
        column: u32,
    },
    File {
        path: PathBuf,
        line: u32,
        column: u32,
    },
    Outside(String),
    Nothing,
}

#[derive(Clone, Debug)]
pub enum PageState {
    Pending,
    Ready(Arc<PageImage>),
}

#[derive(Clone)]
pub struct PageImage {
    pub version: u64,
    pub layout: u64,
    pub page: u32,
    pub pixels_per_pt: f32,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl fmt::Debug for PageImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PageImage")
            .field("version", &self.version)
            .field("page", &self.page)
            .field("size_px", &(self.width, self.height))
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug)]
pub struct SymbolInfo {
    pub name: String,
    pub value: String,
    pub ch: Option<char>,
    pub deprecated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TypTok {
    Text,
    Comment,
    Punct,
    Escape,
    Strong,
    Emph,
    Link,
    Raw,
    Label,
    Ref,
    Heading,
    ListMarker,
    MathDelim,
    MathOp,
    Keyword,
    Operator,
    Number,
    String,
    Function,
    Interpolated,
    Error,
}

pub(crate) fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic".to_string()
    }
}

const MATH_CACHE_BYTES: usize = 64 * 1024 * 1024;
const PAGE_CACHE_BYTES: usize = 256 * 1024 * 1024;
const MATH_QUEUE_CAP: usize = 1024;
const PAGE_QUEUE_CAP: usize = 64;
const MATH_BATCH: usize = 1;
const RENDER_THREADS: usize = 2;
const FONT_WAIT: Duration = Duration::from_millis(300);

type PageKey = (DocId, u32, u32);

struct CachedPage {
    image: Arc<PageImage>,
    generation: u64,
}

struct DocEntry {
    instance: u64,
    pending: Option<(u64, Arc<Input>)>,
    last_input: Option<Arc<Input>>,
    compiling: bool,
    snapshot: Option<Arc<DocSnapshot>>,
    good: Option<Arc<Good>>,
    files: Arc<DocFiles>,
    sources: FxHashMap<typst::syntax::FileId, typst::syntax::Source>,
    epoch: u64,
    fonts_gen: u64,
}

enum Action {
    Jump {
        id: DocId,
        click: u64,
        page: u32,
        x: f32,
        y: f32,
    },
    Export {
        id: DocId,
        out: PathBuf,
        format: ExportFormat,
        write: WriteFile,
        stops: usize,
    },
    Pdf {
        id: DocId,
    },
}

pub type PdfBytes = (u64, Result<Arc<Vec<u8>>, Arc<str>>);

struct Docs {
    map: FxHashMap<DocId, DocEntry>,
    seq: u64,
    instances: u64,
    generation: u64,
    pages: Lru<PageKey, CachedPage>,
    page_pending: FxHashSet<PageKey>,
    page_queue: VecDeque<PageKey>,
    page_failed: FxHashSet<(PageKey, u64)>,
    actions: VecDeque<Action>,
    jumps: FxHashMap<DocId, (u64, SourceTarget)>,
    clicks: u64,
    exports: FxHashMap<DocId, Result<PathBuf, ExportError>>,
    pdfs: FxHashMap<DocId, PdfBytes>,
    pdf_pending: FxHashSet<DocId>,
    all_closed: bool,
    ide_queue: VecDeque<(DocId, u64, Box<IdeRequest>)>,
    ide_seq: u64,
    ide_latest: FxHashMap<DocId, u64>,
    ide: FxHashMap<DocId, IdeReply>,
    ide_cache: FxHashMap<DocId, ide::IdeCache>,
}

enum MathEntry {
    Ready(Arc<MathImage>),
    Error(Arc<str>),
}

struct MathQ {
    cache: Lru<u64, MathEntry>,
    pending: FxHashSet<u64>,
    queue: VecDeque<(u64, MathJob)>,
}

struct Inner {
    cfg: EngineConfig,
    shared: OnceLock<Arc<Shared>>,
    shared_init: StdMutex<()>,
    fonts_once: Once,
    fonts_done: Mutex<bool>,
    cv_fonts: Condvar,
    warm_once: Once,
    warming_lib: AtomicBool,
    docs_started: Once,
    render_started: Once,
    ide_started: Once,
    math_started: Once,
    shutdown: AtomicBool,
    docs: Mutex<Docs>,
    cv_compile: Condvar,
    cv_render: Condvar,
    cv_ide: Condvar,
    math: Mutex<MathQ>,
    cv_math: Condvar,
    evict_counter: AtomicUsize,
    html_compiles: AtomicUsize,
    cache_clears: AtomicUsize,
    compiles: AtomicUsize,
    export_stops: AtomicUsize,
    writing: Mutex<()>,
}

impl Inner {
    fn notify(&self) {
        (self.cfg.notify)();
    }

    fn shared(self: &Arc<Self>) -> Arc<Shared> {
        match self.shared.get() {
            Some(shared) => shared.clone(),
            None => {
                let _guard = self
                    .shared_init
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                self.shared.get_or_init(|| Arc::new(Shared::new())).clone()
            }
        }
    }

    fn start_fonts(self: &Arc<Self>) {
        if !self.cfg.system_fonts {
            return;
        }
        let inner = self.clone();
        self.fonts_once.call_once(move || {
            let spawned = std::thread::Builder::new()
                .name("typst-fonts".into())
                .spawn(move || {
                    let system = catch_unwind(AssertUnwindSafe(Shared::scan_system_fonts))
                        .unwrap_or_default();
                    let _ = catch_unwind(AssertUnwindSafe(|| {
                        inner.shared().install_system_fonts(system);
                    }));
                    inner.requeue_all_documents();
                    *inner.fonts_done.lock() = true;
                    inner.cv_fonts.notify_all();
                    inner.notify();
                });
            if spawned.is_err() {
                *self.fonts_done.lock() = true;
            }
        });
    }

    fn wait_fonts(&self, max: Duration) {
        let deadline = Instant::now() + max;
        let mut done = self.fonts_done.lock();
        while !*done {
            if self.cv_fonts.wait_until(&mut done, deadline).timed_out() {
                break;
            }
        }
    }

    fn requeue_all_documents(&self) {
        let generation = self.shared.get().map_or(0, |s| s.fonts().generation);
        {
            let mut guard = self.docs.lock();
            let docs = &mut *guard;
            for entry in docs.map.values_mut() {
                if entry.pending.is_none()
                    && entry.fonts_gen < generation
                    && let Some(input) = entry.last_input.clone()
                {
                    docs.seq += 1;
                    entry.pending = Some((docs.seq, input));
                }
            }
        }
        self.cv_compile.notify_all();
    }

    fn evict_cache(&self, every: usize, max_age: usize) {
        if self.evict_counter.fetch_add(1, Ordering::Relaxed) % every == every - 1 {
            comemo::evict(max_age);
        }
    }
}

pub struct Engine {
    inner: Arc<Inner>,
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.inner.shutdown.store(true, Ordering::SeqCst);
        drop(self.inner.docs.lock());
        drop(self.inner.math.lock());
        self.inner.cv_compile.notify_all();
        self.inner.cv_render.notify_all();
        self.inner.cv_ide.notify_all();
        self.inner.cv_math.notify_all();
    }
}

fn spawn(name: &str, f: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().name(name.to_string()).spawn(f);
}

impl Engine {
    pub fn new(config: EngineConfig) -> Engine {
        let config_fonts = config.system_fonts;
        Engine {
            inner: Arc::new(Inner {
                cfg: config,
                shared: OnceLock::new(),
                shared_init: StdMutex::new(()),
                fonts_once: Once::new(),
                fonts_done: Mutex::new(!config_fonts),
                cv_fonts: Condvar::new(),
                warm_once: Once::new(),
                warming_lib: AtomicBool::new(false),
                docs_started: Once::new(),
                render_started: Once::new(),
                ide_started: Once::new(),
                math_started: Once::new(),
                shutdown: AtomicBool::new(false),
                docs: Mutex::new(Docs {
                    map: FxHashMap::default(),
                    seq: 0,
                    instances: 0,
                    generation: 0,
                    pages: Lru::new(PAGE_CACHE_BYTES),
                    page_pending: FxHashSet::default(),
                    page_queue: VecDeque::new(),
                    page_failed: FxHashSet::default(),
                    actions: VecDeque::new(),
                    jumps: FxHashMap::default(),
                    clicks: 0,
                    exports: FxHashMap::default(),
                    pdfs: FxHashMap::default(),
                    pdf_pending: FxHashSet::default(),
                    all_closed: false,
                    ide_queue: VecDeque::new(),
                    ide_seq: 0,
                    ide_latest: FxHashMap::default(),
                    ide: FxHashMap::default(),
                    ide_cache: FxHashMap::default(),
                }),
                cv_compile: Condvar::new(),
                cv_render: Condvar::new(),
                cv_ide: Condvar::new(),
                math: Mutex::new(MathQ {
                    cache: Lru::new(MATH_CACHE_BYTES),
                    pending: FxHashSet::default(),
                    queue: VecDeque::new(),
                }),
                cv_math: Condvar::new(),
                evict_counter: AtomicUsize::new(0),
                html_compiles: AtomicUsize::new(0),
                cache_clears: AtomicUsize::new(0),
                compiles: AtomicUsize::new(0),
                export_stops: AtomicUsize::new(0),
                writing: Mutex::new(()),
            }),
        }
    }

    pub fn warm(&self) {
        self.inner.start_fonts();
        let inner = self.inner.clone();
        self.inner.warm_once.call_once(|| {
            inner.warming_lib.store(true, Ordering::Release);
            spawn("typst-warm", move || {
                let _ = catch_unwind(AssertUnwindSafe(|| drop(inner.shared())));
                inner.warming_lib.store(false, Ordering::Release);
                inner.notify();
            });
        });
    }

    pub fn warming(&self) -> Option<&'static str> {
        let i = &self.inner;
        if i.warming_lib.load(Ordering::Acquire) && i.shared.get().is_none() {
            Some("Loading Typst library…")
        } else if i.fonts_once.is_completed() && !*i.fonts_done.lock() {
            Some("Loading Typst fonts…")
        } else {
            None
        }
    }

    pub fn maths_pending(&self) -> usize {
        self.inner.math.lock().pending.len()
    }

    pub fn compiles_pending(&self) -> usize {
        self.inner
            .docs
            .lock()
            .map
            .values()
            .filter(|e| e.pending.is_some() || e.compiling)
            .count()
    }

    fn start_docs(&self) {
        self.warm();
        self.inner.docs_started.call_once(|| {
            let inner = self.inner.clone();
            spawn("typst-compile", move || worker::compile_worker(inner));
        });
    }

    fn start_render(&self) {
        self.inner.render_started.call_once(|| {
            for i in 0..RENDER_THREADS {
                let inner = self.inner.clone();
                spawn(&format!("typst-render-{i}"), move || {
                    worker::render_worker(inner);
                });
            }
        });
    }

    fn start_math(&self) {
        self.warm();
        self.inner.math_started.call_once(|| {
            let cpus = std::thread::available_parallelism().map_or(2, std::num::NonZero::get);
            let threads = cpus.saturating_sub(1).clamp(2, 4);
            for i in 0..threads {
                let inner = self.inner.clone();
                spawn(&format!("typst-math-{i}"), move || {
                    worker::math_worker(inner);
                });
            }
        });
    }

    pub fn math(&self, req: &MathRequest) -> MathState {
        let key = math_key(req);
        let mut q = self.inner.math.lock();
        match q.cache.get(&key) {
            Some(MathEntry::Ready(img)) => return MathState::Ready(img.clone()),
            Some(MathEntry::Error(msg)) => return MathState::Error(msg.clone()),
            None => {}
        }
        if q.pending.contains(&key) {
            bump(&mut q.queue, key);
            return MathState::Pending;
        }
        q.pending.insert(key);
        q.queue.push_back((
            key,
            MathJob {
                source: req.source.to_string(),
                display: req.display,
                font_size_pt: req.font_size_pt,
                color: req.color,
                pixels_per_pt: req.pixels_per_pt,
                latex: req.latex,
            },
        ));
        while q.queue.len() > MATH_QUEUE_CAP {
            if let Some((old, _)) = q.queue.pop_front() {
                q.pending.remove(&old);
            }
        }
        drop(q);
        self.start_math();
        self.inner.cv_math.notify_one();
        MathState::Pending
    }

    pub fn check_equations(&self, eqs: &[&str]) -> Vec<bool> {
        if eqs.is_empty() {
            return Vec::new();
        }
        math::check_equations(&self.inner.shared(), eqs)
    }

    pub fn set_document(
        &self,
        id: DocId,
        path: Option<PathBuf>,
        root: Option<PathBuf>,
        text: String,
        version: u64,
    ) {
        self.set_document_files(id, path, root, Some(text), version, Vec::new());
    }

    pub fn set_document_files(
        &self,
        id: DocId,
        path: Option<PathBuf>,
        root: Option<PathBuf>,
        text: Option<String>,
        version: u64,
        files: Vec<(PathBuf, String)>,
    ) {
        let input = Arc::new(Input {
            path,
            root,
            text,
            version,
            files,
        });
        {
            let mut docs = self.inner.docs.lock();
            let docs = &mut *docs;
            docs.seq += 1;
            let seq = docs.seq;
            docs.instances += 1;
            let instance = docs.instances;
            let entry = docs.map.entry(id).or_insert_with(|| DocEntry {
                instance,
                pending: None,
                last_input: None,
                compiling: false,
                snapshot: None,
                good: None,
                files: Arc::new(DocFiles::default()),
                sources: FxHashMap::default(),
                epoch: 0,
                fonts_gen: 0,
            });
            entry.last_input = Some(input.clone());
            entry.pending = Some((seq, input));
        }
        self.start_docs();
        self.inner.cv_compile.notify_one();
    }

    pub fn close_document(&self, id: DocId) {
        let mut docs = self.inner.docs.lock();
        if docs.map.remove(&id).is_some() && docs.map.is_empty() {
            docs.all_closed = true;
            self.inner.cv_compile.notify_one();
        }
        docs.pages.retain(|k| k.0 != id);
        docs.page_queue.retain(|k| k.0 != id);
        docs.page_pending.retain(|k| k.0 != id);
        docs.page_failed.retain(|(k, _)| k.0 != id);
        docs.actions.retain(|a| match a {
            Action::Jump { id: i, .. } | Action::Export { id: i, .. } | Action::Pdf { id: i } => {
                *i != id
            }
        });
        docs.ide_queue.retain(|q| q.0 != id);
        docs.ide_latest.remove(&id);
        docs.ide.remove(&id);
        docs.ide_cache.remove(&id);
        docs.jumps.remove(&id);
        docs.exports.remove(&id);
        docs.pdfs.remove(&id);
        docs.pdf_pending.remove(&id);
    }

    pub fn document(&self, id: DocId) -> Option<Arc<DocSnapshot>> {
        self.inner.docs.lock().map.get(&id)?.snapshot.clone()
    }

    pub fn page(&self, id: DocId, page: u32, pixels_per_pt: f32) -> PageState {
        let mut ppp = if pixels_per_pt.is_finite() {
            pixels_per_pt.clamp(0.1, 8.0)
        } else {
            1.0
        };
        let mut docs = self.inner.docs.lock();
        let docs = &mut *docs;
        let Some(good) = docs.map.get(&id).and_then(|e| e.good.clone()) else {
            return PageState::Pending;
        };
        let Some(size) = good.pages.get(page as usize) else {
            return PageState::Pending;
        };
        let area = f64::from(size[0].max(1.0)) * f64::from(size[1].max(1.0));
        let max_ppp = (48.0e6 / area).sqrt() as f32;
        if ppp > max_ppp {
            ppp = max_ppp.max(0.01);
        }
        let key: PageKey = (id, page, ppp.to_bits());
        let mut stale = None;
        if let Some(cached) = docs.pages.get(&key) {
            if cached.generation == good.generation {
                return PageState::Ready(cached.image.clone());
            }
            stale = Some(cached.image.clone());
        }
        if !docs.page_failed.contains(&(key, good.generation)) && docs.page_pending.insert(key) {
            docs.page_queue.push_back(key);
            while docs.page_queue.len() > PAGE_QUEUE_CAP {
                if let Some(old) = docs.page_queue.pop_front() {
                    docs.page_pending.remove(&old);
                }
            }
            self.start_render();
            self.inner.cv_render.notify_one();
        }
        match stale {
            Some(image) => PageState::Ready(image),
            None => PageState::Pending,
        }
    }

    pub fn jump_from_click(&self, id: DocId, page: u32, x_pt: f32, y_pt: f32) -> u64 {
        let mut docs = self.inner.docs.lock();
        docs.clicks += 1;
        let click = docs.clicks;
        docs.actions.push_back(Action::Jump {
            id,
            click,
            page,
            x: x_pt,
            y: y_pt,
        });
        drop(docs);
        self.start_render();
        self.inner.cv_render.notify_one();
        click
    }

    pub fn take_jump(&self, id: DocId, click: u64) -> Option<SourceTarget> {
        let mut docs = self.inner.docs.lock();
        if docs.jumps.get(&id)?.0 != click {
            return None;
        }
        docs.jumps.remove(&id).map(|j| j.1)
    }

    pub fn ide(&self, id: DocId, req: IdeRequest) {
        {
            let mut docs = self.inner.docs.lock();
            let docs = &mut *docs;
            docs.ide_queue.retain(|q| q.0 != id);
            docs.ide_seq += 1;
            let seq = docs.ide_seq;
            docs.ide_latest.insert(id, seq);
            docs.ide.remove(&id);
            docs.ide_queue.push_back((id, seq, Box::new(req)));
        }
        self.warm();
        self.inner.ide_started.call_once(|| {
            let inner = self.inner.clone();
            spawn("typst-ide", move || worker::ide_worker(inner));
        });
        self.inner.cv_ide.notify_one();
    }

    pub fn take_ide(&self, id: DocId) -> Option<IdeReply> {
        self.inner.docs.lock().ide.remove(&id)
    }

    pub fn export_pdf(&self, id: DocId, out: PathBuf, write: WriteFile) {
        self.export(
            id,
            out,
            ExportFormat::Pdf {
                standard: None,
                pages: None,
            },
            write,
        );
    }

    pub fn export(&self, id: DocId, out: PathBuf, format: ExportFormat, write: WriteFile) {
        let stops = self.inner.export_stops.load(Ordering::SeqCst);
        self.inner.docs.lock().actions.push_back(Action::Export {
            id,
            out,
            format,
            write,
            stops,
        });
        self.start_render();
        self.inner.cv_render.notify_one();
    }

    pub fn cancel_exports(&self) {
        self.inner.export_stops.fetch_add(1, Ordering::SeqCst);
    }

    pub fn finish_exports(&self, max: Duration) {
        self.cancel_exports();
        drop(self.inner.writing.try_lock_for(max));
    }

    #[doc(hidden)]
    pub fn compiles(&self) -> usize {
        self.inner.compiles.load(Ordering::Relaxed)
    }

    #[doc(hidden)]
    pub fn cache_clears(&self) -> usize {
        self.inner.cache_clears.load(Ordering::Relaxed)
    }

    #[doc(hidden)]
    pub fn html_compiles(&self) -> usize {
        self.inner.html_compiles.load(Ordering::Relaxed)
    }

    pub fn pdf(&self, id: DocId) -> Option<PdfBytes> {
        let mut docs = self.inner.docs.lock();
        let docs = &mut *docs;
        let layout = docs.map.get(&id)?.good.as_ref()?.generation;
        let current = docs.pdfs.get(&id).is_some_and(|p| p.0 == layout);
        if !current && docs.pdf_pending.insert(id) {
            docs.actions.push_back(Action::Pdf { id });
            self.start_render();
            self.inner.cv_render.notify_one();
        }
        docs.pdfs.get(&id).cloned()
    }

    pub fn take_export_result(&self, id: DocId) -> Option<Result<PathBuf, ExportError>> {
        self.inner.docs.lock().exports.remove(&id)
    }
}

fn bump(queue: &mut VecDeque<(u64, MathJob)>, key: u64) {
    if let Some(i) = queue.iter().rposition(|(k, _)| *k == key)
        && i + 1 < queue.len()
        && let Some(job) = queue.remove(i)
    {
        queue.push_back(job);
    }
}

fn math_key(req: &MathRequest) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    req.source.hash(&mut h);
    req.display.hash(&mut h);
    req.latex.hash(&mut h);
    req.font_size_pt.to_bits().hash(&mut h);
    req.color.hash(&mut h);
    req.pixels_per_pt.to_bits().hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job() -> MathJob {
        MathJob {
            source: String::new(),
            display: false,
            font_size_pt: 10.0,
            color: [0; 4],
            pixels_per_pt: 1.0,
            latex: false,
        }
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn fonts_that_arrive_late_replace_pages_and_pdf_of_the_same_text() {
        let engine = Engine::new(EngineConfig {
            notify: Arc::new(|| {}),
            system_fonts: false,
        });
        let wait = |after: u64| {
            let start = Instant::now();
            loop {
                let snap = engine.document(1).filter(|s| s.layout > after);
                let pdf = engine.pdf(1);
                if let (Some(s), Some((of, _))) = (snap, pdf)
                    && of == s.layout
                    && let PageState::Ready(img) = engine.page(1, 0, 1.0)
                    && img.layout == of
                {
                    return s;
                }
                assert!(start.elapsed() < Duration::from_secs(60), "no new layout");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        engine.set_document(1, None, None, "Text".to_string(), 4);
        let first = wait(0);
        engine.inner.shared().install_system_fonts(Vec::new());
        engine.inner.requeue_all_documents();
        let second = wait(first.layout);
        assert_eq!((first.version, second.version), (4, 4));
    }

    #[test]
    fn asking_again_moves_a_queued_formula_to_the_worker_end() {
        let mut q: VecDeque<(u64, MathJob)> = (1..=4).map(|k| (k, job())).collect();
        bump(&mut q, 1);
        assert_eq!(q.iter().map(|(k, _)| *k).collect::<Vec<_>>(), [2, 3, 4, 1]);
        bump(&mut q, 1);
        bump(&mut q, 99);
        assert_eq!(q.iter().map(|(k, _)| *k).collect::<Vec<_>>(), [2, 3, 4, 1]);
    }
}
