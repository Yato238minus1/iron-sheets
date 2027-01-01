use crate::glob::ExcludeSet;
use crate::index::Index;
use crate::kind::FileKind;
use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::{Condvar, Mutex, RwLock};
use rustc_hash::{FxHashMap, FxHashSet};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{BuildHasher, Hash, Hasher};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering as AtomicOrdering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SKELETON_ROWS: usize = 3;
const TREE_CACHE_MAGIC: &[u8; 8] = b"MDXTRE\0\x01";
const TREE_CACHE_VERSION: u32 = 4;
const MAX_TREE_CACHE_BYTES: usize = 8 * 1024 * 1024;
const MAX_CACHED_DIRS: usize = 256;
const MAX_CACHED_ENTRIES: usize = 25_000;
const REVALIDATE_MTIME_MARGIN_MS: u64 = 2_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub kind: FileKind,
}

#[derive(Debug, Clone)]
pub struct TreeRow {
    pub depth: u16,
    pub entry: Arc<TreeEntry>,
    pub expanded: bool,
    pub is_root: bool,
    pub skeleton: bool,
    pub note: Option<RowNote>,
    pub folder_note: Option<PathBuf>,
    pub empty: bool,
}

pub fn folder_note<'a>(dir_name: &str, children: &'a [Arc<TreeEntry>]) -> Option<&'a Path> {
    let mut found = None;
    for e in children.iter().filter(|e| {
        !e.is_dir
            && Path::new(&e.name)
                .file_stem()
                .is_some_and(|s| s == dir_name)
    }) {
        match e.kind {
            FileKind::Markdown => return Some(&e.path),
            FileKind::Typst => found = Some(e.path.as_path()),
            _ => {}
        }
    }
    found
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowNote {
    Empty,
    Unreadable(String),
}

fn note_row(depth: u16, note: RowNote) -> TreeRow {
    TreeRow {
        note: Some(note),
        ..skeleton_row(depth)
    }
}

fn skeleton_row(depth: u16) -> TreeRow {
    TreeRow {
        depth,
        entry: Arc::new(TreeEntry {
            name: String::new(),
            path: PathBuf::new(),
            is_dir: false,
            kind: FileKind::Other,
        }),
        expanded: false,
        is_root: false,
        skeleton: true,
        note: None,
        folder_note: None,
        empty: false,
    }
}

pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let si = i;
            while i < a.len() && a[i].is_ascii_digit() {
                i += 1;
            }
            let sj = j;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let na = trim_zeros(&a[si..i]);
            let nb = trim_zeros(&b[sj..j]);
            let o = na.len().cmp(&nb.len()).then_with(|| na.cmp(nb));
            if o != Ordering::Equal {
                return o;
            }
        } else {
            let o = a[i].cmp(&b[j]);
            if o != Ordering::Equal {
                return o;
            }
            i += 1;
            j += 1;
        }
    }
    (a.len() - i).cmp(&(b.len() - j))
}

fn name_cmp(a: &str, b: &str) -> Ordering {
    let split = |s| str::rsplit_once(s, '.').unwrap_or((s, ""));
    let ((a, x), (b, y)) = (split(a), split(b));
    natural_cmp(a, b).then_with(|| natural_cmp(x, y))
}

fn trim_zeros(s: &[u8]) -> &[u8] {
    let n = s.iter().take_while(|&&c| c == b'0').count();
    &s[n..]
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortKey {
    #[default]
    Name,
    Modified,
    Created,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TreeSort {
    pub key: SortKey,
    pub desc: bool,
}

impl TreeSort {
    pub fn label(self) -> &'static str {
        match (self.key, self.desc) {
            (SortKey::Name, false) => "Name, asc.",
            (SortKey::Name, true) => "Name, desc.",
            (SortKey::Modified, false) => "Modified, asc.",
            (SortKey::Modified, true) => "Modified, desc.",
            (SortKey::Created, false) => "Created, asc.",
            (SortKey::Created, true) => "Created, desc.",
        }
    }
}

struct DetHasher(u64);

impl DetHasher {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn write_bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }

    fn write_str(&mut self, s: &str) {
        self.write_u64(s.len() as u64);
        self.write_bytes(s.as_bytes());
    }

    fn write_path(&mut self, p: &Path) {
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let b = p.as_os_str().as_bytes();
            self.write_u64(b.len() as u64);
            self.write_bytes(b);
        }
        #[cfg(not(unix))]
        {
            self.write_str(&p.to_string_lossy());
        }
    }
}

impl Hasher for DetHasher {
    fn finish(&self) -> u64 {
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        x ^ (x >> 31)
    }

    fn write(&mut self, bytes: &[u8]) {
        self.write_bytes(bytes);
    }

    fn write_u8(&mut self, v: u8) {
        self.write_bytes(&[v]);
    }

    fn write_u64(&mut self, v: u64) {
        self.write_bytes(&v.to_le_bytes());
    }
}

fn kind_to_u8(k: FileKind) -> u8 {
    match k {
        FileKind::Markdown => 0,
        FileKind::Typst => 1,
        FileKind::Image => 2,
        FileKind::Other => 3,
        FileKind::Excalidraw => 4,
        FileKind::Pdf => 5,
        FileKind::Svg => 6,
        FileKind::Html => 7,
        FileKind::Sheet => 8,
        FileKind::Document => 9,
        FileKind::D2 => 10,
    }
}

fn kind_from_u8(v: u8) -> Option<FileKind> {
    match v {
        0 => Some(FileKind::Markdown),
        1 => Some(FileKind::Typst),
        2 => Some(FileKind::Image),
        3 => Some(FileKind::Other),
        4 => Some(FileKind::Excalidraw),
        5 => Some(FileKind::Pdf),
        6 => Some(FileKind::Svg),
        7 => Some(FileKind::Html),
        8 => Some(FileKind::Sheet),
        9 => Some(FileKind::Document),
        10 => Some(FileKind::D2),
        _ => None,
    }
}

fn entries_content_hash(entries: &[Arc<TreeEntry>]) -> u64 {
    let mut h = DetHasher::new();
    h.write_u64(entries.len() as u64);
    for e in entries {
        h.write_str(&e.name);
        h.write_path(&e.path);
        h.write_u8(u8::from(e.is_dir));
        h.write_u8(kind_to_u8(e.kind));
    }
    h.finish()
}

fn exclude_sig(excludes: &ExcludeSet) -> u64 {
    let mut h = DetHasher::new();
    excludes.hash(&mut h);
    h.finish()
}

fn system_time_ms(t: SystemTime) -> Option<u64> {
    t.duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis() as u64)
}

fn now_ms() -> u64 {
    system_time_ms(SystemTime::now()).unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DirMeta {
    dir_mtime_ms: Option<u64>,
    content_hash: u64,
    has_symlinks: bool,
    saved_at_ms: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(unix), allow(dead_code))]
struct RevalidateHint {
    cached_mtime_ms: u64,
    saved_at_ms: u64,
    has_symlinks: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedEntry {
    name: String,
    path: String,
    is_dir: bool,
    kind: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedDir {
    path: String,
    dir_mtime_ms: Option<u64>,
    content_hash: u64,
    has_symlinks: bool,
    entries: Vec<CachedEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TreeCacheSnapshot {
    saved_at_ms: u64,
    config_hash: u64,
    roots_hash: u64,
    dirs: Vec<CachedDir>,
}

impl TreeCacheSnapshot {
    pub fn config_hash(&self) -> u64 {
        self.config_hash
    }

    pub fn dir_count(&self) -> usize {
        self.dirs.len()
    }

    pub fn entry_count(&self) -> usize {
        self.dirs.iter().map(|d| d.entries.len()).sum()
    }
}

pub fn read_dir_sorted(
    dir: &Path,
    show_hidden: bool,
    sort: TreeSort,
) -> io::Result<Vec<Arc<TreeEntry>>> {
    read_dir_sorted_filtered(dir, show_hidden, true, &ExcludeSet::default(), "", sort)
}

pub fn read_dir_sorted_filtered(
    dir: &Path,
    show_hidden: bool,
    show_other: bool,
    excludes: &ExcludeSet,
    rel_base: &str,
    sort: TreeSort,
) -> io::Result<Vec<Arc<TreeEntry>>> {
    read_dir_with_meta(
        dir,
        (show_hidden, false),
        show_other,
        excludes,
        rel_base,
        sort,
    )
    .map(|(v, _)| v)
}

pub fn os_hidden_attrs(attrs: u32) -> bool {
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    attrs & (HIDDEN | SYSTEM) != 0
}

#[cfg(windows)]
pub fn os_hidden(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    os_hidden_attrs(m.file_attributes())
}

#[cfg(not(windows))]
pub fn os_hidden(_: &std::fs::Metadata) -> bool {
    false
}

pub fn online_only_attrs(attrs: u32) -> bool {
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x4_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
    attrs & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
}

#[cfg(windows)]
pub fn online_only(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    online_only_attrs(m.file_attributes())
}

#[cfg(not(windows))]
pub fn online_only(_: &std::fs::Metadata) -> bool {
    false
}

#[cfg(windows)]
pub fn online_only_file(file: &std::fs::File) -> bool {
    crate::carry::attributes(file).is_some_and(online_only_attrs)
}

#[cfg(not(windows))]
pub fn online_only_file(_: &std::fs::File) -> bool {
    false
}

#[cfg(all(test, windows))]
pub(crate) fn set_offline(p: &Path, on: bool) {
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_ARCHIVE, FILE_ATTRIBUTE_OFFLINE, SetFileAttributesW,
    };
    let flag = if on { FILE_ATTRIBUTE_OFFLINE } else { 0 };
    let name = crate::carry::wide(p);
    // SAFETY: `name` is a NUL-terminated UTF-16 string that outlives the call.
    let ok = unsafe { SetFileAttributesW(name.as_ptr(), FILE_ATTRIBUTE_ARCHIVE | flag) };
    assert_ne!(ok, 0, "{}", std::io::Error::last_os_error());
}

pub fn os_hidden_entry(e: &std::fs::DirEntry) -> bool {
    cfg!(windows) && e.metadata().is_ok_and(|m| os_hidden(&m))
}

fn read_dir_with_meta(
    dir: &Path,
    (show_hidden, hide_os): (bool, bool),
    show_other: bool,
    excludes: &ExcludeSet,
    rel_base: &str,
    sort: TreeSort,
) -> io::Result<(Vec<Arc<TreeEntry>>, DirMeta)> {
    let dir_mtime_ms = std::fs::metadata(dir)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(system_time_ms);
    let mut has_symlinks = std::fs::symlink_metadata(dir).is_ok_and(|m| m.file_type().is_symlink());
    let mut v: Vec<(String, Option<SystemTime>, TreeEntry)> = Vec::new();
    let mut rel_buf = String::new();
    if !excludes.is_empty() && !rel_base.is_empty() {
        rel_buf.push_str(rel_base);
        rel_buf.push('/');
    }
    let prefix_len = rel_buf.len();
    for e in std::fs::read_dir(dir)? {
        let Ok(e) = e else { continue };
        let name = e.file_name().to_string_lossy().into_owned();
        if (!show_hidden && name.starts_with('.')) || (hide_os && os_hidden_entry(&e)) {
            continue;
        }
        if !excludes.is_empty() {
            let excluded = if prefix_len == 0 {
                excludes.matches(&name, &name)
            } else {
                rel_buf.truncate(prefix_len);
                rel_buf.push_str(&name);
                excludes.matches(&rel_buf, &name)
            };
            if excluded {
                continue;
            }
        }
        let ft = e.file_type();
        let (is_dir, path_opt) = match ft {
            Ok(t) if t.is_dir() => (true, None),
            Ok(t) if t.is_symlink() => {
                has_symlinks = true;
                let p = e.path();
                let d = std::fs::metadata(&p).is_ok_and(|m| m.is_dir());
                (d, Some(p))
            }
            _ => (false, None),
        };
        let kind = if is_dir {
            FileKind::Other
        } else {
            FileKind::from_path(Path::new(&name))
        };
        if !show_other && !is_dir && kind == FileKind::Other {
            continue;
        }
        let path = path_opt.unwrap_or_else(|| e.path());
        let time = match sort.key {
            SortKey::Name => None,
            SortKey::Modified => e.metadata().and_then(|m| m.modified()).ok(),
            SortKey::Created => e
                .metadata()
                .ok()
                .and_then(|m| m.created().or_else(|_| m.modified()).ok()),
        };
        v.push((
            name.to_lowercase(),
            time,
            TreeEntry {
                name,
                path,
                is_dir,
                kind,
            },
        ));
    }
    v.sort_by(|(ka, ta, a), (kb, tb, b)| {
        b.is_dir.cmp(&a.is_dir).then_with(|| {
            let by_name = if a.is_dir { natural_cmp } else { name_cmp };
            let o = if sort.key == SortKey::Name {
                by_name(ka, kb)
            } else {
                ta.cmp(tb)
            };
            let o = if sort.desc { o.reverse() } else { o };
            o.then_with(|| by_name(ka, kb))
                .then_with(|| a.name.cmp(&b.name))
        })
    });
    let entries: Vec<Arc<TreeEntry>> = v.into_iter().map(|(.., e)| Arc::new(e)).collect();
    let content_hash = entries_content_hash(&entries);
    Ok((
        entries,
        DirMeta {
            dir_mtime_ms,
            content_hash,
            has_symlinks,
            saved_at_ms: None,
        },
    ))
}

fn rel_base(roots: &[PathBuf], dir: &Path) -> String {
    roots
        .iter()
        .filter(|r| dir.starts_with(r))
        .max_by_key(|r| r.components().count())
        .and_then(|r| dir.strip_prefix(r).ok())
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum LoadPriority {
    High = 0,
    Normal = 1,
    Low = 2,
}

enum LoadOutcome {
    Unchanged,
    Loaded {
        entries: Vec<Arc<TreeEntry>>,
        meta: DirMeta,
        missing: bool,
        error: Option<String>,
    },
}

struct LoadResult {
    load_gen: u64,
    seq: u64,
    dir: PathBuf,
    outcome: LoadOutcome,
}

struct LoadJob {
    dir: PathBuf,
    load_gen: u64,
    seq: u64,
    hint: Option<RevalidateHint>,
}

#[derive(Clone, Copy)]
struct QueuedEntry {
    load_gen: u64,
    prio: LoadPriority,
    seq: u64,
    hint: Option<RevalidateHint>,
}

struct QueueState {
    load_gen: u64,
    closed: bool,
    paused: bool,
    active: usize,
    queues: [VecDeque<LoadJob>; 3],
    queued: FxHashMap<PathBuf, QueuedEntry>,
    roots: Vec<PathBuf>,
    show_hidden: (bool, bool),
    show_other: bool,
    excludes: ExcludeSet,
    sort: TreeSort,
}

impl QueueState {
    fn queues_empty(&self) -> bool {
        self.queues.iter().all(VecDeque::is_empty)
    }

    fn clear_queues(&mut self) {
        for q in &mut self.queues {
            q.clear();
        }
        self.queued.clear();
    }
}

struct LoaderShared {
    lock: Mutex<QueueState>,
    work_cv: Condvar,
    idle_cv: Condvar,
    gen_atomic: AtomicU64,
    closed_atomic: AtomicBool,
    reads: Arc<AtomicUsize>,
}

struct TreeLoader {
    shared: Arc<LoaderShared>,
    tx: Sender<LoadResult>,
    rx: Receiver<LoadResult>,
    waker: Arc<dyn Fn() + Send + Sync>,
    spawned: bool,
}

impl TreeLoader {
    #[allow(clippy::too_many_arguments)]
    fn new(
        waker: Arc<dyn Fn() + Send + Sync>,
        load_gen: u64,
        roots: Vec<PathBuf>,
        show_hidden: (bool, bool),
        show_other: bool,
        excludes: ExcludeSet,
        sort: TreeSort,
        reads: Arc<AtomicUsize>,
    ) -> Self {
        let (tx, rx) = unbounded();
        let shared = Arc::new(LoaderShared {
            lock: Mutex::new(QueueState {
                load_gen,
                closed: false,
                paused: false,
                active: 0,
                queues: [VecDeque::new(), VecDeque::new(), VecDeque::new()],
                queued: FxHashMap::default(),
                roots,
                show_hidden,
                show_other,
                excludes,
                sort,
            }),
            work_cv: Condvar::new(),
            idle_cv: Condvar::new(),
            gen_atomic: AtomicU64::new(load_gen),
            closed_atomic: AtomicBool::new(false),
            reads,
        });
        TreeLoader {
            shared,
            tx,
            rx,
            waker,
            spawned: false,
        }
    }

    fn ensure_spawned(&mut self) {
        if self.spawned {
            return;
        }
        self.spawned = true;
        let shared = self.shared.clone();
        let tx = self.tx.clone();
        let waker = self.waker.clone();
        if std::thread::Builder::new()
            .name("iron-sheets-tree".into())
            .spawn(move || worker_loop(shared, tx, waker))
            .is_err()
        {
            self.shared
                .closed_atomic
                .store(true, AtomicOrdering::Release);
            let mut q = self.shared.lock.lock();
            q.closed = true;
            q.clear_queues();
            self.shared.idle_cv.notify_all();
        }
    }

    fn enqueue(
        &mut self,
        dir: PathBuf,
        prio: LoadPriority,
        seq: u64,
        hint: Option<RevalidateHint>,
    ) -> Option<u64> {
        self.ensure_spawned();
        let mut q = self.shared.lock.lock();
        if q.closed {
            return None;
        }
        let load_gen = q.load_gen;
        if let Some(&old) = q.queued.get(&dir) {
            if old.load_gen == load_gen
                && old.prio <= prio
                && (old.hint.is_none() || hint.is_some())
            {
                return Some(old.seq);
            }
        }
        q.queued.insert(
            dir.clone(),
            QueuedEntry {
                load_gen,
                prio,
                seq,
                hint,
            },
        );
        q.queues[prio as usize].push_back(LoadJob {
            dir,
            load_gen,
            seq,
            hint,
        });
        self.shared.work_cv.notify_one();
        Some(seq)
    }

    fn upgrade_if_queued(&mut self, dir: &Path, prio: LoadPriority, seq: u64) -> Option<u64> {
        let mut q = self.shared.lock.lock();
        if q.closed {
            return None;
        }
        let load_gen = q.load_gen;
        let &old = q.queued.get(dir)?;
        if old.load_gen != load_gen || old.prio <= prio {
            return Some(old.seq);
        }
        q.queued.insert(
            dir.to_path_buf(),
            QueuedEntry {
                load_gen,
                prio,
                seq,
                hint: old.hint,
            },
        );
        q.queues[prio as usize].push_back(LoadJob {
            dir: dir.to_path_buf(),
            load_gen,
            seq,
            hint: old.hint,
        });
        self.shared.work_cv.notify_one();
        Some(seq)
    }

    fn update_config(
        &mut self,
        load_gen: u64,
        roots: Vec<PathBuf>,
        show_hidden: (bool, bool),
        show_other: bool,
        excludes: ExcludeSet,
        sort: TreeSort,
    ) {
        self.shared
            .gen_atomic
            .store(load_gen, AtomicOrdering::Release);
        let mut q = self.shared.lock.lock();
        q.load_gen = load_gen;
        q.clear_queues();
        q.roots = roots;
        q.show_hidden = show_hidden;
        q.show_other = show_other;
        q.excludes = excludes;
        q.sort = sort;
    }

    fn try_recv(&self) -> Option<LoadResult> {
        if self.rx.is_empty() || self.shared.lock.lock().paused {
            return None;
        }
        self.rx.try_recv().ok()
    }
}

impl Drop for TreeLoader {
    fn drop(&mut self) {
        self.shared
            .closed_atomic
            .store(true, AtomicOrdering::Release);
        let mut q = self.shared.lock.lock();
        q.closed = true;
        q.clear_queues();
        self.shared.work_cv.notify_all();
        self.shared.idle_cv.notify_all();
    }
}

fn pop_next(q: &mut QueueState) -> Option<LoadJob> {
    for prio in 0..3 {
        while let Some(job) = q.queues[prio].pop_front() {
            if job.load_gen == q.load_gen
                && q.queued
                    .get(&job.dir)
                    .is_some_and(|e| e.load_gen == job.load_gen && e.seq == job.seq)
            {
                q.queued.remove(&job.dir);
                return Some(job);
            }
        }
    }
    None
}

#[cfg(unix)]
fn can_skip_readdir(dir: &Path, sort: TreeSort, hint: RevalidateHint) -> bool {
    if sort.key != SortKey::Name || hint.has_symlinks {
        return false;
    }
    if hint
        .cached_mtime_ms
        .checked_add(REVALIDATE_MTIME_MARGIN_MS)
        .is_none_or(|t| t >= hint.saved_at_ms)
    {
        return false;
    }
    let Ok(md) = std::fs::metadata(dir) else {
        return false;
    };
    md.is_dir() && md.modified().ok().and_then(system_time_ms) == Some(hint.cached_mtime_ms)
}

fn worker_loop(
    shared: Arc<LoaderShared>,
    tx: Sender<LoadResult>,
    waker: Arc<dyn Fn() + Send + Sync>,
) {
    loop {
        let (job, roots, show_hidden, show_other, excludes, sort) = {
            let mut q = shared.lock.lock();
            loop {
                if q.closed {
                    return;
                }
                if !q.paused {
                    if let Some(job) = pop_next(&mut q) {
                        q.active += 1;
                        break (
                            job,
                            q.roots.clone(),
                            q.show_hidden,
                            q.show_other,
                            q.excludes.clone(),
                            q.sort,
                        );
                    }
                }
                if q.active == 0 {
                    shared.idle_cv.notify_all();
                }
                shared.work_cv.wait(&mut q);
            }
        };
        let LoadJob {
            dir,
            load_gen: job_gen,
            seq: job_seq,
            hint,
        } = job;
        let skip = {
            #[cfg(unix)]
            {
                hint.is_some_and(|h| can_skip_readdir(&dir, sort, h))
            }
            #[cfg(not(unix))]
            {
                let _ = hint;
                false
            }
        };
        let outcome = if skip {
            LoadOutcome::Unchanged
        } else {
            let rel = rel_base(&roots, &dir);
            shared.reads.fetch_add(1, AtomicOrdering::Relaxed);
            match read_dir_with_meta(&dir, show_hidden, show_other, &excludes, &rel, sort) {
                Ok((entries, meta)) => LoadOutcome::Loaded {
                    entries,
                    meta,
                    missing: false,
                    error: None,
                },
                Err(e) => LoadOutcome::Loaded {
                    entries: Vec::new(),
                    meta: DirMeta {
                        dir_mtime_ms: None,
                        content_hash: entries_content_hash(&[]),
                        has_symlinks: false,
                        saved_at_ms: None,
                    },
                    missing: !dir.is_dir(),
                    error: Some(e.to_string()),
                },
            }
        };
        let still_valid = !shared.closed_atomic.load(AtomicOrdering::Acquire)
            && shared.gen_atomic.load(AtomicOrdering::Acquire) == job_gen;
        if still_valid {
            let _ = tx.send(LoadResult {
                load_gen: job_gen,
                seq: job_seq,
                dir,
                outcome,
            });
        }
        if still_valid {
            (waker)();
        }
        let mut q = shared.lock.lock();
        q.active -= 1;
        if q.active == 0 && q.queues_empty() {
            shared.idle_cv.notify_all();
        }
    }
}

fn path_hash(path: &Path) -> u64 {
    let mut x = rustc_hash::FxBuildHasher.hash_one(path);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

pub struct TreeModel {
    roots: Vec<PathBuf>,
    show_hidden: bool,
    hide_os: bool,
    show_other: bool,
    excludes: ExcludeSet,
    expanded: HashSet<PathBuf>,
    unfocused_expanded: Option<HashSet<PathBuf>>,
    expanded_hash: u64,
    sorted_expanded: OnceLock<Vec<PathBuf>>,
    children: HashMap<PathBuf, Vec<Arc<TreeEntry>>>,
    errors: HashMap<PathBuf, String>,
    dir_meta: FxHashMap<PathBuf, DirMeta>,
    rows: Vec<TreeRow>,
    dirty: bool,
    reads: Arc<AtomicUsize>,
    sort: TreeSort,
    filter_sig: u64,
    last_persisted_hash: Option<u64>,
    cache_needs_resave: bool,
    cache_revalidated: bool,
    focus: Vec<PathBuf>,
    folder_notes: bool,
    folder_note_hide: bool,
    index: Option<Arc<RwLock<Index>>>,
    index_notes: FxHashMap<PathBuf, Option<PathBuf>>,
    index_gen: u64,
    async_loader: Option<TreeLoader>,
    loading: FxHashMap<PathBuf, u64>,
    restored_expanded: FxHashSet<PathBuf>,
    pending_restore: bool,
    load_gen: u64,
    next_seq: u64,
    rows_gen: u64,
    changes: Option<Vec<Option<PathBuf>>>,
}

impl TreeModel {
    pub fn new(roots: Vec<PathBuf>, show_hidden: bool) -> Self {
        TreeModel {
            roots,
            show_hidden,
            hide_os: false,
            show_other: true,
            excludes: Default::default(),
            expanded: HashSet::new(),
            unfocused_expanded: None,
            expanded_hash: 0,
            sorted_expanded: OnceLock::new(),
            children: HashMap::new(),
            errors: HashMap::new(),
            dir_meta: FxHashMap::default(),
            rows: Vec::new(),
            dirty: true,
            reads: Arc::new(AtomicUsize::new(0)),
            sort: TreeSort::default(),
            filter_sig: 0,
            last_persisted_hash: None,
            cache_needs_resave: false,
            cache_revalidated: false,
            focus: Vec::new(),
            folder_notes: true,
            folder_note_hide: true,
            index: None,
            index_notes: FxHashMap::default(),
            index_gen: 0,
            async_loader: None,
            loading: FxHashMap::default(),
            restored_expanded: FxHashSet::default(),
            pending_restore: false,
            load_gen: 0,
            next_seq: 1,
            rows_gen: 0,
            changes: None,
        }
    }

    pub fn enable_async(&mut self, waker: Arc<dyn Fn() + Send + Sync>) {
        self.loading.clear();
        self.load_gen += 1;
        self.async_loader = Some(TreeLoader::new(
            waker,
            self.load_gen,
            self.roots.clone(),
            (self.show_hidden, self.hide_os),
            self.show_other,
            self.excludes.clone(),
            self.sort,
            self.reads.clone(),
        ));
    }

    pub fn restore_expanded(&mut self, paths: &[PathBuf]) {
        for p in paths {
            if self.insert_expanded(p) {
                self.dirty = true;
            }
            if !self.roots.iter().any(|r| r == p) {
                self.restored_expanded.insert(p.clone());
            }
        }
        if !self.restored_expanded.is_empty() {
            self.pending_restore = true;
        }
    }

    fn sync_loader_config(&mut self) {
        self.load_gen += 1;
        self.loading.clear();
        if let Some(loader) = self.async_loader.as_mut() {
            loader.update_config(
                self.load_gen,
                self.roots.clone(),
                (self.show_hidden, self.hide_os),
                self.show_other,
                self.excludes.clone(),
                self.sort,
            );
        }
    }

    fn enqueue(&mut self, dir: PathBuf, prio: LoadPriority, hint: Option<RevalidateHint>) {
        let Some(loader) = self.async_loader.as_mut() else {
            return;
        };
        let seq = self.next_seq;
        if let Some(effective) = loader.enqueue(dir.clone(), prio, seq, hint) {
            if effective == seq {
                self.next_seq += 1;
            }
            self.loading.insert(dir, effective);
        } else {
            self.loading.remove(&dir);
            self.restored_expanded.remove(&dir);
            self.children.remove(&dir);
            self.dir_meta.remove(&dir);
            self.load_children(&dir);
            self.dirty = true;
        }
    }

    fn revalidate_hint(&self, dir: &Path) -> Option<RevalidateHint> {
        let m = self.dir_meta.get(dir)?;
        Some(RevalidateHint {
            cached_mtime_ms: m.dir_mtime_ms?,
            saved_at_ms: m.saved_at_ms?,
            has_symlinks: m.has_symlinks,
        })
    }

    fn config_hash(&self) -> u64 {
        let mut h = DetHasher::new();
        h.write_u8(u8::from(self.show_hidden));
        h.write_u8(u8::from(self.hide_os));
        h.write_u8(u8::from(self.show_other));
        h.write_u8(match self.sort.key {
            SortKey::Name => 0,
            SortKey::Modified => 1,
            SortKey::Created => 2,
        });
        h.write_u8(u8::from(self.sort.desc));
        h.write_u64(exclude_sig(&self.excludes));
        h.write_u64(self.filter_sig);
        h.finish()
    }

    fn roots_hash(&self) -> u64 {
        let mut h = DetHasher::new();
        h.write_u64(self.roots.len() as u64);
        for r in &self.roots {
            h.write_path(r);
        }
        h.finish()
    }

    pub fn set_filter_sig(&mut self, sig: u64) {
        self.filter_sig = sig;
    }

    pub fn seed_from_cache(&mut self, cache_path: &Path) -> usize {
        let Ok(file) = std::fs::File::open(cache_path) else {
            return 0;
        };
        let Ok(meta) = file.metadata() else {
            return 0;
        };
        if meta.len() > MAX_TREE_CACHE_BYTES as u64 {
            return 0;
        }
        let mut bytes = Vec::with_capacity((meta.len() as usize).min(MAX_TREE_CACHE_BYTES));
        if file
            .take(MAX_TREE_CACHE_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .is_err()
            || bytes.len() > MAX_TREE_CACHE_BYTES
        {
            return 0;
        }
        let Some(rest) = bytes.strip_prefix(TREE_CACHE_MAGIC.as_slice()) else {
            return 0;
        };
        let Some(ver_bytes) = rest.get(..4).and_then(|b| <[u8; 4]>::try_from(b).ok()) else {
            return 0;
        };
        if u32::from_le_bytes(ver_bytes) != TREE_CACHE_VERSION {
            return 0;
        }
        let Ok(snap) = postcard::from_bytes::<TreeCacheSnapshot>(&rest[4..]) else {
            return 0;
        };
        if snap.config_hash != self.config_hash() || snap.roots_hash != self.roots_hash() {
            return 0;
        }
        if snap.dirs.len() > MAX_CACHED_DIRS {
            return 0;
        }
        let mut total_entries = 0usize;
        let mut validated: Vec<(PathBuf, Vec<Arc<TreeEntry>>, DirMeta)> =
            Vec::with_capacity(snap.dirs.len());
        let mut any_young = false;
        for cd in snap.dirs {
            total_entries = total_entries.saturating_add(cd.entries.len());
            if total_entries > MAX_CACHED_ENTRIES {
                return 0;
            }
            let mut entries = Vec::with_capacity(cd.entries.len());
            for ce in cd.entries {
                let Some(kind) = kind_from_u8(ce.kind) else {
                    return 0;
                };
                if !ce.is_dir && kind != FileKind::from_path(Path::new(&ce.path)) {
                    return 0;
                }
                entries.push(Arc::new(TreeEntry {
                    name: ce.name,
                    path: PathBuf::from(ce.path),
                    is_dir: ce.is_dir,
                    kind,
                }));
            }
            if entries_content_hash(&entries) != cd.content_hash {
                return 0;
            }
            let p = PathBuf::from(cd.path);
            if self.expanded.contains(&p) && self.roots.iter().any(|r| p.starts_with(r)) {
                if cd.dir_mtime_ms.is_some_and(|m| {
                    m.checked_add(REVALIDATE_MTIME_MARGIN_MS)
                        .is_none_or(|t| t >= snap.saved_at_ms)
                }) {
                    any_young = true;
                }
                validated.push((
                    p,
                    entries,
                    DirMeta {
                        dir_mtime_ms: cd.dir_mtime_ms,
                        content_hash: cd.content_hash,
                        has_symlinks: cd.has_symlinks,
                        saved_at_ms: Some(snap.saved_at_ms),
                    },
                ));
            }
        }
        let seeded = validated.len();
        for (p, entries, dir_meta) in validated {
            self.restored_expanded.remove(&p);
            self.children.insert(p.clone(), entries);
            self.dir_meta.insert(p, dir_meta);
        }
        if self.restored_expanded.is_empty() {
            self.pending_restore = false;
        }
        if seeded > 0 {
            self.dirty = true;
            let (hash, _) = self.collect_cache_dirs(false);
            self.last_persisted_hash = Some(hash);
            self.cache_needs_resave = any_young;
            self.cache_revalidated = false;
        }
        seeded
    }

    pub fn prefetch_startup(&mut self) {
        if self.async_loader.is_none() {
            return;
        }
        let shown = self.shown_tops();
        let mut stack: Vec<(PathBuf, bool)> = Vec::new();
        for r in shown.into_iter().rev() {
            if self.expanded.contains(&r) {
                stack.push((r, true));
            }
        }
        while let Some((dir, is_top)) = stack.pop() {
            if self.children.contains_key(&dir) {
                if !self.loading.contains_key(&dir) {
                    let hint = self.revalidate_hint(&dir);
                    self.enqueue(dir.clone(), LoadPriority::Low, hint);
                }
                if let Some(kids) = self.children.get(&dir) {
                    for e in kids.iter().rev() {
                        if e.is_dir && self.expanded.contains(&e.path) {
                            stack.push((e.path.clone(), false));
                        }
                    }
                }
            } else if !self.loading.contains_key(&dir) {
                let prio = if is_top || !self.restored_expanded.contains(&dir) {
                    LoadPriority::High
                } else {
                    LoadPriority::Normal
                };
                self.enqueue(dir, prio, None);
            }
        }
        if self.pending_restore {
            self.pending_restore = false;
            let mut restored: Vec<PathBuf> = self
                .restored_expanded
                .iter()
                .filter(|p| {
                    self.in_focus(p)
                        && self.is_ancestry_expanded(p)
                        && !self.children.contains_key(p.as_path())
                        && !self.loading.contains_key(p.as_path())
                })
                .cloned()
                .collect();
            restored.sort_by_key(|p| p.components().count());
            for p in restored {
                self.enqueue(p, LoadPriority::Normal, None);
            }
        }
        let extra: Vec<PathBuf> = self
            .children
            .keys()
            .filter(|p| self.is_dir_visible_expanded(p) && !self.loading.contains_key(p.as_path()))
            .cloned()
            .collect();
        for p in extra {
            let hint = self.revalidate_hint(&p);
            self.enqueue(p, LoadPriority::Low, hint);
        }
    }

    fn collect_cache_dirs(&self, with_entries: bool) -> (u64, Vec<CachedDir>) {
        let mut paths: Vec<&PathBuf> = self
            .children
            .keys()
            .filter(|p| self.expanded.contains(*p) && self.roots.iter().any(|r| p.starts_with(r)))
            .collect();
        paths.sort_by(|a, b| {
            a.components()
                .count()
                .cmp(&b.components().count())
                .then_with(|| a.as_os_str().cmp(b.as_os_str()))
        });

        let mut dirs = Vec::with_capacity(paths.len().min(MAX_CACHED_DIRS));
        let mut total_entries = 0usize;
        for p in paths {
            if dirs.len() >= MAX_CACHED_DIRS {
                break;
            }
            let Some(path_str) = p.to_str() else { continue };
            let Some(entries) = self.children.get(p) else {
                continue;
            };
            if total_entries + entries.len() > MAX_CACHED_ENTRIES {
                continue;
            }
            let mut cached_entries =
                Vec::with_capacity(if with_entries { entries.len() } else { 0 });
            let mut all_utf8 = true;
            for e in entries {
                let Some(ep) = e.path.to_str() else {
                    all_utf8 = false;
                    break;
                };
                if with_entries {
                    cached_entries.push(CachedEntry {
                        name: e.name.clone(),
                        path: ep.to_string(),
                        is_dir: e.is_dir,
                        kind: kind_to_u8(e.kind),
                    });
                }
            }
            if !all_utf8 {
                continue;
            }
            total_entries += entries.len();
            let (dir_mtime_ms, content_hash, has_symlinks) = match self.dir_meta.get(p) {
                Some(m) => (m.dir_mtime_ms, m.content_hash, m.has_symlinks),
                None => (None, entries_content_hash(entries), false),
            };
            dirs.push(CachedDir {
                path: path_str.to_string(),
                dir_mtime_ms,
                content_hash,
                has_symlinks,
                entries: cached_entries,
            });
        }

        let mut h = DetHasher::new();
        h.write_u64(self.config_hash());
        h.write_u64(self.roots_hash());
        h.write_u64(dirs.len() as u64);
        for d in &dirs {
            h.write_str(&d.path);
            match d.dir_mtime_ms {
                Some(ms) => {
                    h.write_u8(1);
                    h.write_u64(ms);
                }
                None => h.write_u8(0),
            }
            h.write_u64(d.content_hash);
            h.write_u8(u8::from(d.has_symlinks));
        }
        (h.finish(), dirs)
    }

    pub fn cache_snapshot(&self) -> Option<(u64, TreeCacheSnapshot)> {
        let (hash, dirs) = self.collect_cache_dirs(false);
        if dirs.is_empty() && self.last_persisted_hash.is_none() {
            return None;
        }
        let force_resave =
            self.cache_needs_resave && self.cache_revalidated && !self.has_pending_loads();
        if self.last_persisted_hash == Some(hash) && !force_resave {
            return None;
        }
        Some((
            hash,
            TreeCacheSnapshot {
                saved_at_ms: now_ms(),
                config_hash: self.config_hash(),
                roots_hash: self.roots_hash(),
                dirs: self.collect_cache_dirs(true).1,
            },
        ))
    }

    pub fn mark_cache_persisted(&mut self, hash: u64) {
        self.last_persisted_hash = Some(hash);
        self.cache_needs_resave = false;
    }

    pub fn save_cache_snapshot(path: &Path, snap: &TreeCacheSnapshot) -> io::Result<()> {
        let mut bytes = Vec::with_capacity(snap.dirs.len() * 256 + 64);
        bytes.extend_from_slice(TREE_CACHE_MAGIC);
        bytes.extend_from_slice(&TREE_CACHE_VERSION.to_le_bytes());
        let payload = postcard::to_stdvec(snap).map_err(io::Error::other)?;
        bytes.extend_from_slice(&payload);
        if bytes.len() > MAX_TREE_CACHE_BYTES {
            return Err(io::Error::other("tree cache snapshot exceeds 8 MiB cap"));
        }
        if let Some(dir) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        crate::textio::atomic_write(path, &bytes)
    }

    fn is_ancestry_expanded(&self, dir: &Path) -> bool {
        let Some(root) = self
            .roots
            .iter()
            .filter(|r| dir.starts_with(r))
            .max_by_key(|r| r.components().count())
        else {
            return false;
        };
        let mut cur = root.clone();
        if !self.expanded.contains(&cur) {
            return false;
        }
        if let Ok(rel) = dir.strip_prefix(root) {
            for c in rel.components() {
                cur.push(c);
                if !self.expanded.contains(&cur) {
                    return false;
                }
            }
        }
        true
    }

    fn is_dir_visible_expanded(&self, dir: &Path) -> bool {
        if self.focus.is_empty() {
            return self.is_ancestry_expanded(dir);
        }
        self.focus.iter().any(|focus| {
            let Ok(rel) = dir.strip_prefix(focus) else {
                return false;
            };
            let mut cur = focus.clone();
            self.expanded.contains(&cur)
                && rel.components().all(|c| {
                    cur.push(c);
                    self.expanded.contains(&cur)
                })
        })
    }

    fn in_focus(&self, p: &Path) -> bool {
        self.focus.is_empty() || self.focus.iter().any(|f| p.starts_with(f))
    }

    fn shown_tops(&self) -> Vec<PathBuf> {
        if self.focus.is_empty() {
            self.roots.clone()
        } else {
            self.focus.clone()
        }
    }

    pub fn poll_loads(&mut self) -> bool {
        let mut any = false;
        while let Some(res) = self.async_loader.as_mut().and_then(|l| l.try_recv()) {
            if res.load_gen != self.load_gen {
                continue;
            }
            any = true;
            self.cache_revalidated = true;
            if self.loading.get(&res.dir) == Some(&res.seq) {
                self.loading.remove(&res.dir);
            }
            self.restored_expanded.remove(&res.dir);
            match res.outcome {
                LoadOutcome::Unchanged => {}
                LoadOutcome::Loaded {
                    entries,
                    meta,
                    missing,
                    error,
                } => {
                    if missing {
                        self.remove_focus(&res.dir);
                    }
                    let prev_hash = self.dir_meta.get(&res.dir).map(|m| m.content_hash);
                    let same_error = self.errors.get(&res.dir) == error.as_ref();
                    let same_entries = same_error
                        && prev_hash == Some(meta.content_hash)
                        && self.children.get(&res.dir) == Some(&entries);
                    match error {
                        Some(e) => self.errors.insert(res.dir.clone(), e),
                        None => self.errors.remove(&res.dir),
                    };
                    self.dir_meta.insert(res.dir.clone(), meta);
                    if !same_entries {
                        self.children.insert(res.dir, entries);
                        self.dirty = true;
                        self.rows_gen += 1;
                    }
                }
            }
        }
        any
    }

    pub fn has_pending_loads(&self) -> bool {
        !self.loading.is_empty()
    }

    pub fn is_loading(&self, dir: &Path) -> bool {
        self.loading.contains_key(dir)
    }

    #[doc(hidden)]
    pub fn set_async_paused(&self, paused: bool) {
        if let Some(loader) = &self.async_loader {
            let mut q = loader.shared.lock.lock();
            q.paused = paused;
            if !paused {
                loader.shared.work_cv.notify_all();
            }
        }
    }

    pub fn wait_idle(&mut self) {
        if self.async_loader.is_none() {
            return;
        }
        let _ = self.rows();
        loop {
            self.poll_loads();
            if self.dirty {
                let _ = self.rows();
            }
            let Some(loader) = &self.async_loader else {
                break;
            };
            let mut q = loader.shared.lock.lock();
            let busy = q.active > 0 || (!q.paused && !q.queues_empty());
            if !busy && !self.has_pending_loads() && !self.dirty {
                break;
            }
            if busy || self.has_pending_loads() {
                loader
                    .shared
                    .idle_cv
                    .wait_for(&mut q, Duration::from_millis(50));
            }
        }
    }

    fn insert_expanded(&mut self, path: &Path) -> bool {
        if self.expanded.contains(path) {
            return false;
        }
        self.expanded.insert(path.to_path_buf());
        self.expanded_hash ^= path_hash(path);
        let _ = self.sorted_expanded.take();
        true
    }

    fn remove_expanded(&mut self, path: &Path) -> bool {
        if self.expanded.remove(path) {
            self.expanded_hash ^= path_hash(path);
            let _ = self.sorted_expanded.take();
            true
        } else {
            false
        }
    }

    pub fn set_roots(&mut self, roots: Vec<PathBuf>) {
        if self.roots != roots {
            self.roots = roots;
            let had = self.focus.len();
            let roots = &self.roots;
            self.focus
                .retain(|f| roots.iter().any(|r| f.starts_with(r)));
            if had > 0 && self.focus.is_empty() {
                self.clear_focus();
            }
            self.sync_loader_config();
            self.dirty = true;
        }
    }

    pub fn set_sort(&mut self, sort: TreeSort) {
        if self.sort != sort {
            self.sort = sort;
            self.children.clear();
            self.dir_meta.clear();
            self.sync_loader_config();
            self.dirty = true;
        }
    }

    pub fn focus(&self) -> Option<&Path> {
        self.focus.first().map(PathBuf::as_path)
    }

    pub fn focuses(&self) -> &[PathBuf] {
        &self.focus
    }

    pub fn set_focus(&mut self, dir: Option<PathBuf>) {
        if dir
            .as_ref()
            .is_some_and(|d| !self.roots.iter().any(|r| d.starts_with(r)))
            || self.focus.as_slice() == dir.as_slice()
        {
            return;
        }
        let Some(d) = dir else {
            return self.clear_focus();
        };
        self.focus.clear();
        self.add_focus(d);
    }

    pub fn set_focuses(&mut self, dirs: Vec<PathBuf>) {
        if self.focus == dirs {
            return;
        }
        let had = !self.focus.is_empty();
        self.focus.clear();
        for d in dirs {
            self.add_focus(d);
        }
        if self.focus.is_empty() && had {
            self.clear_focus();
        }
        self.dirty = true;
    }

    pub fn add_focus(&mut self, d: PathBuf) {
        if !self.roots.iter().any(|r| d.starts_with(r))
            || self.focus.iter().any(|f| d.starts_with(f))
        {
            return;
        }
        self.focus.retain(|f| !f.starts_with(&d));
        self.restored_expanded.remove(&d);
        self.insert_expanded(&d);
        self.focus.push(d);
        self.dirty = true;
    }

    pub fn remove_focus(&mut self, d: &Path) {
        let had = self.focus.len();
        self.focus.retain(|f| f != d);
        if self.focus.len() != had {
            if self.focus.is_empty() {
                self.clear_focus();
            }
            self.dirty = true;
        }
    }

    pub fn set_show_hidden(&mut self, show: bool) {
        if self.show_hidden != show {
            self.show_hidden = show;
            self.children.clear();
            self.dir_meta.clear();
            self.sync_loader_config();
            self.dirty = true;
        }
    }

    pub fn set_hide_os_hidden(&mut self, hide: bool) {
        let hide = hide && cfg!(windows);
        if self.hide_os != hide {
            self.hide_os = hide;
            self.children.clear();
            self.dir_meta.clear();
            self.sync_loader_config();
            self.dirty = true;
        }
    }

    pub fn kinds_changed(&mut self) {
        self.children.clear();
        self.dir_meta.clear();
        self.sync_loader_config();
        self.dirty = true;
    }

    pub fn set_filter(&mut self, show_other: bool, excludes: ExcludeSet) {
        if self.show_other == show_other && self.excludes == excludes {
            return;
        }
        self.show_other = show_other;
        self.excludes = excludes;
        self.kinds_changed();
    }

    pub fn set_folder_notes(&mut self, on: bool, hide: bool) {
        if (self.folder_notes, self.folder_note_hide) != (on, hide) {
            (self.folder_notes, self.folder_note_hide) = (on, hide);
            self.dirty = true;
        }
    }

    pub fn notes_in(&self, dir: &Path) -> Option<Vec<String>> {
        let note = |k: FileKind| {
            matches!(
                k,
                FileKind::Markdown | FileKind::Typst | FileKind::Excalidraw
            )
        };
        if let Some(c) = self.children.get(dir) {
            return Some(
                c.iter()
                    .filter(|e| !e.is_dir && note(e.kind))
                    .map(|e| e.name.clone())
                    .collect(),
            );
        }
        let ix = self.index.as_ref()?.try_read()?;
        let mut v: Vec<String> = ix
            .notes()
            .filter(|n| n.path.parent() == Some(dir))
            .filter_map(|n| Some(n.path.file_name()?.to_string_lossy().into_owned()))
            .collect();
        v.sort_by(|a, b| natural_cmp(a, b));
        Some(v)
    }

    pub fn set_index(&mut self, index: Arc<RwLock<Index>>) {
        self.index = Some(index);
        self.index_notes.clear();
        self.index_gen = u64::MAX;
        self.dirty = true;
    }

    fn sync_index_notes(&mut self) {
        if self.index_notes.is_empty() {
            return;
        }
        let Some(ix) = self.index.as_ref().and_then(|i| i.try_read()) else {
            return;
        };
        if ix.generation() == self.index_gen {
            return;
        }
        self.index_gen = ix.generation();
        for (dir, note) in &mut self.index_notes {
            let now = ix.folder_note(dir);
            if note.as_deref() != now {
                *note = now.map(Path::to_path_buf);
                self.dirty = true;
            }
        }
    }

    fn folder_note_of(&mut self, dir: &Path) -> Option<PathBuf> {
        if !self.folder_notes
            || self.focus.iter().any(|f| f == dir)
            || self.roots.iter().any(|r| r == dir)
        {
            return None;
        }
        if let Some(kids) = self.children.get(dir) {
            return folder_note(&dir.file_name()?.to_string_lossy(), kids).map(Path::to_path_buf);
        }
        if let Some(n) = self.index_notes.get(dir) {
            return n.clone();
        }
        let n = match self.index.as_ref()?.try_read() {
            Some(ix) => ix.folder_note(dir).map(Path::to_path_buf),
            None => {
                self.index_gen = u64::MAX;
                None
            }
        };
        self.index_notes.insert(dir.to_path_buf(), n.clone());
        n
    }

    fn shown_children(&mut self, dir: &Path) -> Vec<Arc<TreeEntry>> {
        let mut kids = self.children.get(dir).cloned().unwrap_or_default();
        if self.folder_note_hide {
            if let Some(n) = self.folder_note_of(dir) {
                kids.retain(|e| e.path != n);
            }
        }
        kids
    }

    fn entry_row(&mut self, depth: u16, entry: Arc<TreeEntry>) -> TreeRow {
        let expanded = entry.is_dir && self.expanded.contains(&entry.path);
        let folder_note = if entry.is_dir {
            self.folder_note_of(&entry.path)
        } else {
            None
        };
        let empty = entry.is_dir
            && !expanded
            && !self.errors.contains_key(&entry.path)
            && self.children.get(&entry.path).is_some_and(|c| {
                c.iter()
                    .all(|e| self.folder_note_hide && folder_note.as_ref() == Some(&e.path))
            });
        TreeRow {
            depth,
            entry,
            expanded,
            is_root: false,
            skeleton: false,
            note: None,
            folder_note,
            empty,
        }
    }

    pub fn dir_reads(&self) -> usize {
        self.reads.load(AtomicOrdering::Relaxed)
    }

    fn root_entry(p: &Path) -> TreeEntry {
        let name = p.file_name().map_or_else(
            || p.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        TreeEntry {
            name,
            path: p.to_path_buf(),
            is_dir: true,
            kind: FileKind::Other,
        }
    }

    fn load_children(&mut self, dir: &Path) {
        if !self.children.contains_key(dir) {
            self.reads.fetch_add(1, AtomicOrdering::Relaxed);
            let rel = rel_base(&self.roots, dir);
            let (v, meta) = match read_dir_with_meta(
                dir,
                (self.show_hidden, self.hide_os),
                self.show_other,
                &self.excludes,
                &rel,
                self.sort,
            ) {
                Ok(pair) => {
                    self.errors.remove(dir);
                    pair
                }
                Err(e) => {
                    self.errors.insert(dir.to_path_buf(), e.to_string());
                    (
                        Vec::new(),
                        DirMeta {
                            dir_mtime_ms: None,
                            content_hash: entries_content_hash(&[]),
                            has_symlinks: false,
                            saved_at_ms: None,
                        },
                    )
                }
            };
            self.children.insert(dir.to_path_buf(), v);
            self.dir_meta.insert(dir.to_path_buf(), meta);
        }
    }

    fn empty_note(&self, dir: &Path) -> RowNote {
        self.errors
            .get(dir)
            .map_or(RowNote::Empty, |e| RowNote::Unreadable(e.clone()))
    }

    fn push_children(&mut self, dir: &Path, depth: u16, out: &mut Vec<TreeRow>) {
        self.load_children(dir);
        let kids = self.shown_children(dir);
        if kids.is_empty() {
            out.push(note_row(depth, self.empty_note(dir)));
        }
        for entry in kids {
            if entry.is_dir && self.expanded.contains(&entry.path) {
                self.load_children(&entry.path);
            }
            let row = self.entry_row(depth, entry);
            let path = row.expanded.then(|| row.entry.path.clone());
            out.push(row);
            if let Some(p) = path {
                self.push_children(&p, depth.saturating_add(1), out);
            }
        }
    }

    fn push_children_async(
        &mut self,
        dir: &Path,
        depth: u16,
        default_prio: LoadPriority,
        out: &mut Vec<TreeRow>,
    ) {
        if !self.children.contains_key(dir) {
            if !self.loading.contains_key(dir) {
                let prio = if depth <= 1
                    && (self.focus.iter().any(|f| f == dir) || self.roots.iter().any(|r| r == dir))
                {
                    LoadPriority::High
                } else if self.restored_expanded.contains(dir) {
                    LoadPriority::Normal
                } else {
                    default_prio
                };
                self.enqueue(dir.to_path_buf(), prio, None);
            }
            if !self.children.contains_key(dir) {
                for _ in 0..SKELETON_ROWS {
                    out.push(skeleton_row(depth));
                }
                return;
            }
        }
        let kids = self.shown_children(dir);
        if kids.is_empty() {
            out.push(note_row(depth, self.empty_note(dir)));
        }
        for entry in kids {
            let row = self.entry_row(depth, entry);
            let path = row.expanded.then(|| row.entry.path.clone());
            out.push(row);
            if let Some(p) = path {
                self.push_children_async(&p, depth.saturating_add(1), LoadPriority::High, out);
            }
        }
    }

    pub fn rows(&mut self) -> &[TreeRow] {
        self.sync_index_notes();
        if self.dirty {
            self.index_notes.clear();
            let is_async = self.async_loader.is_some();
            if !is_async {
                let gone: Vec<PathBuf> =
                    self.focus.iter().filter(|f| !f.is_dir()).cloned().collect();
                for f in gone {
                    self.remove_focus(&f);
                }
            }
            let mut out = Vec::new();
            for r in self.shown_tops() {
                let expanded = self.expanded.contains(&r);
                out.push(TreeRow {
                    depth: 0,
                    entry: Arc::new(Self::root_entry(&r)),
                    expanded,
                    is_root: true,
                    skeleton: false,
                    note: None,
                    folder_note: None,
                    empty: false,
                });
                if expanded {
                    if is_async {
                        self.push_children_async(&r, 1, LoadPriority::High, &mut out);
                    } else {
                        self.push_children(&r, 1, &mut out);
                    }
                }
            }
            if is_async && self.pending_restore {
                self.pending_restore = false;
                let mut restored: Vec<PathBuf> = self
                    .restored_expanded
                    .iter()
                    .filter(|p| {
                        self.in_focus(p)
                            && self.is_ancestry_expanded(p)
                            && !self.children.contains_key(p.as_path())
                            && !self.loading.contains_key(p.as_path())
                    })
                    .cloned()
                    .collect();
                restored.sort_by_key(|p| p.components().count());
                for p in restored {
                    self.enqueue(p, LoadPriority::Normal, None);
                }
            }
            self.rows = out;
            self.rows_gen += 1;
            self.dirty = false;
        }
        &self.rows
    }

    pub fn rows_gen(&self) -> u64 {
        self.rows_gen
    }

    pub fn loaded_files(&self) -> impl Iterator<Item = &TreeEntry> {
        let all = self.children.values().flatten();
        all.map(|e| &**e).filter(|e| !e.is_dir)
    }

    pub fn toggle(&mut self, path: &Path) {
        let e = !self.is_expanded(path);
        self.set_expanded(path, e);
    }

    pub fn set_expanded(&mut self, path: &Path, expanded: bool) {
        self.restored_expanded.remove(path);
        let changed = if expanded {
            self.insert_expanded(path)
        } else {
            self.remove_expanded(path)
        };
        if changed {
            self.dirty = true;
        }
    }

    pub fn collapse_all(&mut self) {
        if !self.focus.is_empty() {
            if self.unfocused_expanded.is_none() {
                self.unfocused_expanded = Some(self.expanded.clone());
            }
            let inner: Vec<PathBuf> = self
                .expanded
                .iter()
                .filter(|p| self.focus.iter().any(|f| p.starts_with(f) && *p != f))
                .cloned()
                .collect();
            for p in inner {
                self.restored_expanded.remove(&p);
                self.remove_expanded(&p);
            }
            self.dirty = true;
            return;
        }
        self.expanded.clear();
        self.restored_expanded.clear();
        self.pending_restore = false;
        self.expanded_hash = 0;
        let _ = self.sorted_expanded.take();
        self.dirty = true;
    }

    fn clear_focus(&mut self) {
        self.focus.clear();
        for p in self.unfocused_expanded.take().unwrap_or_default() {
            self.insert_expanded(&p);
        }
        self.dirty = true;
    }

    pub fn session_expanded(&self) -> Vec<PathBuf> {
        let mut v = self.expanded();
        if let Some(saved) = &self.unfocused_expanded {
            v.extend(
                saved
                    .iter()
                    .filter(|p| !self.expanded.contains(*p))
                    .cloned(),
            );
            v.sort();
        }
        v
    }

    pub fn is_expanded(&self, path: &Path) -> bool {
        self.expanded.contains(path)
    }

    pub fn expanded_hash(&self) -> u64 {
        self.expanded_hash
    }

    pub fn expanded(&self) -> Vec<PathBuf> {
        self.sorted_expanded
            .get_or_init(|| {
                let mut v: Vec<PathBuf> = self.expanded.iter().cloned().collect();
                v.sort();
                v
            })
            .clone()
    }

    pub fn record_changes(&mut self, on: bool) {
        if on != self.changes.is_some() {
            self.changes = on.then(Vec::new);
        }
    }

    pub fn take_changes(&mut self) -> Vec<Option<PathBuf>> {
        self.changes
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    pub fn follow(&mut self, main: &TreeModel, changes: &[Option<PathBuf>]) {
        if self.roots != main.roots {
            self.set_roots(main.roots.clone());
        }
        self.set_show_hidden(main.show_hidden);
        self.set_hide_os_hidden(main.hide_os);
        if self.show_other != main.show_other || self.excludes != main.excludes {
            self.set_filter(main.show_other, main.excludes.clone());
        }
        self.set_folder_notes(main.folder_notes, main.folder_note_hide);
        self.set_sort(main.sort);
        self.filter_sig = main.filter_sig;
        if let Some(ix) = main
            .index
            .as_ref()
            .filter(|ix| !self.index.as_ref().is_some_and(|o| Arc::ptr_eq(o, ix)))
        {
            self.set_index(ix.clone());
        }
        for c in changes {
            match c {
                Some(dir) => self.invalidate(dir),
                None => self.invalidate_all(),
            }
        }
    }

    pub fn invalidate(&mut self, dir: &Path) {
        if let Some(c) = &mut self.changes {
            c.push(Some(dir.to_path_buf()));
        }
        if self.async_loader.is_none() {
            self.dir_meta.remove(dir);
            if self.children.remove(dir).is_some() {
                self.dirty = true;
            }
            return;
        }
        if self.children.contains_key(dir) {
            if self.is_dir_visible_expanded(dir) {
                self.enqueue(dir.to_path_buf(), LoadPriority::Low, None);
            } else {
                self.children.remove(dir);
                self.dir_meta.remove(dir);
                self.dirty = true;
            }
        } else if self.loading.contains_key(dir) && self.is_dir_visible_expanded(dir) {
            self.enqueue(dir.to_path_buf(), LoadPriority::Low, None);
        }
    }

    pub fn invalidate_all(&mut self) {
        if let Some(c) = &mut self.changes {
            c.push(None);
        }
        if self.async_loader.is_none() {
            self.children.clear();
            self.dir_meta.clear();
            self.dirty = true;
            return;
        }
        let cached: Vec<PathBuf> = self.children.keys().cloned().collect();
        for dir in cached {
            if !self.is_dir_visible_expanded(&dir) {
                self.children.remove(&dir);
                self.dir_meta.remove(&dir);
                self.dirty = true;
            }
        }
        self.recheck_shown();
    }

    pub fn recheck_shown(&mut self) {
        if self.async_loader.is_none() {
            return;
        }
        let known = self.children.keys().chain(self.loading.keys());
        let mut shown: Vec<PathBuf> = known
            .filter(|d| self.is_dir_visible_expanded(d))
            .cloned()
            .collect();
        shown.sort();
        shown.dedup();
        for dir in shown {
            self.enqueue(dir, LoadPriority::Low, None);
        }
    }

    pub fn reveal(&mut self, path: &Path) -> Option<usize> {
        let root = self
            .roots
            .iter()
            .filter(|r| path.starts_with(r))
            .max_by_key(|r| r.components().count())?
            .clone();
        let mut cur = root.clone();
        self.set_expanded(&cur, true);
        let mut ancestors = vec![cur.clone()];
        if let Ok(rel) = path.strip_prefix(&root) {
            let comps: Vec<_> = rel.components().collect();
            let mut n = comps.len().saturating_sub(1);
            let parent = path.parent().filter(|_| n > 0);
            if parent.is_some_and(|d| {
                self.folder_note_hide && self.folder_note_of(d).is_some_and(|f| f == path)
            }) {
                n -= 1;
            }
            for c in comps.iter().take(n) {
                cur.push(c);
                self.set_expanded(&cur, true);
                ancestors.push(cur.clone());
            }
        }
        if self.async_loader.is_some() {
            for anc in &ancestors {
                if !self.children.contains_key(anc) && !self.loading.contains_key(anc) {
                    self.enqueue(anc.clone(), LoadPriority::High, None);
                } else if self.loading.contains_key(anc) {
                    let seq = self.next_seq;
                    let updated = self
                        .async_loader
                        .as_mut()
                        .and_then(|l| l.upgrade_if_queued(anc, LoadPriority::High, seq));
                    if let Some(eff) = updated {
                        if eff == seq {
                            self.next_seq += 1;
                        }
                        self.loading.insert(anc.clone(), eff);
                    }
                }
            }
        }
        let rows = self.rows();
        let from = rows
            .iter()
            .position(|r| r.is_root && r.entry.path == root)
            .unwrap_or(0);
        let find = |from: usize| {
            rows[from..]
                .iter()
                .position(|r| !r.skeleton && r.entry.path == path)
                .or_else(|| {
                    rows[from..]
                        .iter()
                        .position(|r| r.folder_note.as_deref() == Some(path))
                })
                .map(|i| i + from)
        };
        find(from).or_else(|| find(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_in_lists_loaded_note_children_without_io() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("root");
        let a = root.join("a");
        std::fs::create_dir_all(a.join("sub")).unwrap();
        for f in ["x.md", "y.typ", "pic.png"] {
            std::fs::write(a.join(f), "").unwrap();
        }
        std::fs::create_dir_all(root.join("b")).unwrap();
        let mut m = TreeModel::new(vec![root.clone()], false);
        m.set_expanded(&root, true);
        m.set_expanded(&a, true);
        m.rows();
        let reads = m.dir_reads();
        assert_eq!(
            m.notes_in(&a),
            Some(vec!["x.md".to_string(), "y.typ".to_string()])
        );
        assert_eq!(m.notes_in(&root.join("b")), None, "never read and no index");
        assert_eq!(m.dir_reads(), reads);
    }

    #[test]
    fn a_closed_folder_is_empty_only_when_its_listing_is_known_and_empty() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("root");
        let (empty, full, unread, noted) = (
            root.join("empty"),
            root.join("full"),
            root.join("unread"),
            root.join("noted"),
        );
        for d in [&empty, &full, &unread, &noted] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(full.join("x.md"), "").unwrap();
        std::fs::write(noted.join("noted.md"), "").unwrap();
        let mut m = TreeModel::new(vec![root.clone()], false);
        m.set_expanded(&root, true);
        for d in [&empty, &full, &noted] {
            m.set_expanded(d, true);
            m.rows();
            m.set_expanded(d, false);
        }
        let reads = m.dir_reads();
        let empty_of = |m: &mut TreeModel, p: &Path| {
            m.rows().iter().find(|r| r.entry.path == p).map(|r| r.empty)
        };
        assert_eq!(empty_of(&mut m, &empty), Some(true));
        assert_eq!(empty_of(&mut m, &full), Some(false));
        assert_eq!(empty_of(&mut m, &unread), Some(false), "never listed");
        assert_eq!(
            empty_of(&mut m, &noted),
            Some(true),
            "only its hidden folder note"
        );
        assert_eq!(m.dir_reads(), reads, "no read for the mark");
        std::fs::write(empty.join("new.md"), "").unwrap();
        m.invalidate(&empty);
        assert_eq!(
            empty_of(&mut m, &empty),
            Some(false),
            "stale listing dropped"
        );
    }

    fn synthetic_cache(n_dirs: usize, per_dir: usize) -> (tempfile::TempDir, PathBuf, PathBuf) {
        synthetic_cache_of(n_dirs, per_dir, FileKind::Markdown)
    }

    fn synthetic_cache_of(
        n_dirs: usize,
        per_dir: usize,
        kind: FileKind,
    ) -> (tempfile::TempDir, PathBuf, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("root");
        let m = expanded_model(&root, n_dirs);
        let mut dirs = Vec::new();
        for d in 0..n_dirs {
            let dir = root.join(format!("dir{d:03}"));
            let entries: Vec<Arc<TreeEntry>> = (0..per_dir)
                .map(|i| TreeEntry {
                    name: format!("note {i:03}.md"),
                    path: dir.join(format!("note {i:03}.md")),
                    is_dir: false,
                    kind,
                })
                .map(Arc::new)
                .collect();
            let entries_c = entries
                .iter()
                .map(|e| CachedEntry {
                    name: e.name.clone(),
                    path: e.path.to_str().unwrap().to_string(),
                    is_dir: false,
                    kind: kind_to_u8(e.kind),
                })
                .collect();
            dirs.push(CachedDir {
                path: dir.to_str().unwrap().to_string(),
                dir_mtime_ms: Some(1),
                content_hash: entries_content_hash(&entries),
                has_symlinks: false,
                entries: entries_c,
            });
        }
        let snap = TreeCacheSnapshot {
            saved_at_ms: now_ms(),
            config_hash: m.config_hash(),
            roots_hash: m.roots_hash(),
            dirs,
        };
        let cache = t.path().join("tree.bin");
        TreeModel::save_cache_snapshot(&cache, &snap).unwrap();
        (t, cache, root)
    }

    fn expanded_model(root: &Path, n_dirs: usize) -> TreeModel {
        let mut m = TreeModel::new(vec![root.to_path_buf()], false);
        for d in 0..n_dirs {
            m.set_expanded(&root.join(format!("dir{d:03}")), true);
        }
        m.set_expanded(root, true);
        m
    }

    #[test]
    fn cache_with_kinds_of_another_build_is_not_seeded() {
        let (_t, cache, root) = synthetic_cache_of(2, 3, FileKind::Image);
        let mut m = expanded_model(&root, 2);
        assert_eq!(m.seed_from_cache(&cache), 0);
    }

    #[test]
    fn seeding_records_the_hash_of_what_was_seeded() {
        let (_t, cache, root) = synthetic_cache(5, 7);
        let mut m = expanded_model(&root, 5);
        assert_eq!(m.seed_from_cache(&cache), 5);
        assert_eq!(m.last_persisted_hash, Some(m.collect_cache_dirs(true).0));
        assert!(
            m.cache_snapshot().is_none(),
            "a freshly seeded cache needs no resave"
        );
    }

    #[test]
    #[ignore = "perf measurement"]
    fn seed_time_at_the_cache_caps() {
        let (_t, cache, root) = synthetic_cache(MAX_CACHED_DIRS, 97);
        let mut best = f64::MAX;
        for _ in 0..7 {
            let mut m = expanded_model(&root, MAX_CACHED_DIRS);
            let t = std::time::Instant::now();
            assert_eq!(m.seed_from_cache(&cache), MAX_CACHED_DIRS);
            best = best.min(t.elapsed().as_secs_f64() * 1000.0);
        }
        println!(
            "PERF tree seed_from_cache 256 dirs / {} entries: best of 7 {best:.1} ms",
            MAX_CACHED_DIRS * 97
        );
    }

    #[test]
    #[ignore = "perf measurement"]
    fn rows_and_snapshot_time_with_50000_files() {
        let t = tempfile::tempdir().unwrap();
        for d in 0..200 {
            let dir = t.path().join(format!("dir{d:03}"));
            std::fs::create_dir_all(&dir).unwrap();
            for i in 0..250 {
                std::fs::write(dir.join(format!("note {i:03}.md")), "").unwrap();
            }
        }
        let mut m = expanded_model(t.path(), 200);
        let rows = m.rows().len();
        let median = |mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            (v[v.len() / 2], v[v.len() - 1])
        };
        let (mut toggle, mut snap) = (Vec::new(), Vec::new());
        for i in 0..40 {
            m.set_expanded(&t.path().join("dir000"), i % 2 == 1);
            let at = std::time::Instant::now();
            std::hint::black_box(m.rows().len());
            toggle.push(at.elapsed().as_secs_f64() * 1000.0);
        }
        if let Some((hash, _)) = m.cache_snapshot() {
            m.mark_cache_persisted(hash);
        }
        for _ in 0..40 {
            let at = std::time::Instant::now();
            std::hint::black_box(m.cache_snapshot().is_some());
            snap.push(at.elapsed().as_secs_f64() * 1000.0);
        }
        println!(
            "PERF tree {rows} rows: rows() after a toggle median/max {:.1?} ms, unchanged cache_snapshot {:.1?} ms",
            median(toggle),
            median(snap)
        );
    }

    #[test]
    fn sort_label_names_key_and_order() {
        assert_eq!(TreeSort::default().label(), "Name, asc.");
        assert_eq!(
            TreeSort {
                key: SortKey::Modified,
                desc: true
            }
            .label(),
            "Modified, desc."
        );
    }

    #[test]
    fn collapse_all_in_focus_closes_only_the_shown_folders_and_leaving_restores() {
        let t = tempfile::tempdir().unwrap();
        let (r, a) = (t.path().to_path_buf(), t.path().join("a"));
        let (b, c, x) = (a.join("b"), a.join("b/c"), r.join("x"));
        for d in [&c, &x] {
            std::fs::create_dir_all(d).unwrap();
        }
        let mut m = TreeModel::new(vec![r.clone()], false);
        for d in [&r, &a, &b, &c, &x] {
            m.set_expanded(d, true);
        }
        let before = m.expanded();
        m.set_focus(Some(a.clone()));
        m.collapse_all();
        assert_eq!(m.expanded(), vec![r.clone(), a.clone(), x.clone()]);
        assert_eq!(m.session_expanded(), before);
        m.collapse_all();
        assert_eq!(m.expanded(), vec![r.clone(), a.clone(), x.clone()]);
        m.set_focus(None);
        assert_eq!(m.expanded(), before);
        m.set_focus(Some(a.clone()));
        m.collapse_all();
        m.set_expanded(&b, true);
        m.set_focus(Some(b.clone()));
        m.set_focus(None);
        assert_eq!(m.expanded(), before, "breadcrumb moves keep the snapshot");
        m.collapse_all();
        assert!(m.expanded().is_empty());
        assert_eq!(m.session_expanded(), Vec::<PathBuf>::new());
    }

    #[test]
    fn os_hidden_means_the_hidden_or_system_attribute() {
        assert!(os_hidden_attrs(0x2));
        assert!(os_hidden_attrs(0x4));
        assert!(os_hidden_attrs(0x26));
        assert!(!os_hidden_attrs(0x20));
        assert!(!os_hidden_attrs(0x10));
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join("desktop.ini"), "").unwrap();
        let mut m = TreeModel::new(vec![t.path().to_path_buf()], false);
        m.set_hide_os_hidden(true);
        m.set_expanded(t.path(), true);
        assert_eq!(m.rows().len(), 2, "a plain file is never OS-hidden");
    }

    fn names(rows: &[TreeRow]) -> Vec<String> {
        rows.iter()
            .map(|r| format!("{}{}", " ".repeat(r.depth as usize), r.entry.name))
            .collect()
    }

    fn entry(name: &str, is_dir: bool) -> Arc<TreeEntry> {
        Arc::new(TreeEntry {
            name: name.into(),
            path: PathBuf::from("/r/Foo").join(name),
            is_dir,
            kind: if is_dir {
                FileKind::Other
            } else {
                FileKind::from_path(Path::new(name))
            },
        })
    }

    #[test]
    fn folder_note_detection() {
        let name =
            |n: Option<&Path>| n.map(|p| p.file_name().unwrap().to_string_lossy().into_owned());
        let kids = |v: &[(&str, bool)]| v.iter().map(|(n, d)| entry(n, *d)).collect::<Vec<_>>();
        assert_eq!(
            name(folder_note(
                "Foo",
                &kids(&[("a.md", false), ("Foo.md", false)])
            )),
            Some("Foo.md".into())
        );
        assert_eq!(
            name(folder_note("Foo", &kids(&[("Foo.typ", false)]))),
            Some("Foo.typ".into())
        );
        assert_eq!(
            name(folder_note(
                "Foo",
                &kids(&[("Foo.typ", false), ("Foo.md", false)])
            )),
            Some("Foo.md".into()),
            ".md wins"
        );
        assert_eq!(
            folder_note(
                "Foo",
                &kids(&[
                    ("foo.md", false),
                    ("Foo.png", false),
                    ("Foo.txt", false),
                    ("Foo.md.bak", false)
                ])
            ),
            None,
            "exact stem, note kinds only"
        );
        assert_eq!(
            folder_note("Foo", &kids(&[("Foo.md", true)])),
            None,
            "a folder is no note"
        );
        assert_eq!(
            name(folder_note("Foo", &kids(&[("Foo.MD", false)]))),
            Some("Foo.MD".into())
        );
        assert_eq!(folder_note("Foo", &[]), None);
    }

    #[test]
    fn folder_note_row_follows_a_deleted_note_after_invalidate() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("root");
        std::fs::create_dir_all(r.join("Foo")).unwrap();
        std::fs::write(r.join("Foo/Foo.md"), "").unwrap();
        let mut m = TreeModel::new(vec![r.clone()], false);
        m.toggle(&r);
        m.toggle(&r.join("Foo"));
        m.rows();
        m.toggle(&r.join("Foo"));
        assert!(m.rows()[1].folder_note.is_some());
        std::fs::remove_file(r.join("Foo/Foo.md")).unwrap();
        m.invalidate(&r.join("Foo"));
        assert!(m.rows()[1].folder_note.is_none());
    }

    #[test]
    fn folder_note_rows_hide_and_reveal() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("root");
        std::fs::create_dir_all(r.join("Foo")).unwrap();
        std::fs::create_dir_all(r.join("Plain")).unwrap();
        for f in ["Foo/Foo.md", "Foo/Other.md", "Plain/x.md", "root.md"] {
            std::fs::write(r.join(f), "").unwrap();
        }
        let mut m = TreeModel::new(vec![r.clone()], false);
        m.toggle(&r);
        assert!(m.rows().iter().all(|x| x.folder_note.is_none()));
        m.toggle(&r.join("Foo"));
        m.toggle(&r.join("Plain"));
        let note = r.join("Foo/Foo.md");
        let foo = m.rows().iter().find(|x| x.entry.name == "Foo").unwrap();
        assert_eq!(foo.folder_note.as_deref(), Some(note.as_path()));
        assert!(
            m.rows()
                .iter()
                .find(|x| x.entry.name == "Plain")
                .unwrap()
                .folder_note
                .is_none()
        );
        assert!(m.rows()[0].folder_note.is_none(), "a root has none");
        assert_eq!(
            names(m.rows()),
            vec!["root", " Foo", "  Other.md", " Plain", "  x.md", " root.md"],
            "note row hidden"
        );
        m.toggle(&r.join("Foo"));
        assert_eq!(m.reveal(&note), Some(1), "reveal selects the folder row");
        assert!(!m.is_expanded(&r.join("Foo")), "and does not open it");
        m.toggle(&r.join("Foo"));
        m.set_folder_notes(true, false);
        assert!(names(m.rows()).contains(&"  Foo.md".to_string()));
        let i = m.reveal(&note).unwrap();
        assert_eq!(m.rows()[i].entry.name, "Foo.md");
        m.set_folder_notes(false, true);
        assert!(m.rows().iter().all(|x| x.folder_note.is_none()));
        assert!(
            names(m.rows()).contains(&"  Foo.md".to_string()),
            "switched off: nothing hidden"
        );
    }

    #[test]
    fn an_unloaded_folder_takes_its_note_from_the_index() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("root");
        std::fs::create_dir_all(r.join("Foo")).unwrap();
        let note = r.join("Foo/Foo.md");
        std::fs::write(&note, "").unwrap();
        let index = Arc::new(RwLock::new(Index::new()));
        let mut m = TreeModel::new(vec![r.clone()], false);
        m.set_index(index.clone());
        m.toggle(&r);
        assert!(m.rows()[1].folder_note.is_none(), "not indexed yet");
        {
            let mut ix = index.write();
            ix.insert(
                note.clone(),
                0,
                "Foo/Foo.md".into(),
                FileKind::Markdown,
                Some(crate::index::NoteData {
                    mtime_ms: 0,
                    size: 0,
                    scan: Default::default(),
                }),
            );
            ix.bump();
        }
        assert_eq!(m.rows()[1].folder_note.as_deref(), Some(note.as_path()));
        assert_eq!(m.reveal(&note), Some(1), "reveal selects the folder row");
        assert!(!m.is_expanded(&r.join("Foo")), "and does not open it");
        assert_eq!(m.dir_reads(), 1, "Foo was never read");
    }

    #[test]
    fn kind_u8_roundtrip() {
        for kind in [
            FileKind::Markdown,
            FileKind::Typst,
            FileKind::Image,
            FileKind::Other,
            FileKind::Excalidraw,
            FileKind::Pdf,
            FileKind::Svg,
            FileKind::Html,
            FileKind::Sheet,
            FileKind::Document,
            FileKind::D2,
        ] {
            assert_eq!(kind_from_u8(kind_to_u8(kind)), Some(kind));
        }
        assert_eq!(kind_from_u8(11), None);
    }

    #[test]
    fn natural_order() {
        let mut v = vec!["a10", "a2", "B", "a02x", "a1"];
        v.sort_by(|a, b| natural_cmp(&a.to_lowercase(), &b.to_lowercase()));
        assert_eq!(v, vec!["a1", "a2", "a02x", "a10", "B"]);
    }

    #[test]
    fn a_name_comes_before_the_longer_names_that_start_with_it() {
        let mut v = vec![
            "note 1.md",
            "note-old.md",
            "note.typ",
            "note.md",
            "v1.10",
            "v1.2",
        ];
        v.sort_by(|a, b| name_cmp(a, b));
        assert_eq!(
            v,
            [
                "note.md",
                "note.typ",
                "note 1.md",
                "note-old.md",
                "v1.2",
                "v1.10"
            ]
        );
    }

    #[test]
    fn numbered_folders_are_in_the_order_of_their_numbers() {
        let t = tempfile::tempdir().unwrap();
        for d in ["1.2", "1.1.1", "1.10", "1.1", "1"] {
            std::fs::create_dir(t.path().join(d)).unwrap();
        }
        for f in ["1.1 b.md", "1.1.md"] {
            std::fs::write(t.path().join(f), "").unwrap();
        }
        let v = read_dir_sorted(t.path(), false, TreeSort::default()).unwrap();
        let v: Vec<&str> = v.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            v,
            ["1", "1.1", "1.1.1", "1.2", "1.10", "1.1.md", "1.1 b.md"]
        );
    }

    #[test]
    fn sorted_and_hidden() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir(t.path().join("zdir")).unwrap();
        std::fs::create_dir(t.path().join(".git")).unwrap();
        for f in ["b.md", "A.md", "note10.md", "note2.md", ".hidden", "p.png"] {
            std::fs::write(t.path().join(f), "").unwrap();
        }
        let v = read_dir_sorted(t.path(), false, TreeSort::default()).unwrap();
        let n: Vec<_> = v.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            n,
            vec!["zdir", "A.md", "b.md", "note2.md", "note10.md", "p.png"]
        );
        assert_eq!(v[5].kind, FileKind::Image);
        assert_eq!(
            read_dir_sorted(t.path(), true, TreeSort::default())
                .unwrap()
                .len(),
            8
        );
        assert!(read_dir_sorted(&t.path().join("nope"), false, TreeSort::default()).is_err());
    }

    #[test]
    fn sort_orders_keep_folders_first() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir(t.path().join("adir")).unwrap();
        let base = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        for (i, f) in ["f1.md", "f2.md", "f10.md"].iter().enumerate() {
            let file = std::fs::File::create(t.path().join(f)).unwrap();
            file.set_modified(base + std::time::Duration::from_secs(100 - i as u64))
                .unwrap();
        }
        let list = |key, desc| -> Vec<String> {
            read_dir_sorted(t.path(), false, TreeSort { key, desc })
                .unwrap()
                .into_iter()
                .map(|e| e.name.clone())
                .collect()
        };
        assert_eq!(
            list(SortKey::Name, false),
            ["adir", "f1.md", "f2.md", "f10.md"]
        );
        assert_eq!(
            list(SortKey::Name, true),
            ["adir", "f10.md", "f2.md", "f1.md"]
        );
        assert_eq!(
            list(SortKey::Modified, false),
            ["adir", "f10.md", "f2.md", "f1.md"]
        );
        assert_eq!(
            list(SortKey::Modified, true),
            ["adir", "f1.md", "f2.md", "f10.md"]
        );
        assert_eq!(list(SortKey::Created, false).len(), 4);
    }

    #[test]
    fn a_second_tree_follows_the_main_trees_settings_and_changes_but_keeps_its_own_view() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("r");
        std::fs::create_dir_all(r.join("a")).unwrap();
        std::fs::create_dir_all(r.join("b")).unwrap();
        let mut main = TreeModel::new(vec![r.clone()], false);
        main.set_expanded(&r, true);
        main.record_changes(true);
        let mut two = TreeModel::new(vec![], false);
        two.follow(&main, &[]);
        two.set_focus(Some(r.join("b")));
        assert_eq!(names(two.rows()), vec!["b", " "], "an empty folder note");
        assert_eq!(names(main.rows()), vec!["r", " a", " b"]);
        std::fs::write(r.join("b/new.md"), "").unwrap();
        main.invalidate(&r.join("b"));
        main.set_sort(TreeSort {
            key: SortKey::Name,
            desc: true,
        });
        let changes = main.take_changes();
        assert_eq!(changes, vec![Some(r.join("b"))]);
        assert!(main.take_changes().is_empty(), "drained");
        two.follow(&main, &changes);
        assert_eq!(names(two.rows()), vec!["b", " new.md"]);
        assert_eq!(two.focus(), Some(r.join("b").as_path()), "own focus");
        assert_eq!(names(main.rows()), vec!["r", " b", " a"], "own expansion");
        main.record_changes(false);
        main.invalidate_all();
        assert!(main.take_changes().is_empty(), "not recorded when off");
    }

    #[test]
    fn several_folders_and_whole_roots_can_be_shown_at_once() {
        let t = tempfile::tempdir().unwrap();
        let (r1, r2) = (t.path().join("one"), t.path().join("two"));
        std::fs::create_dir_all(r1.join("a/b")).unwrap();
        std::fs::create_dir_all(r1.join("c")).unwrap();
        std::fs::write(r1.join("a/x.md"), "").unwrap();
        std::fs::create_dir_all(r2.join("d")).unwrap();
        let mut m = TreeModel::new(vec![r1.clone(), r2.clone()], false);
        m.set_focus(Some(r1.join("a")));
        m.add_focus(r2.clone());
        assert_eq!(m.focuses(), [r1.join("a"), r2.clone()]);
        assert_eq!(names(m.rows()), vec!["a", " b", " x.md", "two", " d"]);
        assert!(m.rows().iter().filter(|r| r.depth == 0).all(|r| r.is_root));
        m.add_focus(r1.join("a/b"));
        assert_eq!(m.focuses().len(), 2, "already shown inside a");
        m.add_focus(t.path().join("elsewhere"));
        assert_eq!(m.focuses().len(), 2, "outside the roots");
        m.add_focus(r1.clone());
        assert_eq!(m.focuses(), [r2.clone(), r1.clone()], "the root replaces a");
        m.collapse_all();
        assert_eq!(names(m.rows()), vec!["two", " d", "one", " a", " c"]);
        m.remove_focus(&r2);
        assert_eq!(m.focuses(), std::slice::from_ref(&r1));
        m.set_focuses(vec![r1.join("c"), r2.clone(), t.path().join("elsewhere")]);
        assert_eq!(m.focuses(), [r1.join("c"), r2.clone()]);
        m.set_focuses(vec![r1.clone()]);
        m.set_roots(vec![r2.clone()]);
        assert_eq!(m.focus(), None, "a focus outside the new roots goes");
        m.set_roots(vec![r1, r2.clone()]);
        m.set_focus(Some(r2.clone()));
        m.remove_focus(&r2);
        assert_eq!(m.focus(), None);
        assert_eq!(names(m.rows())[0], "one");
    }

    #[test]
    fn sort_change_rereads_and_focus_replaces_roots() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("root");
        std::fs::create_dir_all(r.join("a/b")).unwrap();
        std::fs::write(r.join("a/x.md"), "").unwrap();
        std::fs::write(r.join("z.md"), "").unwrap();
        let mut m = TreeModel::new(vec![r.clone()], false);
        m.toggle(&r);
        m.set_sort(TreeSort {
            key: SortKey::Name,
            desc: true,
        });
        assert_eq!(names(m.rows()), vec!["root", " a", " z.md"]);
        m.set_focus(Some(r.join("a")));
        assert_eq!(names(m.rows()), vec!["a", " b", " x.md"]);
        assert!(m.rows()[0].is_root);
        m.set_focus(Some(t.path().join("elsewhere")));
        assert_eq!(
            m.focus(),
            Some(r.join("a").as_path()),
            "outside the roots is ignored"
        );
        m.set_roots(vec![t.path().join("other")]);
        assert_eq!(m.focus(), None);
        m.set_roots(vec![r.clone()]);
        m.set_focus(None);
        assert_eq!(names(m.rows())[0], "root");
    }

    #[test]
    fn lazy_and_reveal() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("root");
        std::fs::create_dir_all(r.join("a/b/c")).unwrap();
        std::fs::create_dir_all(r.join("other")).unwrap();
        std::fs::write(r.join("a/b/c/deep.md"), "").unwrap();
        std::fs::write(r.join("a/x.md"), "").unwrap();
        let mut m = TreeModel::new(vec![r.clone()], false);
        assert_eq!(names(m.rows()), vec!["root"]);
        assert_eq!(m.dir_reads(), 0);
        m.toggle(&r);
        assert_eq!(names(m.rows()), vec!["root", " a", " other"]);
        assert_eq!(m.dir_reads(), 1);
        assert_eq!(m.loaded_files().count(), 0, "folders only");
        let g = m.rows_gen();
        let idx = m.reveal(&r.join("a/b/c/deep.md")).unwrap();
        assert_eq!(m.rows()[idx].entry.name, "deep.md");
        assert_eq!(m.rows()[idx].depth, 4);
        assert_eq!(m.dir_reads(), 4);
        assert!(m.rows_gen() > g, "a load rebuilds the rows");
        let mut files: Vec<_> = m.loaded_files().map(|e| e.name.as_str()).collect();
        files.sort_unstable();
        assert_eq!(files, vec!["deep.md", "x.md"]);
        m.toggle(&r.join("a"));
        assert_eq!(names(m.rows()), vec!["root", " a", " other"]);
        m.toggle(&r.join("a"));
        assert_eq!(m.dir_reads(), 4);
        std::fs::write(r.join("a/new.md"), "").unwrap();
        assert!(!names(m.rows()).iter().any(|n| n.contains("new.md")));
        m.invalidate(&r.join("a"));
        assert!(names(m.rows()).iter().any(|n| n.contains("new.md")));
        assert!(m.expanded().contains(&r.join("a/b")));
        assert_eq!(m.reveal(&t.path().join("elsewhere.md")), None);
        m.invalidate_all();
        m.rows();
    }

    #[test]
    fn a_nested_root_shows_twice_and_reveal_picks_the_innermost_root() {
        let t = tempfile::tempdir().unwrap();
        let outer = t.path().join("outer");
        let inner = outer.join("inner");
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::write(inner.join("x.md"), "").unwrap();
        let mut m = TreeModel::new(vec![outer.clone(), inner.clone()], false);
        m.set_expanded(&outer, true);
        let idx = m.reveal(&inner.join("x.md")).unwrap();
        assert_eq!(
            names(m.rows()),
            vec!["outer", " inner", "  x.md", "inner", " x.md"]
        );
        assert_eq!((idx, m.rows()[idx].depth), (4, 1));
        std::fs::rename(inner.join("x.md"), inner.join("y.md")).unwrap();
        m.invalidate(&inner);
        assert_eq!(
            names(m.rows()),
            vec!["outer", " inner", "  y.md", "inner", " y.md"]
        );
    }

    #[test]
    fn expanded_hash_is_order_independent_and_incremental() {
        fn assert_sync<T: Sync>() {}
        assert_sync::<TreeModel>();

        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("root");
        let a = r.join("dir_01");
        let b = r.join("dir_02");
        let c = r.join("dir_03");
        let d = r.join("dir_00");

        let mut m1 = TreeModel::new(vec![r.clone()], false);
        let mut m2 = TreeModel::new(vec![r.clone()], false);
        assert_eq!(m1.expanded_hash(), 0);
        assert!(m1.expanded().is_empty());

        m1.set_expanded(&a, true);
        m1.set_expanded(&b, true);
        m1.set_expanded(&c, true);

        m2.set_expanded(&c, true);
        m2.set_expanded(&a, true);
        m2.set_expanded(&b, true);

        assert_eq!(m1.expanded_hash(), m2.expanded_hash());
        assert_eq!(m1.expanded(), m2.expanded());
        assert_ne!(m1.expanded_hash(), 0);

        m1.set_expanded(&b, false);
        let mut m3 = TreeModel::new(vec![r], false);
        m3.set_expanded(&c, true);
        m3.set_expanded(&a, true);
        assert_eq!(m1.expanded_hash(), m3.expanded_hash());
        assert_eq!(m1.expanded(), vec![a.clone(), c.clone()]);

        m3.set_expanded(&d, true);
        assert_ne!(m3.expanded_hash(), m1.expanded_hash());
        m3.set_expanded(&d, false);
        assert_eq!(m3.expanded_hash(), m1.expanded_hash());

        m1.set_expanded(&a, false);
        m1.set_expanded(&c, false);
        assert_eq!(m1.expanded_hash(), 0);
        assert!(m1.expanded().is_empty());
    }

    #[test]
    fn expanded_hash_invariants_and_sorted_cache_invalidation() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("root");
        let a = r.join("alpha");
        let b = r.join("beta");
        let c = r.join("gamma");
        let deep = b.join("sub");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("note.md"), "").unwrap();

        let mut m = TreeModel::new(vec![r.clone()], false);
        assert!(m.expanded().is_empty());

        m.set_expanded(&c, true);
        assert_eq!(m.expanded(), vec![c.clone()]);
        let h_c = m.expanded_hash();

        m.set_expanded(&c, true);
        assert_eq!(m.expanded_hash(), h_c);
        assert_eq!(m.expanded(), vec![c.clone()]);
        m.set_expanded(&r.join("absent"), false);
        assert_eq!(m.expanded_hash(), h_c);
        assert_eq!(m.expanded(), vec![c.clone()]);

        m.toggle(&a);
        assert_eq!(m.expanded(), vec![a.clone(), c.clone()]);
        assert_ne!(m.expanded_hash(), h_c);
        m.toggle(&a);
        assert_eq!(m.expanded_hash(), h_c);
        assert_eq!(m.expanded(), vec![c.clone()]);

        m.set_focus(Some(t.path().join("outside")));
        assert_eq!(m.expanded_hash(), h_c);
        assert_eq!(m.expanded(), vec![c.clone()]);

        m.set_focus(Some(b.clone()));
        assert_eq!(m.expanded(), vec![b.clone(), c.clone()]);
        let mut expected_bc = TreeModel::new(vec![r.clone()], false);
        expected_bc.set_expanded(&b, true);
        expected_bc.set_expanded(&c, true);
        assert_eq!(m.expanded_hash(), expected_bc.expanded_hash());

        let h_bc = m.expanded_hash();
        m.set_focus(Some(c.clone()));
        assert_eq!(m.expanded_hash(), h_bc);
        assert_eq!(m.expanded(), vec![b.clone(), c.clone()]);
        m.set_focus(None);
        assert_eq!(m.expanded_hash(), h_bc);
        assert_eq!(m.expanded(), vec![b.clone(), c.clone()]);
        m.set_focus(Some(c.clone()));

        m.collapse_all();
        assert_eq!(m.expanded(), vec![b.clone(), c.clone()]);
        assert_eq!(m.expanded_hash(), h_bc);
        m.collapse_all();
        assert_eq!(m.expanded(), vec![b.clone(), c.clone()]);
        assert_eq!(m.expanded_hash(), h_bc);

        m.set_roots(vec![t.path().join("other")]);
        assert_eq!(m.focus(), None);
        assert_eq!(m.expanded_hash(), h_bc);
        assert_eq!(m.expanded(), vec![b.clone(), c.clone()]);

        m.collapse_all();
        assert_eq!(m.expanded_hash(), 0);
        assert!(m.expanded().is_empty());

        m.set_roots(vec![r.clone()]);
        assert!(m.reveal(&deep.join("note.md")).is_some());
        let mut expected_reveal = TreeModel::new(vec![r.clone()], false);
        expected_reveal.set_expanded(&r, true);
        expected_reveal.set_expanded(&b, true);
        expected_reveal.set_expanded(&deep, true);
        assert_eq!(m.expanded_hash(), expected_reveal.expanded_hash());
        assert_eq!(m.expanded(), expected_reveal.expanded());
    }

    #[test]
    fn filtered_read_dir_excludes_before_sort_and_metadata() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("root");
        std::fs::create_dir_all(r.join("skip_dir")).unwrap();
        std::fs::create_dir_all(r.join("sub")).unwrap();
        std::fs::write(r.join("sub/keep.md"), "").unwrap();
        std::fs::write(r.join("sub/ignore.bak"), "").unwrap();
        std::fs::write(r.join("note.md"), "").unwrap();
        std::fs::write(r.join("pic.png"), "").unwrap();
        std::fs::write(r.join("blob.bin"), "").unwrap();
        std::fs::write(r.join(".dot.md"), "").unwrap();

        let ex = ExcludeSet::new(&["skip_dir", "*.bak", "sub/ignore.bak"]);
        let v = read_dir_sorted_filtered(
            &r,
            false,
            false,
            &ex,
            "",
            TreeSort {
                key: SortKey::Modified,
                desc: false,
            },
        )
        .unwrap();
        let n: Vec<_> = v.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(n, vec!["sub", "note.md", "pic.png"]);

        let sub =
            read_dir_sorted_filtered(&r.join("sub"), false, true, &ex, "sub", TreeSort::default())
                .unwrap();
        assert_eq!(
            sub.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            vec!["keep.md"]
        );
    }

    #[test]
    fn expanded_empty_folder_gets_an_empty_note_row() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("root");
        std::fs::create_dir_all(r.join("sub")).unwrap();
        for is_async in [false, true] {
            let mut m = TreeModel::new(vec![r.clone()], false);
            if is_async {
                m.enable_async(Arc::new(|| {}));
            }
            m.set_expanded(&r, true);
            m.set_expanded(&r.join("sub"), true);
            m.wait_idle();
            m.poll_loads();
            let rows = m.rows();
            let last = rows.last().unwrap();
            assert_eq!(last.note, Some(RowNote::Empty), "async={is_async}");
            assert!(
                last.skeleton && last.depth == 2,
                "a note row is not an entry"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_folder_gets_an_error_note_row() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("root");
        let locked = r.join("locked");
        std::fs::create_dir_all(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        struct Restore(PathBuf);
        impl Drop for Restore {
            fn drop(&mut self) {
                let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
            }
        }
        let _restore = Restore(locked.clone());
        let readable = std::fs::read_dir(&locked).is_ok();
        for is_async in [false, true] {
            let mut m = TreeModel::new(vec![r.clone()], false);
            if is_async {
                m.enable_async(Arc::new(|| {}));
            }
            m.set_expanded(&r, true);
            m.set_expanded(&locked, true);
            m.wait_idle();
            m.poll_loads();
            let note = m.rows().last().unwrap().note.clone();
            if !readable {
                assert!(
                    matches!(note, Some(RowNote::Unreadable(ref e)) if !e.is_empty()),
                    "async={is_async}: {note:?}"
                );
            }
        }
    }

    #[test]
    fn async_lazy_spawn_skeleton_and_poll() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("root");
        std::fs::create_dir_all(r.join("sub")).unwrap();
        std::fs::write(r.join("a.md"), "").unwrap();
        std::fs::write(r.join("sub/b.md"), "").unwrap();

        let woken = Arc::new(AtomicUsize::new(0));
        let w = woken.clone();
        let mut m = TreeModel::new(vec![r.clone()], false);
        m.enable_async(Arc::new(move || {
            w.fetch_add(1, AtomicOrdering::Relaxed);
        }));
        m.set_expanded(&r, true);
        assert_eq!(m.dir_reads(), 0);
        assert!(!m.has_pending_loads());

        m.set_async_paused(true);
        let rows = m.rows();
        assert_eq!(rows.len(), 1 + SKELETON_ROWS);
        assert!(rows[0].is_root && !rows[0].skeleton);
        for (idx, row) in rows[1..].iter().enumerate() {
            assert!(row.skeleton, "row {idx} should be skeleton");
            assert_eq!(row.depth, 1);
            assert!(!row.is_root && !row.expanded);
        }
        assert!(m.has_pending_loads());
        assert!(m.is_loading(&r));

        m.set_async_paused(false);
        m.wait_idle();
        assert!(!m.has_pending_loads());
        assert!(!m.is_loading(&r));
        assert!(woken.load(AtomicOrdering::Relaxed) >= 1);
        assert_eq!(names(m.rows()), vec!["root", " sub", " a.md"]);
        assert_eq!(m.dir_reads(), 1, "collapsed sub must not be read");
    }

    #[test]
    fn wait_idle_returns_only_after_the_loader_woke_the_ui() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("root");
        std::fs::create_dir_all(&r).unwrap();
        std::fs::write(r.join("a.md"), "").unwrap();
        let woken = Arc::new(AtomicUsize::new(0));
        let w = woken.clone();
        let mut m = TreeModel::new(vec![r.clone()], false);
        m.enable_async(Arc::new(move || {
            std::thread::sleep(Duration::from_millis(100));
            w.fetch_add(1, AtomicOrdering::Relaxed);
        }));
        m.set_expanded(&r, true);
        let _ = m.rows();
        m.wait_idle();
        assert_eq!(woken.load(AtomicOrdering::Relaxed), 1);
        assert_eq!(names(m.rows()), vec!["root", " a.md"]);
    }

    #[test]
    fn async_priority_queue_orders_high_normal_low_and_upgrades() {
        let mut loader = TreeLoader::new(
            Arc::new(|| {}),
            1,
            vec![],
            (false, false),
            true,
            ExcludeSet::default(),
            TreeSort::default(),
            Arc::new(AtomicUsize::new(0)),
        );
        loader.spawned = true;
        loader.enqueue(PathBuf::from("low_1"), LoadPriority::Low, 1, None);
        loader.enqueue(PathBuf::from("norm_1"), LoadPriority::Normal, 2, None);
        loader.enqueue(PathBuf::from("high_1"), LoadPriority::High, 3, None);
        loader.enqueue(PathBuf::from("norm_2"), LoadPriority::Normal, 4, None);
        assert_eq!(
            loader.upgrade_if_queued(Path::new("low_1"), LoadPriority::High, 5),
            Some(5)
        );
        assert_eq!(
            loader.enqueue(PathBuf::from("high_1"), LoadPriority::Normal, 6, None),
            Some(3)
        );

        let mut popped = Vec::new();
        {
            let mut q = loader.shared.lock.lock();
            while let Some(job) = pop_next(&mut q) {
                popped.push(job.dir);
            }
        }
        assert_eq!(
            popped,
            vec![
                PathBuf::from("high_1"),
                PathBuf::from("low_1"),
                PathBuf::from("norm_1"),
                PathBuf::from("norm_2"),
            ]
        );
    }

    #[test]
    fn async_top_level_roots_load_before_restored_nested_and_skip_collapsed() {
        let t = tempfile::tempdir().unwrap();
        let r1 = t.path().join("r1");
        let r2 = t.path().join("r2");
        let n1 = r1.join("nested");
        let collapsed = r1.join("collapsed");
        let skipped_grand = collapsed.join("grand");
        std::fs::create_dir_all(&n1).unwrap();
        std::fs::create_dir_all(&skipped_grand).unwrap();
        std::fs::create_dir_all(&r2).unwrap();
        std::fs::write(n1.join("in_nested.md"), "").unwrap();
        std::fs::write(skipped_grand.join("should_not_read.md"), "").unwrap();

        let mut m = TreeModel::new(vec![r1.clone(), r2.clone()], false);
        m.enable_async(Arc::new(|| {}));
        m.set_expanded(&r1, true);
        m.set_expanded(&r2, true);
        m.restore_expanded(&[r1.clone(), n1.clone(), skipped_grand.clone()]);
        m.set_async_paused(true);
        let _ = m.rows();

        {
            let loader = m.async_loader.as_ref().unwrap();
            let q = loader.shared.lock.lock();
            let high: Vec<_> = q.queues[LoadPriority::High as usize]
                .iter()
                .map(|j| j.dir.clone())
                .collect();
            let norm: Vec<_> = q.queues[LoadPriority::Normal as usize]
                .iter()
                .map(|j| j.dir.clone())
                .collect();
            assert_eq!(high, vec![r1.clone(), r2.clone()]);
            assert_eq!(norm, vec![n1.clone()]);
            assert!(!q.queued.contains_key(&skipped_grand));
        }

        m.set_async_paused(false);
        m.wait_idle();
        assert_eq!(
            m.dir_reads(),
            3,
            "r1, r2, and n1 read; collapsed subtree never read"
        );
        assert!(
            m.rows()
                .iter()
                .any(|row| row.entry.path == n1.join("in_nested.md"))
        );
    }

    #[test]
    fn async_stale_while_revalidate_reveal_and_generation_cancellation() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("root");
        std::fs::create_dir_all(r.join("a/b")).unwrap();
        std::fs::write(r.join("z.md"), "").unwrap();
        std::fs::write(r.join("a/b/deep.md"), "").unwrap();

        let mut m = TreeModel::new(vec![r.clone()], false);
        m.enable_async(Arc::new(|| {}));
        m.set_expanded(&r, true);
        m.wait_idle();
        assert_eq!(names(m.rows()), vec!["root", " a", " z.md"]);

        std::fs::write(r.join("a_new.md"), "").unwrap();
        m.set_async_paused(true);
        m.invalidate(&r);
        assert!(m.has_pending_loads());
        let during = m.rows();
        assert!(
            !during.iter().any(|row| row.skeleton),
            "zero skeleton flicker during invalidate"
        );
        assert_eq!(names(during), vec!["root", " a", " z.md"]);
        m.set_async_paused(false);
        m.wait_idle();
        assert_eq!(names(m.rows()), vec!["root", " a", " a_new.md", " z.md"]);

        m.set_async_paused(true);
        assert_eq!(m.reveal(&r.join("a/b/deep.md")), None);
        assert!(m.has_pending_loads());
        m.set_async_paused(false);
        m.wait_idle();
        let idx = m
            .reveal(&r.join("a/b/deep.md"))
            .expect("revealed after load");
        assert_eq!(m.rows()[idx].entry.name, "deep.md");

        let loader = m.async_loader.as_ref().unwrap();
        let old_gen = m.load_gen;
        loader
            .tx
            .send(LoadResult {
                load_gen: old_gen,
                seq: 999,
                dir: r.clone(),
                outcome: LoadOutcome::Loaded {
                    entries: vec![Arc::new(TreeEntry {
                        name: "stale.md".into(),
                        path: r.join("stale.md"),
                        is_dir: false,
                        kind: FileKind::Markdown,
                    })],
                    meta: DirMeta {
                        dir_mtime_ms: None,
                        content_hash: 0,
                        has_symlinks: false,
                        saved_at_ms: None,
                    },
                    missing: false,
                    error: None,
                },
            })
            .unwrap();
        m.set_sort(TreeSort {
            key: SortKey::Name,
            desc: true,
        });
        assert!(!m.poll_loads(), "stale load_gen must be discarded");
        m.wait_idle();
        assert!(!m.rows().iter().any(|row| row.entry.name == "stale.md"));
    }

    #[test]
    fn failed_loader_spawn_falls_back_synchronously_without_stuck_loading() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("root");
        std::fs::create_dir_all(&r).unwrap();
        std::fs::write(r.join("note.md"), "").unwrap();

        let mut m = TreeModel::new(vec![r.clone()], false);
        m.enable_async(Arc::new(|| {}));
        {
            let loader = m.async_loader.as_mut().unwrap();
            loader.spawned = true;
            loader.shared.lock.lock().closed = true;
            assert_eq!(loader.enqueue(r.clone(), LoadPriority::High, 1, None), None);
        }

        m.set_expanded(&r, true);
        let rows = m.rows();
        assert!(
            !rows.iter().any(|row| row.skeleton),
            "sync fallback must emit real rows immediately"
        );
        assert_eq!(names(rows), vec!["root", " note.md"]);
        assert!(
            !m.has_pending_loads(),
            "has_pending_loads must not stay stuck true"
        );
        assert!(!m.is_loading(&r));

        std::fs::write(r.join("added.md"), "").unwrap();
        m.invalidate(&r);
        assert!(!m.has_pending_loads());
        assert_eq!(names(m.rows()), vec!["root", " added.md", " note.md"]);
    }

    #[test]
    fn disk_cache_roundtrip_and_config_invalidation() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("root");
        let sub = r.join("sub");
        let collapsed = r.join("collapsed");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::create_dir_all(&collapsed).unwrap();
        std::fs::write(r.join("a.md"), "# A").unwrap();
        std::fs::write(r.join("b.typ"), "= B").unwrap();
        std::fs::write(r.join("pic.png"), "png").unwrap();
        std::fs::write(sub.join("c.md"), "# C").unwrap();
        std::fs::write(collapsed.join("hidden.md"), "# H").unwrap();
        let cache = t.path().join("cache/tree-test.bin");

        let mut m1 = TreeModel::new(vec![r.clone()], false);
        m1.enable_async(Arc::new(|| {}));
        m1.set_filter_sig(42);
        m1.set_expanded(&r, true);
        m1.set_expanded(&sub, true);
        m1.wait_idle();
        assert_eq!(m1.dir_reads(), 2);

        let (hash1, snap) = m1.cache_snapshot().expect("initial snapshot");
        assert_eq!(snap.dirs.len(), 2, "only expanded dirs under root cached");
        m1.mark_cache_persisted(hash1);
        assert!(
            m1.cache_snapshot().is_none(),
            "no redundant snapshot once persisted"
        );
        TreeModel::save_cache_snapshot(&cache, &snap).unwrap();

        let mut m2 = TreeModel::new(vec![r.clone()], false);
        m2.enable_async(Arc::new(|| {}));
        m2.set_filter_sig(42);
        m2.set_expanded(&r, true);
        m2.restore_expanded(&[r.clone(), sub.clone()]);
        m2.set_async_paused(true);
        assert_eq!(m2.seed_from_cache(&cache), 2);
        assert!(
            m2.cache_snapshot().is_none(),
            "seeded state matches persisted snapshot"
        );
        assert_eq!(m2.dir_reads(), 0);
        let rows = m2.rows();
        assert!(
            !rows.iter().any(|row| row.skeleton),
            "zero skeleton rows from cache"
        );
        assert_eq!(
            names(rows),
            vec![
                "root",
                " collapsed",
                " sub",
                "  c.md",
                " a.md",
                " b.typ",
                " pic.png"
            ]
        );

        let mut m_sort = TreeModel::new(vec![r.clone()], false);
        m_sort.set_filter_sig(42);
        m_sort.set_sort(TreeSort {
            key: SortKey::Name,
            desc: true,
        });
        m_sort.set_expanded(&r, true);
        assert_eq!(m_sort.seed_from_cache(&cache), 0);

        let mut m_sig = TreeModel::new(vec![r.clone()], false);
        m_sig.set_filter_sig(999);
        m_sig.set_expanded(&r, true);
        assert_eq!(m_sig.seed_from_cache(&cache), 0);

        let mut m_hidden = TreeModel::new(vec![r.clone()], true);
        m_hidden.set_filter_sig(42);
        m_hidden.set_expanded(&r, true);
        assert_eq!(m_hidden.seed_from_cache(&cache), 0);

        let mut m_other = TreeModel::new(vec![r.clone()], false);
        m_other.set_filter_sig(42);
        m_other.set_filter(false, ExcludeSet::default());
        m_other.set_expanded(&r, true);
        assert_eq!(m_other.seed_from_cache(&cache), 0);

        let mut m_roots = TreeModel::new(vec![t.path().join("other")], false);
        m_roots.set_filter_sig(42);
        assert_eq!(m_roots.seed_from_cache(&cache), 0);

        let mut orig = std::fs::read(&cache).unwrap();
        let last = orig.len() - 1;
        for junk in [
            b"".as_slice(),
            b"garbage",
            b"MDXTRE\0\x01\x02\0\0\0",
            &orig[..orig.len() - 2],
        ] {
            std::fs::write(&cache, junk).unwrap();
            let mut mc = TreeModel::new(vec![r.clone()], false);
            mc.set_filter_sig(42);
            mc.set_expanded(&r, true);
            assert_eq!(mc.seed_from_cache(&cache), 0);
        }
        orig[last] ^= 0xff;
        std::fs::write(&cache, &orig).unwrap();
        let mut mc = TreeModel::new(vec![r.clone()], false);
        mc.set_filter_sig(42);
        mc.set_expanded(&r, true);
        assert_eq!(mc.seed_from_cache(&cache), 0);
    }

    #[test]
    fn startup_revalidation_reconciles_external_changes() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("root");
        let sub = r.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(r.join("keep.md"), "").unwrap();
        std::fs::write(r.join("remove_me.md"), "").unwrap();
        std::fs::write(sub.join("sub_keep.md"), "").unwrap();
        std::fs::write(sub.join("sub_gone.md"), "").unwrap();
        let cache = t.path().join("tree-reval.bin");

        {
            let mut m1 = TreeModel::new(vec![r.clone()], false);
            m1.enable_async(Arc::new(|| {}));
            m1.set_expanded(&r, true);
            m1.set_expanded(&sub, true);
            m1.wait_idle();
            let (_, snap) = m1.cache_snapshot().unwrap();
            TreeModel::save_cache_snapshot(&cache, &snap).unwrap();
        }

        std::fs::remove_file(r.join("remove_me.md")).unwrap();
        std::fs::remove_file(sub.join("sub_gone.md")).unwrap();
        std::fs::write(r.join("added.md"), "").unwrap();
        std::fs::write(sub.join("sub_added.md"), "").unwrap();

        let mut m2 = TreeModel::new(vec![r.clone()], false);
        m2.enable_async(Arc::new(|| {}));
        m2.set_expanded(&r, true);
        m2.restore_expanded(&[r.clone(), sub]);
        assert_eq!(m2.seed_from_cache(&cache), 2);
        let seeded_names = names(m2.rows());
        assert!(seeded_names.iter().any(|n| n.contains("remove_me.md")));
        assert!(!m2.rows().iter().any(|row| row.skeleton));

        m2.prefetch_startup();
        m2.wait_idle();
        let final_names = names(m2.rows());
        assert!(final_names.iter().any(|n| n.contains("added.md")));
        assert!(final_names.iter().any(|n| n.contains("sub_added.md")));
        assert!(!final_names.iter().any(|n| n.contains("remove_me.md")));
        assert!(!final_names.iter().any(|n| n.contains("sub_gone.md")));
    }

    #[cfg(unix)]
    #[test]
    fn unix_name_sort_fast_stat_skips_readdir_on_aged_unchanged_dir() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("root");
        std::fs::create_dir_all(&r).unwrap();
        std::fs::write(r.join("a.md"), "a").unwrap();
        std::fs::write(r.join("b.md"), "b").unwrap();
        let cache = t.path().join("tree-unix.bin");

        let mut m1 = TreeModel::new(vec![r.clone()], false);
        m1.enable_async(Arc::new(|| {}));
        m1.set_expanded(&r, true);
        m1.wait_idle();
        let (_, mut snap) = m1.cache_snapshot().unwrap();
        let mtime = snap.dirs[0].dir_mtime_ms.expect("dir mtime");
        snap.saved_at_ms = mtime + 10_000;
        TreeModel::save_cache_snapshot(&cache, &snap).unwrap();

        let mut m2 = TreeModel::new(vec![r.clone()], false);
        m2.enable_async(Arc::new(|| {}));
        m2.set_expanded(&r, true);
        assert_eq!(m2.seed_from_cache(&cache), 1);
        m2.prefetch_startup();
        m2.wait_idle();
        assert_eq!(
            m2.dir_reads(),
            0,
            "aged unchanged dir on Unix Name-sort must skip read_dir"
        );
        assert_eq!(names(m2.rows()), vec!["root", " a.md", " b.md"]);
        assert!(m2.cache_snapshot().is_none());

        snap.saved_at_ms = mtime + 500;
        TreeModel::save_cache_snapshot(&cache, &snap).unwrap();
        let mut m_recent = TreeModel::new(vec![r.clone()], false);
        m_recent.enable_async(Arc::new(|| {}));
        m_recent.set_expanded(&r, true);
        assert_eq!(m_recent.seed_from_cache(&cache), 1);
        m_recent.prefetch_startup();
        m_recent.wait_idle();
        assert_eq!(
            m_recent.dir_reads(),
            1,
            "recent cache within 2s margin must still read_dir"
        );

        let mut m_mod_build = TreeModel::new(vec![r.clone()], false);
        m_mod_build.set_sort(TreeSort {
            key: SortKey::Modified,
            desc: false,
        });
        m_mod_build.enable_async(Arc::new(|| {}));
        m_mod_build.set_expanded(&r, true);
        m_mod_build.wait_idle();
        let (_, mut mod_snap) = m_mod_build.cache_snapshot().unwrap();
        mod_snap.saved_at_ms = mod_snap.dirs[0].dir_mtime_ms.expect("mtime") + 10_000;
        TreeModel::save_cache_snapshot(&cache, &mod_snap).unwrap();

        let mut m_mod = TreeModel::new(vec![r.clone()], false);
        m_mod.set_sort(TreeSort {
            key: SortKey::Modified,
            desc: false,
        });
        m_mod.enable_async(Arc::new(|| {}));
        m_mod.set_expanded(&r, true);
        assert_eq!(m_mod.seed_from_cache(&cache), 1);
        m_mod.prefetch_startup();
        m_mod.wait_idle();
        assert_eq!(m_mod.dir_reads(), 1, "SortKey::Modified must run read_dir");

        snap.saved_at_ms = mtime + 10_000;
        TreeModel::save_cache_snapshot(&cache, &snap).unwrap();
        std::thread::sleep(Duration::from_millis(25));
        std::fs::write(r.join("touched.md"), "new").unwrap();
        let mut m_touched = TreeModel::new(vec![r.clone()], false);
        m_touched.enable_async(Arc::new(|| {}));
        m_touched.set_expanded(&r, true);
        assert_eq!(m_touched.seed_from_cache(&cache), 1);
        m_touched.prefetch_startup();
        m_touched.wait_idle();
        assert_eq!(
            m_touched.dir_reads(),
            1,
            "modified dir mtime must trigger read_dir"
        );
        assert!(
            names(m_touched.rows())
                .iter()
                .any(|n| n.contains("touched.md"))
        );
    }

    #[cfg(unix)]
    #[test]
    fn young_mtime_cache_resaves_once_after_revalidation_and_then_hits_fast_stat() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("root");
        std::fs::create_dir_all(&r).unwrap();
        std::fs::write(r.join("a.md"), "a").unwrap();
        std::fs::write(r.join("b.md"), "b").unwrap();
        let cache = t.path().join("tree-young.bin");

        let old_dir_time = SystemTime::now() - Duration::from_secs(10);
        std::fs::File::open(&r)
            .unwrap()
            .set_modified(old_dir_time)
            .unwrap();

        let mut m1 = TreeModel::new(vec![r.clone()], false);
        m1.enable_async(Arc::new(|| {}));
        m1.set_expanded(&r, true);
        m1.wait_idle();
        let (_, mut snap1) = m1.cache_snapshot().unwrap();
        let dir_mtime = snap1.dirs[0].dir_mtime_ms.expect("dir mtime");
        snap1.saved_at_ms = dir_mtime + 500;
        TreeModel::save_cache_snapshot(&cache, &snap1).unwrap();

        let mut m2 = TreeModel::new(vec![r.clone()], false);
        m2.enable_async(Arc::new(|| {}));
        m2.set_expanded(&r, true);
        assert_eq!(m2.seed_from_cache(&cache), 1);
        assert!(
            m2.cache_snapshot().is_none(),
            "must not resave before revalidation runs"
        );
        m2.set_async_paused(true);
        m2.prefetch_startup();
        assert!(m2.has_pending_loads());
        assert!(
            m2.cache_snapshot().is_none(),
            "must not resave while revalidation is pending"
        );
        m2.set_async_paused(false);
        m2.wait_idle();
        assert_eq!(
            m2.dir_reads(),
            1,
            "young-mtime cache must run full read_dir once"
        );

        let (hash2, snap2) = m2
            .cache_snapshot()
            .expect("young-mtime cache must request a single resave after revalidation");
        assert!(snap2.saved_at_ms > dir_mtime + REVALIDATE_MTIME_MARGIN_MS);
        TreeModel::save_cache_snapshot(&cache, &snap2).unwrap();
        m2.mark_cache_persisted(hash2);
        assert!(
            m2.cache_snapshot().is_none(),
            "no second resave after mark_cache_persisted"
        );

        let mut m3 = TreeModel::new(vec![r.clone()], false);
        m3.enable_async(Arc::new(|| {}));
        m3.set_expanded(&r, true);
        assert_eq!(m3.seed_from_cache(&cache), 1);
        m3.prefetch_startup();
        m3.wait_idle();
        assert_eq!(
            m3.dir_reads(),
            0,
            "following startup must hit fast-stat with zero dir reads"
        );
        assert!(m3.cache_snapshot().is_none());
    }

    #[test]
    fn online_only_means_offline_or_recalled_on_use() {
        for a in [0x1000, 0x40000, 0x400000, 0x401220] {
            assert!(online_only_attrs(a), "{a:#x}");
        }
        for a in [0, 0x2, 0x20, 0x80, 0x400, 0x800, 0x80000, 0x100000] {
            assert!(!online_only_attrs(a), "{a:#x}");
        }
    }
}
