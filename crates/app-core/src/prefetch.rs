use crate::docs::Derived;
use crate::platform::Waker;
use iron_sheets_core::FileKind;
use iron_sheets_core::textio::{self, LoadedText};
use iron_sheets_md::Document;
use parking_lot::{Condvar, Mutex};
use std::hash::BuildHasher;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

const MAX_FILE: u64 = 16 * 1024 * 1024;
const MAX_ENTRIES: usize = 16;
const MAX_BYTES: usize = 32 * 1024 * 1024;
const PARSE_FACTOR: usize = 15;
const MAX_PARSES: usize = 4;
const MAX_OPEN_RESULTS: usize = 4;

struct Entry {
    path: PathBuf,
    loaded: LoadedText,
    derived: Derived,
    size: u64,
    mtime: Option<SystemTime>,
    parse: Option<(u64, Arc<Document>)>,
    bytes: usize,
}

struct OpenEntry {
    loaded: LoadedText,
    derived: Derived,
    parse: Option<(u64, Arc<Document>)>,
}

pub(crate) type Stop = Arc<std::sync::atomic::AtomicBool>;

pub(crate) type Base = Option<(u64, Arc<str>)>;

type Check = (PathBuf, u64, Option<SystemTime>, Arc<dyn Waker>);

#[derive(Default)]
struct Queue {
    pending_open: Option<(PathBuf, Arc<dyn Waker>, Base)>,
    in_flight_open: Option<PathBuf>,
    in_flight_open_invalidated: bool,
    documents: Vec<(PathBuf, Stop)>,
    pending_prefetch: Option<PathBuf>,
    in_flight_prefetch: Option<PathBuf>,
    in_flight_prefetch_invalidated: bool,
    open_paused: bool,
    checks: Vec<Check>,
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    wake: Condvar,
    cache: Mutex<Cache>,
    closed: std::sync::atomic::AtomicBool,
    busy: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    panic_next: std::sync::atomic::AtomicBool,
}

#[derive(Default)]
struct Cache {
    entries: Vec<Entry>,
    open_results: Vec<(PathBuf, io::Result<OpenEntry>)>,
    parses: Vec<(PathBuf, usize, u64, Arc<Document>)>,
    once: rustc_hash::FxHashSet<PathBuf>,
    last: Option<PathBuf>,
    reads: usize,
    hits: usize,
    stale: Vec<PathBuf>,
}

pub struct Prefetch {
    shared: Arc<Shared>,
    started: std::sync::atomic::AtomicBool,
}

impl Default for Prefetch {
    fn default() -> Self {
        Prefetch {
            shared: Arc::new(Shared::default()),
            started: Default::default(),
        }
    }
}

impl Queue {
    fn stop_documents(&mut self, which: impl Fn(&Path) -> bool) {
        self.documents.retain(|(p, stop)| {
            let hit = which(p);
            stop.fetch_or(hit, std::sync::atomic::Ordering::Relaxed);
            !hit
        });
    }
}

impl Drop for Prefetch {
    fn drop(&mut self) {
        let mut q = self.shared.queue.lock();
        q.stop_documents(|_| true);
        self.shared
            .closed
            .store(true, std::sync::atomic::Ordering::Release);
        self.shared.wake.notify_all();
    }
}

pub fn text_hash(text: &str) -> u64 {
    rustc_hash::FxBuildHasher.hash_one(text)
}

pub fn parse_rules() -> (bool, bool) {
    (
        iron_sheets_md::inline_html(),
        iron_sheets_md::math::lenient(),
    )
}

fn parse_key(text: &str, rules: (bool, bool)) -> u64 {
    rustc_hash::FxBuildHasher.hash_one((text, rules))
}

fn size_estimate(l: &LoadedText, parsed: bool) -> usize {
    l.text.len() * if parsed { 1 + PARSE_FACTOR } else { 1 } + 256
}

fn prefetchable(path: &Path) -> bool {
    !FileKind::from_path(path).is_viewed()
}

impl Prefetch {
    pub fn request(&self, path: &Path) {
        if !prefetchable(path) {
            return;
        }
        {
            let mut c = self.shared.cache.lock();
            if c.last.as_deref() == Some(path) {
                return;
            }
            c.last = Some(path.to_path_buf());
        }
        self.start();
        self.shared.queue.lock().pending_prefetch = Some(path.to_path_buf());
        self.shared.wake.notify_one();
    }

    pub fn request_once(&self, path: &Path) -> bool {
        if !prefetchable(path) || !self.shared.cache.lock().once.insert(path.to_path_buf()) {
            return false;
        }
        self.request(path);
        true
    }

    pub fn is_idle(&self) -> bool {
        let q = self.shared.queue.lock();
        q.pending_open.is_none() && q.pending_prefetch.is_none() && self.idle()
    }

    pub fn request_open(&self, path: &Path, waker: Arc<dyn Waker>) {
        self.request_reload(path, waker, None);
    }

    pub(crate) fn request_reload(&self, path: &Path, waker: Arc<dyn Waker>, base: Base) {
        if self
            .shared
            .cache
            .lock()
            .open_results
            .iter()
            .any(|(p, _)| p == path)
        {
            waker.wake();
            return;
        }
        {
            let mut q = self.shared.queue.lock();
            if q.in_flight_open.as_deref() == Some(path) && !q.in_flight_open_invalidated
                || q.documents.iter().any(|(p, _)| p == path)
            {
                return;
            }
            q.pending_open = Some((path.to_path_buf(), waker.clone(), base));
        }
        if !self.start() {
            self.shared.queue.lock().pending_open = None;
            self.shared.cache.lock().push_open_result(
                path.to_path_buf(),
                Err(io::Error::other(crate::i18n::tr(
                    "cannot start background reader",
                ))),
            );
            waker.wake();
            return;
        }
        self.shared.wake.notify_one();
    }

    pub fn is_ready(&self, path: &Path) -> bool {
        self.has(path)
            || self
                .shared
                .cache
                .lock()
                .open_results
                .iter()
                .any(|(p, _)| p == path)
    }

    pub fn set_open_paused(&self, paused: bool) {
        let mut q = self.shared.queue.lock();
        q.open_paused = paused;
        if !paused {
            self.shared.wake.notify_all();
        }
    }

    pub fn has_pending_open(&self, path: &Path) -> bool {
        let q = self.shared.queue.lock();
        (!q.in_flight_open_invalidated && q.in_flight_open.as_deref() == Some(path))
            || q.pending_open.as_ref().is_some_and(|(p, ..)| p == path)
            || q.documents.iter().any(|(p, _)| p == path)
    }

    pub(crate) fn stop_document(&self, path: &Path) {
        self.shared.queue.lock().stop_documents(|p| p == path);
    }

    fn start(&self) -> bool {
        if self.started.swap(true, std::sync::atomic::Ordering::AcqRel) {
            return true;
        }
        let sh = self.shared.clone();
        let spawned = std::thread::Builder::new()
            .name("iron-sheets-prefetch".into())
            .spawn(move || worker(sh));
        if spawned.is_err() {
            self.started
                .store(false, std::sync::atomic::Ordering::Release);
            return false;
        }
        true
    }

    pub fn take_open(&self, path: &Path) -> Option<io::Result<LoadedText>> {
        self.take_open_with_derived(path)
            .map(|res| res.map(|(loaded, _)| loaded))
    }

    pub(crate) fn take_open_with_derived(
        &self,
        path: &Path,
    ) -> Option<io::Result<(LoadedText, Derived)>> {
        let has_hover_entry = {
            let mut c = self.shared.cache.lock();
            if let Some(i) = c.open_results.iter().position(|(p, _)| p == path) {
                let (_, res) = c.open_results.remove(i);
                return Some(res.map(|e| {
                    c.record_taken(path, e.loaded.text.len(), e.parse);
                    (e.loaded, e.derived)
                }));
            }
            c.entries.iter().any(|e| e.path == path)
        };
        if has_hover_entry {
            return self.take_with_derived(path).map(Ok);
        }
        None
    }

    pub fn take_checked(&self, path: &Path, waker: &Arc<dyn Waker>) -> Option<LoadedText> {
        let stamp = {
            let c = self.shared.cache.lock();
            let e = c.entries.iter().find(|e| e.path == path)?;
            (e.size, e.mtime)
        };
        let l = self.take(path)?;
        self.shared
            .queue
            .lock()
            .checks
            .push((path.to_path_buf(), stamp.0, stamp.1, waker.clone()));
        self.shared.wake.notify_one();
        Some(l)
    }

    pub fn take_stale(&self) -> Vec<PathBuf> {
        std::mem::take(&mut self.shared.cache.lock().stale)
    }

    pub fn take(&self, path: &Path) -> Option<LoadedText> {
        self.take_with_derived(path).map(|(loaded, _)| loaded)
    }

    pub(crate) fn take_with_derived(&self, path: &Path) -> Option<(LoadedText, Derived)> {
        let mut c = self.shared.cache.lock();
        let i = c.entries.iter().position(|e| e.path == path)?;
        let e = c.entries.remove(i);
        if c.last.as_deref() == Some(path) {
            c.last = None;
        }
        e.mtime?;
        c.open_results.retain(|(p, _)| p != path);
        c.record_taken(path, e.loaded.text.len(), e.parse);
        Some((e.loaded, e.derived))
    }

    pub fn parsed(&self, path: &Path, text: &str) -> Option<Arc<Document>> {
        self.parsed_under(path, text, parse_rules())
    }

    fn parsed_under(&self, path: &Path, text: &str, rules: (bool, bool)) -> Option<Arc<Document>> {
        let mut c = self.shared.cache.lock();
        let i = c.parses.iter().position(|p| p.0 == path)?;
        let (_, len, hash, doc) = c.parses.remove(i);
        drop(c);
        (len == text.len() && parse_key(text, rules) == hash).then_some(doc)
    }

    pub fn forget(&self, path: &Path) {
        let mut c = self.shared.cache.lock();
        c.parses.retain(|p| p.0 != path);
        c.open_results.retain(|(p, _)| p != path);
    }

    pub fn invalidate(&self, path: &Path) {
        let mut q = self.shared.queue.lock();
        q.stop_documents(|p| p == path);
        if q.pending_open.as_ref().is_some_and(|(p, ..)| p == path) {
            q.pending_open = None;
        }
        if q.pending_prefetch.as_deref() == Some(path) {
            q.pending_prefetch = None;
        }
        if q.in_flight_open.as_deref() == Some(path) {
            q.in_flight_open_invalidated = true;
        }
        if q.in_flight_prefetch.as_deref() == Some(path) {
            q.in_flight_prefetch_invalidated = true;
        }
        let mut c = self.shared.cache.lock();
        c.entries.retain(|e| e.path != path);
        c.open_results.retain(|(p, _)| p != path);
        c.parses.retain(|p| p.0 != path);
        c.once.remove(path);
        if c.last.as_deref() == Some(path) {
            c.last = None;
        }
    }

    pub fn invalidate_all(&self) {
        let mut q = self.shared.queue.lock();
        q.stop_documents(|_| true);
        q.pending_open = None;
        q.pending_prefetch = None;
        if q.in_flight_open.is_some() {
            q.in_flight_open_invalidated = true;
        }
        if q.in_flight_prefetch.is_some() {
            q.in_flight_prefetch_invalidated = true;
        }
        let mut c = self.shared.cache.lock();
        c.entries.clear();
        c.open_results.clear();
        c.parses.clear();
        c.once.clear();
        c.last = None;
    }

    #[cfg(test)]
    fn cached_bytes(&self) -> usize {
        self.shared
            .cache
            .lock()
            .entries
            .iter()
            .map(|e| e.bytes)
            .sum()
    }

    #[cfg(test)]
    fn cached_count(&self) -> usize {
        self.shared.cache.lock().entries.len()
    }

    pub fn counters(&self) -> (usize, usize) {
        let c = self.shared.cache.lock();
        (c.reads, c.hits)
    }

    pub fn has(&self, path: &Path) -> bool {
        self.shared
            .cache
            .lock()
            .entries
            .iter()
            .any(|e| e.path == path)
    }

    pub fn wait_idle(&self, timeout: std::time::Duration) {
        let t = std::time::Instant::now();
        while t.elapsed() < timeout {
            let q = self.shared.queue.lock();
            let pending = q.pending_prefetch.is_some()
                || (!q.open_paused && q.pending_open.is_some())
                || !q.checks.is_empty();
            drop(q);
            if !pending && self.idle() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    fn idle(&self) -> bool {
        self.shared.busy.load(std::sync::atomic::Ordering::Acquire) == 0
    }
}

impl Cache {
    fn record_taken(&mut self, path: &Path, len: usize, parse: Option<(u64, Arc<Document>)>) {
        self.hits += 1;
        if let Some((hash, doc)) = parse {
            self.parses.retain(|p| p.0 != path);
            self.parses.push((path.to_path_buf(), len, hash, doc));
            trim(self);
        }
    }

    fn push_open_result(&mut self, path: PathBuf, res: io::Result<OpenEntry>) {
        self.open_results.retain(|(p, _)| p != &path);
        self.open_results.push((path, res));
        while self.open_results.len() > MAX_OPEN_RESULTS {
            let _ = self.open_results.remove(0);
        }
    }
}

fn trim(c: &mut Cache) {
    let bytes = |c: &Cache| {
        c.entries.iter().map(|e| e.bytes).sum::<usize>()
            + c.parses.iter().map(|p| p.1 * PARSE_FACTOR).sum::<usize>()
    };
    while c.parses.len() > MAX_PARSES || (!c.parses.is_empty() && bytes(c) > MAX_BYTES) {
        c.parses.remove(0);
    }
    for i in 0..c.entries.len() {
        if bytes(c) <= MAX_BYTES {
            break;
        }
        let e = &mut c.entries[i];
        if e.parse.take().is_some() {
            e.bytes = size_estimate(&e.loaded, false);
        }
    }
    while c.entries.len() > MAX_ENTRIES || (c.entries.len() > 1 && bytes(c) > MAX_BYTES) {
        c.entries.remove(0);
    }
}

enum Work {
    Open(PathBuf, Arc<dyn Waker>, Base),
    Document(PathBuf, Arc<dyn Waker>, Stop),
    Prefetch(PathBuf),
    Check(PathBuf, u64, Option<SystemTime>, Arc<dyn Waker>),
}

fn maybe_parse_markdown(path: &Path, text: &str, cancel: bool) -> Option<(u64, Arc<Document>)> {
    if !cancel
        && FileKind::from_path(path) == FileKind::Markdown
        && text.len() * PARSE_FACTOR <= MAX_BYTES / MAX_PARSES
    {
        let rules = parse_rules();
        let doc = iron_sheets_md::parse(text);
        (rules == parse_rules()).then(|| (parse_key(text, rules), Arc::new(doc)))
    } else {
        None
    }
}

impl Shared {
    #[cfg(test)]
    fn test_panic(&self) {
        let armed = self
            .panic_next
            .swap(false, std::sync::atomic::Ordering::AcqRel);
        assert!(!armed, "test panic");
    }
}

fn load_for_open(sh: &Shared, path: &Path, stop: &Stop, base: Base) -> io::Result<OpenEntry> {
    catch_unwind(AssertUnwindSafe(|| read_for_open(sh, path, stop, base))).unwrap_or_else(|_| {
        Err(io::Error::other(crate::i18n::tr(
            "the file could not be loaded",
        )))
    })
}

fn read_for_open(sh: &Shared, path: &Path, stop: &Stop, base: Base) -> io::Result<OpenEntry> {
    #[cfg(test)]
    sh.test_panic();
    if std::fs::metadata(path).is_ok_and(|m| m.is_dir()) {
        return Err(io::Error::other(crate::i18n::tr("is a folder")));
    }
    let kind = FileKind::from_path(path);
    let loaded = crate::docs::load_file(path, kind, stop)?;
    let mut derived = Derived::of(&loaded.text);
    derived.back = base.map(|(v, old)| (v, crate::docs::edit_between(&loaded.text, &old)));
    let newer_open = sh.queue.lock().pending_open.is_some();
    let parse = maybe_parse_markdown(path, &loaded.text, newer_open);
    Ok(OpenEntry {
        loaded,
        derived,
        parse,
    })
}

fn load_document(sh: &Arc<Shared>, path: PathBuf, waker: Arc<dyn Waker>, stop: Stop) {
    let done = {
        let (sh, path, stop) = (sh.clone(), path.clone(), stop.clone());
        move |res| {
            let mut q = sh.queue.lock();
            let n = q.documents.len();
            q.documents.retain(|(_, s)| !Arc::ptr_eq(s, &stop));
            if q.documents.len() < n {
                sh.cache.lock().push_open_result(path.clone(), res);
            }
            drop(q);
            sh.busy.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
            waker.wake();
        }
    };
    let failed = done.clone();
    let sh = sh.clone();
    let spawned = std::thread::Builder::new()
        .name("iron-sheets-document".into())
        .spawn(move || done(load_for_open(&sh, &path, &stop, None)));
    if let Err(e) = spawned {
        failed(Err(e));
    }
}

fn worker(sh: Arc<Shared>) {
    loop {
        let work = {
            let mut q = sh.queue.lock();
            loop {
                if sh.closed.load(std::sync::atomic::Ordering::Acquire) {
                    return;
                }
                if !q.open_paused {
                    if let Some((path, waker, base)) = q.pending_open.take() {
                        if FileKind::from_path(&path) == FileKind::Document {
                            let stop = Stop::default();
                            q.documents.push((path.clone(), stop.clone()));
                            sh.busy.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
                            break Work::Document(path, waker, stop);
                        }
                        q.in_flight_open = Some(path.clone());
                        q.in_flight_open_invalidated = false;
                        sh.busy.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
                        break Work::Open(path, waker, base);
                    }
                }
                if let Some(path) = q.pending_prefetch.take() {
                    q.in_flight_prefetch = Some(path.clone());
                    q.in_flight_prefetch_invalidated = false;
                    sh.busy.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
                    break Work::Prefetch(path);
                }
                if let Some((p, size, mtime, w)) = q.checks.pop() {
                    sh.busy.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
                    break Work::Check(p, size, mtime, w);
                }
                sh.wake.wait(&mut q);
            }
        };
        match work {
            Work::Check(path, size, mtime, waker) => {
                let same = std::fs::metadata(&path)
                    .is_ok_and(|m| m.len() == size && m.modified().ok() == mtime);
                if !same {
                    sh.cache.lock().stale.push(path);
                    waker.wake();
                }
                sh.busy.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
            }
            Work::Document(path, waker, stop) => load_document(&sh, path, waker, stop),
            Work::Open(path, waker, base) => {
                let kind = FileKind::from_path(&path);
                let res = load_for_open(&sh, &path, &Stop::default(), base);
                {
                    let mut q = sh.queue.lock();
                    let invalidated = q.in_flight_open_invalidated;
                    if q.in_flight_open.as_deref() == Some(path.as_path()) {
                        q.in_flight_open = None;
                        q.in_flight_open_invalidated = false;
                    }
                    if !invalidated {
                        let mut c = sh.cache.lock();
                        if res.is_ok() && !kind.is_viewed() {
                            c.reads += 1;
                        }
                        c.push_open_result(path, res);
                    }
                }
                waker.wake();
                sh.busy.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
            }
            Work::Prefetch(path) => {
                let newer = |sh: &Shared| {
                    let q = sh.queue.lock();
                    q.pending_prefetch.is_some() || (!q.open_paused && q.pending_open.is_some())
                };
                let result = catch_unwind(AssertUnwindSafe(|| {
                    #[cfg(test)]
                    sh.test_panic();
                    let file = std::fs::File::open(&path).ok()?;
                    let meta = file.metadata().ok()?;
                    if !meta.is_file()
                        || meta.len() > MAX_FILE
                        || iron_sheets_core::tree::online_only(&meta)
                    {
                        return None;
                    }
                    let size = meta.len();
                    let mtime = meta.modified().ok();
                    {
                        let c = sh.cache.lock();
                        if c.entries
                            .iter()
                            .any(|e| e.path == path && e.size == size && e.mtime == mtime)
                        {
                            return None;
                        }
                    }
                    let loaded = textio::load_text_from_file_bounded(file, &meta, MAX_FILE).ok()?;
                    let derived = Derived::of(&loaded.text);
                    let parse = maybe_parse_markdown(&path, &loaded.text, newer(sh.as_ref()));
                    let bytes = size_estimate(&loaded, parse.is_some());
                    Some(Entry {
                        path: path.clone(),
                        loaded,
                        derived,
                        size,
                        mtime,
                        parse,
                        bytes,
                    })
                }))
                .unwrap_or_default();
                {
                    let mut q = sh.queue.lock();
                    let invalidated = q.in_flight_prefetch_invalidated;
                    if q.in_flight_prefetch.as_deref() == Some(path.as_path()) {
                        q.in_flight_prefetch = None;
                        q.in_flight_prefetch_invalidated = false;
                    }
                    if !invalidated {
                        if let Some(e) = result {
                            let mut c = sh.cache.lock();
                            c.reads += 1;
                            c.entries.retain(|x| x.path != e.path);
                            c.entries.push(e);
                            trim(&mut c);
                        }
                    }
                }
                sh.busy.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_while_loading_is_reported_and_loading_goes_on() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        std::fs::write(&p, "a").unwrap();
        let pf = Prefetch::default();
        let w: Arc<dyn Waker> = Arc::new(crate::test_support::NoopWaker);
        let arm = || {
            pf.shared
                .panic_next
                .store(true, std::sync::atomic::Ordering::Release);
        };
        let wait = std::time::Duration::from_secs(5);
        arm();
        pf.request_open(&p, w.clone());
        pf.wait_idle(wait);
        assert!(pf.take_open(&p).expect("a result").is_err());
        arm();
        pf.request(&p);
        pf.wait_idle(wait);
        assert!(!pf.has(&p));
        pf.request_open(&p, w);
        pf.wait_idle(wait);
        assert_eq!(pf.take_open(&p).expect("still serving").unwrap().text, "a");
    }

    #[test]
    fn only_notes_whose_parse_fits_the_cache_are_parsed() {
        let p = Path::new("n.md");
        assert!(maybe_parse_markdown(p, "# A\n\ntext\n", false).is_some());
        let big = "para graph\n\n".repeat(MAX_BYTES / MAX_PARSES / PARSE_FACTOR / 12 + 1);
        assert!(
            maybe_parse_markdown(p, &big, false).is_none(),
            "{} bytes",
            big.len()
        );
    }

    #[test]
    fn a_parse_made_under_other_rules_is_not_taken() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        let text = "# A\n\n<b>x</b> $y$\n";
        std::fs::write(&p, text).unwrap();
        let pf = Prefetch::default();
        let flip = |r: (bool, bool)| (!r.0, r.1);
        for (rules, taken) in [(flip(parse_rules()), false), (parse_rules(), true)] {
            pf.request(&p);
            pf.wait_idle(std::time::Duration::from_secs(5));
            pf.take(&p).expect("cached");
            assert_eq!(pf.parsed_under(&p, text, rules).is_some(), taken);
        }
    }

    #[test]
    fn the_byte_cap_drops_parses_before_texts() {
        let t = tempfile::tempdir().unwrap();
        let pf = Prefetch::default();
        let paths: Vec<PathBuf> = (0..10).map(|i| t.path().join(format!("n{i}.md"))).collect();
        for p in &paths {
            std::fs::write(p, "# T\n\npara graph text\n\n".repeat(250 * 1024 / 23)).unwrap();
            assert!(pf.request_once(p));
            pf.wait_idle(std::time::Duration::from_secs(10));
        }
        assert!(
            paths.iter().all(|p| pf.has(p)),
            "{} of 10 texts cached",
            paths.iter().filter(|p| pf.has(p)).count()
        );
        let c = pf.shared.cache.lock();
        assert!(c.entries.iter().map(|e| e.bytes).sum::<usize>() <= MAX_BYTES);
        assert!(
            c.entries.last().is_some_and(|e| e.parse.is_some()),
            "the newest keeps its parse"
        );
    }

    #[test]
    fn a_checked_take_reports_a_file_changed_since_it_was_read() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("a.md"), t.path().join("b.md"));
        std::fs::write(&a, "one").unwrap();
        std::fs::write(&b, "two").unwrap();
        let pf = Prefetch::default();
        let w: Arc<dyn Waker> = Arc::new(crate::test_support::NoopWaker);
        for p in [&a, &b] {
            pf.request(p);
            pf.wait_idle(std::time::Duration::from_secs(5));
        }
        std::fs::write(&a, "changed outside").unwrap();
        assert_eq!(pf.take_checked(&a, &w).expect("cached").text, "one");
        assert_eq!(pf.take_checked(&b, &w).expect("cached").text, "two");
        pf.wait_idle(std::time::Duration::from_secs(5));
        assert_eq!(pf.take_stale(), [a]);
        assert!(pf.take_stale().is_empty());
    }

    #[test]
    fn prefetched_text_is_taken_once_without_a_stat() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        std::fs::write(&p, "# A\n\nsome text\n").unwrap();
        let pf = Prefetch::default();
        pf.request(&p);
        pf.wait_idle(std::time::Duration::from_secs(5));
        assert!(pf.has(&p));
        let l = pf.take(&p).expect("cached");
        assert_eq!(l.text, "# A\n\nsome text\n");
        assert!(pf.take(&p).is_none(), "taken once");
        let doc = pf
            .parsed(&p, "# A\n\nsome text\n")
            .expect("parse kept for the preview");
        assert!(!doc.blocks.is_empty());
        assert!(pf.parsed(&p, "# A\n\nsome text\n").is_none(), "used up");
        pf.request(&p);
        pf.wait_idle(std::time::Duration::from_secs(5));
        assert!(pf.has(&p), "requested again after it was taken");
        pf.take(&p);
        assert!(
            pf.parsed(&p, "# B\n\nsome text\n").is_none(),
            "other text: no parse"
        );
        assert!(
            pf.parsed(&p, "# A\n\nsome text\n").is_none(),
            "mismatch used it up"
        );
        pf.request(&p);
        pf.wait_idle(std::time::Duration::from_secs(5));
        pf.take(&p);
        pf.forget(&p);
        assert!(pf.parsed(&p, "# A\n\nsome text\n").is_none(), "forgotten");
        let q = t.path().join("b.md");
        std::fs::write(&q, "one").unwrap();
        pf.request(&q);
        pf.wait_idle(std::time::Duration::from_secs(5));
        std::fs::write(&q, "changed text").unwrap();
        assert_eq!(
            pf.take(&q).expect("no stat here").text,
            "one",
            "the caller verifies on the save worker"
        );
    }

    #[test]
    fn cache_is_bounded() {
        let t = tempfile::tempdir().unwrap();
        let pf = Prefetch::default();
        for i in 0..40 {
            let p = t.path().join(format!("n{i}.md"));
            std::fs::write(&p, format!("# {i}\n").repeat(100)).unwrap();
            pf.request(&p);
            pf.wait_idle(std::time::Duration::from_secs(5));
        }
        assert!(pf.cached_count() <= MAX_ENTRIES);
        assert!(pf.cached_bytes() <= MAX_BYTES);
    }

    #[test]
    fn request_open_handles_large_files_errors_and_pause() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        struct CountWaker(AtomicUsize);
        impl Waker for CountWaker {
            fn wake(&self) {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }
        let t = tempfile::tempdir().unwrap();
        let pf = Prefetch::default();
        let waker = Arc::new(CountWaker(AtomicUsize::new(0)));

        let big = t.path().join("17m.md");
        std::fs::write(&big, vec![b'a'; 17 * 1024 * 1024]).unwrap();
        pf.request(&big);
        pf.wait_idle(std::time::Duration::from_secs(5));
        assert!(!pf.has(&big), "hover prefetch stays capped at 16 MiB");

        pf.set_open_paused(true);
        pf.request_open(&big, waker.clone());
        assert!(pf.has_pending_open(&big));
        assert!(pf.take_open(&big).is_none());
        pf.set_open_paused(false);
        pf.wait_idle(std::time::Duration::from_secs(5));
        let loaded = pf.take_open(&big).expect("ready").expect("ok");
        assert_eq!(loaded.text.len(), 17 * 1024 * 1024);
        assert!(waker.0.load(Ordering::Relaxed) >= 1);

        let bin = t.path().join("bin.md");
        std::fs::write(&bin, b"abc\0def").unwrap();
        pf.request_open(&bin, waker.clone());
        pf.wait_idle(std::time::Duration::from_secs(5));
        let err = pf.take_open(&bin).expect("ready").unwrap_err();
        assert_eq!(err.to_string(), "binary file, not opened");

        let missing = t.path().join("missing.md");
        pf.request_open(&missing, waker.clone());
        pf.wait_idle(std::time::Duration::from_secs(5));
        let err = pf.take_open(&missing).expect("ready").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);

        let too_big = t.path().join("too_big.md");
        std::fs::File::create(&too_big)
            .unwrap()
            .set_len(crate::docs::MAX_TEXT_BYTES + 1)
            .unwrap();
        pf.request_open(&too_big, waker);
        pf.wait_idle(std::time::Duration::from_secs(5));
        let err = pf.take_open(&too_big).expect("ready").unwrap_err();
        assert_eq!(err.to_string(), "file is too large to open");
    }

    #[test]
    fn prefetch_and_request_open_compute_counts_and_lines_off_thread() {
        struct NoopWaker;
        impl Waker for NoopWaker {
            fn wake(&self) {}
        }

        let t = tempfile::tempdir().unwrap();
        let pf = Prefetch::default();
        let waker: Arc<dyn Waker> = Arc::new(NoopWaker);

        let p_hover = t.path().join("hover.md");
        std::fs::write(&p_hover, "one two\nthree\u{a0}four  ").unwrap();
        pf.request(&p_hover);
        pf.wait_idle(std::time::Duration::from_secs(5));
        let (loaded, d) = pf.take_with_derived(&p_hover).expect("cached");
        assert_eq!(d.counts, crate::docs::count_text(&loaded.text));
        assert_eq!(d.lines, crate::editor::buffer::LineIndex::new(&loaded.text));

        let p_open = t.path().join("open.md");
        std::fs::write(&p_open, "alpha beta\ngamma wörld").unwrap();
        pf.request_open(&p_open, waker);
        pf.wait_idle(std::time::Duration::from_secs(5));
        let (loaded, d) = pf
            .take_open_with_derived(&p_open)
            .expect("ready")
            .expect("ok");
        assert_eq!(d.counts, crate::docs::count_text(&loaded.text));
        assert_eq!(d.lines, crate::editor::buffer::LineIndex::new(&loaded.text));
    }

    #[test]
    fn invalidate_and_invalidate_all_drop_cached_and_open_results() {
        struct NoopWaker;
        impl Waker for NoopWaker {
            fn wake(&self) {}
        }

        let t = tempfile::tempdir().unwrap();
        let a = t.path().join("a.md");
        let b = t.path().join("b.md");
        let c = t.path().join("c.md");
        std::fs::write(&a, "# A\n\nhello\n").unwrap();
        std::fs::write(&b, "# B\n\nworld\n").unwrap();
        std::fs::write(&c, "# C\n\nother\n").unwrap();

        let pf = Prefetch::default();
        let waker: Arc<dyn Waker> = Arc::new(NoopWaker);

        pf.request(&a);
        pf.wait_idle(std::time::Duration::from_secs(5));
        assert!(pf.has(&a));
        pf.request_open(&a, waker.clone());
        pf.wait_idle(std::time::Duration::from_secs(5));
        pf.request_open(&b, waker.clone());
        pf.wait_idle(std::time::Duration::from_secs(5));
        pf.request(&c);
        pf.wait_idle(std::time::Duration::from_secs(5));
        assert!(pf.has(&c));

        pf.invalidate(&a);
        assert!(!pf.has(&a));
        assert!(pf.take_open(&a).is_none());
        assert!(pf.parsed(&a, "# A\n\nhello\n").is_none());
        pf.request(&a);
        pf.wait_idle(std::time::Duration::from_secs(5));
        assert!(pf.has(&a));

        assert!(pf.has(&c));
        pf.invalidate_all();
        assert!(!pf.has(&a));
        assert!(!pf.has(&c));
        assert!(pf.take_open(&b).is_none());
        assert!(pf.take_open(&c).is_none());
    }
}

#[cfg(all(test, unix, feature = "office"))]
mod document_tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn a_slow_document_blocks_no_note_and_a_closed_one_is_dropped() {
        let t = tempfile::tempdir().expect("dir");
        let slow = t.path().join("slow.docx");
        let made = std::process::Command::new("mkfifo").arg(&slow).status();
        assert!(made.expect("mkfifo").success());
        let note = t.path().join("a.md");
        std::fs::write(&note, "x").expect("write");
        let pf = Prefetch::default();
        let waker: Arc<dyn Waker> = Arc::new(crate::test_support::NoopWaker);
        let start = Instant::now();
        let wait = |what: &str, done: &dyn Fn() -> bool| {
            while !done() {
                assert!(start.elapsed() < Duration::from_secs(30), "{what}");
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        pf.request_open(&slow, waker.clone());
        wait("started", &|| !pf.shared.queue.lock().documents.is_empty());
        assert!(pf.has_pending_open(&slow));
        pf.request_open(&slow, waker.clone());
        pf.request_open(&note, waker.clone());
        wait("the note", &|| pf.is_ready(&note));
        assert!(!pf.is_idle(), "the overlay shows the document");
        pf.stop_document(&slow);
        assert!(!pf.has_pending_open(&slow));
        std::fs::write(&slow, b"").expect("let the reader go");
        wait("the end", &|| pf.is_idle());
        assert!(pf.take_open(&slow).is_none());

        std::fs::remove_file(&slow).expect("remove");
        std::fs::write(&slow, b"no zip").expect("write");
        pf.request_open(&slow, waker);
        wait("the error", &|| pf.is_ready(&slow));
        assert!(pf.take_open(&slow).expect("done").is_err());
        assert!(!pf.has_pending_open(&slow));
    }
}

#[cfg(test)]
mod drop_tests {
    use super::*;

    #[test]
    fn worker_exits_when_dropped() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.md");
        std::fs::write(&p, "x").unwrap();
        for _ in 0..200 {
            let pf = Prefetch::default();
            pf.request(&p);
            let sh = Arc::downgrade(&pf.shared);
            drop(pf);
            let t0 = std::time::Instant::now();
            while sh.strong_count() > 0 {
                assert!(
                    t0.elapsed() < std::time::Duration::from_secs(30),
                    "worker leaked"
                );
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
    }
}
