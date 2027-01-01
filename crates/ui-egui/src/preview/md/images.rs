use super::play::{Act, BarState, Plays, Poses, ZOOM_SECONDS, Zoom, is_shown};
use super::{diagram, mermaid};
#[cfg(feature = "excalidraw")]
use crate::preview::excalidraw::{self, RenderError};
use crate::tiles::{self, Tiled};
use crossbeam_channel::{Receiver, Sender, unbounded};
use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use iron_sheets_core::index::Index;
use parking_lot::RwLock;
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_SIDE: u32 = 2048;
const WIDTH_STEP: f32 = 128.0;
const TEXTURE_CAP_BYTES: usize = 192 * 1024 * 1024;
const MAX_JOBS: usize = 3;
const UPLOAD_BYTES_PER_FRAME: usize = 8 * 1024 * 1024;
pub(crate) const DEBOUNCE: Duration = Duration::from_millis(300);
const RETRY: Duration = Duration::from_secs(1);
const ZOOM_DEBOUNCE: Duration = Duration::from_millis(250);
const PROBE_WAIT: Duration = Duration::from_millis(2);

type Probe = (PathBuf, Result<[u32; 2], String>);

#[cfg(feature = "excalidraw")]
#[derive(Clone)]
pub struct ExcalidrawEmbedJob {
    pub path: PathBuf,
    pub source: Option<String>,
    pub dark: bool,
    pub w_pts: f32,
    pub ppp: f32,
    pub px_w: Option<f32>,
    pub index: Arc<RwLock<Index>>,
}

#[derive(Clone)]
enum RenderJob {
    Mermaid(mermaid::Job),
    #[cfg(feature = "excalidraw")]
    Excalidraw(ExcalidrawEmbedJob),
}

enum Msg {
    Dims(PathBuf, [u32; 2]),
    Done(
        PathBuf,
        Tiled<ColorImage>,
        Option<[u32; 2]>,
        Option<Arc<mermaid::DiagramText>>,
        mermaid::Extras,
    ),
    Failed(PathBuf, String, Vec<PathBuf>),
    Retry(PathBuf),
}

enum Entry {
    Probing,
    Sized([u32; 2]),
    Loading {
        dims: Option<[u32; 2]>,
    },
    Ready {
        dims: [u32; 2],
        tex: Tiled<TextureHandle>,
        bytes: usize,
        used: u64,
        text: Option<Arc<mermaid::DiagramText>>,
        extras: mermaid::Extras,
    },
    Failed(String),
}

struct Slot {
    key: PathBuf,
    good: Option<PathBuf>,
    err: Option<String>,
}

#[derive(Debug)]
pub struct Mer {
    pub path: PathBuf,
    pub info: ImgInfo,
    pub err: Option<String>,
    pub pending: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImgInfo {
    Unknown,
    Known([u32; 2]),
    Failed(String),
}

type UploadItem = (
    PathBuf,
    Tiled<ColorImage>,
    Option<[u32; 2]>,
    Option<Arc<mermaid::DiagramText>>,
    mermaid::Extras,
);

pub struct ImageCache {
    entries: FxHashMap<PathBuf, Entry>,
    queue: VecDeque<PathBuf>,
    in_view: usize,
    uploads: VecDeque<UploadItem>,
    jobs: FxHashMap<PathBuf, RenderJob>,
    delayed: Vec<(Instant, PathBuf)>,
    sizes: FxHashMap<PathBuf, [u32; 2]>,
    want_w: FxHashMap<PathBuf, u32>,
    decoding: FxHashMap<PathBuf, u32>,
    slots: FxHashMap<u64, Slot>,
    boards: FxHashMap<u64, String>,
    pressed: FxHashSet<u64>,
    sources: FxHashMap<u64, Box<str>>,
    revs: FxHashMap<u64, u64>,
    wants: FxHashMap<u64, Vec<String>>,
    failed_files: FxHashMap<PathBuf, Vec<PathBuf>>,
    late: FxHashMap<PathBuf, Vec<Option<PathBuf>>>,
    motion: bool,
    #[cfg(feature = "d2")]
    program: Option<iron_sheets_app_core::d2::own::Program>,
    #[cfg(feature = "d2")]
    defaults: iron_sheets_app_core::d2::own::Defaults,
    pub(crate) plays: Plays,
    zooms: FxHashMap<(u64, usize), (PathBuf, Zoom)>,
    portals: FxHashMap<(u64, String), egui::Rect>,
    zoom: [Option<PathBuf>; 2],
    mark: u64,
    pass: u64,
    cold: FxHashSet<PathBuf>,
    running: usize,
    probe_tx: Option<Sender<PathBuf>>,
    probe_out: Sender<Probe>,
    probe_in: Receiver<Probe>,
    probing: usize,
    wait_left: Duration,
    waker: Arc<std::sync::OnceLock<Context>>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    bytes: usize,
    tick: u64,
    created: FxHashMap<String, PathBuf>,
    stale: FxHashMap<PathBuf, Option<[u32; 2]>>,
    outdated: FxHashSet<PathBuf>,
    retried: FxHashSet<PathBuf>,
    resized: bool,
    look_rev: u64,
    pub(crate) remote: super::remote::Remote,
}

impl Default for ImageCache {
    fn default() -> Self {
        let (tx, rx) = unbounded();
        let (probe_out, probe_in) = unbounded();
        ImageCache {
            entries: Default::default(),
            queue: VecDeque::new(),
            in_view: 0,
            uploads: VecDeque::new(),
            jobs: Default::default(),
            delayed: Vec::new(),
            slots: Default::default(),
            boards: Default::default(),
            pressed: Default::default(),
            sources: Default::default(),
            revs: Default::default(),
            wants: Default::default(),
            failed_files: Default::default(),
            late: Default::default(),
            motion: true,
            #[cfg(feature = "d2")]
            program: None,
            #[cfg(feature = "d2")]
            defaults: Default::default(),
            plays: Default::default(),
            zooms: Default::default(),
            portals: Default::default(),
            sizes: Default::default(),
            want_w: Default::default(),
            decoding: Default::default(),
            zoom: [None, None],
            mark: 0,
            pass: u64::MAX,
            cold: Default::default(),
            running: 0,
            probe_tx: None,
            probe_out,
            probe_in,
            probing: 0,
            wait_left: PROBE_WAIT,
            waker: Default::default(),
            tx,
            rx,
            bytes: 0,
            tick: 0,
            created: Default::default(),
            stale: Default::default(),
            outdated: Default::default(),
            retried: Default::default(),
            resized: false,
            look_rev: 0,
            remote: Default::default(),
        }
    }
}

impl ImageCache {
    pub fn in_flight(&self) -> usize {
        self.running + self.probing + self.queue.len() + self.uploads.len()
    }

    pub fn busy(&self) -> bool {
        self.in_flight() + self.delayed.len() > 0
    }

    pub fn look_rev(&self) -> u64 {
        self.look_rev + self.remote.rev
    }

    fn mark_resized(&mut self) {
        self.resized = true;
        self.look_rev += 1;
    }

    fn fail(&mut self, p: PathBuf, e: String) {
        if self.stale.contains_key(&p) && self.retried.insert(p.clone()) {
            self.delayed.push((Instant::now() + RETRY, p));
            return;
        }
        let file = !self.jobs.contains_key(&p);
        self.drop_entry(&p);
        self.entries.insert(p, Entry::Failed(e));
        if file {
            self.mark_resized();
        }
    }

    pub fn take_wait(&mut self) -> Duration {
        std::mem::take(&mut self.wait_left)
    }

    pub fn set_wait(&mut self, wait: Duration) {
        self.wait_left = wait;
    }

    #[cfg(feature = "d2")]
    pub fn set_d2(&mut self, c: &iron_sheets_core::config::AppConfig) {
        use iron_sheets_app_core::d2::own::{Defaults, chosen};
        let (program, defaults) = (chosen(c), Defaults::of(c));
        let played = self.plays.set(c.d2_autoplay, c.d2_speed);
        if played || program != self.program || defaults != self.defaults {
            (self.program, self.defaults) = (program, defaults);
            self.look_rev += 1;
        }
    }

    pub fn poll(&mut self, ctx: &Context) -> bool {
        let _ = self.waker.set(ctx.clone());
        self.wait_left = PROBE_WAIT;
        let motion = ctx.global_style().animation_time > 0.0;
        let mut changed = motion != self.motion;
        if changed {
            self.motion = motion;
            self.look_rev += 1;
        }
        self.plays.poll(ctx);
        if self.plays.take_news() {
            changed = true;
            self.look_rev += 1;
        }
        while let Ok(m) = self.probe_in.try_recv() {
            changed = true;
            self.probed(m);
        }
        while let Ok(m) = self.rx.try_recv() {
            changed = true;
            match m {
                Msg::Dims(p, d) => {
                    if let Some(Entry::Loading { dims }) = self.entries.get_mut(&p) {
                        *dims = Some(d);
                    }
                }
                Msg::Done(p, img, dims_pts, text, extras) => {
                    self.running = self.running.saturating_sub(1);
                    self.changed_meanwhile(&p, &extras.files);
                    self.uploads.push_back((p, img, dims_pts, text, extras));
                }
                Msg::Failed(p, e, files) => {
                    self.changed_meanwhile(&p, &files);
                    if self.failed_files.len() > 256 {
                        self.failed_files.clear();
                    }
                    if !files.is_empty() {
                        self.failed_files.insert(p.clone(), files);
                    }
                    self.running = self.running.saturating_sub(1);
                    if self.read_again(&p) {
                        continue;
                    }
                    self.decoding.remove(&p);
                    if self.entries.contains_key(&p) {
                        self.fail(p, e);
                    }
                }
                Msg::Retry(p) => {
                    self.running = self.running.saturating_sub(1);
                    self.decoding.remove(&p);
                    if self.entries.contains_key(&p) {
                        self.delayed.push((Instant::now() + RETRY, p));
                    }
                }
            }
        }
        let mut uploaded = 0;
        while uploaded < UPLOAD_BYTES_PER_FRAME {
            let Some((p, img, dims_pts, text, extras)) = self.uploads.pop_front() else {
                break;
            };
            if self.read_again(&p) || !self.entries.contains_key(&p) {
                continue;
            }
            let asked = self.decoding.remove(&p);
            let wider = self.want_w.get(&p) > asked.as_ref();
            let decoded = asked.is_some() || !self.jobs.contains_key(&p);
            let fresh = self.stale.remove(&p);
            self.retried.remove(&p);
            if decoded
                && fresh.is_none()
                && let Some(Entry::Ready { tex, .. }) = self.entries.get(&p)
                && tex.size[0] > img.size[0]
            {
                if wider {
                    self.redecode(&p);
                }
                continue;
            }
            changed = true;
            let dims = match (dims_pts, &text, self.entries.get(&p)) {
                (Some(d), _, _) => d,
                (_, Some(t), _) => [t.size[0].ceil() as u32, t.size[1].ceil() as u32],
                _ if let Some(Some(d)) = fresh => d,
                (_, _, Some(Entry::Loading { dims: Some(d) } | Entry::Ready { dims: d, .. })) => *d,
                _ => [img.size[0] as u32, img.size[1] as u32],
            };
            if let Some(Entry::Ready {
                bytes, dims: old, ..
            }) = self.entries.get(&p)
            {
                self.bytes = self.bytes.saturating_sub(*bytes);
                if *old != dims {
                    self.mark_resized();
                }
            }
            let pixels = img.size[0] * img.size[1] * 4;
            uploaded += pixels;
            let bytes = pixels + extras.film.as_ref().map_or(0, |f| f.weight());
            let options = if decoded {
                TextureOptions::LINEAR
            } else {
                TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear))
            };
            let tex = img.load(ctx, &format!("md-img:{}", p.display()), options);
            self.bytes += bytes;
            if dims_pts.is_some() || text.is_some() {
                if self.sizes.len() > 4096 {
                    self.sizes.clear();
                }
                self.sizes.insert(p.clone(), dims);
            }
            self.entries.insert(
                p.clone(),
                Entry::Ready {
                    dims,
                    tex,
                    bytes,
                    used: self.tick,
                    text,
                    extras,
                },
            );
            if decoded && wider {
                self.redecode(&p);
            }
        }
        if !self.uploads.is_empty() {
            ctx.request_repaint();
        }
        let now = Instant::now();
        let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.delayed)
            .into_iter()
            .partition(|(t, _)| *t <= now);
        self.delayed = later;
        if let Some(t) = self.delayed.iter().map(|(t, _)| *t).min() {
            ctx.request_repaint_after_for(t - now, egui::ViewportId::ROOT);
        }
        for (_, p) in due {
            if self.retried.contains(&p) {
                self.probe(p);
            } else {
                self.queue.push_back(p);
            }
        }
        let pass = ctx.cumulative_pass_nr();
        if pass != self.pass {
            self.pass = pass;
            self.in_view = 0;
            let shown = std::mem::replace(&mut self.mark, self.tick);
            self.evict(shown);
        }
        while self.running + self.uploads.len() < MAX_JOBS {
            let Some(p) = self.queue.pop_front() else {
                break;
            };
            self.in_view = self.in_view.saturating_sub(1);
            self.running += 1;
            let (tx, ctx2) = (self.tx.clone(), ctx.clone());
            let job = self.jobs.get(&p).cloned();
            let want_w = self.want_w.get(&p).copied();
            if job.is_none() {
                self.decoding.insert(p.clone(), want_w.unwrap_or(MAX_SIDE));
            }
            let key = p.clone();
            let spawned = std::thread::Builder::new()
                .name("iron-sheets-md-img".into())
                .spawn(move || {
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match &job {
                        Some(RenderJob::Mermaid(job)) => render_mermaid(&p, job, &tx, &ctx2),
                        #[cfg(feature = "excalidraw")]
                        Some(RenderJob::Excalidraw(job)) => render_excalidraw(&p, job, &tx, &ctx2),
                        None => decode(&p, want_w, &tx, &ctx2),
                    }));
                    if r.is_err() {
                        let _ = tx.send(Msg::Failed(p, "the worker crashed".into(), vec![]));
                    }
                    crate::platform_egui::wake_root(&ctx2);
                });
            if spawned.is_err() {
                self.running -= 1;
                self.delayed.push((Instant::now() + RETRY, key));
            }
        }
        changed
    }

    pub fn info(&mut self, path: &Path) -> ImgInfo {
        match self.entries.get(path) {
            Some(Entry::Sized(d) | Entry::Loading { dims: Some(d) }) => ImgInfo::Known(*d),
            Some(Entry::Probing | Entry::Loading { dims: None }) => ImgInfo::Unknown,
            Some(Entry::Ready { dims, .. }) => ImgInfo::Known(*dims),
            Some(Entry::Failed(e)) => ImgInfo::Failed(e.clone()),
            None if is_network(path) => {
                self.entries
                    .insert(path.to_path_buf(), Entry::Loading { dims: None });
                self.queue.push_back(path.to_path_buf());
                ImgInfo::Unknown
            }
            None => {
                self.entries.insert(path.to_path_buf(), Entry::Probing);
                self.probe(path.to_path_buf());
                self.await_probe(path);
                match self.entries.get(path) {
                    Some(Entry::Sized(d)) => ImgInfo::Known(*d),
                    Some(Entry::Failed(e)) => ImgInfo::Failed(e.clone()),
                    _ => ImgInfo::Unknown,
                }
            }
        }
    }

    #[cfg(feature = "remote-images")]
    pub(crate) fn info_from_header(&mut self, path: &Path) -> ImgInfo {
        if is_network(path) && !self.entries.contains_key(path) {
            self.entries.insert(path.to_path_buf(), Entry::Probing);
            self.probe(path.to_path_buf());
        }
        self.info(path)
    }

    fn read_again(&mut self, p: &Path) -> bool {
        if !self.outdated.remove(p) {
            return false;
        }
        self.decoding.remove(p);
        let known = matches!(self.stale.get(p), Some(Some(_)))
            || matches!(self.entries.get(p), Some(Entry::Loading { .. }));
        if known {
            self.queue.push_back(p.to_path_buf());
        }
        true
    }

    fn probed(&mut self, (p, r): Probe) {
        self.probing = self.probing.saturating_sub(1);
        if self.stale.contains_key(&p) {
            match r {
                Ok(dims) => {
                    self.stale.insert(p.clone(), Some(dims));
                    if !self.decoding.contains_key(&p) && !self.queue.contains(&p) {
                        self.queue.push_back(p);
                    }
                }
                Err(e) => self.fail(p, e),
            }
            return;
        }
        if let Some(entry @ (Entry::Probing | Entry::Sized(_) | Entry::Failed(_))) =
            self.entries.get_mut(&p)
        {
            *entry = r.map_or_else(Entry::Failed, Entry::Sized);
        }
    }

    fn await_probe(&mut self, path: &Path) {
        while matches!(self.entries.get(path), Some(Entry::Probing)) && !self.wait_left.is_zero() {
            let t = Instant::now();
            let r = self.probe_in.recv_timeout(self.wait_left);
            self.wait_left = self.wait_left.saturating_sub(t.elapsed());
            match r {
                Ok(m) => self.probed(m),
                Err(_) => break,
            }
        }
    }

    fn probe(&mut self, p: PathBuf) {
        self.probing += 1;
        let p = match &self.probe_tx {
            Some(tx) => match tx.send(p) {
                Ok(()) => return,
                Err(e) => e.0,
            },
            None => p,
        };
        let (tx, rx) = unbounded();
        let (out, waker) = (self.probe_out.clone(), self.waker.clone());
        let spawned = std::thread::Builder::new()
            .name("iron-sheets-md-probe".into())
            .spawn(move || prober(rx, out, waker));
        if spawned.is_ok() && tx.send(p.clone()).is_ok() {
            self.probe_tx = Some(tx);
        } else {
            self.probing -= 1;
            self.entries
                .insert(p, Entry::Failed("the image worker did not start".into()));
        }
    }

    fn outdate(&mut self, path: Option<&Path>) -> bool {
        let changed = |files: &[PathBuf]| match path {
            Some(p) => files.iter().any(|f| f == p),
            None => !files.is_empty(),
        };
        for s in self.slots.values() {
            let loading = matches!(self.entries.get(&s.key), Some(Entry::Loading { .. }));
            if loading && self.jobs.contains_key(&s.key) {
                let late = self.late.entry(s.key.clone()).or_default();
                late.push(path.filter(|_| late.len() < 64).map(Path::to_path_buf));
                late.truncate(65);
            }
        }
        let old: Vec<u64> = self
            .slots
            .iter()
            .filter(|(_, s)| {
                matches!(self.entries.get(&s.key), Some(Entry::Ready { extras, .. })
                    if changed(&extras.files))
                    || self.failed_files.get(&s.key).is_some_and(|f| changed(f))
            })
            .map(|(k, _)| *k)
            .collect();
        self.redraw(&old);
        !old.is_empty()
    }

    fn redraw(&mut self, slots: &[u64]) {
        for slot in slots {
            *self.revs.entry(*slot).or_default() += 1;
        }
        if !slots.is_empty() {
            self.look_rev += 1;
        }
    }

    fn changed_meanwhile(&mut self, key: &Path, files: &[PathBuf]) {
        let late = self.late.remove(key).unwrap_or_default();
        let hit = |c: &Option<PathBuf>| c.as_ref().is_none_or(|c| files.contains(c));
        if !files.is_empty() && late.iter().any(hit) {
            let slots = self.slots.iter().filter(|(_, s)| s.key == key);
            let slots: Vec<u64> = slots.map(|(k, _)| *k).collect();
            self.redraw(&slots);
        }
    }

    pub fn forget(&mut self, path: &Path) -> bool {
        let used = self.outdate(Some(path));
        let arrived: Vec<PathBuf> = self
            .entries
            .iter()
            .filter(|(p, e)| matches!(e, Entry::Failed(_)) && p.starts_with(path) && *p != path)
            .filter(|(p, _)| p.exists())
            .map(|(p, _)| p.clone())
            .collect();
        for p in &arrived {
            self.forget_entry(p);
        }
        self.forget_entry(path) || used || !arrived.is_empty()
    }

    fn forget_entry(&mut self, path: &Path) -> bool {
        let Some(entry) = self.entries.get(path) else {
            return false;
        };
        let keep = matches!(entry, Entry::Ready { .. }) && !self.jobs.contains_key(path);
        if self.decoding.contains_key(path) {
            self.outdated.insert(path.to_path_buf());
        }
        self.retried.remove(path);
        if keep {
            self.queue.retain(|q| q != path);
            self.delayed.retain(|(_, q)| q != path);
            self.stale.insert(path.to_path_buf(), None);
        } else {
            self.drop_entry(path);
            self.sizes.remove(path);
            self.entries.insert(path.to_path_buf(), Entry::Probing);
        }
        self.probe(path.to_path_buf());
        true
    }

    pub fn forget_files(&mut self) -> bool {
        let files: Vec<PathBuf> = self
            .entries
            .keys()
            .filter(|p| p.is_absolute() && !self.jobs.contains_key(*p))
            .cloned()
            .collect();
        let used = self.outdate(None);
        files.iter().filter(|p| self.forget_entry(p)).count() > 0 || used
    }

    pub fn take_resized(&mut self) -> bool {
        std::mem::take(&mut self.resized)
    }

    pub fn note_created(&mut self, path: PathBuf) {
        let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            return;
        };
        if self.created.len() >= 64 {
            self.created.clear();
        }
        self.forget(&path);
        self.created.insert(name, path);
    }

    pub fn created(&self, name: &str) -> Option<&Path> {
        self.created.get(name).map(PathBuf::as_path)
    }

    fn drop_entry(&mut self, k: &Path) {
        self.cold.remove(k);
        self.stale.remove(k);
        self.retried.remove(k);
        self.queue.retain(|q| q != k);
        self.delayed.retain(|(_, q)| q != k);
        self.jobs.remove(k);
        self.late.remove(k);
        if let Some(Entry::Ready { bytes, .. }) = self.entries.remove(k) {
            self.bytes = self.bytes.saturating_sub(bytes);
        }
    }

    fn release(&mut self, k: &Path) {
        if !self
            .slots
            .values()
            .any(|s| s.key == k || s.good.as_deref() == Some(k))
        {
            self.drop_entry(k);
        }
    }

    fn ready(&self, k: &Path) -> Option<[u32; 2]> {
        match self.entries.get(k) {
            Some(Entry::Ready { dims, .. }) => Some(*dims),
            _ => None,
        }
    }

    pub fn mermaid(
        &mut self,
        key: &Path,
        slot: u64,
        hold: bool,
        job: impl FnOnce() -> mermaid::Job,
    ) -> Mer {
        self.slot_render(key, slot, hold, || RenderJob::Mermaid(job()))
    }

    pub fn diagram(
        &mut self,
        slot: u64,
        hold: bool,
        (syntax, src): (mermaid::Syntax, &str),
        (note, index): (&Path, &Arc<RwLock<Index>>),
        (dark, w, ppp, scale): (bool, f32, f32, f32),
    ) -> Mer {
        self.meet(slot, src);
        for _ in 0..3 {
            let context = self.diagram_context(syntax, slot, note, index);
            let board = self.board(slot).to_string();
            let (key, job) = mermaid::job(syntax, (src, &board), dark, w, ppp, (scale, context));
            if self.keep_board(slot, &key) {
                continue;
            }
            let m = self.mermaid(&key, slot, hold, || job);
            let Some(Entry::Ready { extras, .. }) = self.entries.get(&m.path) else {
                return m;
            };
            if !m.pending && self.wants.get(&slot) != Some(&extras.remote) {
                let remote = extras.remote.clone();
                self.wants.insert(slot, remote.clone());
                if !remote.is_empty() {
                    continue;
                }
            }
            if !m.pending && m.path == key && extras.film.is_none() {
                self.plays.forget(slot);
            }
            return m;
        }
        let context = self.diagram_context(syntax, slot, note, index);
        let board = self.board(slot).to_string();
        let (key, job) = mermaid::job(syntax, (src, &board), dark, w, ppp, (scale, context));
        self.mermaid(&key, slot, hold, || job)
    }

    fn meet(&mut self, slot: u64, src: &str) {
        let old = self.sources.get(&slot);
        if old.is_some_and(|old| **old == *src) {
            return;
        }
        if old.is_some_and(|old| !same_diagram(old, src)) {
            self.plays.forget(slot);
            self.pressed.remove(&slot);
            self.boards.remove(&slot);
        }
        if self.sources.len() > 1024 {
            self.sources.clear();
        }
        self.sources.insert(slot, src.into());
    }

    fn keep_board(&mut self, slot: u64, key: &Path) -> bool {
        let Some(Entry::Ready { extras, text, .. }) = self.entries.get(key) else {
            return false;
        };
        let known = text.as_ref().map_or(&[][..], |t| &t.boards);
        let Some(board) = self.plays.board(slot).filter(|b| {
            extras.film.is_none() && *b != self.board(slot) && known.iter().any(|k| k == b)
        }) else {
            return false;
        };
        let board = board.to_owned();
        self.set_board(slot, board);
        if let Some(s) = self.slots.get_mut(&slot)
            && let Some(film) = s.good.take()
        {
            let main = std::mem::replace(&mut s.key, film);
            self.release(&main);
        }
        true
    }

    fn diagram_context(
        &mut self,
        syntax: mermaid::Syntax,
        slot: u64,
        note: &Path,
        index: &Arc<RwLock<Index>>,
    ) -> mermaid::Context {
        if syntax != mermaid::Syntax::D2 {
            return Default::default();
        }
        let looks = self.wanted(slot, note);
        mermaid::Context {
            note: note.to_path_buf(),
            index: Some(index.clone()),
            remote: looks
                .into_iter()
                .filter_map(|(u, l)| match l {
                    super::remote::RemoteLook::Image(p) => Some((u, p)),
                    _ => None,
                })
                .collect(),
            rev: self.revs.get(&slot).copied().unwrap_or(0),
            motion: self.motion,
            play: self.pressed.contains(&slot),
            #[cfg(feature = "d2")]
            program: self.program.clone(),
            #[cfg(feature = "d2")]
            defaults: self.defaults,
        }
    }

    pub fn missing(&mut self, slot: u64, note: &Path) -> Vec<(String, super::remote::RemoteLook)> {
        let mut looks = self.wanted(slot, note);
        looks.retain(|(_, l)| !matches!(l, super::remote::RemoteLook::Image(_)));
        looks
    }

    fn wanted(&mut self, slot: u64, note: &Path) -> Vec<(String, super::remote::RemoteLook)> {
        let urls = self.wants.get(&slot).cloned().unwrap_or_default();
        urls.into_iter()
            .filter_map(|u| self.remote_look(&u, note).map(|l| (u, l)))
            .collect()
    }

    pub fn stamp(&self, slot: u64) -> u64 {
        let remote = self.wants.get(&slot).is_some_and(|w| !w.is_empty());
        std::hash::BuildHasher::hash_one(
            &rustc_hash::FxBuildHasher,
            (
                self.board(slot),
                self.revs.get(&slot),
                remote.then_some(self.remote.rev),
                self.motion,
                #[cfg(feature = "d2")]
                (&self.program, self.defaults),
                self.pressed.contains(&slot),
                self.plays.stop(slot),
                self.plays.troubled(slot),
            ),
        )
    }

    fn sync_play(&mut self, slot: u64, path: &Path) {
        if let Some(Entry::Ready { extras, .. }) = self.entries.get(path) {
            let film = extras.film.clone();
            let board = self.boards.get(&slot).map_or("", String::as_str);
            self.plays.load(slot, film, board);
        }
    }

    pub fn play(
        &mut self,
        (slot, surface): (u64, usize),
        path: &Path,
        still: Option<Tiled<TextureHandle>>,
        width: f32,
        ctx: &Context,
    ) -> Option<Tiled<TextureHandle>> {
        self.sync_play(slot, path);
        let window = match surface {
            2 => diagram::window(ctx),
            _ => ctx.viewport_id(),
        };
        let size = self.dims(path).map(|d| d.map(|v| v as f32));
        let look = size.map(|size| (width, size));
        match look.and_then(|l| self.plays.show((slot, surface), l, window, ctx)) {
            Some(t) => Some(Tiled::whole(t)),
            None => still.filter(|_| self.plays.board(slot).is_none_or(|b| b == self.board(slot))),
        }
    }

    pub fn tidy(&mut self, ctx: &Context) {
        self.zooms.retain(|_, (_, z)| is_shown(&z.seen, ctx));
        if let Some(wait) = self.plays.retire(ctx) {
            ctx.request_repaint_after(Duration::from_secs_f64(wait));
        }
    }

    pub fn bar(&mut self, slot: u64, path: &Path) -> Option<BarState> {
        self.sync_play(slot, path);
        let film = self.plays.bar(slot);
        let boards = self.texts(path).map(|t| t.boards.clone());
        let boards = boards.unwrap_or_default();
        if boards.is_empty() || film.as_ref().is_some_and(|b| b.boards.len() > 1) {
            return film;
        }
        let at = boards.iter().position(|b| b == self.board(slot));
        let (playing, trouble) = match film {
            Some(b) => (b.playing, b.trouble),
            None => (self.motion.then_some(self.plays.begun(slot)), None),
        };
        Some(BarState {
            at: at.unwrap_or(0),
            boards,
            playing,
            line: None,
            trouble,
        })
    }

    pub fn act(&mut self, slot: u64, bar: &BarState, act: Act) {
        self.look_rev += 1;
        if self.plays.begun(slot) {
            self.plays.forget(slot);
            if act == Act::Toggle {
                self.pressed.remove(&slot);
                return;
            }
        }
        let tour = act == Act::Toggle && bar.playing == Some(false);
        if tour && bar.boards.len() > 1 && self.plays.board(slot).is_none() {
            self.pressed.insert(slot);
            if !self.plays.known(slot) {
                let board = self.board(slot).to_owned();
                self.plays.begin(slot, &board);
            }
        }
        if self.plays.act(slot, act) {
            return;
        }
        match act {
            Act::Board(i) => {
                if let Some(b) = bar.boards.get(i) {
                    self.set_board(slot, b.clone());
                }
            }
            Act::Toggle | Act::Seek(_) => {}
        }
    }

    pub fn follow(
        &mut self,
        (slot, surface): (u64, usize),
        path: &Path,
        board: &str,
        portal: egui::Rect,
        ctx: &Context,
    ) {
        let shown = self.plays.board(slot);
        let here = shown.unwrap_or_else(|| self.board(slot)).to_string();
        if here == board {
            return;
        }
        let inward = board.len() > here.len();
        let key = (slot, if inward { board } else { here.as_str() }.to_string());
        let portal = if inward {
            self.portals.insert(key, portal);
            Some(portal)
        } else {
            self.portals.get(&key).copied()
        };
        let bar = self.bar(slot, path);
        let at = bar
            .as_ref()
            .and_then(|b| b.boards.iter().position(|b| b == board));
        let (Some(b), Some(i)) = (bar, at) else {
            return;
        };
        let own = self.plays.open(slot, i);
        if let Some(portal) = portal.filter(|_| self.motion && own != Some(true))
            && let Some(from) = self
                .plays
                .take_texture((slot, surface))
                .or_else(|| self.tiles(path))
        {
            let own = match self.entries.get(path) {
                Some(Entry::Ready { extras, .. }) => extras.zoom_ms,
                _ => 0,
            };
            let zoom = Zoom {
                from,
                portal,
                inward,
                seconds: match own {
                    0 => ZOOM_SECONDS,
                    ms => ms as f64 / 1000.0 / self.plays.speed(),
                },
                start: None,
                seen: (ctx.viewport_id(), ctx.cumulative_pass_nr()),
            };
            self.zooms
                .insert((slot, surface), (path.to_path_buf(), zoom));
        }
        if own.is_none() {
            self.act(slot, &b, Act::Board(i));
        }
        self.look_rev += 1;
    }

    pub fn zoom_poses(
        &mut self,
        (slot, surface): (u64, usize),
        path: &Path,
        pic: egui::Rect,
        ctx: &Context,
    ) -> Option<Poses> {
        let at = (slot, surface);
        let (from, zoom) = self.zooms.get_mut(&at)?;
        zoom.seen = (ctx.viewport_id(), ctx.cumulative_pass_nr());
        let now = ctx.input(|i| i.time);
        let failed = |s: &Slot| matches!(self.entries.get(&s.key), Some(Entry::Failed(_)));
        let failed = self.slots.get(&slot).is_none_or(failed) || self.plays.troubled(slot);
        if zoom.start.is_none() && failed {
            self.zooms.remove(&at);
            return None;
        }
        let fresh = !self.plays.waiting(at);
        if zoom.start.is_none() && fresh && (from != path || self.plays.known(slot)) {
            zoom.start = Some(now);
        }
        if zoom.start.is_none() {
            return Some((zoom.from.clone(), true, [(pic, 1.0), (pic, 0.0)]));
        }
        let poses = zoom.poses(pic, now);
        let (from, inward) = (zoom.from.clone(), zoom.inward);
        if poses.is_none() {
            self.zooms.remove(&at);
        }
        ctx.request_repaint();
        poses.map(|p| (from, inward, p))
    }

    #[cfg(feature = "excalidraw")]
    pub fn excalidraw(
        &mut self,
        key: &Path,
        slot: u64,
        hold: bool,
        job: impl FnOnce() -> ExcalidrawEmbedJob,
    ) -> Mer {
        self.slot_render(key, slot, hold, || RenderJob::Excalidraw(job()))
    }

    fn slot_render(
        &mut self,
        key: &Path,
        slot: u64,
        hold: bool,
        job: impl FnOnce() -> RenderJob,
    ) -> Mer {
        let prev = self.slots.remove(&slot);
        let mut cur = Slot {
            key: key.to_path_buf(),
            good: None,
            err: None,
        };
        let mut edited = false;
        if let Some(p) = prev {
            if p.key == key
                || (hold && !self.entries.contains_key(key) && self.ready(&p.key).is_some())
            {
                cur = p;
            } else {
                edited = true;
                if self.ready(&p.key).is_some() {
                    if let Some(g) = p.good.filter(|g| *g != key) {
                        self.release(&g);
                    }
                    cur.good = Some(p.key);
                } else {
                    cur.err = match self.entries.get(&p.key) {
                        Some(Entry::Failed(e)) => Some(e.clone()),
                        _ => p.err,
                    };
                    cur.good = p.good.filter(|g| self.ready(g).is_some());
                    self.release(&p.key);
                }
            }
        }
        if !self.entries.contains_key(&cur.key) {
            self.entries.insert(
                cur.key.clone(),
                Entry::Loading {
                    dims: self.sizes.get(&cur.key).copied(),
                },
            );
            self.jobs.insert(cur.key.clone(), job());
            if edited {
                self.delayed
                    .push((Instant::now() + DEBOUNCE, cur.key.clone()));
            } else {
                self.queue.push_back(cur.key.clone());
            }
        }
        let k = cur.key.clone();
        let info = self.info(&k);
        let good = cur
            .good
            .as_ref()
            .and_then(|g| self.ready(g).map(|d| (g.clone(), d)));
        let ready =
            self.ready(&k).is_some() || matches!(self.entries.get(&k), Some(Entry::Sized(_)));
        let stale = if ready { cur.good.take() } else { None };
        cur.err = cur.err.filter(|_| !ready);
        let err = cur.err.clone();
        self.slots.insert(slot, cur);
        if let Some(g) = stale {
            self.release(&g);
        }
        match (good, info) {
            (Some((g, d)), ImgInfo::Failed(e)) => Mer {
                path: g,
                info: ImgInfo::Known(d),
                err: Some(e),
                pending: false,
            },
            (Some((g, d)), _) if !ready => Mer {
                path: g,
                info: ImgInfo::Known(d),
                err: None,
                pending: true,
            },
            (None, ImgInfo::Unknown) if let Some(e) = err => Mer {
                path: k,
                info: ImgInfo::Failed(e),
                err: None,
                pending: true,
            },
            (_, info) => {
                let failed = matches!(self.entries.get(&k), Some(Entry::Failed(_)));
                Mer {
                    path: k,
                    info,
                    err: None,
                    pending: !ready && !failed,
                }
            }
        }
    }

    pub fn texts(&self, path: &Path) -> Option<Arc<mermaid::DiagramText>> {
        match self.entries.get(path) {
            Some(Entry::Ready { text, .. }) => text.clone(),
            _ => None,
        }
    }

    pub fn slot_texts(&self, slot: u64, path: &Path) -> Option<Arc<mermaid::DiagramText>> {
        let Some(Entry::Ready { extras, text, .. }) = self.entries.get(path) else {
            return None;
        };
        match (&extras.film, self.plays.stop(slot)) {
            (Some(f), Some(stop)) => Some(f.text(stop)),
            _ => text.clone(),
        }
    }

    pub fn slot_path(&self, slot: u64) -> Option<PathBuf> {
        let s = self.slots.get(&slot)?;
        if !self.entries.contains_key(&s.key) {
            return None;
        }
        Some(
            s.good
                .as_ref()
                .filter(|g| self.ready(&s.key).is_none() && self.ready(g).is_some())
                .unwrap_or(&s.key)
                .clone(),
        )
    }

    pub fn board(&self, slot: u64) -> &str {
        self.boards.get(&slot).map_or("", String::as_str)
    }

    pub fn set_board(&mut self, slot: u64, board: String) {
        if board.is_empty() {
            self.boards.remove(&slot);
        } else {
            self.boards.insert(slot, board);
        }
    }

    pub fn slot_key(&self, slot: u64) -> Option<&Path> {
        self.slots.get(&slot).map(|s| s.key.as_path())
    }

    pub fn full_size(&mut self, path: &Path) -> Option<[f32; 2]> {
        self.hint(path, f32::INFINITY);
        let [w, h] = self.dims(path)?.map(|v| v as f32);
        let k = (MAX_SIDE as f32 / w.max(h).max(1.0)).min(1.0);
        Some([w * k, h * k])
    }

    pub fn dims(&self, path: &Path) -> Option<[u32; 2]> {
        match self.entries.get(path) {
            Some(
                Entry::Ready { dims, .. }
                | Entry::Sized(dims)
                | Entry::Loading { dims: Some(dims) },
            ) => Some(*dims),
            _ => None,
        }
    }

    pub fn zoom_texture(
        &mut self,
        base: &Path,
        need_px: f32,
        viewer: usize,
    ) -> Option<Tiled<TextureHandle>> {
        let (base_w, dims) = match self.entries.get(base) {
            Some(Entry::Ready { tex, dims, .. }) => (tex.size[0] as f32, dims.map(|v| v as f32)),
            _ => return None,
        };
        if need_px <= base_w * 1.05 {
            return None;
        }
        let bucket = tiles::zoom_bucket(need_px, dims);
        let key = PathBuf::from(format!("{}@{bucket}@{viewer}", base.display()));
        if self.zoom[viewer].as_ref() != Some(&key) {
            self.release_zoom(viewer);
            let mut j = self.jobs.get(base).cloned()?;
            match &mut j {
                RenderJob::Mermaid(m) => m.px_w = Some(bucket as f32),
                #[cfg(feature = "excalidraw")]
                RenderJob::Excalidraw(e) => e.px_w = Some(bucket as f32),
            }
            self.zoom[viewer] = Some(key.clone());
            self.entries
                .insert(key.clone(), Entry::Loading { dims: None });
            self.jobs.insert(key.clone(), j);
            self.delayed
                .push((Instant::now() + ZOOM_DEBOUNCE, key.clone()));
        }
        self.tick += 1;
        match self.entries.get_mut(&key) {
            Some(Entry::Ready { tex, used, .. }) => {
                *used = self.tick;
                Some(tex.clone())
            }
            _ => None,
        }
    }

    pub fn release_zoom(&mut self, viewer: usize) {
        if let Some(k) = self.zoom[viewer].take() {
            self.drop_entry(&k);
        }
    }

    pub fn hint(&mut self, path: &Path, px_w: f32) {
        let w = ((px_w / WIDTH_STEP).ceil() * WIDTH_STEP).clamp(WIDTH_STEP, MAX_SIDE as f32) as u32;
        if self.want_w.get(path).is_some_and(|&o| o >= w) {
            return;
        }
        if self.want_w.len() > 4096 {
            self.want_w.clear();
        }
        self.want_w.insert(path.to_path_buf(), w);
        self.redecode(path);
    }

    fn redecode(&mut self, path: &Path) {
        let Some(&w) = self.want_w.get(path) else {
            return;
        };
        if let Some(Entry::Ready { tex, dims, .. }) = self.entries.get(path)
            && !self.jobs.contains_key(path)
            && !self.decoding.contains_key(path)
            && (tex.size[0] as u32) < w.min(dims[0]).min(MAX_SIDE)
            && !self.stale.contains_key(path)
            && !self.queue.iter().any(|q| q == path)
        {
            self.queue.push_back(path.to_path_buf());
        }
    }

    pub fn texture(&mut self, path: &Path) -> Option<TextureHandle> {
        let t = self.shown(path)?;
        debug_assert!(t.parts.len() <= 1, "base images fit one texture");
        t.parts.first().map(|(_, h)| h.clone())
    }

    pub fn tiles(&mut self, path: &Path) -> Option<Tiled<TextureHandle>> {
        self.shown(path).cloned()
    }

    fn shown(&mut self, path: &Path) -> Option<&Tiled<TextureHandle>> {
        self.tick += 1;
        self.cold.remove(path);
        if matches!(self.entries.get(path), Some(Entry::Sized(_))) {
            self.want(path);
            return None;
        }
        match self.entries.get_mut(path) {
            Some(Entry::Ready { tex, used, .. }) => {
                *used = self.tick;
                Some(tex)
            }
            Some(Entry::Loading { .. }) => {
                if let Some(i) = self.queue.iter().position(|q| q == path)
                    && i >= self.in_view
                    && let Some(p) = self.queue.remove(i)
                {
                    self.queue.insert(self.in_view, p);
                    self.in_view += 1;
                }
                None
            }
            _ => None,
        }
    }

    pub fn want(&mut self, path: &Path) {
        if let Some(Entry::Sized(d)) = self.entries.get(path) {
            let d = *d;
            self.entries
                .insert(path.to_path_buf(), Entry::Loading { dims: Some(d) });
            if !self.outdated.contains(path) {
                self.queue.push_back(path.to_path_buf());
            }
        }
    }

    pub fn prefetch(&mut self, path: &Path) {
        if !self.cold.contains(path) {
            self.want(path);
        }
    }

    pub fn started(&self) -> usize {
        self.entries
            .values()
            .filter(|e| matches!(e, Entry::Loading { .. } | Entry::Ready { .. }))
            .count()
    }

    fn evict(&mut self, shown: u64) {
        while self.bytes > TEXTURE_CAP_BYTES {
            let oldest = self
                .entries
                .iter()
                .filter_map(|(p, e)| {
                    if let Entry::Ready { used, .. } = e {
                        Some((*used, p.clone())).filter(|(u, _)| *u <= shown)
                    } else {
                        None
                    }
                })
                .min();
            let Some((_, p)) = oldest else { break };
            if let Some(z) = self.zoom.iter_mut().find(|z| z.as_ref() == Some(&p)) {
                *z = None;
                self.drop_entry(&p);
            } else {
                self.cold.insert(p.clone());
                self.unload(p);
            }
        }
    }

    fn unload(&mut self, p: PathBuf) {
        if let Some(Entry::Ready { bytes, dims, .. }) = self.entries.remove(&p) {
            self.bytes = self.bytes.saturating_sub(bytes);
            self.entries.insert(p, Entry::Sized(dims));
        }
    }

    pub fn loaded(&self) -> usize {
        self.entries
            .values()
            .filter(|e| matches!(e, Entry::Ready { .. }))
            .count()
    }

    pub fn keep_recent(&mut self, n: usize) {
        if self.loaded() <= n {
            return;
        }
        let mut ready: Vec<(u64, PathBuf)> = self
            .entries
            .iter()
            .filter_map(|(p, e)| match e {
                Entry::Ready { used, .. } => Some((*used, p.clone())),
                _ => None,
            })
            .collect();
        ready.sort_unstable_by_key(|r| std::cmp::Reverse(r.0));
        for (_, p) in ready.drain(n..) {
            self.unload(p);
        }
    }
}

pub(crate) fn is_network(p: &Path) -> bool {
    let s = p.as_os_str().as_encoded_bytes();
    matches!(s, [b'/' | b'\\', b'/' | b'\\', ..])
}

fn prober(rx: Receiver<PathBuf>, tx: Sender<Probe>, waker: Arc<std::sync::OnceLock<Context>>) {
    while let Ok(p) = rx.recv() {
        let r = std::panic::catch_unwind(|| header(&p))
            .unwrap_or_else(|_| Err("the worker crashed".into()));
        if tx.send((p, r)).is_err() {
            return;
        }
        if rx.is_empty()
            && let Some(c) = waker.get()
        {
            crate::platform_egui::wake_root(c);
        }
    }
}

fn header(p: &Path) -> Result<[u32; 2], String> {
    #[cfg(feature = "svg")]
    if iron_sheets_core::FileKind::from_path(p) == iron_sheets_core::FileKind::Svg {
        reader(p).map_err(|e| e.to_string())?;
        return crate::preview::excalidraw::svg_file_dims(p);
    }
    let mut d = decoder(p).map_err(|e| match e {
        image::ImageError::Limits(_) => {
            iron_sheets_app_core::i18n::tr("the image has too many pixels").to_string()
        }
        e => e.to_string(),
    })?;
    let (w, h) = image::ImageDecoder::dimensions(&d);
    Ok(if turned(image::ImageDecoder::orientation(&mut d)) {
        [h, w]
    } else {
        [w, h]
    })
}

fn turned(o: image::ImageResult<image::metadata::Orientation>) -> bool {
    use image::metadata::Orientation as O;
    matches!(
        o,
        Ok(O::Rotate90 | O::Rotate270 | O::Rotate90FlipH | O::Rotate270FlipH)
    )
}

trait Source: std::io::BufRead + std::io::Seek {}
impl<T: std::io::BufRead + std::io::Seek> Source for T {}

fn reader(p: &Path) -> std::io::Result<image::ImageReader<Box<dyn Source>>> {
    #[cfg(feature = "office")]
    if let Some(data) = iron_sheets_core::office::media(p) {
        let data: Box<dyn Source> = Box::new(std::io::Cursor::new(data?));
        return image::ImageReader::new(data).with_guessed_format();
    }
    if !std::fs::metadata(p)?.is_file() {
        return Err(std::io::Error::other("not a regular file"));
    }
    let file: Box<dyn Source> = Box::new(std::io::BufReader::new(std::fs::File::open(p)?));
    let mut r = image::ImageReader::new(file);
    if let Ok(f) = image::ImageFormat::from_path(p) {
        r.set_format(f);
    }
    Ok(r)
}

const MAX_DECODED_BYTES: u64 = 1 << 30;
pub(super) const MAX_FOREIGN_PIXELS: u64 = 64_000_000;
static SHARED: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

pub(crate) fn set_shared_dir(dir: PathBuf) {
    let _ = SHARED.set(dir);
}

fn too_big([w, h]: [u32; 2], bytes: u64, p: &Path, shared: Option<&Path>) -> bool {
    let pixels = u64::from(w) * u64::from(h);
    let foreign = shared.is_some_and(|d| p.starts_with(d));
    bytes.max(pixels.saturating_mul(4)) > MAX_DECODED_BYTES
        || (foreign && pixels > MAX_FOREIGN_PIXELS)
}

fn decoder(p: &Path) -> image::ImageResult<impl image::ImageDecoder> {
    let d = reader(p)?.into_decoder()?;
    let (w, h) = image::ImageDecoder::dimensions(&d);
    let bytes = image::ImageDecoder::total_bytes(&d);
    let foreign = SHARED.get().map(PathBuf::as_path);
    #[cfg(feature = "office")]
    let foreign = if iron_sheets_core::office::is_inside(p) {
        Some(p)
    } else {
        foreign
    };
    if too_big([w, h], bytes, p, foreign) {
        use image::error::{LimitError, LimitErrorKind};
        let kind = LimitErrorKind::DimensionError;
        return Err(image::ImageError::Limits(LimitError::from_kind(kind)));
    }
    Ok(d)
}

pub(crate) fn open(p: &Path) -> image::ImageResult<image::DynamicImage> {
    let mut d = decoder(p)?;
    let o = image::ImageDecoder::orientation(&mut d);
    let mut img = image::DynamicImage::from_decoder(d)?;
    img.apply_orientation(o.unwrap_or(image::metadata::Orientation::NoTransforms));
    Ok(img)
}

pub fn check(p: &Path) -> Result<(), String> {
    header(p)?;
    #[cfg(feature = "svg")]
    if iron_sheets_core::FileKind::from_path(p) == iron_sheets_core::FileKind::Svg {
        return crate::preview::excalidraw::svg_file_image(p, Some(64)).map(drop);
    }
    open(p).map(drop).map_err(|e| e.to_string())
}

fn decode(p: &Path, want_w: Option<u32>, tx: &Sender<Msg>, ctx: &Context) {
    let fail = |e: String| {
        let _ = tx.send(Msg::Failed(p.to_path_buf(), e, vec![]));
        crate::platform_egui::wake_root(ctx);
    };
    #[cfg(feature = "svg")]
    if iron_sheets_core::FileKind::from_path(p) == iron_sheets_core::FileKind::Svg {
        let w = want_w.map(|w| w.min(MAX_SIDE));
        return match crate::preview::excalidraw::svg_file_image(p, w) {
            Ok(img) => {
                let _ = tx.send(Msg::Done(
                    p.to_path_buf(),
                    split(img, ctx),
                    None,
                    None,
                    Default::default(),
                ));
            }
            Err(e) => fail(e),
        };
    }
    let img = match open(p) {
        Ok(i) => i,
        Err(e) => return fail(e.to_string()),
    };
    let w = want_w.map_or(MAX_SIDE, |w| w.min(MAX_SIDE));
    let k = (img.width() / w.max(1)).max(img.height() / MAX_SIDE);
    let img = shrink(img, k);
    let img = if img.width() > w || img.height() > MAX_SIDE {
        img.resize(w, MAX_SIDE, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let _ = tx.send(Msg::Done(
        p.to_path_buf(),
        split(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()), ctx),
        None,
        None,
        Default::default(),
    ));
}

fn shrink(img: image::DynamicImage, k: u32) -> image::DynamicImage {
    if k < 2 {
        return img;
    }
    average(&img, k).map_or(img, Into::into)
}

pub(crate) fn average(img: &image::DynamicImage, k: u32) -> Option<image::RgbaImage> {
    let (w, k) = (img.width() as usize, k as usize);
    match img {
        image::DynamicImage::ImageRgb8(i) => blocks::<3>(i.as_raw(), w, k),
        image::DynamicImage::ImageRgba8(i) => blocks::<4>(i.as_raw(), w, k),
        other => blocks::<4>(other.to_rgba8().as_raw(), w, k),
    }
}

fn blocks<const N: usize>(raw: &[u8], sw: usize, k: usize) -> Option<image::RgbaImage> {
    let sh = raw.len().checked_div(sw * N).unwrap_or(0);
    let (w, h) = (sw / k, sh / k);
    if w == 0 || h == 0 {
        return None;
    }
    let mut out = vec![255; w * h * 4];
    let mut acc = vec![[0u32; N]; w];
    let n = (k * k) as u32;
    for (band, line) in (raw.chunks_exact(k * sw * N)).zip(out.chunks_exact_mut(w * 4)) {
        acc.fill([0; N]);
        for row in band.chunks_exact(sw * N) {
            for (a, px) in acc.iter_mut().zip(row.chunks_exact(k * N)) {
                for p in px.as_chunks::<N>().0 {
                    for (s, v) in a.iter_mut().zip(p) {
                        *s += u32::from(*v);
                    }
                }
            }
        }
        for (a, px) in acc.iter().zip(line.as_chunks_mut::<4>().0) {
            for (v, o) in a.iter().zip(px) {
                *o = (v / n) as u8;
            }
        }
    }
    image::RgbaImage::from_raw(w as u32, h as u32, out)
}

fn split(img: ColorImage, ctx: &Context) -> Tiled<ColorImage> {
    tiles::split(img, ctx.input(|i| i.max_texture_side))
}

fn same_diagram(old: &str, new: &str) -> bool {
    let (old, new) = (old.as_bytes(), new.as_bytes());
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let ends = old[start..].iter().rev().zip(new[start..].iter().rev());
    let end = ends.take_while(|(a, b)| a == b).count();
    2 * (start + end) >= old.len().max(new.len())
}

fn render_mermaid(key: &Path, job: &mermaid::Job, tx: &Sender<Msg>, ctx: &Context) {
    let k = key.to_path_buf();
    let _ = match mermaid::render(job) {
        Ok(r) => {
            let _ = tx.send(Msg::Dims(k.clone(), r.dims));
            tx.send(Msg::Done(
                k,
                split(r.image, ctx),
                Some(r.dims),
                Some(r.text),
                r.extras,
            ))
        }
        Err(f) if f.transient => tx.send(Msg::Retry(k)),
        Err(f) => tx.send(Msg::Failed(k, f.msg, f.files)),
    };
    crate::platform_egui::wake_root(ctx);
}

#[cfg(feature = "excalidraw")]
fn render_excalidraw(key: &Path, job: &ExcalidrawEmbedJob, tx: &Sender<Msg>, ctx: &Context) {
    let k = key.to_path_buf();
    let rjob = excalidraw::RasterJob {
        path: job.path.clone(),
        source: job.source.clone(),
        dark: job.dark,
        w_pts: job.w_pts,
        ppp: job.ppp,
        px_w: job.px_w,
        index: job.index.clone(),
        svg: false,
        parsed: std::sync::Arc::default(),
    };
    let _ = match excalidraw::rasterise_job(&rjob) {
        Ok(r) => {
            let _ = tx.send(Msg::Dims(k.clone(), r.dims));
            tx.send(Msg::Done(
                k,
                split(r.image, ctx),
                Some(r.dims),
                None,
                Default::default(),
            ))
        }
        Err(RenderError::Empty) => {
            tx.send(Msg::Failed(k, "Empty Excalidraw drawing".into(), vec![]))
        }
        Err(RenderError::Failed {
            transient: true, ..
        }) => tx.send(Msg::Retry(k)),
        Err(RenderError::Failed { message, .. }) => tx.send(Msg::Failed(k, message, vec![])),
    };
    crate::platform_egui::wake_root(ctx);
}

#[cfg(test)]
mod tests {
    #[test]
    fn network_paths_are_known_in_every_spelling() {
        for p in [
            "//host/a.md",
            "\\\\host\\a.md",
            "/\\host/a.md",
            "\\/host/a.md",
        ] {
            assert!(is_network(Path::new(p)), "{p}");
        }
        for p in ["/home/a.md", "C:\\a.md", "a//b.md", "/", ""] {
            assert!(!is_network(Path::new(p)), "{p}");
        }
    }

    #[test]
    fn a_very_tall_picture_is_decoded_once() {
        let dir = tempfile::tempdir().expect("dir");
        let p = dir.path().join("tall.png");
        image::RgbImage::new(300, 9000).save(&p).expect("png");
        let (mut c, ctx) = (ImageCache::default(), Context::default());
        c.hint(&p, 40.0);
        let end = Instant::now() + std::time::Duration::from_secs(20);
        while c.ready(&p).is_none() {
            assert!(Instant::now() < end, "decoded");
            c.poll(&ctx);
            c.info(&p);
            c.want(&p);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!((c.running, c.queue.len()), (0, 0), "not once more");
        c.hint(&p, 600.0);
        assert_eq!(c.queue.len(), 1, "but again when it is shown wider");
    }

    #[test]
    fn only_the_most_recently_shown_textures_are_kept() {
        let mut c = ImageCache::default();
        for (k, used) in [("a", 3), ("b", 9), ("c", 5)] {
            ready(&mut c, k);
            if let Some(Entry::Ready { used: u, .. }) = c.entries.get_mut(Path::new(k)) {
                *u = used;
            }
        }
        c.keep_recent(2);
        assert_eq!(c.loaded(), 2);
        assert!(matches!(
            c.entries.get(Path::new("a")),
            Some(Entry::Sized(_))
        ));
        assert!(c.queue.is_empty(), "nothing is decoded again until shown");
    }

    #[test]
    fn exif_orientation_turns_the_image_and_its_size() {
        let p = std::env::temp_dir().join(format!(
            "iron-sheets-img-test-{}-exif.jpg",
            std::process::id()
        ));
        let img = image::RgbImage::from_fn(4, 2, |x, _| image::Rgb([x as u8 * 60, 0, 0]));
        let mut exif = b"II*\0\x08\0\0\0\x01\0".to_vec();
        exif.extend_from_slice(&[0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0]);
        let mut bytes = Vec::new();
        let mut enc = image::codecs::jpeg::JpegEncoder::new(&mut bytes);
        image::ImageEncoder::set_exif_metadata(&mut enc, exif).expect("exif");
        image::ImageEncoder::write_image(enc, img.as_raw(), 4, 2, image::ExtendedColorType::Rgb8)
            .expect("jpeg");
        std::fs::write(&p, bytes).expect("write");
        assert_eq!(header(&p), Ok([2, 4]), "the probed size is the turned size");
        let got = open(&p).expect("decode");
        assert_eq!((got.width(), got.height()), (2, 4));
        let _ = std::fs::remove_file(p);
    }

    fn png_claiming(name: &str, side: u32, kind: image::ExtendedColorType) -> PathBuf {
        let mut png = Vec::new();
        let enc = image::codecs::png::PngEncoder::new(&mut png);
        image::ImageEncoder::write_image(enc, &[0; 4][..kind.channel_count() as usize], 1, 1, kind)
            .expect("png");
        let mut ihdr = b"IHDR".to_vec();
        ihdr.extend([side.to_be_bytes(), side.to_be_bytes()].concat());
        ihdr.extend(&png[24..29]);
        let crc = ihdr.iter().fold(!0u32, |c, b| {
            (0..8).fold(c ^ u32::from(*b), |c, _| {
                (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg())
            })
        });
        png.splice(12..33, ihdr.into_iter().chain((!crc).to_be_bytes()));
        let p = std::env::temp_dir().join(format!("{name}-{}.png", std::process::id()));
        std::fs::write(&p, png).expect("write");
        p
    }

    #[test]
    fn a_small_file_with_huge_dimensions_is_refused_before_decoding() {
        for (side, kind) in [
            (60_000, image::ExtendedColorType::Rgba8),
            (32_768, image::ExtendedColorType::L8),
        ] {
            let p = png_claiming("bomb", side, kind);
            let got = open(&p);
            let size = header(&p);
            let _ = std::fs::remove_file(&p);
            assert!(matches!(got, Err(image::ImageError::Limits(_))), "{got:?}");
            assert!(size.is_err(), "the preview must show the failure: {size:?}");
        }
    }

    #[test]
    fn large_photos_of_ones_own_open_and_a_shared_one_has_a_smaller_limit() {
        let (own, dir) = (Path::new("/n/p.jpg"), Path::new("/c/shared"));
        let shared = dir.join("Team").join("p.jpg");
        let big = |size: [u32; 2], p: &Path| {
            too_big(
                size,
                u64::from(size[0]) * u64::from(size[1]) * 3,
                p,
                Some(dir),
            )
        };
        assert!(!big([16_320, 12_240], own), "a 200 megapixel phone photo");
        assert!(big([16_320, 12_240], &shared));
        assert!(!big([9_000, 7_000], &shared));
        assert!(big([32_768, 32_768], own));
    }

    #[test]
    fn shrink_averages_whole_blocks_and_keeps_small_images() {
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(9, 4, |x, _| {
            image::Rgb([if x % 2 == 0 { 0 } else { 200 }, 10, 20])
        }));
        let out = super::shrink(img.clone(), 2).to_rgba8();
        assert_eq!(out.dimensions(), (4, 2));
        assert_eq!(out.get_pixel(0, 0).0, [100, 10, 20, 255]);
        assert_eq!(super::shrink(img.clone(), 1).width(), 9);
        assert_eq!(
            super::shrink(img, 5).height(),
            4,
            "never shrinks to nothing"
        );
    }

    use super::super::play::{Film, Open, Stop, Way};
    use super::*;

    fn job(s: &str) -> mermaid::Job {
        mermaid::Job {
            syntax: mermaid::Syntax::Mermaid,
            source: s.into(),
            dark: true,
            w_pts: 100.0,
            ppp: 1.0,
            px_w: None,
            board: String::new(),
            context: Default::default(),
        }
    }

    fn ready(c: &mut ImageCache, k: &str) {
        let tex = tiles::split(ColorImage::example(), 4096).load(
            &Context::default(),
            "t",
            TextureOptions::LINEAR,
        );
        c.entries.insert(
            PathBuf::from(k),
            Entry::Ready {
                dims: [40, 20],
                tex,
                bytes: 4,
                used: 0,
                text: None,
                extras: Default::default(),
            },
        );
    }

    fn png(name: &str, w: u32, h: u32) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "iron-sheets-img-test-{}-{name}.png",
            std::process::id()
        ));
        image::RgbaImage::new(w, h).save(&p).expect("png");
        p
    }

    fn settled(c: &mut ImageCache, ctx: &Context, p: &Path) -> ImgInfo {
        for _ in 0..500 {
            c.poll(ctx);
            match c.info(p) {
                ImgInfo::Unknown => std::thread::sleep(Duration::from_millis(2)),
                i => return i,
            }
        }
        ImgInfo::Unknown
    }

    #[test]
    fn a_wider_hint_while_decoding_waits_and_a_narrower_upload_never_wins() {
        let p = png("hint", 1000, 100);
        let ctx = Context::default();
        let mut c = ImageCache::default();
        assert_eq!(settled(&mut c, &ctx, &p), ImgInfo::Known([1000, 100]));
        c.hint(&p, 200.0);
        assert!(c.texture(&p).is_none());
        c.poll(&ctx);
        assert_eq!(c.running, 1, "one decode started");
        c.hint(&p, 600.0);
        assert!(c.queue.is_empty(), "no second decode while one runs");
        let width = |c: &mut ImageCache| c.texture(&p).map(|t| t.resolution()[0]);
        let mut seen = Vec::new();
        for _ in 0..1000 {
            c.poll(&ctx);
            assert!(c.running <= 1, "at most one decode of the path at a time");
            let w = width(&mut c);
            if seen.last() != Some(&w) {
                seen.push(w);
            }
            if w == Some(640) && c.running == 0 && c.queue.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(seen.last(), Some(&Some(640)), "{seen:?}");
        let _ = c.tx.send(Msg::Done(
            p.clone(),
            tiles::split(ColorImage::example(), 4096),
            None,
            None,
            Default::default(),
        ));
        c.poll(&ctx);
        assert_eq!(
            width(&mut c),
            Some(640),
            "a narrower late upload is dropped"
        );
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn forgetting_a_path_reads_it_again_and_a_created_file_resolves_by_name() {
        let p = png("forget", 7, 5);
        let ctx = Context::default();
        let mut c = ImageCache::default();
        std::fs::write(&p, b"not a png").expect("write");
        assert!(matches!(settled(&mut c, &ctx, &p), ImgInfo::Failed(_)));
        image::RgbaImage::new(9, 4).save(&p).expect("png");
        assert!(
            matches!(c.info(&p), ImgInfo::Failed(_)),
            "a failure is kept"
        );
        c.forget(&p);
        assert_eq!(settled(&mut c, &ctx, &p), ImgInfo::Known([9, 4]));
        c.probing += 1;
        c.probed((p.clone(), Ok([3, 2])));
        assert_eq!(
            c.info(&p),
            ImgInfo::Known([3, 2]),
            "the reply of a later probe wins"
        );
        let never = Path::new("never-seen.png");
        c.forget(never);
        assert!(
            !c.entries.contains_key(never),
            "nothing to forget, nothing read"
        );
        let name = p.file_name().and_then(|n| n.to_str()).expect("name");
        assert_eq!(c.created(name), None);
        c.note_created(p.clone());
        assert_eq!(c.created(name), Some(p.as_path()));
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn a_missing_picture_shows_when_its_folder_is_moved_into_place() {
        let t = tempfile::tempdir().expect("tempdir");
        let (old, img) = (t.path().join("old"), t.path().join("img"));
        std::fs::create_dir(&old).expect("mkdir");
        image::RgbaImage::new(9, 4)
            .save(old.join("a.png"))
            .expect("png");
        let p = img.join("a.png");
        let ctx = Context::default();
        let mut c = ImageCache::default();
        assert!(matches!(settled(&mut c, &ctx, &p), ImgInfo::Failed(_)));
        assert!(!c.forget(&img), "still missing: nothing to draw again");
        std::fs::rename(&old, &img).expect("rename");
        assert!(c.forget(&img));
        assert_eq!(settled(&mut c, &ctx, &p), ImgInfo::Known([9, 4]));
    }

    #[test]
    fn a_failed_diagram_does_not_lay_the_note_out_again() {
        let mut c = ImageCache::default();
        let p = PathBuf::from("mermaid:ü");
        let job = RenderJob::Mermaid(job("a"));
        c.slot_render(&p, 1, false, || job);
        c.fail(p.clone(), "bad".into());
        assert!(!c.take_resized() && c.look_rev == 0);
        assert!(matches!(c.info(&p), ImgInfo::Failed(_)));
        c.fail(PathBuf::from("ü.png"), "bad".into());
        assert!(c.take_resized() && c.look_rev == 1);
    }

    #[test]
    fn a_rewritten_image_stays_until_the_new_pixels_are_there_and_old_ones_never_return() {
        let p = png("rewrite", 8, 4);
        let ctx = Context::default();
        let mut c = ImageCache::default();
        settled(&mut c, &ctx, &p);
        let shown = |c: &mut ImageCache| c.texture(&p).map(|t| t.resolution());
        let until = |c: &mut ImageCache, want: [usize; 2]| {
            for _ in 0..1000 {
                c.poll(&ctx);
                match shown(c) {
                    Some(s) if s == want => return,
                    None if want != [8, 4] => panic!("the image blinked out"),
                    _ => std::thread::sleep(Duration::from_millis(2)),
                }
            }
            panic!("never showed {want:?}");
        };
        until(&mut c, [8, 4]);
        image::RgbaImage::new(6, 9).save(&p).expect("png");
        assert!(c.forget_files());
        assert_eq!(c.info(&p), ImgInfo::Known([8, 4]));
        until(&mut c, [6, 9]);
        assert_eq!(c.info(&p), ImgInfo::Known([6, 9]));
        assert!(c.take_resized() && !c.take_resized());

        c.decoding.insert(p.clone(), 64);
        c.running += 1;
        image::RgbaImage::new(5, 5).save(&p).expect("png");
        c.forget(&p);
        let _ = c.tx.send(Msg::Done(
            p.clone(),
            tiles::split(ColorImage::filled([99, 99], egui::Color32::RED), 4096),
            None,
            None,
            Default::default(),
        ));
        for _ in 0..1000 {
            c.poll(&ctx);
            let s = shown(&mut c);
            assert_ne!(s, Some([99, 99]), "a decode of the old file");
            if s == Some([5, 5]) {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(shown(&mut c), Some([5, 5]));
        std::fs::write(&p, b"half").expect("write");
        c.forget(&p);
        let written = Instant::now();
        while written.elapsed() < RETRY / 5 {
            c.poll(&ctx);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(shown(&mut c), Some([5, 5]), "a half-written file");
        image::RgbaImage::new(7, 3).save(&p).expect("png");
        until(&mut c, [7, 3]);
        assert_eq!(c.info(&p), ImgInfo::Known([7, 3]), "read once more");

        c.queue.push_back(p.clone());
        c.forget(&p);
        assert!(!c.queue.contains(&p), "no decode ahead of the header");
        until(&mut c, [7, 3]);
        let _ = c.take_resized();
        let rev = c.look_rev;
        let _ = std::fs::remove_file(&p);
        c.forget(&p);
        for _ in 0..1000 {
            c.poll(&ctx);
            if matches!(c.info(&p), ImgInfo::Failed(_)) {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(c.take_resized() && c.look_rev > rev);
        assert!(
            matches!(c.info(&p), ImgInfo::Failed(_)),
            "a deleted image goes"
        );
        assert_eq!((c.bytes, c.in_flight()), (0, 0));
    }

    #[test]
    fn looking_reads_the_header_on_the_worker_and_painting_queues_the_decode() {
        let (a, missing) = (
            png("dims", 30, 20),
            std::env::temp_dir().join("iron-sheets-img-test-missing.png"),
        );
        let ctx = Context::default();
        let mut c = ImageCache {
            wait_left: Duration::ZERO,
            ..Default::default()
        };
        assert_eq!(c.info(&a), ImgInfo::Unknown, "no disk read on the caller");
        assert_eq!(c.in_flight(), 1);
        assert_eq!(settled(&mut c, &ctx, &a), ImgInfo::Known([30, 20]));
        assert!(c.queue.is_empty(), "layout alone never decodes");
        assert!(matches!(
            settled(&mut c, &ctx, &missing),
            ImgInfo::Failed(_)
        ));
        assert!(c.queue.is_empty() && c.in_flight() == 0);
        let b = PathBuf::from("b");
        c.entries.insert(b.clone(), Entry::Sized([1, 1]));
        assert!(c.texture(&b).is_none() && c.texture(&a).is_none() && c.texture(&b).is_none());
        assert_eq!(c.queue, [b, a.clone()]);
        let _ = std::fs::remove_file(a);
    }

    #[test]
    fn a_picture_in_view_is_decoded_before_those_scrolled_past() {
        let mut c = ImageCache::default();
        for i in 0..20 {
            let p = PathBuf::from(format!("{i}.png"));
            c.entries.insert(p.clone(), Entry::Sized([9, 9]));
            c.want(&p);
        }
        assert!(c.texture(Path::new("18.png")).is_none());
        assert!(c.texture(Path::new("19.png")).is_none());
        let first: Vec<_> = c.queue.iter().take(3).collect();
        assert_eq!(first, ["18.png", "19.png", "0.png"].map(Path::new));
        assert_eq!(c.queue.len(), 20);
    }

    #[test]
    fn evicted_textures_wait_until_painted_again() {
        let mut c = ImageCache::default();
        ready(&mut c, "x");
        c.bytes = TEXTURE_CAP_BYTES + 1;
        c.evict(u64::MAX);
        assert!(
            c.queue.is_empty()
                && matches!(c.entries.get(Path::new("x")), Some(Entry::Sized([40, 20])))
        );
    }

    #[test]
    fn a_texture_evicted_before_it_was_painted_is_not_prefetched_again() {
        let ctx = Context::default();
        let mut c = ImageCache::default();
        ready(&mut c, "x");
        c.bytes = TEXTURE_CAP_BYTES + 1;
        for _ in 0..2 {
            ctx.run_ui(Default::default(), |_| {})
                .textures_delta
                .clear();
            c.poll(&ctx);
        }
        assert!(matches!(
            c.entries.get(Path::new("x")),
            Some(Entry::Sized(_))
        ));
        c.prefetch(Path::new("x"));
        assert!(
            matches!(c.entries.get(Path::new("x")), Some(Entry::Sized(_))),
            "a prefetch would only be evicted again"
        );
        assert!(c.tiles(Path::new("x")).is_none());
        assert!(matches!(
            c.entries.get(Path::new("x")),
            Some(Entry::Loading { .. })
        ));
    }

    #[test]
    fn a_texture_painted_last_frame_survives_a_second_poll_in_that_frame() {
        let ctx = Context::default();
        let next = || {
            ctx.run_ui(Default::default(), |_| {})
                .textures_delta
                .clear();
        };
        let mut c = ImageCache::default();
        ready(&mut c, "x");
        c.bytes = TEXTURE_CAP_BYTES + 1;
        assert!(c.tiles(Path::new("x")).is_some());
        next();
        c.poll(&ctx);
        assert!(c.tiles(Path::new("x")).is_some());
        c.poll(&ctx);
        next();
        c.poll(&ctx);
        assert!(
            matches!(c.entries.get(Path::new("x")), Some(Entry::Ready { .. })),
            "painted in the previous frame, still on screen"
        );
        next();
        c.poll(&ctx);
        assert!(matches!(
            c.entries.get(Path::new("x")),
            Some(Entry::Sized(_))
        ));
    }

    #[test]
    fn layout_waits_for_the_prober_only_within_the_frame_budget() {
        let a = png("budget", 7, 5);
        let mut c = ImageCache {
            wait_left: Duration::from_secs(5),
            ..Default::default()
        };
        assert_eq!(
            c.info(&a),
            ImgInfo::Known([7, 5]),
            "the layout waits for the prober within its budget"
        );
        c.wait_left = Duration::ZERO;
        assert_eq!(c.info(Path::new("/nonexistent/b.png")), ImgInfo::Unknown);
        c.poll(&Context::default());
        assert_eq!(c.wait_left, PROBE_WAIT, "each frame gets the budget again");
        let _ = std::fs::remove_file(a);
    }

    #[test]
    fn network_paths_get_their_size_from_the_decode_pool() {
        let mut c = ImageCache::default();
        assert_eq!(c.info(Path::new("//server/share/a.png")), ImgInfo::Unknown);
        assert_eq!(c.info(Path::new("\\\\server\\a.png")), ImgInfo::Unknown);
        assert_eq!(
            (c.queue.len(), c.probing),
            (2, 0),
            "a hung share never blocks the prober"
        );
    }

    #[test]
    fn special_files_fail_on_the_worker() {
        let ctx = Context::default();
        let mut c = ImageCache::default();
        let dir = std::env::temp_dir();
        assert!(matches!(settled(&mut c, &ctx, &dir), ImgInfo::Failed(_)));
        assert!(c.queue.is_empty(), "nothing to decode");
    }

    #[test]
    fn texture_uploads_per_frame_are_capped() {
        let ctx = Context::default();
        let mut c = ImageCache::default();
        for i in 0..3 {
            let k = PathBuf::from(format!("img{i}"));
            c.entries.insert(
                k.clone(),
                Entry::Loading {
                    dims: Some([1600, 1600]),
                },
            );
            let _ = c.tx.send(Msg::Done(
                k,
                tiles::split(
                    ColorImage::new([1600, 1600], vec![egui::Color32::WHITE; 1600 * 1600]),
                    4096,
                ),
                None,
                None,
                Default::default(),
            ));
        }
        let ready = |c: &ImageCache| {
            c.entries
                .values()
                .filter(|e| matches!(e, Entry::Ready { .. }))
                .count()
        };
        c.poll(&ctx);
        assert_eq!(
            (ready(&c), c.uploads.len()),
            (1, 2),
            "10 MB each: one per frame"
        );
        c.poll(&ctx);
        c.poll(&ctx);
        assert_eq!((ready(&c), c.uploads.len()), (3, 0));
        for i in 3..8 {
            let k = PathBuf::from(format!("img{i}"));
            c.entries.insert(
                k.clone(),
                Entry::Loading {
                    dims: Some([100, 100]),
                },
            );
            let _ = c.tx.send(Msg::Done(
                k,
                tiles::split(
                    ColorImage::new([100, 100], vec![egui::Color32::WHITE; 10_000]),
                    4096,
                ),
                None,
                None,
                Default::default(),
            ));
        }
        c.poll(&ctx);
        assert_eq!(ready(&c), 8);
    }

    #[test]
    fn a_diagram_that_comes_back_reserves_its_old_size() {
        let ctx = Context::default();
        let mut c = ImageCache::default();
        assert_eq!(
            c.mermaid(Path::new("mermaid:a"), 1, false, || job("a"))
                .info,
            ImgInfo::Unknown
        );
        let text = Some(Arc::new(mermaid::DiagramText {
            size: [94.9, 163.2],
            ..Default::default()
        }));
        let _ = c.tx.send(Msg::Done(
            "mermaid:a".into(),
            tiles::split(ColorImage::example(), 4096),
            None,
            text,
            Default::default(),
        ));
        c.poll(&ctx);
        c.drop_entry(Path::new("mermaid:a"));
        c.slots.clear();
        let m = c.mermaid(Path::new("mermaid:a"), 1, false, || job("a"));
        assert_eq!(
            (m.info, m.pending),
            (ImgInfo::Known([95, 164]), true),
            "known size, still rendering"
        );
    }

    #[test]
    fn an_evicted_diagram_keeps_its_size_and_is_not_pending() {
        let mut c = ImageCache::default();
        c.mermaid(Path::new("mermaid:a"), 1, false, || job("a"));
        ready(&mut c, "mermaid:a");
        c.unload("mermaid:a".into());
        let m = c.mermaid(Path::new("mermaid:a"), 1, false, || job("a"));
        assert_eq!((m.info, m.pending), (ImgInfo::Known([40, 20]), false));
    }

    #[test]
    fn editing_a_diagram_replaces_the_queued_one_and_debounces() {
        let mut c = ImageCache::default();
        c.mermaid(Path::new("mermaid:a"), 1, false, || job("a"));
        assert_eq!(c.queue.len(), 1);
        c.mermaid(Path::new("mermaid:b"), 1, false, || job("b"));
        assert!(c.queue.is_empty() && c.delayed.len() == 1 && c.jobs.len() == 1);
        assert!(!c.entries.contains_key(Path::new("mermaid:a")));
        c.mermaid(Path::new("mermaid:c"), 2, false, || job("c"));
        assert_eq!((c.queue.len(), c.jobs.len()), (1, 2));
    }

    #[test]
    fn last_good_render_stays_while_the_new_source_renders_and_after_it_fails() {
        let mut c = ImageCache::default();
        c.mermaid(Path::new("mermaid:a"), 1, false, || job("a"));
        ready(&mut c, "mermaid:a");
        let m = c.mermaid(Path::new("mermaid:b"), 1, false, || job("b"));
        assert_eq!(
            (m.path.as_path(), m.pending, m.err.as_deref()),
            (Path::new("mermaid:a"), true, None)
        );
        assert!(matches!(m.info, ImgInfo::Known([40, 20])));
        c.entries
            .insert("mermaid:b".into(), Entry::Failed("bad".into()));
        let m = c.mermaid(Path::new("mermaid:b"), 1, false, || job("b"));
        assert_eq!(
            (m.path.as_path(), m.pending, m.err.as_deref()),
            (Path::new("mermaid:a"), false, Some("bad"))
        );
        let m = c.mermaid(Path::new("mermaid:c"), 1, false, || job("c"));
        assert_eq!(
            (m.path.as_path(), m.pending),
            (Path::new("mermaid:a"), true)
        );
        ready(&mut c, "mermaid:c");
        let m = c.mermaid(Path::new("mermaid:c"), 1, false, || job("c"));
        assert_eq!(
            (m.path.as_path(), m.pending, m.err),
            (Path::new("mermaid:c"), false, None)
        );
        assert!(
            !c.entries.contains_key(Path::new("mermaid:a"))
                && !c.entries.contains_key(Path::new("mermaid:b"))
        );
    }

    #[test]
    fn without_a_good_render_a_failure_is_reported_as_before() {
        let mut c = ImageCache::default();
        c.mermaid(Path::new("mermaid:a"), 1, false, || job("a"));
        c.entries
            .insert("mermaid:a".into(), Entry::Failed("bad".into()));
        let m = c.mermaid(Path::new("mermaid:a"), 1, false, || job("a"));
        assert!(matches!(m.info, ImgInfo::Failed(_)) && m.err.is_none() && !m.pending);
    }

    #[test]
    fn the_last_error_stays_while_the_next_source_renders_until_the_first_picture() {
        let mut c = ImageCache::default();
        let show = |c: &mut ImageCache, k: &str| c.mermaid(Path::new(k), 1, false, || job(k));
        assert_eq!(show(&mut c, "mermaid:a").info, ImgInfo::Unknown);
        c.fail("mermaid:a".into(), "bad".into());
        show(&mut c, "mermaid:a");
        for k in ["mermaid:b", "mermaid:c"] {
            let m = show(&mut c, k);
            assert_eq!(m.info, ImgInfo::Failed("bad".into()), "{k}");
            assert!(m.pending, "{k}");
        }
        c.fail("mermaid:c".into(), "worse".into());
        let m = show(&mut c, "mermaid:c");
        assert_eq!(m.info, ImgInfo::Failed("worse".into()));
        assert!(!m.pending);
        show(&mut c, "mermaid:d");
        ready(&mut c, "mermaid:d");
        assert!(matches!(show(&mut c, "mermaid:d").info, ImgInfo::Known(_)));
        c.entries.remove(Path::new("mermaid:d"));
        assert_eq!(show(&mut c, "mermaid:e").info, ImgInfo::Unknown);
    }

    #[test]
    fn on_save_holds_the_render_until_released() {
        let mut c = ImageCache::default();
        c.mermaid(Path::new("mermaid:a"), 1, true, || job("a"));
        ready(&mut c, "mermaid:a");
        c.queue.clear();
        let m = c.mermaid(Path::new("mermaid:b"), 1, true, || job("b"));
        assert_eq!(
            (m.path.as_path(), m.pending),
            (Path::new("mermaid:a"), false)
        );
        assert!(
            c.queue.is_empty()
                && c.delayed.is_empty()
                && !c.entries.contains_key(Path::new("mermaid:b"))
        );
        let m = c.mermaid(Path::new("mermaid:b"), 1, false, || job("b"));
        assert_eq!(
            (m.path.as_path(), m.pending),
            (Path::new("mermaid:a"), true)
        );
        assert_eq!(c.delayed.len(), 1);
    }

    #[test]
    fn zoom_raster_is_requested_once_per_size_class() {
        let mut c = ImageCache::default();
        c.mermaid(Path::new("mermaid:a"), 1, false, || job("a"));
        ready(&mut c, "mermaid:a");
        assert!(c.zoom_texture(Path::new("mermaid:a"), 60.0, 0).is_none() && c.delayed.is_empty());
        assert!(c.zoom_texture(Path::new("mermaid:a"), 500.0, 0).is_none());
        assert_eq!(c.delayed.len(), 1);
        assert!(c.zoom_texture(Path::new("mermaid:a"), 480.0, 0).is_none());
        assert_eq!(c.delayed.len(), 1, "same class: no second job");
        c.zoom_texture(Path::new("mermaid:a"), 3000.0, 0);
        assert_eq!(c.delayed.len(), 1, "the old class is dropped");
        assert_eq!(
            c.jobs
                .get(Path::new("mermaid:a@4096@0"))
                .and_then(|j| match j {
                    RenderJob::Mermaid(m) => m.px_w,
                    #[cfg(feature = "excalidraw")]
                    RenderJob::Excalidraw(e) => e.px_w,
                }),
            Some(4096.0)
        );
    }

    #[test]
    fn a_square_diagram_is_not_rendered_again_above_its_area_cap() {
        let mut c = ImageCache::default();
        c.mermaid(Path::new("mermaid:a"), 1, false, || job("a"));
        ready(&mut c, "mermaid:a");
        if let Some(Entry::Ready { dims, .. }) = c.entries.get_mut(Path::new("mermaid:a")) {
            *dims = [100, 100];
        }
        c.zoom_texture(Path::new("mermaid:a"), 4096.0, 0);
        c.zoom_texture(Path::new("mermaid:a"), 8192.0, 0);
        c.zoom_texture(Path::new("mermaid:a"), 16384.0, 0);
        assert_eq!(c.delayed.len(), 1, "one render for the whole zoom range");
        assert!(c.entries.contains_key(Path::new("mermaid:a@4096@0")));
    }

    #[test]
    fn viewers_have_their_own_zoom_raster_and_release_it() {
        let mut c = ImageCache::default();
        c.mermaid(Path::new("mermaid:a"), 1, false, || job("a"));
        ready(&mut c, "mermaid:a");
        c.zoom_texture(Path::new("mermaid:a"), 500.0, 0);
        c.zoom_texture(Path::new("mermaid:a"), 500.0, 1);
        assert_eq!(c.delayed.len(), 2, "neither job evicts the other's");
        c.release_zoom(0);
        assert_eq!((c.delayed.len(), c.jobs.len()), (1, 2));
        assert!(
            !c.entries.contains_key(Path::new("mermaid:a@512@0"))
                && c.entries.contains_key(Path::new("mermaid:a@512@1"))
        );
    }

    #[test]
    fn evicting_a_zoom_raster_frees_it_instead_of_queueing_a_render() {
        let mut c = ImageCache::default();
        c.mermaid(Path::new("mermaid:a"), 1, false, || job("a"));
        ready(&mut c, "mermaid:a");
        c.queue.clear();
        c.zoom_texture(Path::new("mermaid:a"), 500.0, 0);
        ready(&mut c, "mermaid:a@512@0");
        c.delayed.clear();
        c.bytes = TEXTURE_CAP_BYTES + 1;
        c.entries
            .insert("mermaid:a".into(), Entry::Failed(String::new()));
        c.evict(u64::MAX);
        assert!(
            c.queue.is_empty()
                && !c.entries.contains_key(Path::new("mermaid:a@512@0"))
                && c.zoom[0].is_none()
        );
    }

    #[test]
    fn a_finished_render_replaces_the_bytes_of_the_old_one() {
        let ctx = Context::default();
        let mut c = ImageCache::default();
        c.mermaid(Path::new("mermaid:a"), 1, false, || job("a"));
        ready(&mut c, "mermaid:a");
        c.bytes = 4;
        let _ = c.tx.send(Msg::Done(
            "mermaid:a".into(),
            tiles::split(ColorImage::example(), 4096),
            None,
            None,
            Default::default(),
        ));
        c.poll(&ctx);
        let img = ColorImage::example();
        assert_eq!(
            c.bytes,
            img.resolution()[0] * img.resolution()[1] * 4,
            "old 4 bytes subtracted"
        );
    }

    #[test]
    fn slot_path_follows_the_slot_and_never_invents_keys() {
        let mut c = ImageCache::default();
        assert!(c.slot_path(1).is_none());
        c.mermaid(Path::new("mermaid:a"), 1, false, || job("a"));
        ready(&mut c, "mermaid:a");
        c.mermaid(Path::new("mermaid:b"), 1, false, || job("b"));
        assert_eq!(
            c.slot_path(1).as_deref(),
            Some(Path::new("mermaid:a")),
            "last good while b renders"
        );
        ready(&mut c, "mermaid:b");
        assert_eq!(c.slot_path(1).as_deref(), Some(Path::new("mermaid:b")));
        assert_eq!(c.dims(Path::new("mermaid:zzz")), None);
    }

    #[test]
    fn a_second_render_of_a_ready_key_keeps_the_svg_size() {
        let ctx = Context::default();
        let mut c = ImageCache::default();
        c.mermaid(Path::new("mermaid:a"), 1, false, || job("a"));
        let text = || {
            Some(Arc::new(mermaid::DiagramText {
                size: [94.9, 163.2],
                ..Default::default()
            }))
        };
        for _ in 0..2 {
            let _ = c.tx.send(Msg::Dims("mermaid:a".into(), [95, 164]));
            let _ = c.tx.send(Msg::Done(
                "mermaid:a".into(),
                tiles::split(
                    ColorImage::new([140, 240], vec![egui::Color32::WHITE; 140 * 240]),
                    4096,
                ),
                None,
                text(),
                Default::default(),
            ));
            c.poll(&ctx);
        }
        assert_eq!(c.dims(Path::new("mermaid:a")), Some([95, 164]));
    }

    #[test]
    fn identical_diagrams_keep_their_shared_render_when_one_is_edited() {
        let mut c = ImageCache::default();
        c.mermaid(Path::new("mermaid:a"), 1, false, || job("a"));
        c.mermaid(Path::new("mermaid:a"), 2, false, || job("a"));
        ready(&mut c, "mermaid:a");
        c.mermaid(Path::new("mermaid:b"), 1, false, || job("b"));
        ready(&mut c, "mermaid:b");
        c.mermaid(Path::new("mermaid:b"), 1, false, || job("b"));
        assert!(
            c.ready(Path::new("mermaid:a")).is_some(),
            "slot 2 still shows it"
        );
        c.mermaid(Path::new("mermaid:c"), 2, false, || job("c"));
        ready(&mut c, "mermaid:c");
        c.mermaid(Path::new("mermaid:c"), 2, false, || job("c"));
        assert!(!c.entries.contains_key(Path::new("mermaid:a")));
    }

    #[test]
    fn in_flight_counts_running_queued_and_uploads() {
        let ctx = Context::default();
        let mut c = ImageCache::default();
        assert_eq!(c.in_flight(), 0);
        let k = PathBuf::from("missing_in_flight");
        c.entries.insert(k.clone(), Entry::Sized([10, 10]));
        c.want(&k);
        assert_eq!(c.in_flight(), 1);
        c.queue.clear();
        c.uploads.push_back((
            k,
            tiles::split(ColorImage::example(), 4096),
            None,
            None,
            Default::default(),
        ));
        assert_eq!(c.in_flight(), 1);
        c.poll(&ctx);
        assert_eq!(c.in_flight(), 0);
    }

    fn diagram(c: &mut ImageCache, src: &str) -> Mer {
        let ix = Arc::new(RwLock::new(Index::new()));
        let d2 = mermaid::Syntax::D2;
        let at = (Path::new("/w/n.md"), &ix);
        c.diagram(1, false, (d2, src), at, (true, 100.0, 1.0, 1.0))
    }

    fn drawn(c: &mut ImageCache, k: &Path, files: &[&str], boards: &[&str]) {
        ready(c, &k.to_string_lossy());
        if let Some(Entry::Ready { extras, text, .. }) = c.entries.get_mut(k) {
            extras.files = files.iter().map(PathBuf::from).collect();
            *text = Some(Arc::new(mermaid::DiagramText {
                boards: boards.iter().map(ToString::to_string).collect(),
                ..Default::default()
            }));
        }
    }

    #[test]
    fn a_changed_import_draws_its_diagram_again_behind_the_old_picture() {
        let mut c = ImageCache::default();
        let a = diagram(&mut c, "x: @part").path;
        drawn(&mut c, &a, &["/w/part.d2"], &[]);
        assert_eq!(diagram(&mut c, "x: @part").path, a);
        let stamp = c.stamp(1);
        assert!(!c.forget(Path::new("/w/other.d2")));
        assert_eq!(c.stamp(1), stamp);
        assert!(c.forget(Path::new("/w/part.d2")));
        assert_ne!(c.stamp(1), stamp, "the layout is made again");
        let m = diagram(&mut c, "x: @part");
        assert!(m.pending && m.path == a, "{m:?}");
        assert_ne!(c.slot_key(1), Some(a.as_path()));
        let b = c.slot_key(1).map(Path::to_path_buf).unwrap();
        let failed = Msg::Failed(b, "no such file".into(), vec!["/w/new.d2".into()]);
        let _ = c.tx.send(failed);
        c.poll(&Context::default());
        assert!(c.forget(Path::new("/w/new.d2")), "a missing import appears");
        assert!(c.forget_files());
    }

    #[test]
    fn a_file_that_changes_while_its_diagram_is_drawn_is_read_again() {
        for (change, again) in [
            (Some("/w/part.d2"), true),
            (Some("/w/other.d2"), false),
            (None, true),
        ] {
            let mut c = ImageCache::default();
            let a = diagram(&mut c, "x: @part").path;
            match change {
                Some(p) => c.forget(Path::new(p)),
                None => c.forget_files(),
            };
            let img = tiles::split(ColorImage::example(), 4096);
            let extras = mermaid::Extras {
                files: vec!["/w/part.d2".into()],
                ..Default::default()
            };
            let _ = c.tx.send(Msg::Done(a.clone(), img, None, None, extras));
            c.poll(&Context::default());
            let m = diagram(&mut c, "x: @part");
            assert_eq!((m.path, m.pending), (a, again), "{change:?}");
            assert!(c.late.is_empty(), "nothing is asked twice");
        }
    }

    struct Boards {
        stops: Vec<Stop>,
        fails: bool,
    }

    impl Film for Boards {
        fn period(&self) -> u64 {
            self.stops.len() as u64 * 100
        }
        fn stops(&self) -> &[Stop] {
            &self.stops
        }
        fn stop_at(&self, at: u64) -> usize {
            (at / 100) as usize
        }
        fn next_change(&self, at: u64) -> u64 {
            100 - at % 100
        }
        fn open(&self, to: usize, _: Open) -> Way {
            let own = self.stops[to].arrive..self.stops[to].end;
            Way::new(None, Vec::new(), vec![own.clone()], own)
        }
        fn text(&self, _: usize) -> Arc<mermaid::DiagramText> {
            Default::default()
        }
        fn line(&self) -> Option<[egui::Color32; 2]> {
            None
        }
        fn weight(&self) -> usize {
            0
        }
        fn paint(&self, _: u64, _: u32) -> Result<ColorImage, String> {
            if self.fails {
                return Err("no".into());
            }
            Ok(ColorImage::example())
        }
    }

    fn filmed(c: &mut ImageCache, k: &Path, boards: &[&str], fails: bool) {
        drawn(c, k, &[], boards);
        let stop = |(i, b): (usize, &&str)| Stop {
            path: b.to_string(),
            arrive: i as u64 * 100,
            end: (i as u64 + 1) * 100,
        };
        if let Some(Entry::Ready { extras, .. }) = c.entries.get_mut(k) {
            let stops = boards.iter().enumerate().map(stop).collect();
            extras.film = Some(Arc::new(Boards { stops, fails }));
        }
    }

    fn shown(ctx: &Context, c: &mut ImageCache, at: (u64, usize), k: &Path) -> bool {
        let still = c.tiles(k);
        assert!(still.is_some());
        let mut got = None;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            got = c.play(at, k, still.clone(), 100.0, ui.ctx());
        });
        out.textures_delta.clear();
        while c.plays.busy() {
            c.plays.poll(ctx);
        }
        got.is_some()
    }

    #[test]
    fn a_diagram_that_loses_its_film_stays_on_its_board() {
        let boards = ["", "steps.1", "steps.2"];
        let mut c = ImageCache::default();
        let a = diagram(&mut c, "a").path;
        filmed(&mut c, &a, &boards, false);
        let bar = c.bar(1, &a).unwrap();
        c.act(1, &bar, Act::Board(2));
        c.motion = false;
        let m = diagram(&mut c, "a");
        assert_eq!((&m.path, m.pending), (&a, true));
        let main = c.slot_key(1).map(Path::to_path_buf).unwrap();
        drawn(&mut c, &main, &[], &boards);
        let m = diagram(&mut c, "a");
        assert_eq!(
            (&m.path, m.pending),
            (&a, true),
            "the film stays until then"
        );
        assert_eq!(c.bar(1, &m.path).unwrap().at, 2);
        assert!(
            !c.entries.contains_key(&main),
            "nobody shows the main board"
        );
        let second = c.slot_key(1).map(Path::to_path_buf).unwrap();
        drawn(&mut c, &second, &[], &boards);
        let m = diagram(&mut c, "a");
        assert_eq!((&m.path, m.pending), (&second, false));
        let bar = c.bar(1, &m.path).unwrap();
        assert_eq!((bar.at, bar.playing), (2, None));
        assert!(!c.entries.contains_key(&a), "the film is given back");
    }

    #[test]
    fn a_film_of_one_board_leaves_the_choice_to_the_buttons_and_links() {
        let ctx = Context::default();
        let boards = ["", "layers.x"];
        for (fails, by_link) in [(false, false), (false, true), (true, false), (true, true)] {
            let mut c = ImageCache::default();
            let a = diagram(&mut c, "a").path;
            filmed(&mut c, &a, &boards[..1], fails);
            if let Some(Entry::Ready { text, .. }) = c.entries.get_mut(&a) {
                let boards = boards.map(str::to_owned).into();
                *text = Some(Arc::new(mermaid::DiagramText {
                    boards,
                    ..Default::default()
                }));
            }
            shown(&ctx, &mut c, (1, 0), &a);
            let bar = c.bar(1, &a).unwrap();
            assert_eq!((bar.at, bar.boards.len()), (0, 2));
            assert_eq!((bar.trouble.is_some(), bar.playing), (fails, Some(!fails)));
            if by_link {
                c.follow((1, 0), &a, "layers.x", egui::Rect::ZERO, &ctx);
            } else {
                c.act(1, &bar, Act::Board(1));
            }
            assert!(diagram(&mut c, "a").pending, "{fails} {by_link}");
            let b = c.slot_key(1).map(Path::to_path_buf).unwrap();
            drawn(&mut c, &b, &[], &boards);
            let m = diagram(&mut c, "a");
            assert_eq!((&m.path, m.pending), (&b, false));
            let bar = c.bar(1, &m.path).unwrap();
            assert_eq!((bar.at, bar.trouble), (1, None));
        }
    }

    #[test]
    fn a_picture_drawn_again_for_another_pane_leaves_the_kept_one_in_this_one() {
        let mut c = ImageCache::default();
        ready(&mut c, "mermaid:new");
        let kept = c.tiles(Path::new("mermaid:new"));
        assert!(kept.is_some());
        let gone = Path::new("mermaid:old");
        let got = c.play((1, 0), gone, kept, 100.0, &Context::default());
        assert!(got.is_some(), "no blank frame");
    }

    #[test]
    fn a_film_at_another_board_waits_with_a_blank_instead_of_the_main_board() {
        let ctx = Context::default();
        let mut c = ImageCache::default();
        let a = diagram(&mut c, "a").path;
        filmed(&mut c, &a, &["", "steps.1"], false);
        let shown = |c: &mut ImageCache| shown(&ctx, c, (1, 0), &a);
        assert!(shown(&mut c), "the main board is what the still shows");
        let bar = c.bar(1, &a).unwrap();
        c.plays = Default::default();
        c.bar(1, &a);
        c.act(1, &bar, Act::Board(1));
        assert!(!shown(&mut c));
        assert!(shown(&mut c), "its own frame");
    }

    #[test]
    fn a_zoom_belongs_to_the_place_of_the_click_and_ends_when_the_board_fails() {
        let ctx = Context::default();
        let pic = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(100.0, 50.0));
        let portal = egui::Rect::from_min_size(egui::pos2(0.2, 0.2), egui::vec2(0.2, 0.2));
        let mut c = ImageCache::default();
        let a = diagram(&mut c, "a").path;
        drawn(&mut c, &a, &[], &["", "layers.x"]);
        c.follow((1, 2), &a, "layers.x", portal, &ctx);
        assert_eq!(c.board(1), "layers.x");
        assert!(diagram(&mut c, "a").pending);
        assert!(c.zoom_poses((1, 0), &a, pic, &ctx).is_none());
        let (_, _, poses) = c.zoom_poses((1, 2), &a, pic, &ctx).unwrap();
        assert_eq!(poses, [(pic, 1.0), (pic, 0.0)], "waits for the board");
        let b = c.slot_key(1).map(Path::to_path_buf).unwrap();
        let _ = c.tx.send(Msg::Failed(b, "no".into(), vec![]));
        c.poll(&ctx);
        diagram(&mut c, "a");
        assert!(c.zoom_poses((1, 2), &a, pic, &ctx).is_none());
        assert!(c.zooms.is_empty(), "its texture is given back");
    }

    #[test]
    fn a_zoom_ends_when_nobody_looks_at_it_any_more() {
        let ctx = Context::default();
        let pic = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(100.0, 50.0));
        let mut c = ImageCache::default();
        let a = diagram(&mut c, "a").path;
        drawn(&mut c, &a, &[], &["", "layers.x"]);
        for (what, left) in [("click", 1), ("look", 1), ("look", 1), ("closed", 0)] {
            let mut out = ctx.run_ui(Default::default(), |ui| {
                match what {
                    "click" => c.follow((1, 0), &a, "layers.x", pic, ui.ctx()),
                    "look" => assert!(c.zoom_poses((1, 0), &a, pic, ui.ctx()).is_some()),
                    _ => {}
                }
                c.tidy(ui.ctx());
            });
            out.textures_delta.clear();
            assert_eq!(c.zooms.len(), left, "{what}");
        }
    }

    #[test]
    fn a_zoom_ends_when_the_first_frame_of_the_board_fails() {
        let ctx = Context::default();
        let pic = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(100.0, 50.0));
        let mut c = ImageCache::default();
        let a = diagram(&mut c, "a").path;
        filmed(&mut c, &a, &["", "layers.x"], true);
        c.bar(1, &a);
        c.follow((1, 0), &a, "layers.x", pic, &ctx);
        let waits = c.zoom_poses((1, 0), &a, pic, &ctx);
        assert!(waits.is_some(), "waits for the board");
        shown(&ctx, &mut c, (1, 0), &a);
        assert!(c.zoom_poses((1, 0), &a, pic, &ctx).is_none());
        assert!(c.zooms.is_empty(), "its texture is given back");
    }

    #[test]
    fn boards_are_picked_by_hand_and_play_asks_for_all_of_them() {
        let mut c = ImageCache::default();
        let a = diagram(&mut c, "a").path;
        drawn(&mut c, &a, &[], &["", "layers.x"]);
        let bar = c.bar(1, &a).unwrap();
        assert_eq!((bar.at, bar.playing), (0, Some(false)));
        c.act(1, &bar, Act::Board(1));
        assert_eq!(c.board(1), "layers.x");
        let m = diagram(&mut c, "a");
        assert!(m.pending);
        let key = c.slot_key(1).map(Path::to_path_buf).unwrap();
        c.act(1, &bar, Act::Toggle);
        diagram(&mut c, "a");
        assert_ne!(c.slot_key(1), Some(key.as_path()), "play is a new picture");
        c.motion = false;
        assert_eq!(c.bar(1, &a).unwrap().playing, None, "nothing to play");
    }

    #[test]
    fn a_diagram_that_takes_the_place_of_a_playing_one_does_not_play() {
        for (next, plays) in [
            ("aaaa -> bbbb: more", true),
            ("x: { shape: circle }", false),
        ] {
            let mut c = ImageCache::default();
            c.plays.set(false, 1.0);
            let a = diagram(&mut c, "aaaa -> bbbb").path;
            filmed(&mut c, &a, &[""], false);
            let bar = c.bar(1, &a).unwrap();
            assert_eq!(bar.playing, Some(false));
            c.act(1, &bar, Act::Toggle);
            assert_eq!(c.bar(1, &a).unwrap().playing, Some(true));
            diagram(&mut c, next);
            let b = c.slot_key(1).map(Path::to_path_buf).unwrap();
            filmed(&mut c, &b, &[""], false);
            let m = diagram(&mut c, next);
            assert_eq!(c.bar(1, &m.path).unwrap().playing, Some(plays), "{next}");
        }
    }

    #[test]
    fn a_tour_that_is_still_being_drawn_can_be_stopped_or_turned() {
        for board in [false, true] {
            let mut c = ImageCache::default();
            c.plays.set(false, 1.0);
            let a = diagram(&mut c, "a").path;
            drawn(&mut c, &a, &[], &["", "layers.x"]);
            let bar = c.bar(1, &a).unwrap();
            c.act(1, &bar, Act::Toggle);
            let bar = c.bar(1, &a).unwrap();
            assert_eq!(bar.playing, Some(true), "it says so at once");
            if board {
                c.act(1, &bar, Act::Board(1));
                diagram(&mut c, "a");
                let b = c.slot_key(1).map(Path::to_path_buf).unwrap();
                filmed(&mut c, &b, &["", "layers.x"], false);
                let bar = c.bar(1, &b).unwrap();
                assert_eq!((bar.at, bar.playing), (1, Some(false)));
            } else {
                c.act(1, &bar, Act::Toggle);
                assert_eq!(c.bar(1, &a).unwrap().playing, Some(false));
                assert_eq!(diagram(&mut c, "a").path, a, "the first picture again");
            }
        }
    }

    #[test]
    fn a_tour_that_ends_as_one_still_picture_does_not_claim_to_play() {
        let mut c = ImageCache::default();
        c.plays.set(false, 1.0);
        let boards = ["", "layers.x"];
        let a = diagram(&mut c, "a").path;
        drawn(&mut c, &a, &[], &boards);
        let bar = c.bar(1, &a).unwrap();
        c.act(1, &bar, Act::Toggle);
        diagram(&mut c, "a");
        assert_eq!(c.bar(1, &a).unwrap().playing, Some(true), "being drawn");
        let b = c.slot_key(1).map(Path::to_path_buf).unwrap();
        drawn(&mut c, &b, &[], &boards);
        let m = diagram(&mut c, "a");
        assert_eq!((&m.path, m.pending), (&b, false));
        assert_eq!(c.bar(1, &b).unwrap().playing, Some(false));
    }
}
