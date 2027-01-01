use super::md_feed::{Job, MdFeed};
use crate::command::Command;
use crate::scrollsync::{PageLine, PageLines, PageSpot, PaneScroll};
use crate::scrollsync_egui::scroll_pane;
use crate::state::AppState;
use crate::tiles::{Tiled, grid};
use crossbeam_channel::{Receiver, Sender, unbounded};
use egui::{Color32, Rect, Sense, TextureHandle, TextureOptions, pos2, vec2};
use iron_sheets_app_core::i18n::{fill, tr, trn};
use iron_sheets_app_core::tabs::Tab;
use iron_sheets_core::config::{SyncAlign, ViewMode};
use iron_sheets_core::{FileKind, textio};
use iron_sheets_typst::{
    Anchor, DocSnapshot, Engine, ExportError, ExportFormat, PageState, PdfStandardChoice,
    SourceTarget, Stamp,
};
use rustc_hash::FxHashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MARGIN: f32 = 12.0;
const GAP: f32 = 10.0;
const DEBOUNCE: Duration = Duration::from_millis(60);
const UNSEEN_DEBOUNCE: Duration = Duration::from_millis(500);
const UNSEEN_MAX: usize = 128 * 1024;
const UNSEEN_PAGES: usize = 100;
const ONE_HUNDRED: f32 = 96.0 / 72.0;
const MAX_UPLOADS_PER_FRAME: usize = 2;
const RESIZE_REST: Duration = Duration::from_millis(200);
const JUMP_WAIT: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Zoom {
    Fit,
    Scale(f32),
}

#[derive(Clone)]
struct PageTex {
    tiles: Tiled<TextureHandle>,
    layout: u64,
    ppp_bits: u32,
}

#[derive(Default)]
struct Raster {
    want: f32,
    used: f32,
    changed: Option<Instant>,
}

impl Raster {
    fn settle(&mut self, want: f32, now: Instant) -> (f32, Option<Duration>) {
        let rest = self.changed.map_or(RESIZE_REST, |t| now - t);
        if self.want != want {
            self.want = want;
            self.changed = Some(now);
        }
        if self.used == want || rest >= RESIZE_REST {
            self.used = want;
            return (want, None);
        }
        (self.used, Some(RESIZE_REST))
    }
}

struct TabView {
    path: PathBuf,
    main: Result<PathBuf, Receiver<Option<PathBuf>>>,
    zoom: Zoom,
    last_scale: f32,
    raster: Raster,
    tex: FxHashMap<u32, PageTex>,
    diag_open: bool,
    jump_waiting: Option<(Instant, u64)>,
    jump_to: Option<(PathBuf, u32, Instant)>,
    map_key: Option<(u64, u32, u32)>,
    lines: PageLines,
    lines_of: Option<u64>,
    map_of: u64,
    caret: CaretFollow,
    #[cfg(all(feature = "pdf", feature = "pdf-view"))]
    sync: crate::pdf::SyncIo,
    #[cfg(all(feature = "pdf", feature = "pdf-view"))]
    pdf: Option<(iron_sheets_core::workspace::PdfView, bool)>,
    x: f32,
    width: f32,
    force_x: Option<f32>,
    offset: f32,
    along: f32,
    mode: Option<ViewMode>,
    shown: u64,
    moved: bool,
    arrives: bool,
    looked: Option<(u64, Instant)>,
    again: Option<Receiver<Option<PathBuf>>>,
}

impl TabView {
    fn new(path: PathBuf, main: Result<PathBuf, Receiver<Option<PathBuf>>>) -> TabView {
        TabView {
            path,
            main,
            zoom: Zoom::Fit,
            last_scale: ONE_HUNDRED,
            raster: Raster::default(),
            tex: FxHashMap::default(),
            diag_open: true,
            jump_waiting: None,
            jump_to: None,
            map_key: None,
            lines: PageLines::default(),
            lines_of: None,
            map_of: 0,
            caret: CaretFollow::default(),
            #[cfg(all(feature = "pdf", feature = "pdf-view"))]
            sync: Default::default(),
            #[cfg(all(feature = "pdf", feature = "pdf-view"))]
            pdf: None,
            x: 0.0,
            width: 0.0,
            force_x: None,
            offset: 0.0,
            along: 0.0,
            mode: None,
            shown: 0,
            moved: false,
            arrives: true,
            looked: None,
            again: None,
        }
    }

    fn set_main(&mut self, main: Result<PathBuf, Receiver<Option<PathBuf>>>) {
        self.main = main;
        self.moved = true;
        self.lines_of = None;
    }

    fn arrive(&mut self, tab: &mut crate::tabs::Tab, synced: bool, ctx: &egui::Context) {
        let scroll = &tab.preview_scroll;
        if !self.arrives || scroll.map.is_empty() || scroll.force.is_some() {
            return;
        }
        self.arrives = false;
        if synced && scroll.restore_line.is_none() && !scroll.shows_part() {
            tab.resync = true;
            self.caret.hold = None;
            tab.preview_scroll.hold = false;
            ctx.request_repaint();
        }
    }

    fn poll_main(&mut self) {
        if let Err(rx) = &self.main {
            match rx.try_recv() {
                Ok(found) => self.main = Ok(found.unwrap_or_else(|| self.path.clone())),
                Err(crossbeam_channel::TryRecvError::Empty) => {}
                Err(crossbeam_channel::TryRecvError::Disconnected) => {
                    self.main = Ok(self.path.clone());
                }
            }
        }
    }
}

#[derive(Default)]
struct CaretFollow {
    head: Option<usize>,
    editor_at: f32,
    live: bool,
    due: Option<Instant>,
    hold: Option<Instant>,
}

impl CaretFollow {
    fn watch(&mut self, head: usize, editor_at: f32, new_map: bool, now: Instant) {
        let scrolled = self.editor_at != editor_at;
        self.editor_at = editor_at;
        if scrolled {
            self.hold = self.hold.map(|h| h.max(now + DEBOUNCE));
        }
        self.hold = self.hold.filter(|h| *h > now);
        if self.head != Some(head) {
            self.live = self.head.is_some();
            self.head = Some(head);
            self.due = self.live.then_some(now + DEBOUNCE);
        } else if scrolled && self.due.is_some() {
            self.due = Some(now + DEBOUNCE);
        } else if scrolled {
            self.live = false;
        } else if new_map && self.live && self.due.is_none() {
            self.due = Some(now);
        }
    }

    fn take_due(&mut self, now: Instant) -> bool {
        self.due.take_if(|d| *d <= now).is_some()
    }

    fn stop(&mut self) {
        self.live = false;
        self.due = None;
        self.hold = None;
    }
}

fn caret_line(doc: &crate::docs::Doc, head: usize) -> Option<f32> {
    let index = doc.current_lines()?;
    let line = index.line_of(head);
    let start = index.start_of(line);
    let end = if line + 1 < index.lines() {
        index.start_of(line + 1)
    } else {
        doc.text.len()
    };
    let along = head.saturating_sub(start) as f32 / end.saturating_sub(start).max(1) as f32;
    Some(line as f32 + along.min(0.99))
}

fn caret_height(editor: &PaneScroll, line: f32) -> Option<f32> {
    if editor.map.is_empty() || editor.viewport_h <= 0.0 || editor.force.is_some() {
        return None;
    }
    let y = editor.map.y_for_line(line.floor()) - editor.offset;
    let end = editor.map.y_for_line(line.floor() + 1.0) - editor.offset;
    (end > 0.0 && y < editor.viewport_h).then(|| (y / editor.viewport_h).clamp(0.0, 0.9))
}

type Stamped = (PathBuf, Option<Stamp>);

type FedDocs = FxHashMap<PathBuf, (u64, usize)>;

struct Shared {
    id: u64,
    fed: Option<(u64, std::time::SystemTime)>,
    seen: FxHashMap<PathBuf, (u64, bool)>,
    disk: FxHashMap<PathBuf, std::time::SystemTime>,
    stale: bool,
    disk_seen: u64,
    feeds: Vec<(u64, FedDocs)>,
    check: Option<Receiver<Vec<Stamped>>>,
    md_lines: Option<Vec<u32>>,
    last: Option<u64>,
    parked: Option<TabView>,
    used: u64,
}

struct Env<'a> {
    engine: &'a Arc<Engine>,
    docs: &'a crate::docs::DocStore,
    workspace: &'a iron_sheets_core::workspace::Workspace,
    indexer: &'a iron_sheets_core::index::Indexer,
    config: &'a iron_sheets_core::config::AppConfig,
    waker: &'a Arc<dyn crate::platform::Waker>,
    disk_events: u64,
}

impl Shared {
    fn saw(&mut self, d: &crate::docs::Doc) {
        self.seen.insert(d.path.clone(), (d.version, d.is_dirty()));
        if let Some((_, docs)) = self.feeds.last_mut() {
            docs.insert(d.path.clone(), (d.version, line_count(d)));
        }
    }

    fn page_lines(
        &self,
        snap: &DocSnapshot,
        main: &Path,
        doc: &crate::docs::Doc,
        (revision, copy): (u64, usize),
    ) -> PageLines {
        let line = |a: &Anchor| PageLine {
            line: self.to_src(a.line, 0).0 as f32,
            last: if self.md_lines.is_some() {
                f32::INFINITY
            } else {
                a.last as f32
            },
            from: (a.page as usize, a.y_pt),
            to: (a.end_page as usize, a.end_y_pt),
            flow: a.flow,
        };
        let fed = (self.feeds.iter()).find(|f| f.0 == snap.anchors_version);
        let (version, count) = (fed.and_then(|f| f.1.get(&doc.path).copied()))
            .unwrap_or_else(|| (doc.version, line_count(doc)));
        if doc.path == main {
            let lines = snap.anchors.iter().map(line).collect();
            return PageLines::new(lines, count, version, revision);
        }
        let copies = snap.files.get(&doc.path).into_iter().flatten();
        let copies = copies.map(|c| c.iter().map(line).collect()).collect();
        PageLines::new(Vec::new(), count, version, revision).part(copies, copy)
    }

    fn to_src(&self, line: u32, column: u32) -> (u32, u32) {
        match &self.md_lines {
            Some(m) => (m.get(line as usize).or(m.last()).copied().unwrap_or(0), 0),
            None => (line, column),
        }
    }

    fn changed_on_disk(
        &mut self,
        main: &Path,
        env: &Env,
        fed: (u64, std::time::SystemTime),
    ) -> bool {
        let snap = env.engine.document(self.id).filter(|s| s.version == fed.0);
        let Some(snap) = snap else {
            self.check = None;
            return false;
        };
        let found = match self.check.as_ref().map(Receiver::try_recv) {
            Some(Err(crossbeam_channel::TryRecvError::Empty)) => return false,
            Some(Ok(found)) => found,
            _ => Vec::new(),
        };
        self.check = None;
        let buffers = self.md_lines.is_none();
        let from_buffer = |p: &Path| {
            let open = env.docs.get(p);
            open.is_some_and(|d| p == main || (buffers && d.kind == FileKind::Typst))
        };
        let mut new = false;
        for (p, now) in found {
            if from_buffer(&p) {
                continue;
            }
            new |= match (snap.stamps.get(&p), now) {
                (Some(then), now) => *then != now,
                (None, Some((at, _))) => at > fed.1 && self.disk.insert(p, at) != Some(at),
                _ => false,
            };
        }
        if !new && self.disk_seen != env.disk_events {
            self.disk_seen = env.disk_events;
            let paths = snap.files.keys().filter(|p| !from_buffer(p));
            self.check = Some(check_files(paths.cloned().collect(), env.waker.clone()));
        }
        new
    }

    fn changed(&mut self, main: &Path, env: &Env) -> Option<Option<Instant>> {
        let Some(fed) = self.fed else {
            return Some(None);
        };
        let fed_at = fed.1;
        let snap = env.engine.document(self.id);
        let used = |p: &Path| p == main || snap.as_ref().is_none_or(|s| s.files.contains_key(p));
        let mut last = None;
        for d in env.docs.iter() {
            let typst = d.kind == FileKind::Typst && self.md_lines.is_none();
            if d.path != main && !(typst && used(&d.path)) {
                continue;
            }
            let new = match self.seen.get_mut(&d.path) {
                Some((version, dirty)) => {
                    *dirty = d.is_dirty();
                    let same = *version == d.version;
                    if let Some(at) = d.disk_mtime.filter(|_| same && !*dirty)
                        && self.disk.get(&d.path) != Some(&at)
                    {
                        self.disk.insert(d.path.clone(), at);
                    }
                    !same
                }
                None => {
                    let newer = |t| t > fed_at && self.disk.get(&d.path) != Some(&t);
                    snap.is_some() && (d.is_dirty() || d.disk_mtime.is_some_and(newer))
                }
            };
            if new {
                last = last.max(Some(d.last_edit));
            }
        }
        if last.is_some() {
            return Some(last);
        }
        if self.changed_on_disk(main, env, fed) {
            return Some(None);
        }
        let open = |p: &Path| env.docs.get(p).is_some();
        self.seen
            .retain(|p, (_, dirty)| open(p) || (*dirty && used(p)));
        self.seen.keys().any(|p| !open(p)).then_some(None)
    }

    fn feed(
        &mut self,
        main: &Path,
        env: &Env,
        md_feed: &mut MdFeed,
        debounce: Duration,
    ) -> Result<Option<Duration>, ()> {
        let last = match self.changed(main, env) {
            Some(last) => last,
            None if self.stale => None,
            None => return Ok(None),
        };
        let since = last.map_or(debounce, |t| t.elapsed());
        if since < debounce {
            return Ok(Some(debounce.saturating_sub(since)));
        }
        let main_doc = env.docs.get(main);
        let version = self
            .fed
            .map_or(0, |f| f.0 + 1)
            .max(main_doc.map_or(0, |d| d.version));
        self.fed = Some((version, std::time::SystemTime::now()));
        self.seen.clear();
        self.stale = false;
        let snap = env.engine.document(self.id);
        if let Some(s) = &snap {
            (self.feeds).retain(|f| f.0 >= s.version || f.0 == s.anchors_version);
        }
        self.feeds.push((version, FxHashMap::default()));
        let root = root_for(env.workspace, main);
        if let Some(doc) = main_doc.filter(|d| d.kind == FileKind::Markdown) {
            self.saw(doc);
            self.md_lines.get_or_insert_with(Vec::new);
            let sent = md_feed.send(Job {
                tab: self.id,
                path: main.to_path_buf(),
                root,
                text: doc.text.clone(),
                version,
                index: env.indexer.index(),
                math: env.config.math_syntax,
                engine: env.engine.clone(),
            });
            return if sent { Ok(None) } else { Err(()) };
        }
        let mut files = Vec::new();
        for d in env.docs.iter().filter(|d| d.kind == FileKind::Typst) {
            let used =
                d.path == main || snap.as_ref().is_none_or(|s| s.files.contains_key(&d.path));
            if !used {
                continue;
            }
            self.saw(d);
            if d.path != main {
                files.push((d.path.clone(), d.text.clone()));
            }
        }
        env.engine.set_document_files(
            self.id,
            Some(main.to_path_buf()),
            root,
            main_doc.map(|d| d.text.clone()),
            version,
            files,
        );
        Ok(None)
    }
}

fn line_count(d: &crate::docs::Doc) -> usize {
    match d.current_lines() {
        Some(l) => l.lines(),
        None => d.text.bytes().filter(|&b| b == b'\n').count() + 1,
    }
}

type Picked = (u64, Option<PathBuf>, ExportFormat);

struct Sent {
    doc: u64,
    missing: Vec<String>,
    stopping: bool,
}

struct Export {
    tx: Sender<Picked>,
    rx: Receiver<Picked>,
    dialog_open: bool,
    waiting: Vec<(u64, PathBuf, ExportFormat)>,
    sent: Vec<Sent>,
    form: Option<Form>,
}

#[derive(Clone, Copy, PartialEq)]
enum Fmt {
    Pdf,
    Png,
    Svg,
    Html,
    Markdown,
    Text,
}

struct Form {
    fmt: Fmt,
    standard: Option<PdfStandardChoice>,
    pages: String,
    ppi: f32,
    merged: bool,
    error: Option<String>,
}

impl Default for Form {
    fn default() -> Self {
        Form {
            fmt: if cfg!(feature = "pdf") {
                Fmt::Pdf
            } else {
                Fmt::Png
            },
            standard: None,
            pages: String::new(),
            ppi: 144.0,
            merged: false,
            error: None,
        }
    }
}

fn parse_pages(s: &str) -> Result<Option<(u32, u32)>, ()> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(None);
    }
    let (a, b) = s.split_once('-').unwrap_or((s, s));
    let a: u32 = a.trim().parse().map_err(|_| ())?;
    let b: u32 = b.trim().parse().map_err(|_| ())?;
    (a >= 1 && a <= b).then_some(Some((a, b))).ok_or(())
}

impl Form {
    fn format(&self) -> Result<ExportFormat, String> {
        let pages = parse_pages(&self.pages)
            .map_err(|()| tr("Pages: a number or a range like 2-5").to_string())?;
        Ok(match self.fmt {
            Fmt::Pdf => ExportFormat::Pdf {
                standard: self.standard,
                pages,
            },
            Fmt::Png => ExportFormat::Png {
                ppi: self.ppi.clamp(18.0, 1200.0),
                pages,
            },
            Fmt::Svg => ExportFormat::Svg {
                merged: self.merged,
                pages,
            },
            Fmt::Html => ExportFormat::Html,
            Fmt::Markdown => ExportFormat::Markdown,
            Fmt::Text => ExportFormat::Text,
        })
    }
}

impl Export {
    fn sent(&self, doc: u64) -> bool {
        self.sent.iter().any(|s| s.doc == doc)
    }
}

impl Default for Export {
    fn default() -> Self {
        let (tx, rx) = unbounded();
        Export {
            tx,
            rx,
            dialog_open: false,
            waiting: Vec::new(),
            sent: Vec::new(),
            form: None,
        }
    }
}

#[derive(Default)]
pub struct TypstPreview {
    views: FxHashMap<u64, TabView>,
    docs: FxHashMap<PathBuf, Shared>,
    next_doc: u64,
    disk_events: u64,
    md: MdFeed,
    export: Export,
    #[cfg(all(feature = "pdf", feature = "pdf-view"))]
    embeds: FxHashMap<PathBuf, EmbedFeed>,
}

#[cfg(all(feature = "pdf", feature = "pdf-view"))]
struct EmbedFeed {
    id: u64,
    used: u64,
    fed: Option<u64>,
    shown: Option<u64>,
    disk: Option<(String, u64)>,
    asked: bool,
}

#[cfg(all(feature = "pdf", feature = "pdf-view"))]
const EMBED_KEEP_FRAMES: u64 = 600;

#[cfg(all(feature = "pdf", feature = "pdf-view"))]
fn feed_embeds(me: &mut TypstPreview, state: &mut AppState, ctx: &egui::Context) {
    use std::hash::BuildHasher;
    let frame = ctx.cumulative_frame_nr();
    for path in state.ui.pdf_preview.take_typ_wanted() {
        let id = rustc_hash::FxBuildHasher.hash_one(&path) | (1 << 62);
        let e = me.embeds.entry(path).or_insert_with(|| {
            ctx.request_repaint();
            EmbedFeed {
                id,
                used: frame,
                fed: None,
                shown: None,
                disk: None,
                asked: false,
            }
        });
        e.used = frame;
    }
    let engine = state.typst.clone();
    me.embeds.retain(|path, e| {
        if e.used + EMBED_KEEP_FRAMES < frame {
            engine.close_document(e.id);
            return false;
        }
        let text = match state.docs.get(path) {
            Some(d) => Some((
                d.version,
                (e.fed != Some(d.version)).then(|| d.text.clone()),
            )),
            None => {
                if e.disk.is_none() {
                    if !e.asked {
                        state.docs.prefetch.request(path);
                        e.asked = true;
                    }
                    if let Some(l) = state.docs.prefetch.take_checked(path, &state.waker) {
                        let v = iron_sheets_app_core::prefetch::text_hash(&l.text);
                        e.disk = Some((l.text, v));
                    } else {
                        ctx.request_repaint_after(Duration::from_millis(50));
                    }
                }
                e.disk
                    .as_ref()
                    .map(|(t, v)| (*v, (e.fed != Some(*v)).then(|| t.clone())))
            }
        };
        if let Some((version, Some(text))) = text {
            engine.set_document(
                e.id,
                Some(path.clone()),
                root_for(&state.workspace, path),
                text,
                version,
            );
            e.fed = Some(version);
        }
        match engine.pdf(e.id) {
            Some((v, Ok(bytes))) => {
                let dropped = e.used == frame && !state.ui.pdf_preview.has_typ(path);
                if e.shown != Some(v) || dropped {
                    state.ui.pdf_preview.feed_typ(path, v, bytes, ctx);
                    state.ui.pdf_preview.set_typ_failed(path, None);
                    e.shown = Some(v);
                }
            }
            Some((_, Err(err))) => state
                .ui
                .pdf_preview
                .set_typ_failed(path, Some(err.to_string())),
            None => {
                if let Some(snap) = engine.document(e.id).filter(|s| !s.ok && e.shown.is_none()) {
                    let msg = snap
                        .diagnostics
                        .iter()
                        .find(|d| d.error)
                        .map(|d| format!("{}:{} {}", d.line + 1, d.column + 1, d.message))
                        .unwrap_or_default();
                    state.ui.pdf_preview.set_typ_failed(
                        path,
                        Some(fill(tr("Typst error: {error}"), &[("error", &msg)])),
                    );
                }
            }
        }
        true
    });
}

pub fn line_col_to_byte(text: &str, line: u32, column: u32) -> usize {
    let mut start = 0usize;
    for _ in 0..line {
        match text[start..].find('\n') {
            Some(i) => start += i + 1,
            None => return text.len(),
        }
    }
    let rest = &text[start..];
    let end = rest.find('\n').unwrap_or(rest.len());
    let line_text = &rest[..end];
    start
        + line_text
            .char_indices()
            .nth(column as usize)
            .map_or(line_text.len(), |(i, _)| i)
}

const LOOK_AGAIN: Duration = Duration::from_secs(2);

fn is_typst(path: &Path) -> bool {
    FileKind::from_path(path) == FileKind::Typst
}

fn look_up(path: &Path, env: &Env) -> Receiver<Option<PathBuf>> {
    let (tx, rx) = crossbeam_channel::bounded(1);
    let (path, index, waker) = (path.to_path_buf(), env.indexer.index(), env.waker.clone());
    std::thread::spawn(move || {
        let _ = tx.send(iron_sheets_core::typst_main::find_main_in(&index, &path));
        waker.wake();
    });
    rx
}

fn check_files(
    paths: Vec<PathBuf>,
    waker: Arc<dyn crate::platform::Waker>,
) -> Receiver<Vec<Stamped>> {
    let (tx, rx) = crossbeam_channel::bounded(1);
    std::thread::spawn(move || {
        let stamps = paths.into_iter().map(|p| {
            let s = iron_sheets_typst::file_stamp(&p);
            (p, s)
        });
        let _ = tx.send(stamps.collect());
        waker.wake();
    });
    rx
}

fn root_for(workspace: &iron_sheets_core::workspace::Workspace, path: &Path) -> Option<PathBuf> {
    workspace
        .root_of(path)
        .and_then(|i| workspace.roots.get(i).cloned())
        .or_else(|| path.parent().map(Path::to_path_buf))
}

impl TypstPreview {
    pub fn fs_changed(&mut self) {
        self.disk_events += 1;
    }

    pub fn doc_id(&self, tab: u64) -> Option<u64> {
        let main = self.views.get(&tab)?.main.as_ref().ok()?;
        self.docs.get(main).map(|s| s.id)
    }

    fn known_main(&self, path: &Path, kind: FileKind, engine: &Engine) -> Option<PathBuf> {
        if kind != FileKind::Typst || self.docs.contains_key(path) {
            return Some(path.to_path_buf());
        }
        let includes = |s: &Shared| {
            engine
                .document(s.id)
                .is_some_and(|d| !d.no_main && d.files.contains_key(path))
        };
        self.docs
            .iter()
            .filter(|(_, s)| includes(s))
            .max_by_key(|(_, s)| s.used)
            .map(|(main, _)| main.clone())
    }

    fn main_of(
        &self,
        path: &Path,
        kind: FileKind,
        env: &Env,
    ) -> Result<PathBuf, Receiver<Option<PathBuf>>> {
        match self.known_main(path, kind, env.engine) {
            Some(main) => Ok(main),
            None => Err(look_up(path, env)),
        }
    }

    fn look_again(&mut self, tab: u64, env: &Env) -> Option<Duration> {
        let v = self.views.get_mut(&tab)?;
        if !is_typst(&v.path) {
            return None;
        }
        let now = env.indexer.index().try_read()?.changes();
        let (seen, at) = *v.looked.get_or_insert((now, Instant::now()));
        if v.main.as_ref().ok()? != &v.path {
            return None;
        }
        if let Some(rx) = &v.again {
            let found = match rx.try_recv() {
                Err(crossbeam_channel::TryRecvError::Empty) => return None,
                r => r.ok().flatten().filter(|m| *m != v.path),
            };
            v.again = None;
            if let Some(main) = found {
                v.set_main(Ok(main));
                return None;
            }
        }
        if seen == now {
            return None;
        }
        let wait = LOOK_AGAIN.saturating_sub(at.elapsed());
        if !wait.is_zero() {
            return Some(wait);
        }
        v.looked = Some((now, Instant::now()));
        v.again = Some(look_up(&v.path, env));
        None
    }

    fn lost_main(&self, main: &Path, env: &Env) -> bool {
        self.docs.get(main).is_some_and(|s| {
            env.docs.get(main).is_none()
                && env
                    .engine
                    .document(s.id)
                    .is_some_and(|d| d.no_main && s.fed.is_some_and(|f| f.0 == d.version))
        })
    }

    fn open_view(&mut self, tab: u64, doc: &crate::docs::Doc, env: &Env) {
        if self.views.get(&tab).is_some_and(|v| v.path == doc.path) {
            return;
        }
        let main = self.main_of(&doc.path, doc.kind, env);
        if let (Some(v), Ok(m)) = (self.views.get_mut(&tab), &main)
            && v.main.as_ref().is_ok_and(|old| old == m)
        {
            v.path.clone_from(&doc.path);
            v.moved = true;
            v.lines_of = None;
            v.caret = CaretFollow::default();
            return;
        }
        self.drop_view(tab);
        self.views.insert(tab, TabView::new(doc.path.clone(), main));
    }

    fn drop_view(&mut self, tab: u64) {
        if let Some(v) = self.views.remove(&tab)
            && let Ok(main) = &v.main
            && let Some(s) = self.docs.get_mut(main)
            && s.last == Some(tab)
        {
            s.parked = Some(v);
        }
    }

    fn feed_tab(
        &mut self,
        tab: u64,
        env: &Env,
        debounce: Duration,
        unseen: bool,
    ) -> Result<Option<Duration>, ()> {
        if let Some(v) = self.views.get(&tab)
            && let Ok(main) = &v.main
            && *main != v.path
            && self.lost_main(main, env)
        {
            let found = self.main_of(&v.path, FileKind::Typst, env);
            if let Some(v) = self.views.get_mut(&tab) {
                v.set_main(found);
            }
        }
        let again = self.look_again(tab, env);
        let Some(view) = self.views.get_mut(&tab) else {
            return Ok(None);
        };
        view.poll_main();
        let Ok(main) = &view.main else {
            return Ok(None);
        };
        if unseen && !light(self.docs.get(main), main, &view.path, env.docs, env.engine) {
            return Ok(again);
        }
        if !self.docs.contains_key(main) {
            self.next_doc += 1;
            self.docs.insert(
                main.clone(),
                Shared {
                    id: self.next_doc | 1 << 61,
                    fed: None,
                    seen: FxHashMap::default(),
                    disk: FxHashMap::default(),
                    stale: false,
                    disk_seen: self.disk_events,
                    feeds: Vec::new(),
                    check: None,
                    md_lines: None,
                    last: None,
                    parked: None,
                    used: 0,
                },
            );
        }
        match self.docs.get_mut(main) {
            Some(s) => (s.feed(main, env, &mut self.md, debounce))
                .map(|wait| wait.into_iter().chain(again).min()),
            None => Ok(None),
        }
    }

    pub fn first_error(&self, state: &AppState) -> Option<(usize, Result<Command, String>)> {
        let tab = state.tabs.active_tab().filter(|t| is_typst(&t.path))?;
        let main = self.views.get(&tab.id)?.main.as_ref().ok()?;
        let shared = self.docs.get(main);
        if !shows_pages(tab) && !light(shared, main, &tab.path, &state.docs, &state.typst) {
            return None;
        }
        let snap = state.typst.document(shared?.id)?;
        let mut errors = snap.diagnostics.iter().filter(|d| d.error);
        let first = errors.next()?;
        let path = first.file.as_ref().unwrap_or(main);
        let why = outside(&state.workspace, path).filter(|_| *path != tab.path);
        let go = Command::OpenHit {
            path: path.clone(),
            new_tab: true,
            line: first.line,
            col: first.column,
            text: String::new(),
        };
        Some((errors.count() + 1, why.map_or(Ok(go), Err)))
    }

    pub fn exporting(&self, tab: u64) -> bool {
        let doc = self.doc_id(tab);
        doc.is_some_and(|d| self.export.sent(d))
            || (self.export.waiting.iter())
                .any(|w| w.0 == tab || (doc.is_some() && self.doc_id(w.0) == doc))
    }

    pub fn export_stopping(&self) -> bool {
        self.export.waiting.is_empty() && self.export.sent.iter().all(|s| s.stopping)
    }

    pub fn exports_running(&self) -> bool {
        !self.export.waiting.is_empty() || !self.export.sent.is_empty()
    }

    #[doc(hidden)]
    pub fn export(&self, tab: u64, out: PathBuf, format: ExportFormat) {
        let _ = self.export.tx.send((tab, Some(out), format));
    }

    #[doc(hidden)]
    pub fn up_to_date(&self, tab: u64, docs: &crate::docs::DocStore, engine: &Engine) -> bool {
        let main = self.views.get(&tab).and_then(|v| v.main.as_ref().ok());
        main.and_then(|m| self.docs.get(m)).is_some_and(|s| {
            let done = engine.document(s.id).map(|d| d.version);
            let same =
                |(p, (v, _)): (&PathBuf, &(u64, bool))| docs.get(p).is_none_or(|d| d.version == *v);
            done.is_some() && done == s.fed.map(|f| f.0) && s.seen.iter().all(same)
        })
    }

    pub fn texture_count(&self) -> usize {
        self.views
            .values()
            .flat_map(|v| v.tex.values())
            .map(|t| t.tiles.parts.len())
            .sum()
    }

    pub fn show(&mut self, ui: &mut egui::Ui, state: &mut AppState, tab_index: usize) {
        let ctx = ui.ctx().clone();
        let state_animations = state.config.animations_on(state.system_animations);
        let frame = ctx.cumulative_frame_nr();
        let is_active = state.tabs.active == Some(tab_index);
        let AppState {
            tabs,
            docs,
            typst,
            workspace,
            status,
            indexer,
            config,
            commands,
            waker,
            ..
        } = state;
        let engine: &Arc<Engine> = typst;
        let Some(tab) = tabs.tabs.get_mut(tab_index) else {
            return;
        };
        let Some(doc) = docs.get(&tab.path) else {
            page_skeleton(ui, state_animations);
            return;
        };
        let tab_id = tab.id;
        let env = Env {
            engine,
            docs,
            workspace,
            indexer,
            config,
            waker,
            disk_events: self.disk_events,
        };
        self.open_view(tab_id, doc, &env);
        match self.feed_tab(tab_id, &env, DEBOUNCE, false) {
            Ok(Some(wait)) => ctx.request_repaint_after(wait),
            Ok(None) => {}
            Err(()) => status.error(tr(
                "The preview could not convert this note: edit it to try again",
            )),
        }
        let Some((main, shared)) = self
            .views
            .get(&tab_id)
            .and_then(|v| v.main.clone().ok())
            .and_then(|m| self.docs.get_mut(&m).map(|s| (m, s)))
        else {
            page_skeleton(ui, state_animations);
            return;
        };
        if let Some(lines) = self.md.take_lines(shared.id) {
            shared.md_lines = Some(lines);
        }
        let own = self.views.get(&tab_id);
        let returns = own.is_some_and(|v| v.shown + 1 < frame);
        let from = own
            .filter(|v| v.moved)
            .or_else(|| {
                let last = shared.last.filter(|l| returns && *l != tab_id)?;
                self.views.get(&last).or(shared.parked.as_ref())
            })
            .map(|v| {
                #[cfg(all(feature = "pdf", feature = "pdf-view"))]
                if let Some((at, thumbs)) = v.pdf {
                    state.ui.pdf_preview.adopt(tab_id, &main, at, thumbs);
                    return (v.zoom, None, v.tex.clone());
                }
                (v.zoom, Some((v.x, v.offset)), v.tex.clone())
            });
        let last_shown = shared
            .last
            .and_then(|l| self.views.get(&l))
            .is_some_and(|v| v.shown + 1 >= frame);
        let Some(view) = self.views.get_mut(&tab_id) else {
            return;
        };
        if let Some((zoom, at, tex)) = from {
            view.zoom = zoom;
            view.tex = tex;
            tab.preview_scroll.force_x = at.map(|a| a.0);
            tab.preview_scroll.force = at.map(|a| a.1);
            tab.preview_scroll.follow = None;
            tab.preview_scroll.lead = 0.0;
            view.caret.hold = Some(Instant::now() + JUMP_WAIT);
            tab.preview_scroll.restore_line = None;
            view.arrives = true;
            if let Some(r) = &mut tab.restore {
                r.preview = None;
            }
        }
        view.moved = false;
        if returns {
            view.jump_waiting = None;
            view.jump_to = None;
        }
        view.shown = frame;
        shared.used = frame;
        if is_active || !last_shown {
            shared.last = Some(tab_id);
            shared.parked = None;
        }
        let shared = &*shared;
        let doc_id = shared.id;
        let fed = shared.fed.map(|f| f.0);

        let mut new_cursor = None;
        let mut go = take_jump(&ctx, engine, view, shared, &main, status);
        if let Some((_, line, col)) = go.take_if(|g| g.0 == tab.path) {
            let off = line_col_to_byte(&doc.text, line, col);
            crate::editor::quiet_cursor(&ctx, tab_id, off);
            crate::editor::flash_line(&ctx, &tab.path, line);
            new_cursor = Some(off..off);
            view.caret.hold = Some(Instant::now() + JUMP_WAIT);
        }

        let snap = engine.document(doc_id);
        #[cfg(all(feature = "pdf", feature = "pdf-view"))]
        let (pdf, own_pages) = match engine.pdf(doc_id).filter(|_| snap.is_some()) {
            Some((v, Ok(bytes))) => (Some((v, bytes)), false),
            Some((_, Err(_))) => (None, true),
            None => (None, false),
        };
        #[cfg(not(all(feature = "pdf", feature = "pdf-view")))]
        let own_pages = true;
        toolbar(ui, view, snap.as_deref(), fed, own_pages);

        let rect = ui.max_rect();
        ui.ctx()
            .data_mut(|d| d.insert_temp(crate::app::wheel_owner_id(), (rect, frame)));
        if ui.rect_contains_pointer(ui.max_rect()) {
            let z = ui.input(egui::InputState::zoom_delta);
            if (z - 1.0).abs() > 1e-3 {
                view.zoom = Zoom::Scale((view.last_scale * z).clamp(0.1, 8.0));
            }
        }

        if let Some(s) = &snap {
            if !s.diagnostics.is_empty() {
                let lines = (shared, main.as_path());
                diagnostics_strip(
                    ui,
                    view,
                    s,
                    tab_id,
                    lines,
                    &doc.text,
                    &mut new_cursor,
                    &mut go,
                );
            }
        }
        if let Some(c) = new_cursor {
            tab.pending_cursor = Some(c);
        }
        if let Some((path, line, _)) = go {
            match outside(workspace, &path) {
                Some(why) => status.info(why),
                None => view.jump_to = Some((path, line, Instant::now())),
            }
        }
        if let Some((path, line, since)) = view.jump_to.take() {
            let ready = docs.get(&path).is_some() || docs.prefetch.is_ready(&path);
            if !ready && since.elapsed() < JUMP_WAIT {
                docs.prefetch.request_open(&path, waker.clone());
                view.jump_to = Some((path, line, since));
                ctx.request_repaint_after(Duration::from_millis(50));
            } else {
                if !ready {
                    status.info(fill(
                        tr("Opening {path}..."),
                        &[("path", &path.display().to_string())],
                    ));
                }
                crate::editor::flash_line(&ctx, &path, line);
                commands.push(Command::OpenPath {
                    path,
                    new_tab: true,
                    line: Some(line),
                });
            }
        }

        let Some(snap) = snap else {
            page_skeleton(ui, state_animations);
            return;
        };
        #[cfg(all(feature = "pdf", feature = "pdf-view"))]
        let laid_out = pdf.as_ref().is_none_or(|p| p.0 == snap.layout);
        #[cfg(not(all(feature = "pdf", feature = "pdf-view")))]
        let laid_out = true;
        if laid_out && view.lines_of != Some(snap.layout) {
            view.lines_of = Some(snap.layout);
            let next = (view.lines.revision() + 1, view.lines.copy());
            view.lines = shared.page_lines(&snap, &main, doc, next);
        }
        view.lines.follow_edits(doc, &mut tab.preview_scroll);
        let paged = doc.kind == FileKind::Typst;
        let synced = paged && config.sync_scroll && tab.view == ViewMode::Split;
        tab.preview_scroll.paged = paged;
        if paged && !synced {
            tab.preview_scroll.follow = None;
        }
        let now = Instant::now();
        let mut caret = None;
        if synced && config.sync_align != SyncAlign::Caret {
            let head = tab.sel.primary().head;
            let new_map = view.map_of != view.lines.revision();
            let editor = &tab.editor_scroll;
            if editor.input {
                view.caret.hold = None;
            }
            (view.caret).watch(head, editor.offset, new_map, now);
            if view.caret.take_due(now) {
                caret = caret_line(doc, head)
                    .and_then(|line| caret_height(editor, line).map(|h| (line, h)));
            } else if let Some(due) = view.caret.due {
                ctx.request_repaint_after(due - now);
            }
        }
        view.map_of = view.lines.revision();
        tab.preview_scroll.hold = view.caret.hold.is_some();
        #[cfg(all(feature = "pdf", feature = "pdf-view"))]
        if let Some(pdf) = pdf {
            let mut io = std::mem::take(&mut view.sync);
            std::mem::swap(&mut io.lines, &mut view.lines);
            io.caret = caret.map(|c| c.0);
            std::mem::swap(&mut io.scroll, &mut tab.preview_scroll);
            let touched = crate::preview::markdown::user_input(&ctx);
            io.moved &= !touched && !crate::preview::markdown::typed_anywhere(&ctx);
            let mut viewer = std::mem::take(&mut state.ui.pdf_preview);
            viewer.show_memory(ui, state, tab_index, &main, pdf, &mut io);
            let thumbs = viewer.shows_thumbs(tab_id);
            state.ui.pdf_preview = viewer;
            let mut at = None;
            let mut moved = false;
            let mut ask_again = false;
            if let Some(tab) = state.tabs.tabs.get_mut(tab_index) {
                at = tab.pdf.map(|p| (p, thumbs));
                std::mem::swap(&mut io.scroll, &mut tab.preview_scroll);
                moved = tab.preview_scroll.user_scrolled;
                if tab.preview_scroll.hold_restored_line(touched) {
                    ctx.request_repaint();
                }
                let caret_y = io.caret_y.take();
                ask_again = caret.is_some() && caret_y.is_none();
                if let Some(v) = self.views.get_mut(&tab_id) {
                    v.arrive(tab, synced, &ctx);
                }
                if let (Some((_, frac)), Some(y)) = (caret, caret_y)
                    && tab.preview_scroll.force.is_none()
                    && tab.preview_scroll.reveal(y, frac)
                {
                    ctx.request_repaint();
                }
            }
            if let Some((page, [x, y])) = io.click.take() {
                let click = state.typst.jump_from_click(doc_id, page as u32, x, y);
                if let Some(v) = self.views.get_mut(&tab_id) {
                    v.jump_waiting = Some((Instant::now(), click));
                }
                ctx.request_repaint_after(Duration::from_millis(50));
            }
            if let Some(v) = self.views.get_mut(&tab_id) {
                if ask_again {
                    v.caret.due = Some(now);
                }
                if moved {
                    v.caret.stop();
                }
                std::mem::swap(&mut io.lines, &mut v.lines);
                v.sync = io;
                v.pdf = at;
            }
            return;
        }
        if !own_pages {
            page_skeleton(ui, state_animations);
            return;
        }
        #[cfg(all(feature = "pdf", feature = "pdf-view"))]
        {
            view.pdf = None;
        }
        let mut click: Option<(u32, f32, f32)> = None;
        let mut geo = None;
        if let Some(x) = tab.preview_scroll.force_x.take() {
            view.force_x = Some(x);
        }
        let touched = crate::preview::markdown::user_input(&ctx);
        view.along = tab.preview_scroll.offset / tab.preview_scroll.content_h.max(1.0);
        if view.width > 0.0 {
            let pages = PageTops::new(view.width, view.zoom, &snap);
            pages.fit(view, &mut tab.preview_scroll);
        }
        if view.mode.replace(tab.view).is_some_and(|m| m != tab.view) {
            let offset = tab.preview_scroll.offset;
            tab.preview_scroll.force.get_or_insert(offset);
        }
        scroll_pane(ui, (tab_id, "typ_preview"), &mut tab.preview_scroll, |ui| {
            geo = Some(draw_pages(
                ui, &ctx, engine, view, &snap, doc_id, &mut click,
            ));
        });
        let scroll = &mut tab.preview_scroll;
        scroll.x = view.x;
        view.offset = scroll.offset;
        if scroll.user_scrolled {
            view.caret.stop();
        }
        if let Some(pages) = geo {
            pages.fit(view, scroll);
            if let Some((line, frac)) = caret.filter(|_| scroll.force.is_none()) {
                let y = (view.lines).place(line, &scroll.map, |spot| pages.place(spot));
                scroll.reveal(y, frac);
            }
        }
        view.arrive(tab, synced, &ctx);
        let scroll = &mut tab.preview_scroll;
        if scroll.hold_restored_line(touched) || scroll.force.is_some() {
            ctx.request_repaint();
        }
        if let Some((page, x, y)) = click {
            let click = engine.jump_from_click(doc_id, page, x, y);
            view.jump_waiting = Some((Instant::now(), click));
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }
}

fn page_skeleton(ui: &mut egui::Ui, animations: bool) {
    let pulse = ui.style().animation_time > 0.0 && animations;
    let fill = crate::skeleton::fill(ui, pulse);
    let area = ui.available_rect_before_wrap();
    crate::skeleton::page(ui, area, MARGIN, fill);
}

fn outside(workspace: &iron_sheets_core::workspace::Workspace, path: &Path) -> Option<String> {
    workspace.root_of(path).is_none().then(|| {
        fill(
            tr("{path} is outside the workspace"),
            &[("path", &path.display().to_string())],
        )
    })
}

fn take_jump(
    ctx: &egui::Context,
    engine: &Engine,
    view: &mut TabView,
    shared: &Shared,
    main: &Path,
    status: &mut crate::state::Status,
) -> Option<(PathBuf, u32, u32)> {
    let (t0, click) = view.jump_waiting?;
    let Some(target) = engine.take_jump(shared.id, click) else {
        if t0.elapsed() > Duration::from_secs(3) {
            view.jump_waiting = None;
            status.info(tr("No source location at that position"));
        } else {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        return None;
    };
    view.jump_waiting = None;
    match target {
        SourceTarget::Main { line, column } => {
            let (line, col) = shared.to_src(line, column);
            Some((main.to_path_buf(), line, col))
        }
        SourceTarget::File { path, line, column } => Some((path, line, column)),
        SourceTarget::Outside(name) => {
            status.info(fill(tr("That text comes from {name}"), &[("name", &name)]));
            None
        }
        SourceTarget::Nothing => {
            status.info(tr("No source location at that position"));
            None
        }
    }
}

fn zoom_buttons(ui: &mut egui::Ui, view: &mut TabView) {
    if crate::icons::toggle(
        ui,
        crate::icons::Icon::FitWidth,
        tr("Fit width"),
        view.zoom == Zoom::Fit,
    )
    .on_hover_text(tr("Fit the width of the pane"))
    .clicked()
    {
        view.zoom = Zoom::Fit;
    }
    if crate::icons::toggle(
        ui,
        crate::icons::Icon::ActualSize,
        "100%",
        view.zoom == Zoom::Scale(ONE_HUNDRED),
    )
    .on_hover_text(tr("Actual size (100%)"))
    .clicked()
    {
        view.zoom = Zoom::Scale(ONE_HUNDRED);
    }
    if crate::icons::button(ui, crate::icons::Icon::ZoomOut, tr("Zoom out")).clicked() {
        view.zoom = Zoom::Scale((view.last_scale / 1.25).clamp(0.1, 8.0));
    }
    if crate::icons::button(ui, crate::icons::Icon::ZoomIn, tr("Zoom in")).clicked() {
        view.zoom = Zoom::Scale((view.last_scale * 1.25).clamp(0.1, 8.0));
    }
    ui.weak(format!("{:.0}%", view.last_scale / ONE_HUNDRED * 100.0));
}

fn toolbar(
    ui: &mut egui::Ui,
    view: &mut TabView,
    snap: Option<&DocSnapshot>,
    fed: Option<u64>,
    zoom: bool,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if zoom {
            zoom_buttons(ui, view);
        }
        if let Some(s) = snap {
            let errors = s.diagnostics.iter().filter(|d| d.error).count();
            let pages = ui.weak(trn("{n} page", "{n} pages", s.pages.len()));
            if s.ok {
                pages.on_hover_text(fill(
                    tr("Compiled in {ms} ms"),
                    &[("ms", &format!("{:.0}", s.compile_ms))],
                ));
            } else {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    trn(
                        "compile failed: {n} error",
                        "compile failed: {n} errors",
                        errors,
                    ),
                );
            }
        }
        if fed.is_some_and(|f| snap.is_none_or(|s| s.version != f)) {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak(tr("compiling..."));
            });
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn diagnostics_strip(
    ui: &mut egui::Ui,
    view: &mut TabView,
    s: &DocSnapshot,
    tab_id: u64,
    (shared, main): (&Shared, &Path),
    text: &str,
    new_cursor: &mut Option<Range<usize>>,
    go: &mut Option<(PathBuf, u32, u32)>,
) {
    let errors = s.diagnostics.iter().filter(|d| d.error).count();
    let warnings = s.diagnostics.len() - errors;
    egui::Panel::bottom(egui::Id::NULL.with(("typ_diag", tab_id)))
        .resizable(false)
        .show_separator_line(true)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let arrow = if view.diag_open { "-" } else { "+" };
                let mut title = format!(
                    "{arrow} {}, {}",
                    trn("{n} error", "{n} errors", errors),
                    trn("{n} warning", "{n} warnings", warnings)
                );
                if !s.ok {
                    title.push_str(tr(" (showing last good pages)"));
                }
                if ui
                    .add(
                        egui::Label::new(egui::RichText::new(title).strong()).sense(Sense::click()),
                    )
                    .clicked()
                {
                    view.diag_open = !view.diag_open;
                }
            });
            if view.diag_open {
                egui::ScrollArea::vertical()
                    .id_salt(("typ_diag_scroll", tab_id))
                    .max_height(130.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (i, d) in s.diagnostics.iter().enumerate() {
                            let color = if d.error {
                                ui.visuals().error_fg_color
                            } else {
                                ui.visuals().warn_fg_color
                            };
                            let (file, line, col) = match &d.file {
                                None => {
                                    let (line, col) = shared.to_src(d.line, d.column);
                                    (main, line, col)
                                }
                                Some(f) => (f.as_path(), d.line, d.column),
                            };
                            let here = file == view.path;
                            let place = match file {
                                _ if here => format!("{}:{}", line + 1, col + 1),
                                f => format!(
                                    "{}:{}:{}",
                                    f.file_name()
                                        .map(|n| n.to_string_lossy().into_owned())
                                        .unwrap_or_default(),
                                    line + 1,
                                    col + 1
                                ),
                            };
                            let mut job = egui::text::LayoutJob::default();
                            let font = egui::TextStyle::Body.resolve(ui.style());
                            job.append(
                                if d.error { "error " } else { "warning " },
                                0.0,
                                egui::TextFormat::simple(font.clone(), color),
                            );
                            job.append(
                                &format!("{place}  "),
                                0.0,
                                egui::TextFormat::simple(
                                    font.clone(),
                                    ui.visuals().weak_text_color(),
                                ),
                            );
                            job.append(
                                &d.message,
                                0.0,
                                egui::TextFormat::simple(font, ui.visuals().text_color()),
                            );
                            let resp = ui
                                .push_id(i, |ui| {
                                    ui.add(egui::Label::new(job).sense(Sense::click()).wrap())
                                })
                                .inner;
                            for h in &d.hints {
                                ui.horizontal(|ui| {
                                    ui.add_space(16.0);
                                    ui.weak(format!("hint: {h}"));
                                });
                            }
                            if resp.clicked() && here {
                                let off = line_col_to_byte(text, line, col);
                                *new_cursor = Some(off..off);
                            } else if resp.clicked() {
                                *go = Some((file.to_path_buf(), line, col));
                            }
                            crate::anim::context_menu(
                                &resp,
                                egui::PopupCloseBehavior::CloseOnClick,
                                |ui| {
                                    if ui.button(tr("Copy message")).clicked() {
                                        let mut m = d.message.clone();
                                        for h in &d.hints {
                                            m.push_str("\nhint: ");
                                            m.push_str(h);
                                        }
                                        ui.ctx().copy_text(m);
                                        ui.close();
                                    }
                                },
                            );
                        }
                    });
            }
        });
}

#[allow(clippy::too_many_arguments)]
struct PageTops {
    tops: Vec<f32>,
    scale: f32,
    total_h: f32,
}

impl PageTops {
    fn new(avail_w: f32, zoom: Zoom, snap: &DocSnapshot) -> PageTops {
        let max_w = snap.pages.iter().map(|p| p[0]).fold(1.0f32, f32::max);
        let scale = match zoom {
            Zoom::Fit => ((avail_w - 2.0 * MARGIN) / max_w).clamp(0.05, 8.0),
            Zoom::Scale(s) => s,
        };
        let mut tops = Vec::with_capacity(snap.pages.len());
        let mut y = MARGIN;
        for p in &snap.pages {
            tops.push(y);
            y += p[1] * scale + GAP;
        }
        PageTops {
            tops,
            scale,
            total_h: (y - GAP + MARGIN).max(MARGIN * 2.0),
        }
    }

    fn place(&self, (page, y): PageSpot) -> Option<f32> {
        self.tops.get(page).map(|top| top + y * self.scale)
    }

    fn fit(&self, view: &mut TabView, scroll: &mut PaneScroll) {
        let place = |spot| self.place(spot);
        if (scroll.follow.is_none() || scroll.user_scrolled) && scroll.force.is_none() {
            let at = scroll.offset;
            view.lines.choose(at..at + scroll.viewport_h, place);
        }
        let (scale, total_h) = (self.scale.to_bits(), self.total_h.to_bits());
        let key = (view.lines.revision(), scale, total_h);
        if view.map_key == Some(key) {
            return;
        }
        let scaled = view.map_key.is_some_and(|k| k.1 != key.1);
        let keeps = scaled && scroll.part != crate::scrollsync::Part::Whole;
        view.map_key = Some(key);
        view.lines.fit(scroll, self.total_h, place);
        scroll.content_h = self.total_h;
        if !scroll.user_scrolled {
            let max = (self.total_h - scroll.viewport_h).max(0.0);
            let place = keeps.then_some((view.along * self.total_h).min(max));
            scroll.force = scroll.refollow(max).or(scroll.force).or(place);
        }
    }
}

fn draw_pages(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    engine: &Arc<Engine>,
    view: &mut TabView,
    snap: &DocSnapshot,
    tab_id: u64,
    click: &mut Option<(u32, f32, f32)>,
) -> PageTops {
    let avail_w = ui.available_width();
    let max_w = snap.pages.iter().map(|p| p[0]).fold(1.0f32, f32::max);
    let max_h = snap.pages.iter().map(|p| p[1]).fold(1.0f32, f32::max);
    let pages = PageTops::new(avail_w, view.zoom, snap);
    let (scale, total_h) = (pages.scale, pages.total_h);
    view.width = avail_w;
    view.last_scale = scale;
    let content_w = (max_w * scale + 2.0 * MARGIN).max(avail_w);

    let side = ctx.input(|i| i.max_texture_side) as f32;
    let max_area = snap
        .pages
        .iter()
        .map(|p| p[0] * p[1])
        .fold(1.0f32, f32::max);
    let long = snap
        .pages
        .iter()
        .map(|p| p[0].max(p[1]))
        .fold(1.0f32, f32::max);
    let cap = if long * long > 4.0 * max_area {
        side / max_area.sqrt()
    } else {
        side / long
    };
    let ppp = ((scale * ctx.pixels_per_point()).min(cap) * 8.0)
        .round()
        .max(2.0)
        / 8.0;
    let (ppp, wait) = view.raster.settle(ppp, Instant::now());
    if let Some(wait) = wait {
        ctx.request_repaint_after(wait);
    }

    let geo = PageGeo {
        tops: &pages.tops,
        scale,
        content_w,
        total_h,
        margin: max_h * scale,
        ppp,
    };
    if content_w > avail_w + 0.5 {
        let mut area = egui::ScrollArea::horizontal()
            .id_salt(("typ_hz", tab_id))
            .auto_shrink([false, true]);
        if let Some(x) = view.force_x.take() {
            area = area.horizontal_scroll_offset(x);
        }
        view.x = area
            .show(ui, |ui| {
                paint_pages(ui, ctx, engine, view, snap, tab_id, &geo, click);
            })
            .state
            .clamped_offset()
            .x;
    } else {
        paint_pages(ui, ctx, engine, view, snap, tab_id, &geo, click);
        view.x = 0.0;
        if !snap.pages.is_empty() {
            view.force_x = None;
        }
    }

    pages
}

struct PageGeo<'a> {
    tops: &'a [f32],
    scale: f32,
    content_w: f32,
    total_h: f32,
    margin: f32,
    ppp: f32,
}

#[allow(clippy::too_many_arguments)]
fn paint_pages(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    engine: &Engine,
    view: &mut TabView,
    snap: &DocSnapshot,
    tab_id: u64,
    g: &PageGeo,
    click: &mut Option<(u32, f32, f32)>,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(g.content_w, g.total_h), Sense::hover());
    let visible = ui.clip_rect();
    let dark = ui.visuals().dark_mode;
    ui.painter().rect_filled(
        visible.intersect(rect),
        0.0,
        Color32::from_gray(if dark { 36 } else { 205 }),
    );
    let wanted = visible.expand2(vec2(0.0, g.margin));
    let mut uploads = 0;
    let mut pending = false;
    let mut keep: Vec<u32> = Vec::new();
    for (i, size) in snap.pages.iter().enumerate() {
        let (w, h) = (size[0] * g.scale, size[1] * g.scale);
        let page_rect = Rect::from_min_size(
            pos2(rect.min.x + (g.content_w - w) * 0.5, rect.min.y + g.tops[i]),
            vec2(w, h),
        );
        if !page_rect.intersects(wanted) {
            continue;
        }
        let p = i as u32;
        keep.push(p);
        pending |= request_page(ctx, engine, view, snap, tab_id, p, g.ppp, &mut uploads);
        let painter = ui.painter();
        painter.rect_filled(
            page_rect.translate(vec2(1.5, 2.0)),
            1.0,
            Color32::from_black_alpha(if dark { 90 } else { 40 }),
        );
        painter.rect_filled(page_rect, 0.0, Color32::WHITE);
        if let Some(t) = view.tex.get(&p) {
            t.tiles.paint(painter, page_rect);
        }
        let resp = ui.interact(
            page_rect.intersect(visible),
            ui.scope_id().with(("typ_page", tab_id, p)),
            Sense::click(),
        );
        if resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                *click = Some((
                    p,
                    (pos.x - page_rect.min.x) / g.scale,
                    (pos.y - page_rect.min.y) / g.scale,
                ));
            }
        }
    }
    view.tex.retain(|p, _| keep.contains(p));
    if pending {
        ctx.request_repaint_after(Duration::from_millis(60));
    }
}

#[allow(clippy::too_many_arguments)]
fn request_page(
    ctx: &egui::Context,
    engine: &Engine,
    view: &mut TabView,
    snap: &DocSnapshot,
    tab_id: u64,
    p: u32,
    ppp: f32,
    uploads: &mut usize,
) -> bool {
    let mut pending = false;
    match engine.page(tab_id, p, ppp) {
        PageState::Ready(img) => {
            let cur = view.tex.get(&p).map(|t| (t.layout, t.ppp_bits));
            let new = (img.layout, img.pixels_per_pt.to_bits());
            if cur != Some(new) {
                if *uploads < MAX_UPLOADS_PER_FRAME {
                    *uploads += 1;
                    let (w, h) = (img.width as usize, img.height as usize);
                    let side = ctx.input(|i| i.max_texture_side);
                    let parts = grid(w, h, side)
                        .into_iter()
                        .map(|r @ [x, y, tw, th]| {
                            let ci = if (tw, th) == (w, h) {
                                egui::ColorImage::from_rgba_premultiplied([w, h], &img.rgba)
                            } else {
                                let px = (y..y + th)
                                    .flat_map(|r| {
                                        img.rgba[(r * w + x) * 4..(r * w + x + tw) * 4]
                                            .as_chunks::<4>()
                                            .0
                                    })
                                    .map(|p| {
                                        egui::Color32::from_rgba_premultiplied(
                                            p[0], p[1], p[2], p[3],
                                        )
                                    })
                                    .collect();
                                egui::ColorImage::new([tw, th], px)
                            };
                            let name = format!("typ-{tab_id}-{p}-{x}-{y}");
                            (r, ctx.load_texture(name, ci, TextureOptions::LINEAR))
                        })
                        .collect();
                    view.tex.insert(
                        p,
                        PageTex {
                            tiles: Tiled {
                                size: [w, h],
                                parts,
                            },
                            layout: img.layout,
                            ppp_bits: img.pixels_per_pt.to_bits(),
                        },
                    );
                } else {
                    pending = true;
                }
            }
            if snap.ok && img.layout < snap.layout {
                pending = true;
            }
        }
        PageState::Pending => pending = true,
    }
    pending
}

fn shows_pages(tab: &Tab) -> bool {
    match tab.view {
        ViewMode::Preview => true,
        ViewMode::Split => tab.split_shown.1,
        _ => false,
    }
}

fn light(
    shared: Option<&Shared>,
    main: &Path,
    open: &Path,
    docs: &crate::docs::DocStore,
    engine: &Engine,
) -> bool {
    match shared.and_then(|s| engine.document(s.id)) {
        Some(s) if s.pages.len() > UNSEEN_PAGES => false,
        None if main != open => false,
        _ => main != open || (docs.get(open)).is_some_and(|d| d.text.len() <= UNSEEN_MAX),
    }
}

pub fn poll(state: &mut AppState, ctx: &egui::Context) {
    let mut me = std::mem::take(&mut state.ui.typst_preview);
    let engine = state.typst.clone();
    let closed: Vec<u64> = me
        .views
        .iter()
        .filter(|(id, v)| {
            let tab = |t: &&Tab| t.id == **id || t.id | 1 << 62 == **id;
            state.tabs.tabs.iter().find(tab).is_none_or(|t| {
                t.path != v.path
                    && match state.docs.get(&t.path) {
                        Some(d) => {
                            let main = me.known_main(&t.path, d.kind, &engine);
                            main.is_none() || main.as_ref() != v.main.as_ref().ok()
                        }
                        None => t.load_error.is_some(),
                    }
            })
        })
        .map(|(id, _)| *id)
        .collect();
    for id in closed {
        me.drop_view(id);
        engine.close_document(id);
    }
    me.docs.retain(|main, s| {
        let keep = me
            .views
            .values()
            .any(|v| v.main.as_ref().is_ok_and(|m| m == main))
            || me.export.sent(s.id);
        if !keep {
            me.md.forget(s.id);
            engine.close_document(s.id);
            #[cfg(all(feature = "pdf", feature = "pdf-view"))]
            state.ui.pdf_preview.forget(main);
        }
        keep
    });
    let env = Env {
        engine: &engine,
        docs: &state.docs,
        workspace: &state.workspace,
        indexer: &state.indexer,
        config: &state.config,
        waker: &state.waker,
        disk_events: me.disk_events,
    };
    for (main, s) in &mut me.docs {
        s.stale |= s.changed(main, &env).is_some();
    }
    let unseen = (state.tabs.active_tab())
        .filter(|t| !shows_pages(t))
        .filter(|_| !state.indexer.status().scanning);
    if let Some(tab) = unseen
        && let Some(doc) = state.docs.get(&tab.path)
        && doc.kind == FileKind::Typst
    {
        me.open_view(tab.id, doc, &env);
        if let Ok(Some(wait)) = me.feed_tab(tab.id, &env, UNSEEN_DEBOUNCE, true) {
            ctx.request_repaint_after(wait);
        }
    }
    while let Ok((id, path, format)) = me.export.rx.try_recv() {
        me.export.dialog_open = false;
        if let Some(p) = path {
            state.status.info(tr("Exporting..."));
            me.export.waiting.push((id, p, format));
        }
    }
    let mut sent = std::mem::take(&mut me.export.sent);
    sent.retain(|s| match engine.take_export_result(s.doc) {
        Some(Ok(p)) => {
            state.status.info(exported(&p, &s.missing));
            false
        }
        Some(Err(e)) => {
            match e.reason {
                Some(_) => state.status.error(export_ended(&e)),
                None => state.status.info(export_ended(&e)),
            }
            false
        }
        None => true,
    });
    me.export.sent = sent;
    let mut waiting = std::mem::take(&mut me.export.waiting);
    waiting.retain(|(id, path, format)| {
        let _ = me.feed_tab(*id, &env, Duration::ZERO, false);
        if me.views.get(id).is_some_and(|v| v.main.is_err()) {
            return true;
        }
        let doc = me.doc_id(*id);
        let fed = me
            .docs
            .values()
            .find(|s| Some(s.id) == doc)
            .and_then(|s| Some((s.id, s.fed?.0)));
        let (Some((doc, fed)), true) = (fed, state.tabs.tabs.iter().any(|t| t.id == *id)) else {
            state
                .status
                .error(tr("Export cancelled: the note was closed"));
            return false;
        };
        match engine.document(doc) {
            _ if me.export.sent(doc) => true,
            Some(snap) if snap.version >= fed && snap.ok => {
                let out = path.clone();
                let write = Arc::new(move |p: &Path, bytes: &[u8]| match p == out {
                    true => textio::atomic_write(p, bytes),
                    false => textio::atomic_write_unflushed(p, bytes),
                });
                engine.export(doc, path.clone(), format.clone(), write);
                me.export.sent.push(Sent {
                    doc,
                    missing: me.md.missing(doc),
                    stopping: false,
                });
                false
            }
            Some(snap) if snap.version >= fed => {
                state.status.error(tr(
                    "Export stopped: the note has compile errors (see the preview)",
                ));
                false
            }
            _ => true,
        }
    });
    me.export.waiting = waiting;
    if me.exports_running() {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
    #[cfg(all(feature = "pdf", feature = "pdf-view"))]
    feed_embeds(&mut me, state, ctx);
    let go = me.export.form.as_mut().and_then(|f| export_form(ctx, f));
    state.ui.typst_preview = me;
    match go {
        Some(Some(format)) => {
            state.ui.typst_preview.export.form = None;
            let waker = state.waker.clone();
            start_export(state, &waker, format);
        }
        Some(None) => state.ui.typst_preview.export.form = None,
        None => {}
    }
}

fn exported(path: &Path, missing: &[String]) -> String {
    let path = path.display().to_string();
    let Some(first) = missing.first() else {
        return fill(tr("Exported: {path}"), &[("path", &path)]);
    };
    let name = first.rsplit(['/', '\\']).next().unwrap_or(first);
    let count = missing.iter().collect::<rustc_hash::FxHashSet<_>>().len();
    let text = trn(
        "Exported, {n} picture not found ({name}): {path}",
        "Exported, {n} pictures not found (first: {name}): {path}",
        count,
    );
    fill(&text, &[("name", name), ("path", &path)])
}

fn export_ended(e: &ExportError) -> String {
    let (n, m) = (e.written.to_string(), e.files.to_string());
    let error = e.reason.as_deref().unwrap_or_default();
    let text = match (e.written, &e.reason) {
        (0, Some(_)) => tr("Export failed: {error}"),
        (0, None) => tr("Export cancelled"),
        (_, Some(_)) => tr("Export failed after {n} of {m} files: {error}"),
        (_, None) => tr("Export cancelled after {n} of {m} files"),
    };
    fill(text, &[("n", &n), ("m", &m), ("error", error)])
}

pub fn cancel_exports(state: &mut AppState) {
    let export = &mut state.ui.typst_preview.export;
    export.waiting.clear();
    if export.sent.is_empty() {
        state.status.info(tr("Export cancelled"));
        return;
    }
    export.sent.iter_mut().for_each(|s| s.stopping = true);
    state.status.info(tr("Stopping the export..."));
    state.typst.cancel_exports();
}

fn export_form(ctx: &egui::Context, f: &mut Form) -> Option<Option<ExportFormat>> {
    let mut out = None;
    let id = egui::Id::NULL.with("iron_sheets_export");
    let resp = egui::Modal::new(id).show(ctx, |ui| {
        ui.heading(tr("Export"));
        ui.separator();
        let fmts: &[(Fmt, &str)] = &[
            #[cfg(feature = "pdf")]
            (Fmt::Pdf, "PDF"),
            (Fmt::Png, tr("PNG images")),
            (Fmt::Svg, "SVG"),
            (Fmt::Html, "HTML"),
            (Fmt::Markdown, "Markdown"),
            (Fmt::Text, tr("Plain text")),
        ];
        ui.horizontal_wrapped(|ui| {
            for (fmt, label) in fmts {
                ui.radio_value(&mut f.fmt, *fmt, *label);
            }
        });
        ui.add_space(6.0);
        egui::Grid::new("export_opts")
            .num_columns(2)
            .show(ui, |ui| {
                if f.fmt == Fmt::Pdf {
                    let label = ui.label(tr("Standard"));
                    let name = |s: Option<PdfStandardChoice>| match s {
                        None => tr("None"),
                        Some(PdfStandardChoice::A1b) => "PDF/A-1b",
                        Some(PdfStandardChoice::A2b) => "PDF/A-2b",
                        Some(PdfStandardChoice::A2u) => "PDF/A-2u",
                        Some(PdfStandardChoice::A3b) => "PDF/A-3b",
                        Some(PdfStandardChoice::A3u) => "PDF/A-3u",
                        Some(PdfStandardChoice::A4) => "PDF/A-4",
                        Some(PdfStandardChoice::Ua1) => "PDF/UA-1",
                    };
                    egui::ComboBox::from_id_salt("export_std")
                        .selected_text(name(f.standard))
                        .show_ui(ui, |ui| {
                            for s in [
                                None,
                                Some(PdfStandardChoice::A1b),
                                Some(PdfStandardChoice::A2b),
                                Some(PdfStandardChoice::A2u),
                                Some(PdfStandardChoice::A3b),
                                Some(PdfStandardChoice::A3u),
                                Some(PdfStandardChoice::A4),
                                Some(PdfStandardChoice::Ua1),
                            ] {
                                ui.selectable_value(&mut f.standard, s, name(s));
                            }
                        })
                        .response
                        .labelled_by(label.id);
                    ui.end_row();
                }
                if f.fmt == Fmt::Png {
                    let label = ui.label(tr("Resolution (ppi)"));
                    ui.add(
                        egui::DragValue::new(&mut f.ppi)
                            .range(18.0..=1200.0)
                            .speed(4.0),
                    )
                    .labelled_by(label.id);
                    ui.end_row();
                }
                if f.fmt == Fmt::Svg {
                    ui.label(tr("Pages"));
                    ui.checkbox(&mut f.merged, tr("One file with all pages"));
                    ui.end_row();
                }
                if matches!(f.fmt, Fmt::Pdf | Fmt::Png | Fmt::Svg) {
                    let label = ui.label(tr("Page range"));
                    ui.add(
                        egui::TextEdit::singleline(&mut f.pages)
                            .hint_text(tr("all, or e.g. 2-5"))
                            .desired_width(120.0),
                    )
                    .labelled_by(label.id);
                    ui.end_row();
                }
            });
        ui.add_space(4.0);
        ui.weak(match f.fmt {
            Fmt::Pdf => tr("The compiled document as PDF"),
            Fmt::Png => tr("One image per page (name-1.png, name-2.png, ...)"),
            Fmt::Svg => tr("Vector pages, one file per page unless merged"),
            Fmt::Html => tr("Typst's HTML export (compiled again for HTML)"),
            Fmt::Markdown => tr("Markdown from the HTML export; equations as SVG files next to it"),
            Fmt::Text => tr("The document's text in reading order"),
        });
        if let Some(e) = &f.error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        ui.separator();
        ui.horizontal(|ui| {
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button(tr("Export...")).clicked() || enter {
                match f.format() {
                    Ok(fmt) => out = Some(Some(fmt)),
                    Err(e) => f.error = Some(e),
                }
            }
            if ui.button(tr("Cancel")).clicked() {
                out = Some(None);
            }
        });
    });
    if resp.should_close() && out.is_none() {
        out = Some(None);
    }
    out
}

#[cfg(feature = "pdf")]
pub fn export_pdf(state: &mut AppState, waker: &std::sync::Arc<dyn crate::platform::Waker>) {
    start_export(
        state,
        waker,
        ExportFormat::Pdf {
            standard: None,
            pages: None,
        },
    );
}

pub fn export_dialog(state: &mut AppState) {
    if exportable(state).is_some() {
        state
            .ui
            .typst_preview
            .export
            .form
            .get_or_insert_with(Form::default)
            .error = None;
    }
}

fn exportable(state: &mut AppState) -> Option<(u64, PathBuf)> {
    let i = state.tabs.active?;
    let (tab_id, path) = (state.tabs.tabs[i].id, state.tabs.tabs[i].path.clone());
    let kind = iron_sheets_core::FileKind::from_path(&path);
    if !matches!(
        kind,
        iron_sheets_core::FileKind::Typst | iron_sheets_core::FileKind::Markdown
    ) {
        state
            .status
            .error(tr("Export works on Typst and Markdown notes"));
        return None;
    }
    Some((tab_id, path))
}

fn start_export(
    state: &mut AppState,
    waker: &std::sync::Arc<dyn crate::platform::Waker>,
    format: ExportFormat,
) {
    let Some((tab_id, path)) = exportable(state) else {
        return;
    };
    let Some(doc) = state.docs.get(&path) else {
        return;
    };
    let mut me = std::mem::take(&mut state.ui.typst_preview);
    let busy = me.exporting(tab_id);
    if me.export.dialog_open || busy {
        if busy {
            state
                .status
                .info(tr("An export of this note is still running"));
        }
        state.ui.typst_preview = me;
        return;
    }
    let env = Env {
        engine: &state.typst,
        docs: &state.docs,
        workspace: &state.workspace,
        indexer: &state.indexer,
        config: &state.config,
        waker,
        disk_events: me.disk_events,
    };
    me.open_view(tab_id, doc, &env);
    if me.feed_tab(tab_id, &env, Duration::ZERO, false).is_err() {
        state.status.error(tr(
            "The preview could not convert this note: edit it to try again",
        ));
        state.ui.typst_preview = me;
        return;
    }
    let named = me
        .views
        .get(&tab_id)
        .and_then(|v| v.main.clone().ok())
        .unwrap_or_else(|| path.clone());
    me.export.dialog_open = true;
    let (tx, ctx2) = (me.export.tx.clone(), waker.clone());
    let stem = named
        .file_stem()
        .map_or_else(|| "document".into(), |s| s.to_string_lossy().into_owned());
    let dir = named.parent().map(Path::to_path_buf);
    let ext = format.extension();
    let fallback = free_path(&named, ext);
    let name = fallback.as_deref().and_then(Path::file_name).map_or_else(
        || format!("{stem}.{ext}"),
        |n| n.to_string_lossy().into_owned(),
    );
    let dialog = crate::dialogs::file_dialog();
    let spawned = std::thread::Builder::new()
        .name("iron-sheets-pdf-pick".into())
        .spawn(move || {
            let started = Instant::now();
            let mut d = dialog
                .set_title(tr("Export"))
                .set_file_name(name)
                .add_filter(ext.to_uppercase(), &[ext]);
            if let Some(dir) = dir {
                d = d.set_directory(dir);
            }
            let picked = match d.save_file() {
                Some(p) => Some(p),
                None if started.elapsed().as_millis() < 150 => fallback,
                None => None,
            };
            let _ = tx.send((tab_id, picked, format));
            ctx2.wake();
        });
    if spawned.is_err() {
        me.export.dialog_open = false;
        state.status.error(tr("Cannot open the save dialog"));
    }
    state.ui.typst_preview = me;
}

fn free_path(note: &Path, ext: &str) -> Option<PathBuf> {
    let stem = note.file_stem()?.to_string_lossy().into_owned();
    (0..100)
        .map(|i| match i {
            0 => note.with_extension(ext),
            1 => note.with_file_name(format!("{stem}-export.{ext}")),
            n => note.with_file_name(format!("{stem}-export-{n}.{ext}")),
        })
        .find(|p| !p.exists())
}

#[cfg(test)]
mod tests {
    use super::{RESIZE_REST, Raster, free_path, line_col_to_byte, outside, parse_pages};
    use std::time::{Duration, Instant};

    #[test]
    fn pages_are_drawn_again_once_the_width_rests() {
        let t0 = Instant::now();
        let mut r = Raster::default();
        assert_eq!(r.settle(1.0, t0), (1.0, None));
        let t1 = t0 + Duration::from_secs(5);
        let mut drawn = Vec::new();
        for k in 0..60u32 {
            let now = t1 + Duration::from_millis(16) * k;
            drawn.push(r.settle(1.0 + k as f32 * 0.125, now).0);
        }
        drawn.dedup();
        assert_eq!(drawn, [1.0, 1.125]);
        let last = t1 + Duration::from_millis(16) * 59;
        assert!(
            r.settle(8.375, last + Duration::from_millis(50))
                .1
                .is_some()
        );
        assert_eq!(r.settle(8.375, last + RESIZE_REST), (8.375, None));
        let later = last + Duration::from_secs(3);
        assert_eq!(r.settle(2.0, later), (2.0, None));
    }

    #[test]
    fn an_error_in_a_package_opens_no_tab() {
        let root = std::env::temp_dir().join("is-outside");
        let ws = iron_sheets_core::workspace::Workspace {
            roots: vec![root.clone()],
            ..Default::default()
        };
        let package = std::path::Path::new("@preview/foo:1.0.0/lib.typ");
        assert!(outside(&ws, package).is_some_and(|t| t.contains("@preview/foo")));
        assert_eq!(outside(&ws, &root.join("a.typ")), None);
    }

    #[test]
    fn the_fallback_export_path_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("is-free-path-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let note = dir.join("Note.md");
        std::fs::write(&note, "x").expect("note");
        assert_eq!(free_path(&note, "md"), Some(dir.join("Note-export.md")));
        assert_eq!(free_path(&note, "pdf"), Some(dir.join("Note.pdf")));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn page_ranges() {
        assert_eq!(parse_pages(" "), Ok(None));
        assert_eq!(parse_pages("3"), Ok(Some((3, 3))));
        assert_eq!(parse_pages("2 - 5"), Ok(Some((2, 5))));
        assert!(parse_pages("0").is_err());
        assert!(parse_pages("5-2").is_err());
        assert!(parse_pages("a").is_err());
    }

    #[test]
    fn line_col() {
        let t = "ab\nc\u{e9}d\n\nlast";
        assert_eq!(line_col_to_byte(t, 0, 0), 0);
        assert_eq!(line_col_to_byte(t, 0, 2), 2);
        assert_eq!(line_col_to_byte(t, 0, 99), 2);
        assert_eq!(line_col_to_byte(t, 1, 2), 3 + 1 + 2);
        assert_eq!(line_col_to_byte(t, 2, 0), 8);
        assert_eq!(line_col_to_byte(t, 3, 2), 11);
        assert_eq!(line_col_to_byte(t, 9, 0), t.len());
    }
}
