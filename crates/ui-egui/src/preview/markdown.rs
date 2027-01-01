#[cfg(feature = "codehl")]
#[path = "md/codehl.rs"]
pub mod codehl;
#[cfg(not(feature = "codehl"))]
pub mod codehl {
    use iron_sheets_app_core::platform::Waker;
    use iron_sheets_app_core::services::{CodeHighlighter, CodeHl};
    use std::sync::Arc;

    pub struct SyntectHighlighter;
    impl SyntectHighlighter {
        pub fn shared(_: &Arc<dyn Waker>) -> Arc<SyntectHighlighter> {
            Arc::new(SyntectHighlighter)
        }
        pub fn epoch(&self) -> u64 {
            0
        }
        pub fn is_loading(&self) -> bool {
            false
        }
        pub fn in_flight(&self) -> usize {
            0
        }
    }
    impl CodeHighlighter for SyntectHighlighter {
        fn get(&self, _: &str, _: &str) -> CodeHl {
            CodeHl::Plain
        }
    }
}
#[path = "md/caret.rs"]
mod caret;
#[cfg(feature = "d2")]
#[path = "md/d2_arrange.rs"]
mod d2_arrange;
#[cfg(feature = "d2")]
#[path = "md/d2_ends.rs"]
mod d2_ends;
#[cfg(feature = "d2")]
#[path = "md/d2_export.rs"]
mod d2_export;
#[cfg(feature = "d2")]
#[path = "md/d2_features.rs"]
mod d2_features;
#[cfg(feature = "d2")]
#[path = "md/d2_files.rs"]
mod d2_files;
#[cfg(feature = "d2")]
#[path = "md/d2_film.rs"]
mod d2_film;
#[cfg(feature = "d2")]
#[path = "md/d2_fonts.rs"]
mod d2_fonts;
#[cfg(feature = "d2")]
#[path = "md/d2_images.rs"]
mod d2_images;
#[cfg(feature = "d2")]
#[path = "md/d2_ink.rs"]
mod d2_ink;
#[cfg(feature = "d2")]
#[path = "md/d2_layers.rs"]
mod d2_layers;
#[cfg(feature = "d2")]
#[path = "md/d2_limits.rs"]
mod d2_limits;
#[cfg(feature = "d2")]
#[path = "md/d2_motion.rs"]
mod d2_motion;
#[cfg(feature = "d2")]
#[path = "md/d2_moving.rs"]
mod d2_moving;
#[cfg(feature = "d2")]
#[path = "md/d2_newer.rs"]
mod d2_newer;
#[cfg(feature = "d2")]
#[path = "md/d2_own.rs"]
mod d2_own;
#[cfg(feature = "d2")]
#[path = "md/d2_picture.rs"]
mod d2_picture;
#[cfg(feature = "d2")]
#[path = "md/d2_play.rs"]
mod d2_play;
#[cfg(feature = "d2")]
#[path = "md/d2_render.rs"]
mod d2_render;
#[cfg(feature = "d2")]
#[path = "md/d2_round.rs"]
mod d2_round;
#[cfg(feature = "d2")]
#[path = "md/d2_route.rs"]
mod d2_route;
#[cfg(feature = "d2")]
#[path = "md/d2_scene.rs"]
mod d2_scene;
#[cfg(feature = "d2")]
#[path = "md/d2_sequence.rs"]
mod d2_sequence;
#[cfg(feature = "d2")]
#[path = "md/d2_sheet.rs"]
mod d2_sheet;
#[cfg(feature = "d2")]
#[path = "md/d2_sizes.rs"]
mod d2_sizes;
#[cfg(feature = "d2")]
#[path = "md/d2_slide.rs"]
mod d2_slide;
#[cfg(feature = "d2")]
#[path = "md/d2_smil.rs"]
mod d2_smil;
#[cfg(feature = "d2")]
#[path = "md/d2_spots.rs"]
mod d2_spots;
#[cfg(feature = "d2")]
#[path = "md/d2_steady.rs"]
mod d2_steady;
#[cfg(feature = "d2")]
#[path = "md/d2_tags.rs"]
mod d2_tags;
#[cfg(feature = "d2")]
#[path = "md/d2_tie.rs"]
mod d2_tie;
#[cfg(feature = "d2")]
#[path = "md/d2_tree.rs"]
mod d2_tree;
#[cfg(feature = "d2")]
#[path = "md/d2_values.rs"]
mod d2_values;
#[cfg(feature = "d2")]
#[path = "md/d2_ways.rs"]
mod d2_ways;
#[path = "md/diagram.rs"]
mod diagram;
#[cfg(feature = "d2")]
pub(crate) use d2_export::{
    Exported as D2Exported, Format as D2Format, Request as D2Request, export as export_d2,
};
#[path = "md/d2_file.rs"]
pub(crate) mod d2_file;
#[cfg(feature = "d2")]
pub(crate) use d2_file::note_files;
#[cfg(feature = "d2")]
pub(crate) use d2_render::Files as D2Files;
#[path = "md/embed.rs"]
pub(crate) mod embed;
#[path = "md/html_file.rs"]
mod html_file;
#[path = "md/images.rs"]
pub(crate) mod images;
#[path = "md/layout.rs"]
pub(crate) mod layout;
#[path = "md/mermaid.rs"]
pub(crate) mod mermaid;
#[cfg(feature = "mermaid")]
#[path = "md/mermaid_cache.rs"]
pub(crate) mod mermaid_cache;
#[cfg(feature = "mermaid")]
#[path = "md/mermaid_render.rs"]
mod mermaid_render;
#[cfg(feature = "mermaid")]
#[path = "md/mermaid_svg.rs"]
mod mermaid_svg;
#[path = "md/play.rs"]
pub(crate) mod play;
#[cfg(feature = "plugins")]
#[path = "md/plugin_decos.rs"]
mod plugin_decos;
#[path = "md/remote.rs"]
#[cfg_attr(not(feature = "remote-images"), allow(dead_code))]
pub(crate) mod remote;
#[path = "md/rich.rs"]
pub mod rich;
#[path = "md/select.rs"]
mod select;
pub(crate) use select::{find_text, match_block};
#[cfg(any(feature = "mermaid", feature = "excalidraw", feature = "svg"))]
#[path = "md/svgfonts.rs"]
pub(crate) mod svgfonts;

use super::popup;
use crate::command::Command;
use crate::icons::Icon;
use crate::scrollsync::{PaneScroll, ScrollMap};
use crate::scrollsync_egui::scroll_pane;
use crate::state::AppState;
use crate::theme::PreviewStyle;
use egui::emath::GuiRounding as _;
use egui::epaint::text::Galley;
use egui::{
    Align2, Color32, Context, CursorIcon, FontId, Id, Pos2, Rect, Sense, Stroke, TextureId,
    UiBuilder, pos2, vec2,
};
use embed::EmbedCache;
use images::ImageCache;
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_app_core::prefetch::parse_rules;
use iron_sheets_core::config::{MermaidRender, TreeHoverLink};
use iron_sheets_md::model::*;
pub(super) use layout::percent_decode;
use layout::*;
use rustc_hash::FxHashMap;
use select::{Pos as SelPos, Sel};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) const MAX_W: f32 = 900.0;
const MARGIN: f32 = 20.0;
const TOP_PAD: f32 = 14.0;
const BOTTOM_PAD: f32 = 60.0;
const BIG_TEXT: usize = 200 * 1024;
const SYNC_PARSE_MAX: usize = 24 * 1024;
const HEAD_VERSION: u64 = u64::MAX;
const DEBOUNCE: Duration = Duration::from_millis(150);
const NEAR: usize = 64;
const STILL: f32 = 0.01;
const IDLE_BUDGET: Duration = Duration::from_millis(2);
const TYPING_HOLD: Duration = Duration::from_millis(150);
const MAX_DOCS: usize = 8;
const RESIZE_REST: Duration = Duration::from_millis(200);
const STALE_CUE_AFTER: Duration = Duration::from_millis(150);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
struct Geom {
    width: u32,
    theme: u64,
    epoch: u32,
    dir: u64,
    vlinks: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    hash: u64,
    g: Geom,
}

struct ParseJob {
    version: u64,
    text: String,
    submitted: Instant,
    ctx: Context,
}

struct ParseDone {
    path: PathBuf,
    version: u64,
    rules: (bool, bool),
    doc: Arc<Document>,
    took: Duration,
    latency: Duration,
}

#[derive(Default)]
struct Inbox {
    jobs: FxHashMap<PathBuf, ParseJob>,
    garbage: Vec<Arc<Document>>,
}

struct WorkerShared {
    queue: parking_lot::Mutex<Inbox>,
    wake: parking_lot::Condvar,
    spare: parking_lot::Mutex<Vec<String>>,
    closed: std::sync::atomic::AtomicBool,
    active: std::sync::atomic::AtomicBool,
    paused: std::sync::atomic::AtomicBool,
}

struct ParseWorker {
    shared: Arc<WorkerShared>,
    done: crossbeam_channel::Receiver<ParseDone>,
}

impl ParseWorker {
    fn start() -> Option<ParseWorker> {
        let shared = Arc::new(WorkerShared {
            queue: Default::default(),
            wake: parking_lot::Condvar::new(),
            spare: Default::default(),
            closed: Default::default(),
            active: Default::default(),
            paused: Default::default(),
        });
        let (tx, done) = crossbeam_channel::unbounded();
        let sh = shared.clone();
        std::thread::Builder::new()
            .name("iron-sheets-md-parse".into())
            .spawn(move || {
                let mut parsers: FxHashMap<PathBuf, iron_sheets_md::IncrementalParser> =
                    FxHashMap::default();
                loop {
                    let (path, job, garbage) = {
                        let mut q = sh.queue.lock();
                        loop {
                            if sh.closed.load(std::sync::atomic::Ordering::Acquire) {
                                return;
                            }
                            let garbage = std::mem::take(&mut q.garbage);
                            if !garbage.is_empty() {
                                break (PathBuf::new(), None, garbage);
                            }
                            if !sh.paused.load(std::sync::atomic::Ordering::Acquire) {
                                if let Some(k) = q.jobs.keys().next().cloned() {
                                    let job = q.jobs.remove(&k);
                                    sh.active.store(true, std::sync::atomic::Ordering::Release);
                                    break (k, job, garbage);
                                }
                            }
                            sh.wake.wait(&mut q);
                        }
                    };
                    drop(garbage);
                    let Some(job) = job else { continue };
                    let t = Instant::now();
                    let rules = parse_rules();
                    if parsers.len() >= 4
                        && !parsers.contains_key(&path)
                        && let Some(old) = parsers.keys().next().cloned()
                    {
                        parsers.remove(&old);
                    }
                    let doc = parsers.entry(path.clone()).or_default().parse(&job.text);
                    sh.active.store(false, std::sync::atomic::Ordering::Release);
                    let took = t.elapsed();
                    let latency = job.submitted.elapsed();
                    {
                        let mut spare = sh.spare.lock();
                        if spare.len() < 2 {
                            spare.push(job.text);
                        }
                    }
                    if tx
                        .send(ParseDone {
                            path,
                            version: job.version,
                            rules,
                            doc,
                            took,
                            latency,
                        })
                        .is_err()
                    {
                        return;
                    }
                    crate::platform_egui::wake_root(&job.ctx);
                }
            })
            .ok()?;
        Some(ParseWorker { shared, done })
    }

    fn in_flight(&self) -> usize {
        self.shared.queue.lock().jobs.len()
            + usize::from(
                self.shared
                    .active
                    .load(std::sync::atomic::Ordering::Acquire),
            )
    }

    fn set_paused(&self, paused: bool) {
        let _q = self.shared.queue.lock();
        self.shared
            .paused
            .store(paused, std::sync::atomic::Ordering::Release);
        if !paused {
            self.shared.wake.notify_all();
        }
    }

    fn submit(&self, path: &Path, version: u64, text: &str, ctx: &Context) {
        let mut buf = self.shared.spare.lock().pop().unwrap_or_default();
        buf.clear();
        buf.push_str(text);
        let job = ParseJob {
            version,
            text: buf,
            submitted: Instant::now(),
            ctx: ctx.clone(),
        };
        self.shared
            .queue
            .lock()
            .jobs
            .insert(path.to_path_buf(), job);
        self.shared.wake.notify_one();
    }

    fn discard(&self, doc: Arc<Document>) {
        if Arc::strong_count(&doc) == 1 {
            self.shared.queue.lock().garbage.push(doc);
            self.shared.wake.notify_one();
        }
    }
}

impl Drop for ParseWorker {
    fn drop(&mut self) {
        self.shared
            .closed
            .store(true, std::sync::atomic::Ordering::Release);
        self.shared.wake.notify_all();
    }
}

#[derive(Default, Clone)]
struct DocView {
    doc: Option<Arc<Document>>,
    parsed_version: u64,
    submitted: Option<(u64, Instant)>,
    dirty_since: Option<Instant>,
    geom: Geom,
    widened: Option<Instant>,
    rough: bool,
    heights: Vec<f32>,
    exact: Vec<bool>,
    folds: Vec<Option<usize>>,
    hidden: Vec<bool>,
    fold_key: (u64, u64, u64),
    tops: Vec<f32>,
    total: f32,
    rest: f32,
    end_pad: f32,
    top_pad: f32,
    ppp: f32,
    map_dirty: bool,
    tops_dirty: bool,
    urgent: bool,
    last_off: f32,
    last_vh: f32,
    hashes: Vec<u64>,
    used: u64,
    hold: bool,
    web_tabs: bool,
    tabs: FxHashMap<u64, TabView>,
    shown: u64,
    laid_version: u64,
    toggles: u64,
}

impl DocView {
    fn turn_to(&mut self, tab_id: u64) {
        if self.shown == tab_id {
            return;
        }
        let mut tabs = std::mem::take(&mut self.tabs);
        let doc = self.doc.take();
        let parked = tabs.get_mut(&tab_id).and_then(|t| t.parked.take());
        let mut next = parked.unwrap_or_else(|| {
            Box::new(DocView {
                map_dirty: true,
                ..self.clone()
            })
        });
        next.parsed_version = self.parsed_version;
        next.submitted = self.submitted;
        next.dirty_since = self.dirty_since;
        next.used = self.used;
        next.hold = self.hold;
        next.shown = tab_id;
        std::mem::swap(self, &mut next);
        if let Some(t) = tabs.get_mut(&next.shown) {
            t.parked = Some(next);
        }
        self.doc = doc;
        self.tabs = tabs;
    }
}

#[derive(Default, Clone)]
struct TabView {
    parked: Option<Box<DocView>>,
    used: u64,
    sel: Option<Sel>,
    sel_version: u64,
    ctx_line: Option<u32>,
    sel_active: bool,
    autoscroll: bool,
    stuck: Option<(usize, Rect)>,
    hoff: FxHashMap<usize, f32>,
    embed_hoff: select::EmbedOffs,
    pending_x: Option<FxHashMap<usize, f32>>,
}

struct Cached {
    layout: Arc<BlockLayout>,
    used: u64,
    bytes: usize,
}

const LCACHE_TEXT_BYTES: usize = 256 * 1024;

#[derive(Default)]
struct Core {
    lcache: FxHashMap<Key, Cached>,
    hcache: FxHashMap<Key, f32>,
    images: ImageCache,
    mermaid: mermaid::Kinds,
    hl: Option<Arc<codehl::SyntectHighlighter>>,
    textures: MathTextures,
    nbsp_ratio: f32,
    embeds: EmbedCache,
    cells: layout::CellCache,
    copied: Option<(Id, Instant)>,
}

#[cfg(feature = "collab")]
type CommentBand = (std::ops::RangeInclusive<usize>, Color32, (u64, u64), String);

#[cfg(feature = "collab")]
type Spot = (usize, std::ops::Range<usize>, usize);

#[cfg(feature = "collab")]
#[derive(Default)]
struct PeerMarks {
    sels: Vec<(Spot, Spot, Color32)>,
    tags: Vec<(u64, String, Color32, usize)>,
    follow: Option<Spot>,
    shown: Option<(u64, usize)>,
    marks: bool,
}

#[derive(Default)]
pub struct MarkdownPreview {
    d2_file: Option<(PathBuf, u64, String)>,
    docs: FxHashMap<PathBuf, DocView>,
    carets: Vec<(usize, std::ops::Range<usize>, usize, Option<Color32>)>,
    hit: Option<(usize, std::ops::Range<usize>, std::ops::Range<usize>, f32)>,
    find_hit: Option<(usize, std::ops::Range<usize>, std::ops::Range<usize>, f32)>,
    #[cfg(feature = "collab")]
    comment_bands: Vec<CommentBand>,
    #[cfg(feature = "collab")]
    peers: PeerMarks,
    inline_html: Option<(bool, bool)>,
    worker: Option<ParseWorker>,
    core: Core,
    frame: u64,
    epoch: u32,
    last_ppp: f32,
    pub laid_this_frame: usize,
    pub laid_total: usize,
    pub parse_count: usize,
    pub frames_shown: u64,
    pub unlaid: usize,
    pub textures_painted: usize,
    pub hits: Vec<(Rect, String)>,
    pub block_rects: Vec<(usize, Rect)>,
    pass: u64,
    pass_frames: [u64; 2],
    pub image_full: Option<ImageWin>,
    pub image_win: Option<crate::viewer::Shared<ImageWin>>,
    pub diagram_full: Option<diagram::DiagramView>,
    pub diagram_win: Option<crate::viewer::Shared<diagram::DiagramView>>,
    pub(crate) find: Option<crate::editor::features::PreviewFind>,
    find_cache: FindCache,
    find_follow: Option<(usize, u8)>,
    html: FxHashMap<PathBuf, html_file::Conv>,
    pub rich: rich::RichCopy,
    #[cfg(feature = "plugins")]
    pub plugin_snap: Option<crate::editor::PluginEditorSnap>,
    #[cfg(feature = "plugins")]
    plugin_decos: plugin_decos::DecoCache,
}

pub struct ImageWin {
    pub path: PathBuf,
    pub note: PathBuf,
    pub view: crate::viewer::View,
    pub tex: Option<egui::TextureHandle>,
    size: egui::Vec2,
}

impl ImageWin {
    fn draw(ui: &mut egui::Ui, w: &mut ImageWin, _: &mut Vec<Command>) -> bool {
        let tex = w.tex.as_ref().map(egui::TextureHandle::id);
        crate::viewer::body(ui, &mut w.view, w.size, 1.0, &|_| true, |ui, r, _| {
            paint_tex(ui, tex, r);
        });
        false
    }
}

fn image_size(images: &mut ImageCache, p: &Path, ppp: f32) -> egui::Vec2 {
    match (images.full_size(p), images.texture(p)) {
        (Some([w, h]), Some(_)) => vec2(w, h) / ppp,
        _ => vec2(120.0, 40.0),
    }
}

fn paint_image(ui: &egui::Ui, images: &mut ImageCache, p: &Path, r: Rect) {
    paint_tex(ui, feed_image(images, p).map(|t| t.id()), r);
}

fn feed_image(images: &mut ImageCache, p: &Path) -> Option<egui::TextureHandle> {
    images.hint(p, f32::INFINITY);
    let t = images.texture(p);
    if t.is_none() {
        images.info(p);
    }
    t
}

fn paint_tex(ui: &egui::Ui, tex: Option<egui::TextureId>, r: Rect) {
    match tex {
        Some(t) => {
            ui.painter().image(
                t,
                r,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        None => {
            ui.painter().text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                tr("Loading..."),
                egui::FontId::proportional(16.0),
                Color32::from_gray(160),
            );
        }
    }
}

fn path_hash(p: &Path) -> u64 {
    std::hash::BuildHasher::hash_one(&rustc_hash::FxBuildHasher, p)
}

fn dir_hash(p: &Path) -> u64 {
    std::hash::BuildHasher::hash_one(&rustc_hash::FxBuildHasher, p.parent())
}

fn key(e: &EmbedCache, dv: &DocView, doc: &Document, i: usize) -> Key {
    block_key(e, dv.hold, dv.geom, &dv.folds, doc, i)
}

fn block_key(
    e: &EmbedCache,
    hold: bool,
    g: Geom,
    folds: &[Option<usize>],
    doc: &Document,
    i: usize,
) -> Key {
    let mut k = block_key_unfolded(e, hold, g, doc, i);
    if let Some(Some(f)) = folds.get(i) {
        k.hash ^= (*f as u64 + 1).wrapping_mul(0xA24B_AED4_963E_E407);
    }
    k
}

fn block_key_unfolded(e: &EmbedCache, hold: bool, g: Geom, doc: &Document, i: usize) -> Key {
    let b = &doc.blocks[i];
    if !matches!(&b.kind, BlockKind::Code { lang, .. } if mermaid::is_diagram_lang(lang)) {
        return Key { hash: e.hash(b), g };
    }
    let ord = u64::from(layout::mermaid_ordinal(doc, i)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    Key {
        hash: (e.hash(b) ^ ord) ^ u64::from(hold) << 60,
        g,
    }
}

fn recompute_tops(dv: &mut DocView, doc: &Document, size: f32) {
    let mut y = TOP_PAD + dv.top_pad;
    dv.tops.clear();
    for i in 0..doc.blocks.len() {
        if !fold_hidden(&doc.blocks[i], dv.folds.get(i).copied().flatten()) && !is_hidden(dv, i) {
            y += gap_at(doc, i, size, dv.ppp);
        }
        y = on_pixel(y, dv.ppp);
        dv.tops.push(y);
        y += dv.heights[i];
    }
    if dv.parsed_version == HEAD_VERSION {
        y += y * dv.rest;
    }
    dv.total = on_pixel(y, dv.ppp) + BOTTOM_PAD + dv.end_pad;
    dv.map_dirty = true;
    dv.tops_dirty = false;
    dv.urgent = false;
}

fn is_hidden(dv: &DocView, i: usize) -> bool {
    dv.hidden.get(i).is_some_and(|h| *h)
}

fn hidden_blocks(
    doc: &Document,
    li: &iron_sheets_app_core::editor::buffer::LineIndex,
    ranges: &[Range<usize>],
    len: usize,
) -> Vec<bool> {
    if ranges.is_empty() {
        return Vec::new();
    }
    let lines: Vec<Range<u32>> = ranges
        .iter()
        .map(|r| {
            li.line_of(r.start) as u32..if r.end > len {
                u32::MAX
            } else {
                li.line_of(r.end) as u32
            }
        })
        .collect();
    doc.blocks
        .iter()
        .map(|b| {
            let k = lines.partition_point(|l| l.end <= b.lines.start);
            lines.get(k).is_some_and(|l| l.start <= b.lines.start)
        })
        .collect()
}

fn find_range(dv: &DocView, y0: f32, y1: f32) -> Range<usize> {
    let a = dv.tops.partition_point(|t| *t < y0).saturating_sub(1);
    let b = dv.tops.partition_point(|t| *t <= y1);
    a..b.max(a)
}

fn idle_budget(since_edit: Option<Duration>) -> Duration {
    match since_edit {
        Some(d) if d < TYPING_HOLD => Duration::ZERO,
        _ => IDLE_BUDGET,
    }
}

fn common_ends(a: &[u64], b: &[u64]) -> (usize, usize) {
    let p = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let s = a[p..]
        .iter()
        .rev()
        .zip(b[p..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    (p, s)
}

fn rebuild_heights(
    c: &mut Core,
    dv: &mut DocView,
    doc: &Document,
    st: &PreviewStyle,
    width: f32,
    keep_old: bool,
    reuse: bool,
) {
    let size = st.body_size;
    let old = std::mem::take(&mut dv.heights);
    let old_exact = std::mem::take(&mut dv.exact);
    let old_hashes = std::mem::take(&mut dv.hashes);
    dv.hashes = doc
        .blocks
        .iter()
        .enumerate()
        .map(|(i, b)| b.hash ^ u64::from(is_hidden(dv, i)).wrapping_mul(0x5851_F42D_4C95_7F2D))
        .collect();
    let folds = folds(&doc.blocks, &c.embeds.open);
    let reuse = reuse && folds == dv.folds && dv.toggles == c.embeds.toggles;
    dv.toggles = c.embeds.toggles;
    dv.folds = folds;
    let (p, suf) = if reuse && old.len() == old_hashes.len() && old.len() == old_exact.len() {
        common_ends(&old_hashes, &dv.hashes)
    } else {
        (0, 0)
    };
    let n = doc.blocks.len();
    dv.heights = Vec::with_capacity(n);
    dv.exact = Vec::with_capacity(n);
    if c.hcache.len() > 200_000 {
        c.hcache.clear();
    }
    dv.heights.extend_from_slice(&old[..p]);
    dv.exact.extend_from_slice(&old_exact[..p]);
    for i in p..n - suf {
        if is_hidden(dv, i) {
            dv.heights.push(0.0);
            dv.exact.push(true);
            continue;
        }
        match c.hcache.get(&key(&c.embeds, dv, doc, i)) {
            Some(h) => {
                dv.heights.push(*h);
                dv.exact.push(true);
            }
            None => {
                let h = if fold_hidden(&doc.blocks[i], dv.folds[i]) {
                    0.0
                } else if keep_old && old.len() == n && old[i] > 0.0 {
                    old[i]
                } else {
                    estimate(&doc.blocks[i], width, size, st.soft_breaks) * {
                        let (l, f) = line_factor(&doc.blocks[i], st.spacing);
                        l * f
                    }
                };
                dv.heights.push(h);
                dv.exact.push(false);
            }
        }
    }
    dv.heights.extend_from_slice(&old[old.len() - suf..]);
    dv.exact.extend_from_slice(&old_exact[old.len() - suf..]);
    recompute_tops(dv, doc, size);
}

fn apply_results(
    worker: &ParseWorker,
    path: &Path,
    dv: &mut DocView,
    others: &mut FxHashMap<PathBuf, DocView>,
    perf: &mut crate::perf::Perf,
    parse_count: &mut usize,
) -> bool {
    let mut changed = false;
    while let Ok(r) = worker.done.try_recv() {
        let target = if r.path == path {
            Some(&mut *dv)
        } else {
            others.get_mut(&r.path)
        };
        let Some(t) = target.filter(|t| t.submitted.is_some()) else {
            continue;
        };
        if r.rules != parse_rules() {
            if t.submitted.is_some_and(|(v, _)| v == r.version) {
                t.submitted = None;
            }
            worker.discard(r.doc);
            continue;
        }
        perf.record("md.parse", r.took);
        perf.record("md.parse.latency", r.latency);
        *parse_count += 1;
        if let Some(old) = t.doc.replace(r.doc) {
            worker.discard(old);
        }
        t.parsed_version = r.version;
        if t.submitted.is_some_and(|(v, _)| v == r.version) {
            t.submitted = None;
        }
        changed |= r.path == path;
    }
    changed
}

fn carry_fold(old: &[u64], new: &[u64], open: &mut FxHashMap<u64, bool>) {
    let mut changed = old.iter().zip(new).filter(|(a, b)| a != b);
    if let (true, Some((a, b)), None) = (old.len() == new.len(), changed.next(), changed.next())
        && let Some(&state) = open.get(a)
    {
        open.insert(*b, state);
    }
}

#[allow(clippy::too_many_arguments)]
fn update_parse(
    worker: &mut Option<ParseWorker>,
    others: &mut FxHashMap<PathBuf, DocView>,
    path: &Path,
    dv: &mut DocView,
    text: &str,
    version: u64,
    ctx: &Context,
    perf: &mut crate::perf::Perf,
    parse_count: &mut usize,
    prefetched: Option<Arc<Document>>,
    at_start: bool,
) -> bool {
    let mut changed = false;
    if let Some(w) = worker {
        changed = apply_results(w, path, dv, others, perf, parse_count);
    }
    if dv.doc.is_none() || dv.parsed_version != version {
        if let Some(d) = prefetched {
            dv.doc = Some(d);
            dv.parsed_version = version;
            dv.submitted = None;
            dv.dirty_since = None;
            return true;
        }
        if text.len() <= SYNC_PARSE_MAX || (dv.doc.is_none() && text.len() <= BIG_TEXT) {
            let t = Instant::now();
            let d = iron_sheets_md::parse(text);
            perf.record("md.parse", t.elapsed());
            *parse_count += 1;
            dv.doc = Some(Arc::new(d));
            dv.parsed_version = version;
            dv.submitted = None;
            dv.dirty_since = None;
            changed = true;
        } else if dv.submitted.is_none_or(|(v, _)| v != version) {
            let since = *dv.dirty_since.get_or_insert_with(Instant::now);
            if dv.doc.is_none() || since.elapsed() >= DEBOUNCE {
                if worker.is_none() {
                    *worker = ParseWorker::start();
                }
                match worker {
                    Some(w) => {
                        w.submit(path, version, text, ctx);
                        dv.submitted = Some((version, Instant::now()));
                        dv.dirty_since = None;
                        if dv.doc.is_none()
                            && at_start
                            && let Some((d, rest)) = head(text)
                        {
                            dv.doc = Some(Arc::new(d));
                            dv.parsed_version = HEAD_VERSION;
                            dv.rest = rest;
                            changed = true;
                        }
                    }
                    None => {
                        let d = iron_sheets_md::parse(text);
                        *parse_count += 1;
                        dv.doc = Some(Arc::new(d));
                        dv.parsed_version = version;
                        dv.dirty_since = None;
                        changed = true;
                    }
                }
            } else {
                ctx.request_repaint_after(DEBOUNCE.saturating_sub(since.elapsed()));
            }
        }
    }
    changed
}

fn head(text: &str) -> Option<(Document, f32)> {
    let d = iron_sheets_md::parse_head(text, SYNC_PARSE_MAX)?;
    let shown = d.blocks.last()?.lines.end.max(1);
    let rest = d.line_count.saturating_sub(shown) as f32 / shown as f32;
    Some((d, rest))
}

fn sent_down(tab: &iron_sheets_app_core::tabs::Tab) -> bool {
    let restored = tab.restore.and_then(|r| r.preview.or(r.editor));
    tab.hit.is_some()
        || tab.pending_cursor.as_ref().is_some_and(|c| c.start > 0)
        || restored.is_some_and(|line| line > 0.0)
}

fn at_start(tab: &iron_sheets_app_core::tabs::Tab, preview: &PaneScroll) -> bool {
    let top = |s: &PaneScroll| s.offset <= 0.0 && s.force.is_none() && s.restore_line.is_none();
    top(preview)
        && top(&tab.editor_scroll)
        && !sent_down(tab)
        && tab.cursor.as_ref().is_none_or(|c| c.start == 0)
}

struct LayCtx<'a> {
    ctx: &'a Context,
    style: &'a PreviewStyle,
    math: &'a dyn crate::services::MathRenderer,
    index: &'a Arc<parking_lot::RwLock<iron_sheets_core::index::Index>>,
    docs: &'a iron_sheets_app_core::docs::DocStore,
    note: &'a Path,
    ppp: f32,
    frame: u64,
    vlinks: Option<&'a iron_sheets_app_core::vlinks::Dict>,
    #[cfg(feature = "plugins")]
    plugins: Option<&'a iron_sheets_app_core::plugins::PluginHost>,
    #[cfg(all(feature = "webview", windows))]
    inline: Option<crate::webtab_win::Inline>,
    #[cfg(all(feature = "webview", target_os = "linux"))]
    inline: Option<crate::webtab::Inline<'a>>,
}

#[allow(clippy::too_many_arguments)]
fn get_layout(
    c: &mut Core,
    #[cfg(feature = "pdf-view")] pdf: &mut crate::pdf::PdfPreview,
    dv: &mut DocView,
    doc: &Document,
    i: usize,
    lc: &LayCtx,
    keep: bool,
    laid: &mut usize,
) -> Arc<BlockLayout> {
    let LayCtx {
        ctx,
        style,
        math,
        index,
        docs,
        note,
        ppp,
        frame,
        vlinks,
        ..
    } = *lc;
    let k = key(&c.embeds, dv, doc, i);
    let cached = c
        .lcache
        .get_mut(&k)
        .filter(|e| {
            let ok = !e.layout.pending && e.layout.diagrams_current(&c.images);
            #[cfg(feature = "pdf-view")]
            let ok = ok && e.layout.pdfs_current(pdf);
            ok
        })
        .map(|e| {
            e.used = frame;
            e.layout.clone()
        });
    let hit = cached.is_some();
    let l = cached.unwrap_or_else(|| {
        let g = Geom {
            width: 0,
            ..dv.geom
        };
        let state = (g, c.embeds.names_key());
        c.cells.theme = dv.geom.theme;
        c.cells.near = if keep {
            let (top, vh) = (dv.last_off - dv.tops[i], dv.last_vh);
            egui::Rangef::new(top - vh / 2.0, top + 1.5 * vh)
        } else {
            egui::Rangef::NOTHING
        };
        c.cells.state = std::hash::BuildHasher::hash_one(&rustc_hash::FxBuildHasher, state);
        let mut env = Env {
            ctx,
            style,
            math,
            hl: c.hl.as_deref().map_or(&crate::services::NoHighlight, |h| h),
            index,
            note,
            images: &mut c.images,
            mermaid: c.mermaid,
            mermaid_hold: dv.hold,
            mermaid_ordinal: layout::mermaid_ordinal(doc, i),
            block_index: i,
            blocks: &doc.blocks,
            nbsp_ratio: c.nbsp_ratio,
            ppp,
            embeds: &mut c.embeds,
            #[cfg(feature = "pdf-view")]
            pdf,
            open: docs,
            stack: Vec::new(),
            budget: &mut 0,
            vlinks,
            cells: &mut c.cells,
        };
        *laid += 1;
        let fold = dv.folds.get(i).copied().flatten();
        Arc::new(layout_block(
            &mut env,
            &doc.blocks[i],
            dv.geom.width as f32,
            fold,
        ))
    });
    if (dv.heights[i] - l.height).abs() > 0.01 {
        dv.heights[i] = l.height;
        dv.tops_dirty = true;
        dv.urgent |= keep;
    }
    let waits = l.pending
        && (matches!(&doc.blocks[i].kind, BlockKind::Code { lang, .. } if mermaid::is_diagram_lang(lang))
            || matches!(&l.body, Body::Table(t) if t.cells.is_empty()));
    dv.exact[i] = !waits;
    if hit {
        return l;
    }
    if !waits {
        c.hcache.insert(k, l.height);
    }
    if keep {
        c.lcache.insert(
            k,
            Cached {
                bytes: l.text_bytes(),
                layout: l.clone(),
                used: frame,
            },
        );
    }
    l
}

fn loading_skeleton(ui: &mut egui::Ui, animations: bool) {
    let rect = ui.available_rect_before_wrap();
    let pulse = ui.style().animation_time > 0.0 && animations;
    let fill = crate::skeleton::fill(ui, pulse);
    let max_w = (rect.width() - 2.0 * MARGIN).clamp(24.0, MAX_W);
    let x = rect.left() + ((rect.width() - max_w) / 2.0).max(MARGIN);
    crate::skeleton::text_rows(ui, rect, x, max_w, 20.0, fill);
    ui.allocate_rect(rect, Sense::hover());
}

struct Pc<'a> {
    style: &'a PreviewStyle,
    doc: &'a Document,
    text: &'a str,
    text_ok: bool,
    web_tabs: bool,
    path: &'a Path,
    tab_id: u64,
    tops: &'a [f32],
    textures: &'a mut MathTextures,
    images: &'a mut ImageCache,
    cmds: &'a mut Vec<Command>,
    hits: &'a mut Vec<(Rect, String)>,
    scroll_to: &'a mut Option<f32>,
    painted: usize,
    math: MathKind,
    toggle: Option<(u64, bool)>,
    sel: Option<(SelPos, SelPos)>,
    sel_color: Color32,
    cur: usize,
    seg_off: usize,
    embed: Option<Arc<PathBuf>>,
    view_image: Option<(PathBuf, bool)>,
    open_diagram: Option<(u64, bool)>,
    copied: &'a mut Option<(Id, Instant)>,
    hover: &'a mut Option<popup::LinkHover>,
    hoff: &'a mut FxHashMap<usize, f32>,
    embed_hoff: &'a mut select::EmbedOffs,
    pending_x: &'a mut FxHashMap<usize, f32>,
    find: Option<&'a crate::editor::features::PreviewFind>,
    find_seen: (usize, usize),
    find_cache: &'a mut FindCache,
    find_cur: Option<Rect>,
    sticky: Option<Rect>,
    stuck: Option<(usize, Rect)>,
    clicked: (bool, bool),
    #[cfg(all(feature = "webview", windows))]
    inline: Option<&'a crate::webtab_win::Inline>,
    #[cfg(all(feature = "webview", target_os = "linux"))]
    inline: Option<&'a crate::webtab::Inline<'a>>,
    #[cfg(feature = "plugins")]
    under: Option<(Arc<plugin_decos::Decorated>, egui::Vec2)>,
}

fn plugin_under(ui: &egui::Ui, pc: &mut Pc, body: Pos2) {
    plugin_under_at(ui, pc, body, 1.0);
}

#[cfg(feature = "plugins")]
fn plugin_under_at(ui: &egui::Ui, pc: &mut Pc, body: Pos2, alpha: f32) {
    if let Some((d, off)) = pc.under.take() {
        plugin_decos::paint_under(ui, &d, body.to_vec2() - off, pc.style, alpha);
    }
}

#[cfg(not(feature = "plugins"))]
fn plugin_under_at(_: &egui::Ui, _: &mut Pc, _: Pos2, _: f32) {}

fn slot_rect(galley: &Galley, s: &layout::Slot, pos: Pos2) -> Option<Rect> {
    let (row, gl) = char_row(galley, s.ch)?;
    let baseline = row.pos.y + (row.size.y - s.row_l) / 2.0 + s.row_a;
    Some(Rect::from_min_size(
        pos + vec2(row.pos.x + gl.pos.x, baseline - s.baseline),
        vec2(s.w, s.h),
    ))
}

fn char_row(
    g: &Galley,
    i: usize,
) -> Option<(&egui::epaint::text::PlacedRow, &egui::epaint::text::Glyph)> {
    let mut base = 0usize;
    for row in &g.rows {
        let local = i.checked_sub(base)?;
        if let Some(gl) = row.glyphs.get(local) {
            return Some((row, gl));
        }
        base += row.char_count_including_newline().0;
    }
    None
}

fn char_rect(g: &Galley, i: usize) -> Option<Rect> {
    let (row, gl) = char_row(g, i)?;
    Some(Rect::from_min_size(
        pos2(row.pos.x + gl.pos.x, row.pos.y),
        vec2(gl.advance_width, row.size.y),
    ))
}

fn char_at_pos(g: &Galley, pos: egui::Vec2) -> Option<usize> {
    let mut base = 0usize;
    for row in &g.rows {
        if pos.y >= row.pos.y && pos.y < row.pos.y + row.size.y {
            let x = pos.x - row.pos.x;
            for (k, gl) in row.glyphs.iter().enumerate() {
                if gl.advance_width > 0.0 && x >= gl.pos.x && x < gl.pos.x + gl.advance_width {
                    return Some(base + k);
                }
            }
            return None;
        }
        base += row.char_count_including_newline().0;
    }
    None
}

const MATH_TEXTURE_BYTES: usize = 64 << 20;

pub(crate) type MathTextures = FxHashMap<u64, (egui::TextureHandle, u64)>;

pub(crate) fn math_texture(
    textures: &mut MathTextures,
    ctx: &Context,
    bm: &crate::services::MathBitmap,
) -> TextureId {
    let pass = ctx.cumulative_pass_nr_for(egui::ViewportId::ROOT);
    if let Some((t, used)) = textures.get_mut(&bm.key) {
        *used = pass;
        return t.id();
    }
    let bytes = textures.values().map(|(t, _)| t.byte_size());
    if textures.len() > 400 || bytes.sum::<usize>() > MATH_TEXTURE_BYTES {
        textures.retain(|_, (_, used)| *used + 1 >= pass);
    }
    let tf = ctx
        .global_style()
        .visuals
        .text_options
        .color_transfer_function;
    let img = math_image(ctx, bm, &text_weight(&bm.rgba_premul, tf));
    let name = format!("math-{}", bm.key);
    let t = ctx.load_texture(name, img, egui::TextureOptions::LINEAR);
    let id = t.id();
    textures.insert(bm.key, (t, pass));
    id
}

pub(crate) fn math_image(
    ctx: &Context,
    bm: &crate::services::MathBitmap,
    rgba: &[u8],
) -> egui::ColorImage {
    let side = ctx.input(|i| i.max_texture_side);
    let size = [bm.width as usize, bm.height as usize];
    let long = size[0].max(size[1]);
    let full = image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(bm.width, bm.height, rgba);
    let Some(full) = full.filter(|_| long > side) else {
        return egui::ColorImage::from_rgba_premultiplied(size, rgba);
    };
    let [w, h] = size.map(|v| (v * side / long).max(1) as u32);
    let small = image::imageops::thumbnail(&full, w, h);
    egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], small.as_raw())
}

pub(crate) fn text_weight(rgba: &[u8], tf: egui::epaint::FontColorTransferFunction) -> Vec<u8> {
    let mut out = rgba.to_vec();
    for p in out.as_chunks_mut::<4>().0 {
        if p[3] != 0 && p[3] != 255 {
            let k = tf.alpha_from_coverage(f32::from(p[3]) / 255.0) * 255.0 / f32::from(p[3]);
            p.iter_mut()
                .for_each(|c| *c = (f32::from(*c) * k).round().min(255.0) as u8);
        }
    }
    out
}

pub(crate) fn pixel_snap(r: Rect, ppp: f32) -> Rect {
    use egui::emath::GuiRounding as _;
    Rect::from_min_size(r.min.round_to_pixels(ppp), r.size().round_to_pixels(ppp))
}

#[derive(Clone, Copy, Default)]
struct MathKind {
    tip: bool,
    block: bool,
    inline: bool,
}

pub(crate) fn error_badge(painter: &egui::Painter, r: Rect, row_h: f32) -> Rect {
    let d = (row_h * 0.45).clamp(8.0, 14.0);
    let c = pos2(r.right() + d * 0.25, r.top() + d * 0.25);
    painter.circle_filled(c, d / 2.0, layout::ERROR_RED);
    painter.text(
        c,
        Align2::CENTER_CENTER,
        "!",
        egui::FontId::proportional(d * 0.85),
        Color32::WHITE,
    );
    Rect::from_center_size(c, vec2(d, d))
}

fn st_row(g: &Galley) -> f32 {
    g.rows.first().map_or(16.0, |r| r.size.y)
}

fn math_kind(
    ui: &egui::Ui,
    pc: &mut Pc,
    rect: Rect,
    bm: &crate::services::MathBitmap,
    block: bool,
) {
    let (name, short) = if bm.latex {
        ("LaTeX", "L")
    } else {
        ("Typst", "T")
    };
    if pc.math.tip && ui.rect_contains_pointer(rect) {
        ui.interact(
            rect,
            ui.scope_id().with(("math_tip", bm.key)),
            egui::Sense::hover(),
        )
        .on_hover_text(fill(tr("Rendered as {name}"), &[("name", name)]));
    }
    let (on, text, size, at, anchor) = if block {
        (
            pc.math.block,
            name,
            10.0,
            rect.right_top() + vec2(6.0, 0.0),
            Align2::LEFT_TOP,
        )
    } else {
        (
            pc.math.inline,
            short,
            8.0,
            rect.right_top() + vec2(1.0, 4.0),
            Align2::LEFT_BOTTOM,
        )
    };
    if on {
        let r = ui.painter().text(
            at,
            anchor,
            text,
            FontId::proportional(size),
            ui.visuals().weak_text_color(),
        );
        pc.hits.push((r, format!("math-badge {text}")));
    }
}

impl Pc<'_> {
    fn note(&self) -> &Path {
        self.embed.as_deref().map_or(self.path, |p| p.as_path())
    }
}

fn scroll_heading(pc: &mut Pc, name: &str) {
    let name = percent_decode(name);
    if pc.embed.is_none() {
        if let Some(i) = pc.doc.find_fragment(&name) {
            *pc.scroll_to = Some((pc.tops[i] - 8.0).max(0.0));
            return;
        }
        if !name.starts_with('^') {
            return;
        }
    }
    let p = pc.note().to_path_buf();
    pc.cmds.push(Command::OpenLink {
        note: String::new(),
        heading: Some(name),
        from: Some(p),
        new_tab: false,
    });
}

fn open_url(pc: &mut Pc, u: &str, new_tab: bool) {
    if let Some(h) = u.strip_prefix('#') {
        return scroll_heading(pc, h);
    }
    pc.cmds.extend(url_command(pc.note(), u, new_tab));
}

fn url_command(note: &Path, u: &str, new_tab: bool) -> Option<Command> {
    let lower = u.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:")
        || iron_sheets_core::applink::is_app_link(&lower)
    {
        return Some(Command::OpenUrl(u.to_string()));
    }
    let (p, frag) = match u.split_once('#') {
        Some((p, f)) => (p, Some(percent_decode(f))),
        None => (u, None),
    };
    let dec = percent_decode(p);
    if dec.is_empty() {
        return None;
    }
    let full = note.parent().unwrap_or_else(|| Path::new("")).join(&dec);
    if full.is_file() {
        #[cfg(feature = "pdf-view")]
        if iron_sheets_core::FileKind::from_path(&full) == iron_sheets_core::FileKind::Pdf {
            let f = frag
                .as_deref()
                .map(iron_sheets_core::links::parse_pdf_fragment)
                .unwrap_or_default();
            return Some(Command::OpenPdf {
                path: full,
                page: f.page,
                selection: f.selection,
                new_tab,
            });
        }
        let heading = frag
            .filter(|f| !f.is_empty() && iron_sheets_core::FileKind::from_path(&full).is_note());
        return Some(match heading {
            Some(h) => Command::OpenLink {
                note: String::new(),
                heading: Some(h),
                from: Some(iron_sheets_core::index::lexical(&full)),
                new_tab,
            },
            None => Command::OpenPath {
                path: full,
                new_tab,
                line: None,
            },
        });
    }
    let name = dec.strip_suffix(".md").unwrap_or(&dec).to_string();
    Some(Command::OpenLink {
        note: name,
        heading: frag,
        from: Some(note.to_path_buf()),
        new_tab,
    })
}

fn show_block(pc: &mut Pc, i: usize, new_tab: bool) {
    if pc.embed.is_some() {
        pc.cmds.push(Command::OpenPath {
            path: pc.note().to_path_buf(),
            new_tab,
            line: Some(pc.doc.blocks[i].lines.start),
        });
    } else {
        *pc.scroll_to = Some((pc.tops[i] - 8.0).max(0.0));
    }
}

fn click_link(pc: &mut Pc, l: &LinkSpan, new_tab: bool) {
    if let LinkAction::Remote { url, look } = &l.action {
        let asked = look.clicked(url, pc.note());
        pc.cmds.extend(asked);
    }
    let LinkAction::Target(t) = &l.action else {
        return;
    };
    match t {
        LinkTarget::Url(u) => open_url(pc, u, new_tab),
        LinkTarget::Wiki { note, .. } => {
            if note.is_empty() {
                if let Some(h) = t.fragment() {
                    scroll_heading(pc, &h);
                }
            } else {
                pc.cmds.push(Command::OpenLink {
                    note: note.clone(),
                    heading: t.fragment(),
                    from: Some(pc.note().to_path_buf()),
                    new_tab,
                });
            }
        }
        LinkTarget::Footnote(label) => {
            let i = pc.doc.blocks.iter().position(|b| {
                b.containers.iter().any(
                    |c| matches!(&c.kind, ContainerKind::Footnote { label: l, .. } if l == label),
                )
            });
            if let Some(i) = i {
                show_block(pc, i, new_tab);
            }
        }
        LinkTarget::Tag(t) => pc.cmds.push(Command::GlobalSearch {
            query: Some(format!("#{t}")),
        }),
        LinkTarget::Abbr => {}
    }
}

fn selection(pc: &Pc, seg: usize) -> Option<Range<usize>> {
    let (lo, hi) = pc.sel?;
    select::seg_range(lo, hi, pc.cur, pc.seg_off + seg)
}

fn code_selection(ui: &egui::Ui, pc: &Pc, pos: Pos2, g: &Galley) {
    if let Some(r) = selection(pc, 0) {
        for (_, rect) in select::sel_rects(g, &r) {
            ui.painter()
                .rect_filled(rect.translate(pos.to_vec2()), 0.0, pc.sel_color);
        }
    }
}

#[derive(Default)]
pub(crate) struct FindCache {
    key: u64,
    live: usize,
    map: FxHashMap<usize, (Arc<Galley>, Arc<FindMarks>)>,
}

pub(crate) struct FindMarks {
    ranges: Vec<std::ops::Range<usize>>,
    row_chars: Vec<usize>,
}

const FIND_CACHE_MAX: usize = 512;

impl FindCache {
    fn marks(
        &mut self,
        hl: &iron_sheets_app_core::editor::find_model::Highlighter,
        g: &Arc<Galley>,
    ) -> Arc<FindMarks> {
        let key = hl.key();
        if self.key != key {
            self.key = key;
            self.map.clear();
            self.live = 0;
        } else if self.map.len() > FIND_CACHE_MAX.max(2 * self.live) {
            self.map.retain(|_, (g, _)| Arc::strong_count(g) > 1);
            self.live = self.map.len();
        }
        let id = Arc::as_ptr(g) as usize;
        if let Some((_, m)) = self.map.get(&id) {
            return m.clone();
        }
        if g.text().len() > KEEP_LINES_FROM {
            self.map.retain(|_, (g, _)| Arc::strong_count(g) > 1);
        }
        let mut row_chars = Vec::with_capacity(g.rows.len());
        let mut at = 0;
        for row in &g.rows {
            row_chars.push(at);
            at += row.char_count_including_newline().0;
        }
        let m = Arc::new(FindMarks {
            ranges: hl.chars(g.text()),
            row_chars,
        });
        self.map.insert(id, (g.clone(), m.clone()));
        m
    }
}

fn find_marks(ui: &egui::Ui, pc: &mut Pc, pos: Pos2, g: &Arc<Galley>) {
    let Some(f) = pc.find.filter(|_| pc.embed.is_none()) else {
        return;
    };
    if pc.find_seen.0 != pc.cur {
        pc.find_seen = (pc.cur, 0);
    }
    let marks = pc.find_cache.marks(&f.hl, g);
    let first = pc.find_seen.1;
    pc.find_seen.1 += marks.ranges.len();
    if marks.ranges.is_empty() {
        return;
    }
    let current = f
        .current
        .filter(|c| c.0 == pc.cur)
        .and_then(|c| c.1.checked_sub(first));
    if let Some(m) = current.and_then(|c| marks.ranges.get(c)) {
        pc.find_cur = Some(
            g.pos_from_cursor(egui::text::CCursor::new(m.start))
                .translate(pos.to_vec2()),
        );
    }
    let clip = ui.clip_rect();
    let (y0, y1) = (clip.top() - pos.y, clip.bottom() - pos.y);
    let r0 = g.rows.partition_point(|r| r.pos.y + r.size.y < y0);
    let r1 = g.rows.partition_point(|r| r.pos.y <= y1);
    let painter = ui.painter();
    let (mut any, mut cur_rect) = (false, None);
    for ri in r0..r1.max(r0) {
        let row = &g.rows[ri];
        let start = marks.row_chars[ri];
        let end = start + row.char_count_including_newline().0;
        let mi = marks.ranges.partition_point(|m| m.end <= start);
        for (k, m) in marks.ranges[mi..].iter().enumerate() {
            if m.start >= end {
                break;
            }
            let x =
                |c: usize| row.pos.x + row.glyphs.get(c - start).map_or(row.size.x, |gl| gl.pos.x);
            let rect = Rect::from_min_max(
                pos2(x(m.start.max(start)), row.pos.y),
                pos2(x(m.end.min(end)), row.pos.y + row.size.y),
            )
            .translate(pos.to_vec2());
            let is_cur = current == Some(mi + k);
            if is_cur {
                let p = f
                    .pulse_since
                    .map_or(0.0, |t| crate::anim::hit_pulse_since(ui.ctx(), t, true));
                painter.rect_filled(crate::anim::hit_rect(rect, p), 2.0, crate::anim::HIT_FILL);
            } else {
                painter.rect_filled(rect, 2.0, Color32::from_rgba_unmultiplied(255, 210, 0, 80));
            }
            any = true;
            if is_cur {
                cur_rect.get_or_insert(rect);
            }
        }
    }
    if let Some(r) = cur_rect {
        pc.hits.push((r, "find-current".into()));
    } else if any {
        pc.hits
            .push((Rect::from_min_size(pos, g.size()), "find".into()));
    }
}

fn paint_tb(ui: &mut egui::Ui, pc: &mut Pc, pos: Pos2, tb: &TextBox, id: Id, seg: usize) {
    let ctx = ui.ctx().clone();
    for k in &tb.kbds {
        let r = k.rect.translate(pos.to_vec2());
        ui.painter().rect(
            r,
            3.0,
            k.fill,
            Stroke::new(1.0, k.border),
            egui::StrokeKind::Inside,
        );
        pc.hits.push((r, "kbd".into()));
    }
    let galley = match selection(pc, seg) {
        Some(r) => select::selected(&tb.galley, &r, pc.sel_color),
        None => tb.galley.clone(),
    };
    ui.painter().galley(pos, galley, Color32::PLACEHOLDER);
    let rect = Rect::from_min_size(pos, tb.size());
    let resp = (!tb.links.is_empty()).then(|| ui.interact(rect, id, Sense::hover()));
    let mut over_image = false;
    for s in tb
        .slots
        .iter()
        .filter(|s| !matches!(s.content, SlotContent::Text))
    {
        let Some(mut rect) = slot_rect(&tb.galley, s, pos) else {
            continue;
        };
        if matches!(s.content, SlotContent::Math(..)) {
            rect = pixel_snap(rect, ctx.pixels_per_point());
        }
        let tex = match &s.content {
            SlotContent::Text => None,
            SlotContent::Math(bm, _) => Some(math_texture(pc.textures, &ctx, bm)),
            SlotContent::Image(p) => {
                pc.images.hint(p, rect.width() * ctx.pixels_per_point());
                pc.images.texture(p).map(|t| t.id())
            }
            #[cfg(feature = "excalidraw")]
            SlotContent::Excalidraw { tex_key: p, .. } => pc.images.texture(p).map(|t| t.id()),
        };
        let waits = tex.is_none()
            && match &s.content {
                SlotContent::Image(p) => !matches!(pc.images.info(p), images::ImgInfo::Failed(_)),
                _ => true,
            };
        if waits {
            ui.painter().rect_filled(rect, 2.0, pc.style.code_bg);
            pc.hits.push((rect, "slot-blank".into()));
        }
        if let Some(t) = tex {
            pc.painted += 1;
            ui.painter().image(
                t,
                rect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            pc.hits.push((rect, "slot".into()));
            match &s.content {
                SlotContent::Text => {}
                SlotContent::Math(bm, err) => {
                    math_kind(ui, pc, rect, bm, false);
                    if let Some(e) = err {
                        let b = error_badge(ui.painter(), rect, st_row(&tb.galley));
                        pc.hits.push((b, "math-error".into()));
                        ui.interact(b.union(rect), id.with(("math-err", s.ch)), Sense::hover())
                            .on_hover_text(&**e);
                    }
                }
                SlotContent::Image(p) => {
                    let linked = tb.links.iter().any(|l| {
                        matches!(l.action, LinkAction::Target(_)) && l.chars.contains(&s.ch)
                    });
                    over_image |=
                        ui.rect_contains_pointer(if linked { rect } else { view_area(rect) });
                    if !linked {
                        if let Some(w) = view_buttons(ui, pc, rect, id.with(("slot-img", s.ch))) {
                            pc.view_image = Some((p.clone(), w));
                        }
                    }
                }
                #[cfg(feature = "excalidraw")]
                SlotContent::Excalidraw { target, .. } => {
                    over_image |= ui.rect_contains_pointer(rect);
                    let resp = ui
                        .interact(rect, id.with(("slot-exc", s.ch)), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    pc.hits.push((rect, "excalidraw".into()));
                    if resp.clicked() || resp.middle_clicked() {
                        let new_tab = ui.input(|i| i.modifiers.command) || resp.middle_clicked();
                        pc.cmds.push(Command::OpenPath {
                            path: target.clone(),
                            new_tab,
                            line: None,
                        });
                    }
                }
            }
        }
    }
    let over_text = ui.rect_contains_pointer(rect)
        && ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| {
            tb.galley.rows.iter().any(|r| {
                r.rect_without_leading_space()
                    .translate(pos.to_vec2())
                    .contains(p)
            })
        });
    if over_text && !over_image {
        ctx.set_cursor_icon(CursorIcon::Text);
    }
    let Some(resp) = resp else { return };
    focus_links(ui, pc, pos, tb, id);
    for l in &tb.links {
        if let LinkAction::Remote { url, look } = &l.action {
            let auto = look.auto_load(url, pc.note());
            pc.cmds.extend(auto);
        }
        if let Some(r) = char_rect(&tb.galley, l.chars.start) {
            pc.hits
                .push((r.translate(pos.to_vec2()), format!("link:{}", l.tip)));
        }
    }
    let hp = ui.input(|i| i.pointer.hover_pos());
    if let Some(hp) = hp.filter(|hp| {
        ui.rect_contains_pointer(rect)
            && ctx.dragged_id().is_none()
            && !pc.sticky.is_some_and(|s| s.contains(*hp))
    }) {
        if let Some(ci) = char_at_pos(&tb.galley, hp - pos) {
            if let Some(l) = tb.links.iter().find(|l| l.chars.contains(&ci)) {
                if !matches!(l.action, LinkAction::Tip) {
                    ctx.set_cursor_icon(CursorIcon::PointingHand);
                }
                if let LinkAction::Target(t) = &l.action {
                    if let (Some((note, heading)), Some(r)) =
                        (popup::internal_target(t), char_rect(&tb.galley, ci))
                    {
                        *pc.hover = Some(popup::LinkHover {
                            note,
                            heading,
                            from: pc.note().to_path_buf(),
                            rect: r.translate(pos.to_vec2()),
                        });
                    }
                }
                let tip = l.tip.clone();
                egui::Tooltip::for_widget(&resp).at_pointer().show(|ui| {
                    crate::theme::tip_label(ui, tip);
                });
                let (click, middle) = pc.clicked;
                let m = ctx.input(|i| i.modifiers);
                if middle || (click && !m.alt && !m.shift) {
                    click_link(pc, l, middle || m.command);
                }
            }
        }
    }
}

fn focus_links(ui: &mut egui::Ui, pc: &mut Pc, pos: Pos2, tb: &TextBox, id: Id) {
    let mut links = tb.links.iter().peekable();
    while let Some(l) = links.next() {
        let target = match &l.action {
            LinkAction::Tip | LinkAction::Target(LinkTarget::Abbr) => continue,
            LinkAction::Target(t) => Some(t),
            LinkAction::Remote { .. } => None,
        };
        let mut chars = l.chars.clone();
        while let Some(next) = links.next_if(|n| {
            n.chars.start == chars.end
                && matches!(&n.action, LinkAction::Target(t) if Some(t) == target)
        }) {
            chars.end = next.chars.end;
        }
        let rows =
            || select::sel_rects(&tb.galley, &chars).map(|(_, r)| r.translate(pos.to_vec2()));
        if !rows()
            .any(|r| ui.is_rect_visible(r) && !pc.sticky.is_some_and(|s| s.contains(r.center())))
        {
            continue;
        }
        let area = rows().fold(Rect::NOTHING, Rect::union);
        let rs = ui.interact(
            area,
            id.with(("link", chars.start)),
            Sense::focusable_noninteractive(),
        );
        rs.widget_info(|| {
            let text = tb.galley.text().chars().skip(chars.start);
            let text: String = text.take(chars.len()).collect();
            let name = match text.trim() {
                "" => &l.tip,
                t => t,
            };
            egui::WidgetInfo::labeled(egui::Role::Link, true, name)
        });
        let click = egui::accesskit::Action::Click;
        ui.ctx()
            .accesskit_node_builder(rs.id, |b| b.add_action(click));
        if rs.has_focus() {
            for r in rows() {
                crate::theme::focus_ring(ui, r.expand(2.0), &rs);
            }
        }
        let m = ui.input(|i| i.modifiers);
        let entered =
            rs.has_focus() && !m.alt && !m.shift && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if entered || ui.input(|i| i.has_accesskit_action_request(rs.id, click)) {
            click_link(pc, l, m.command);
        }
    }
}

const COPIED_FOR: Duration = Duration::from_millis(1200);
const COPY_W: f32 = 24.0;

fn copy_button(
    ui: &mut egui::Ui,
    pc: &mut Pc,
    code: Rect,
    id: Id,
    just_copied: bool,
    b: &Block,
) -> bool {
    let st = pc.style;
    let r = Rect::from_min_size(
        pos2(code.max.x - COPY_W - 4.0, code.min.y + 3.0),
        vec2(COPY_W, 18.0),
    );
    let rs = ui.interact(r, id, Sense::click()).on_hover_text(tr("Copy"));
    crate::icons::name(&rs, tr("Copy"));
    if rs.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if rs.clicked() {
        ui.ctx().copy_text(select::block_text(b));
        *pc.copied = Some((id, Instant::now()));
        ui.ctx().request_repaint_after(COPIED_FOR);
    }
    let fill = if rs.hovered() {
        st.rule.gamma_multiply(0.5)
    } else {
        st.rule.gamma_multiply(0.25)
    };
    ui.painter().rect_filled(r, 3.0, fill);
    crate::icons::paint(
        ui.painter(),
        r,
        if just_copied { Icon::Check } else { Icon::Copy },
        st.text,
    );
    pc.hits.push((r, "code-copy".into()));
    rs.hovered()
}

fn view_area(pic: Rect) -> Rect {
    pic.union(Rect::from_min_max(
        pos2(pic.max.x - 60.0, pic.min.y),
        pos2(pic.max.x, pic.min.y + 26.0),
    ))
}

fn view_button(pic: Rect, k: usize) -> Rect {
    let right = pic.max.x - 4.0 - 28.0 * k as f32;
    Rect::from_min_size(pos2(right - 24.0, pic.min.y + 4.0), vec2(24.0, 18.0))
}

fn over_picture(ui: &egui::Ui, d: &DiagramBody, r: Rect) -> Option<Pos2> {
    let pic = r.with_min_y(r.min.y + d.bar);
    let p = ui.input(|i| i.pointer.hover_pos())?;
    let free = ui.rect_contains_pointer(r) && ui.ctx().dragged_id().is_none();
    let button = |k| view_button(pic, k).contains(p);
    (free && pic.contains(p) && !button(0) && !button(1)).then_some(p)
}

fn view_buttons(ui: &mut egui::Ui, pc: &mut Pc, pic: Rect, id: Id) -> Option<bool> {
    if !ui.rect_contains_pointer(view_area(pic)) {
        return None;
    }
    let st = pc.style;
    let mut clicked = None;
    for (k, (tip, icon)) in [
        (tr("Open in new window"), Icon::Window),
        (tr("Fullscreen"), Icon::Fullscreen),
    ]
    .into_iter()
    .enumerate()
    {
        let r = view_button(pic, k);
        let rs = ui
            .interact(r, id.with(("diagram-btn", k)), Sense::click())
            .on_hover_text(tip);
        crate::icons::name(&rs, tip);
        if rs.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if rs.clicked() {
            clicked = Some(k == 0);
        }
        ui.painter().rect_filled(
            r,
            3.0,
            if rs.hovered() {
                st.rule.gamma_multiply(0.7)
            } else {
                st.rule.gamma_multiply(0.45)
            },
        );
        crate::icons::paint(ui.painter(), r, icon, st.text);
        pc.hits.push((
            r,
            if k == 0 {
                "view-window"
            } else {
                "view-fullscreen"
            }
            .into(),
        ));
    }
    clicked
}

fn prefetch_slots(images: &mut ImageCache, tb: &TextBox, ppp: f32) {
    for s in &tb.slots {
        match &s.content {
            SlotContent::Image(p) => {
                images.hint(p, s.w * ppp);
                images.prefetch(p);
            }
            #[cfg(feature = "excalidraw")]
            SlotContent::Excalidraw { tex_key: p, .. } => images.prefetch(p),
            _ => {}
        }
    }
}

fn prefetch_rows(images: &mut ImageCache, t: &TableLayout, top: f32, view: egui::Rangef, ppp: f32) {
    let near = view.expand(view.span());
    for below in [true, false] {
        let mut y = top;
        for (cells, h) in t.cells.chunks(t.cols.len()).zip(&t.rows_h) {
            if (y > view.max) == below && y <= near.max && y + h >= near.min {
                cells.iter().for_each(|tb| prefetch_slots(images, tb, ppp));
            }
            y += h;
        }
    }
}

fn paint_table(ui: &mut egui::Ui, pc: &mut Pc, origin: Pos2, t: &TableLayout, id: Id) {
    let st = pc.style;
    let ncols = t.cols.len();
    let stroke = Stroke::new(1.0, st.table_border);
    let mut y = origin.y;
    let total_h: f32 = t.rows_h.iter().sum();
    let (clip, head) = (ui.clip_rect(), t.rows_h[0]);
    let top = clip.top();
    let bar = (head > 0.0
        && origin.y < top
        && origin.y + total_h > top + 2.0 * head
        && head < clip.height() / 3.0)
        .then(|| {
            let y = top.min(origin.y + total_h - head);
            Rect::from_min_size(pos2(origin.x, y), vec2(t.total_w, head))
        });
    if bar.is_some() {
        pc.sticky = bar;
    }
    ui.painter().rect_filled(
        Rect::from_min_size(origin, vec2(t.total_w, t.rows_h[0])),
        0.0,
        st.code_bg,
    );
    plugin_under(ui, pc, origin);
    let all = pc.find.is_some() || !t.spans.is_empty();
    let in_view = |y: f32, h: f32| y <= clip.max.y && y + h + 1.0 >= clip.min.y;
    for (r, rh) in t.rows_h.iter().enumerate() {
        if !all && !in_view(y, *rh) {
            y += rh;
            continue;
        }
        let mut x = origin.x;
        for c in 0..ncols {
            let i = r * ncols + c;
            let Some(tb) = t.cells.get(i) else { break };
            if t.span(i) != (0, 0) {
                let at = pos2(x + TABLE_PAD_X + cell_dx(t, i, tb), y + TABLE_PAD_Y);
                if in_view(y, t.cell_size(i).y) {
                    paint_tb(ui, pc, at, tb, id.with((r, c)), i);
                }
                find_marks(ui, pc, at, &tb.galley);
                if !t.spans.is_empty()
                    && y <= clip.max.y
                    && (y + rh >= clip.min.y || t.span(i).1 > 1)
                {
                    let cell = Rect::from_min_size(pos2(x, y), t.cell_size(i));
                    if cell.intersects(clip) {
                        ui.painter()
                            .rect_stroke(cell, 0.0, stroke, egui::StrokeKind::Middle);
                    }
                }
            }
            x += t.cols[c];
        }
        y += rh;
        if t.spans.is_empty() {
            ui.painter()
                .hline(origin.x..=origin.x + t.total_w, y, stroke);
        }
    }
    prefetch_rows(
        pc.images,
        t,
        origin.y,
        clip.y_range(),
        ui.pixels_per_point(),
    );
    if t.spans.is_empty() {
        ui.painter()
            .hline(origin.x..=origin.x + t.total_w, origin.y, stroke);
        let mut x = origin.x;
        for w in std::iter::once(&0.0).chain(t.cols.iter()) {
            x += w;
            ui.painter().vline(x, origin.y..=origin.y + total_h, stroke);
        }
    }
    if let Some(bar) = bar {
        let y = bar.min.y;
        pc.sticky = None;
        let seen = pc.find_seen;
        pc.find_seen = (pc.cur, 0);
        ui.painter().rect_filled(bar, 0.0, ui.visuals().panel_fill);
        ui.painter().rect_filled(bar, 0.0, st.code_bg);
        let mut x = origin.x;
        for (c, w) in t.cols.iter().enumerate() {
            let Some(tb) = t.cells.get(c) else { break };
            if t.span(c) != (0, 0) {
                let at = pos2(x + TABLE_PAD_X + cell_dx(t, c, tb), y + TABLE_PAD_Y);
                paint_tb(ui, pc, at, tb, id.with(("sticky", c)), c);
                find_marks(ui, pc, at, &tb.galley);
                ui.painter().vline(x, y..=y + head, stroke);
            }
            x += w;
        }
        ui.painter().vline(x, y..=y + head, stroke);
        ui.painter()
            .hline(origin.x..=origin.x + t.total_w, y + head, stroke);
        pc.find_seen = seen;
        pc.sticky = Some(bar);
        if pc.embed.is_none() {
            pc.stuck = Some((pc.cur, bar));
        }
        pc.hits.push((bar, "table-sticky-header".into()));
    }
}

fn caret_spot(
    docp: &Document,
    li: &iron_sheets_app_core::editor::buffer::LineIndex,
    text: &str,
    at: usize,
) -> Option<(usize, std::ops::Range<usize>, usize)> {
    let line = li.line_of(at) as u32;
    let next = docp.blocks.partition_point(|b| b.lines.end <= line);
    let (i, inside) = match docp.blocks.get(next) {
        Some(b) if b.lines.start <= line => (next, true),
        Some(b)
            if next == 0 || b.lines.start - line < line + 1 - docp.blocks[next - 1].lines.end =>
        {
            (next, false)
        }
        _ => (next.wrapping_sub(1), false),
    };
    let start_of = |n: u32| {
        if (n as usize) < li.lines() {
            li.start_of(n as usize)
        } else {
            text.len()
        }
    };
    let (i, src) = chunk_src(docp, text, i, start_of, inside.then_some(at))?;
    let at = match (inside, i == next) {
        (true, _) => at,
        (false, true) => src.start,
        (false, false) => src.start + text[src.clone()].trim_end_matches(['\n', '\r']).len(),
    };
    Some((i, src, at))
}

fn chunk_src(
    docp: &Document,
    text: &str,
    i: usize,
    start_of: impl Fn(u32) -> usize,
    at: Option<usize>,
) -> Option<(usize, std::ops::Range<usize>)> {
    let begin = |b: &Block| {
        let s = start_of(b.lines.start) + b.col as usize;
        text.is_char_boundary(s).then_some(s)
    };
    let follows = |n: &Block, b: &Block| {
        n.continues_line_of(b)
            || (n.spacing == Spacing::None && n.col > 0 && n.lines.start == b.lines.start)
    };
    let src = |k: usize| {
        let b = docp.blocks.get(k)?;
        let e = match docp.blocks.get(k + 1).filter(|n| follows(n, b)) {
            Some(n) => begin(n)?,
            None => start_of(b.lines.end),
        };
        let s = begin(b)?;
        Some((k, s..e.max(s)))
    };
    let (mut k, mut r) = src(i)?;
    while at.is_some_and(|at| at >= r.end)
        && docp
            .blocks
            .get(k + 1)
            .is_some_and(|n| follows(n, &docp.blocks[k]))
    {
        (k, r) = src(k + 1)?;
    }
    Some((k, r))
}

fn hit_rects(
    text: &str,
    b: &iron_sheets_md::model::Block,
    src: std::ops::Range<usize>,
    l: &BlockLayout,
    body: (f32, f32, f32),
    r: &std::ops::Range<usize>,
) -> Vec<Rect> {
    use caret::Mark;
    let at = |k| caret::locate(text, b, src.clone(), l, (body.0, body.1), k);
    match (at(r.start), at(r.end)) {
        (Some(Mark::Caret(a)), Some(Mark::Caret(e))) if (a.top() - e.top()).abs() < 1.0 => {
            vec![Rect::from_min_max(
                a.left_top(),
                pos2(e.left().max(a.left() + 2.0), a.bottom()),
            )]
        }
        (Some(Mark::Caret(a)), Some(Mark::Caret(e))) if e.top() > a.top() => {
            let mut v = vec![
                Rect::from_min_max(a.left_top(), pos2(body.2, a.bottom())),
                Rect::from_min_max(pos2(body.0, e.top()), e.left_bottom()),
            ];
            if e.top() > a.bottom() + 0.5 {
                v.push(Rect::from_min_max(
                    pos2(body.0, a.bottom()),
                    pos2(body.2, e.top()),
                ));
            }
            v
        }
        (Some(Mark::Outline(m)), _) => vec![m],
        (Some(Mark::Path(points)), _) => vec![Rect::from_points(&points)],
        (Some(Mark::Caret(a)), _) => vec![a.expand2(vec2(1.0, 0.0))],
        (None, _) => Vec::new(),
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_caret(
    painter: &egui::Painter,
    color: Color32,
    text: &str,
    b: &iron_sheets_md::model::Block,
    src: std::ops::Range<usize>,
    l: &BlockLayout,
    body: (f32, f32),
    at: usize,
) -> Option<Rect> {
    match caret::locate(text, b, src, l, body, at)? {
        caret::Mark::Caret(r) => {
            painter.rect_filled(r, 0.0, color);
            Some(r)
        }
        caret::Mark::Outline(r) => {
            painter.rect_stroke(
                r,
                3.0,
                egui::Stroke::new(1.5, color),
                egui::StrokeKind::Outside,
            );
            Some(r)
        }
        caret::Mark::Path(points) => {
            let r = Rect::from_points(&points);
            painter.add(egui::Shape::line(points, egui::Stroke::new(2.5, color)));
            Some(r)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_block(
    ui: &mut egui::Ui,
    pc: &mut Pc,
    doc: &Document,
    i: usize,
    top: f32,
    x0: f32,
    col_w: f32,
    l: &BlockLayout,
) {
    if l.height <= 0.0 {
        return;
    }
    let st = pc.style;
    let b = &doc.blocks[i];
    let bottom = top + l.height;
    let right = x0 + col_w;
    let block_rect = Rect::from_min_max(pos2(x0, top), pos2(right, bottom));
    let tab_id = pc.tab_id;
    let lxs = paint_containers(ui, pc, doc, i, top, x0, right, l);
    let mut ty = top;
    for (k, g, col) in &l.titles {
        let x = lxs.get(*k).map_or(x0 + l.indent, |x| x + 12.0);
        if let Some(Container {
            kind:
                ContainerKind::Alert {
                    folded: Some(folded),
                    ..
                },
            ..
        }) = b.containers.get(*k)
        {
            let r = Rect::from_min_size(pos2(x, ty), g.size());
            let rs = ui.interact(
                r,
                ui.scope_id().with(("md-fold", tab_id, i, *k)),
                Sense::click(),
            );
            if rs.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if rs.clicked() {
                pc.toggle = Some((callout_key(b), !folded));
            }
        }
        ui.painter().galley(pos2(x, ty), g.clone(), *col);
        ty += g.size().y + 4.0;
    }
    let bx = x0 + l.indent;
    let by = top + l.head_h;
    let bw = right - bx;
    let id = ui.scope_id().with(("md-body", tab_id, i));
    match &l.body {
        Body::Text { tb, rule_below } => {
            plugin_under(ui, pc, pos2(bx, by));
            paint_tb(ui, pc, pos2(bx, by), tb, id, 0);
            find_marks(ui, pc, pos2(bx, by), &tb.galley);
            if *rule_below {
                let y = by + tb.size().y + 5.0;
                let x = x0 + total_indent(&b.containers, st.body_size);
                ui.painter().hline(x..=right, y, Stroke::new(1.0, st.rule));
            }
        }
        Body::Code {
            galley,
            lang,
            text_w,
            literal_lines,
            ..
        } => {
            let bw = match b.align {
                iron_sheets_md::Align::Center | iron_sheets_md::Align::Right => {
                    bw.min(text_w + 2.0 * CODE_PAD)
                }
                _ => bw,
            };
            paint_code(
                ui,
                pc,
                b,
                i,
                Rect::from_min_size(pos2(bx, by), vec2(bw, l.body_h)),
                galley,
                lang,
                (*text_w, literal_lines),
            );
        }
        Body::Table(t) => {
            let mut dx = 0.0;
            if t.total_w > bw {
                let r = Rect::from_min_size(pos2(bx, by), vec2(bw, l.body_h));
                let mut child =
                    ui.new_child(UiBuilder::new().id_salt(("md-tbl", tab_id, i)).max_rect(r));
                let min = restore_x(pc, i, egui::ScrollArea::horizontal())
                    .id_salt(("md-tbl-sa", tab_id, i))
                    .auto_shrink([false, false])
                    .show(&mut child, |ui| {
                        let (rr, _) =
                            ui.allocate_exact_size(vec2(t.total_w, l.body_h), Sense::hover());
                        paint_table(ui, pc, rr.min, t, id);
                        rr.min
                    })
                    .inner;
                dx = r.min.x - min.x;
            } else {
                paint_table(ui, pc, pos2(bx, by), t, id);
            }
            set_hoff(pc, i, dx, t.cells.len());
        }
        Body::Rule => {
            plugin_under(ui, pc, pos2(bx, by));
            ui.painter()
                .hline(bx..=right, by + 5.0, Stroke::new(1.5, st.rule));
        }
        Body::Math { bm, w, h, err } => {
            plugin_under(ui, pc, pos2(bx, by));
            let ctx = ui.ctx().clone();
            let t = math_texture(pc.textures, &ctx, bm);
            pc.painted += 1;
            let r = pixel_snap(
                Rect::from_min_size(select::math_min(bx, by), vec2(*w, *h)),
                ctx.pixels_per_point(),
            );
            if let (Some((lo, hi)), None, false) = (pc.sel, &pc.embed, bm.glyphs.is_empty())
                && let Some(sr) = select::seg_range(lo, hi, i, 0)
            {
                let n = bm.glyphs.len();
                for g in select::glyph_rects(bm, r.min, *w)
                    .take(sr.end.min(n))
                    .skip(sr.start)
                {
                    ui.painter().rect_filled(g.expand(1.0), 1.0, pc.sel_color);
                }
            }
            ui.painter().image(
                t,
                r,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            math_kind(ui, pc, r, bm, true);
            let hover = (pc.embed.is_none() && ui.rect_contains_pointer(r))
                .then(|| ui.input(|i| i.pointer.hover_pos()))
                .flatten();
            for g in select::glyph_rects(bm, r.min, *w) {
                if hover.is_some_and(|p| g.contains(p)) {
                    ctx.set_cursor_icon(CursorIcon::Text);
                }
                pc.hits.push((g, "math-glyph".into()));
            }
            if let Some(e) = err {
                let x = bx.min(right - e.line.size().x).max(x0);
                let limit = bottom + gap_below(pc, doc, i);
                let id = id.with("math-err");
                held_error(ui, pc, e, (x, r, limit), "math-error", id);
            }
        }
        Body::Embed(e) => {
            let (tid, ok, outer) = (pc.tab_id, pc.text_ok, pc.embed.take());
            if outer.is_none() {
                let host = pc.cur;
                pc.embed_hoff.retain(|k, _| k.0 != host);
            }
            pc.tab_id = tid.rotate_left(13) ^ (i as u64 + 1);
            pc.text_ok = false;
            pc.embed = Some(e.path.clone());
            paint_embed(
                ui,
                pc,
                e,
                Rect::from_min_size(pos2(bx, by), vec2(bw, l.body_h)),
                id,
            );
            (pc.tab_id, pc.text_ok, pc.embed) = (tid, ok, outer);
        }
        Body::Remote(r) => {
            let rect = Rect::from_min_size(pos2(bx, by), r.size);
            ui.painter().rect(
                rect,
                4.0,
                st.code_bg,
                Stroke::new(1.0, st.rule),
                egui::StrokeKind::Inside,
            );
            plugin_under(ui, pc, pos2(bx, by));
            if let Some(g) = &r.after {
                ui.painter()
                    .galley(pos2(bx, rect.bottom() + 8.0), g.clone(), st.text);
            }
            #[cfg(all(feature = "webview", any(windows, target_os = "linux")))]
            if let Some(w) = pc.inline
                && w.allows(pc.note(), &r.url, pc.embed.is_some())
            {
                let note = pc.note().to_path_buf();
                w.show(ui, rect, &note, &r.url, pc.cmds);
                pc.hits.push((rect, "remote-page".into()));
                return;
            }
            let g = r.label.size();
            let top = rect.center().y - (g.y + 32.0) / 2.0;
            ui.painter().galley(
                pos2(rect.center().x - g.x / 2.0, top),
                r.label.clone(),
                st.text,
            );
            #[cfg(all(feature = "webview", any(windows, target_os = "linux")))]
            let outside = pc.web_tabs && pc.inline.is_none();
            #[cfg(not(all(feature = "webview", any(windows, target_os = "linux"))))]
            let outside = false;
            let (label, width) = if outside {
                (tr("Open in system browser"), 200.0)
            } else if pc.web_tabs {
                (tr("Load"), 80.0)
            } else {
                (tr("Open in browser"), 160.0)
            };
            let br =
                Rect::from_center_size(pos2(rect.center().x, top + g.y + 18.0), vec2(width, 24.0));
            let load = ui.put(br, egui::Button::new(label)).on_hover_text(&r.url);
            if load.clicked() {
                pc.cmds.push(if outside {
                    Command::OpenUrl(r.url.clone())
                } else {
                    Command::LoadRemote {
                        url: r.url.clone(),
                        from: pc.note().to_path_buf(),
                    }
                });
            }
            pc.hits.push((rect, "remote".into()));
        }
        Body::RemoteImage {
            url,
            alt,
            size,
            look,
        } => {
            let rect = Rect::from_min_size(pos2(bx, by), *size);
            plugin_under(ui, pc, pos2(bx, by));
            let (id, note) = (id.with("remote-image"), pc.note().to_path_buf());
            let asked = remote::paint(ui, rect, id, (look, url, alt), &note);
            pc.cmds.extend(asked);
            pc.hits.push((rect, "remote-image".into()));
        }
        Body::Diagram(d) => {
            paint_diagram(ui, pc, d, (pos2(bx, by), b.lines.start + 1), id);
            if let Some(e) = &d.held {
                let pic = Rect::from_min_size(pos2(bx + d.dx, by + d.bar), d.size);
                let limit = if d.asks.is_empty() && d.err.is_none() {
                    bottom + gap_below(pc, doc, i)
                } else {
                    pic.bottom()
                };
                let id = id.with("diagram-err");
                held_error(ui, pc, e, (bx, pic, limit), "diagram-error", id);
            }
        }
        #[cfg(feature = "excalidraw")]
        Body::Excalidraw(e) => paint_excalidraw(ui, pc, e, pos2(bx, by), id),
        #[cfg(feature = "pdf-view")]
        Body::Pdf(p) => paint_pdf(ui, pc, p, pos2(bx, by), id),
        Body::Image { path, size } => {
            let mut r = Rect::from_min_size(pos2(bx, by), *size);
            pc.images.hint(path, r.width() * ui.pixels_per_point());
            let mut grip = None;
            if pc.text_ok && pc.embed.is_none() && matches!(b.kind, BlockKind::Image { .. }) {
                let g = crate::image_grip::grip(ui, r, x0 + col_w - bx, ("preview", i));
                (r, grip) = (g.shown, g.paint);
                if let Some(size) = g.done {
                    resize_image(pc, b, size);
                }
            }
            match pc.images.texture(path) {
                Some(t) => {
                    ui.painter().image(
                        t.id(),
                        r,
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    pc.hits.push((r, "image".into()));
                    if let Some(w) = view_buttons(ui, pc, r, id.with("img")) {
                        pc.view_image = Some((path.clone(), w));
                    }
                }
                None => {
                    ui.painter().rect_filled(r, 2.0, st.code_bg);
                }
            }
            if let Some(g) = grip {
                crate::image_grip::paint(ui.painter(), g);
            }
        }
    }
    plugin_under_at(ui, pc, pos2(bx, by), 0.35);
    if let Some((lo, hi)) = pc.sel {
        if pc.embed.is_none()
            && i >= lo.blk
            && i <= hi.blk
            && !matches!(
                l.body,
                Body::Text { .. }
                    | Body::Code { .. }
                    | Body::Table(_)
                    | Body::Diagram(_)
                    | Body::Embed(_)
            )
            && select::math_of(l).is_none()
        {
            ui.painter()
                .rect_filled(block_rect, 2.0, pc.sel_color.gamma_multiply(0.5));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_containers(
    ui: &mut egui::Ui,
    pc: &mut Pc,
    doc: &Document,
    i: usize,
    top: f32,
    x0: f32,
    right: f32,
    l: &BlockLayout,
) -> Vec<f32> {
    let st = pc.style;
    let b = &doc.blocks[i];
    let bottom = top + l.height;
    let gap_before = gap_at(doc, i, st.body_size, ui.pixels_per_point());
    let mut lx = x0;
    let mut lxs = Vec::with_capacity(b.containers.len());
    let mut list_depth = 0;
    let yc = top + l.head_h + l.first_line_h / 2.0;
    let e = em(st.body_size);
    let fs = first_size(b, st.body_size);
    let m = em(fs);
    for (k, c) in b.containers.iter().enumerate() {
        lxs.push(lx);
        let ind = container_indent(c, st.body_size);
        let up = i > 0 && doc.blocks[i - 1].containers.iter().any(|p| p.id == c.id);
        let ytop = if up { top - gap_before } else { top };
        match &c.kind {
            ContainerKind::Quote => {
                ui.painter().rect_filled(
                    Rect::from_min_max(pos2(lx + 3.0 * e, ytop), pos2(lx + 6.0 * e, bottom)),
                    0.0,
                    st.quote_bar,
                );
            }
            ContainerKind::Alert {
                kind: AlertKind::Details,
                ..
            } => {}
            ContainerKind::Alert { kind, .. } => {
                let col = alert_color(kind, st.dark);
                ui.painter().rect_filled(
                    Rect::from_min_max(pos2(lx, ytop), pos2(right, bottom)),
                    0.0,
                    col.gamma_multiply(0.08),
                );
                ui.painter().rect_filled(
                    Rect::from_min_max(pos2(lx, ytop), pos2(lx + 3.0 * e, bottom)),
                    0.0,
                    col,
                );
            }
            ContainerKind::ListItem {
                ordered,
                bullet,
                task,
                ..
            } => {
                if c.first {
                    let mx = lx + ind - 11.0 * e;
                    if let Some(t) = task {
                        let r = Rect::from_center_size(
                            pos2(lx + ind - 6.0 * e - 7.0 * m, yc),
                            vec2(14.0, 14.0) * m,
                        );
                        let id = ui.scope_id().with(("md-task", pc.tab_id, i, k));
                        let text = match &l.body {
                            Body::Text { tb, .. } => tb.galley.text(),
                            _ => "",
                        };
                        paint_task_box(ui, pc, r, id, *t, text);
                    } else if let Some(n) = ordered {
                        let font = |size| egui::FontId::new(size, crate::theme::families().preview);
                        let (label, room) = (format!("{n}."), ind - 6.0 * e);
                        let mut g = ui
                            .painter()
                            .layout_no_wrap(label.clone(), font(fs), st.text);
                        if g.size().x > room {
                            let fit = fs * room / g.size().x;
                            g = ui.painter().layout_no_wrap(label, font(fit), st.text);
                        }
                        let at = pos2(lx + ind - 6.0 * e - g.size().x, yc - g.size().y / 2.0);
                        ui.painter().galley(at, g, st.text);
                    } else {
                        paint_bullet(ui, pos2(mx, yc), m, *bullet, list_depth % 2 == 0, st.text);
                    }
                }
                list_depth += 1;
            }
            ContainerKind::Footnote { label, number } => {
                if c.first {
                    let r = Rect::from_min_max(pos2(lx, ytop), pos2(lx + ind - 4.0 * e, bottom));
                    paint_note_number(ui, pc, r, yc, (i, k), (label, *number));
                }
            }
        }
        lx += ind;
    }
    lxs
}

fn paint_bullet(ui: &egui::Ui, c: Pos2, m: f32, bullet: u8, filled: bool, color: Color32) {
    let (fill, stroke) = if filled {
        (color, Stroke::NONE)
    } else {
        (Color32::TRANSPARENT, Stroke::new(m, color))
    };
    let p = ui.painter();
    match bullet {
        b'*' => {
            let r = Rect::from_center_size(c, vec2(4.4, 4.4) * m);
            p.rect(r, 0.0, fill, stroke, egui::StrokeKind::Middle);
        }
        b'+' => {
            let d = 3.2 * m;
            let pts = vec![
                c - vec2(0.0, d),
                c + vec2(d, 0.0),
                c + vec2(0.0, d),
                c - vec2(d, 0.0),
            ];
            p.add(egui::Shape::convex_polygon(pts, fill, stroke));
        }
        _ if filled => {
            p.circle_filled(c, 2.5 * m, color);
        }
        _ => {
            p.circle_stroke(c, 2.5 * m, stroke);
        }
    }
}

fn paint_note_number(
    ui: &mut egui::Ui,
    pc: &mut Pc,
    room: Rect,
    yc: f32,
    at: (usize, usize),
    (label, number): (&str, Option<u32>),
) {
    let st = pc.style;
    let color = number.map_or(st.text, |_| st.link);
    let mut job = egui::text::LayoutJob::simple_singleline(
        number.map_or_else(|| label.to_string(), |n| format!("{n}.")),
        egui::FontId::new(st.body_size * 0.85, crate::theme::families().preview),
        color,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(room.width());
    let g = ui.painter().layout_job(job);
    let r = Rect::from_min_size(pos2(room.left(), yc - g.size().y / 2.0), g.size());
    pc.hits.push((r, format!("note-number:{}", g.text())));
    ui.painter().galley(r.min, g, color);
    let id = ui.scope_id().with(("md-note", pc.tab_id, at));
    if number.is_none() {
        ui.interact(r, id, Sense::hover())
            .on_hover_text(fill(tr("Footnote {name}"), &[("name", label)]));
        return;
    }
    let rs = ui.interact(r, id, Sense::click());
    rs.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, tr("Back to the text")));
    crate::theme::focus_ring(ui, r.expand(2.0), &rs);
    let rs = rs
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tr("Back to the text"));
    if rs.clicked() {
        let used = pc.doc.blocks.iter().position(|b| {
            embed::any_inlines(b, |t| {
                (t.links.iter()).any(|l| matches!(&l.target, LinkTarget::Footnote(n) if n == label))
            })
        });
        if let Some(i) = used {
            show_block(pc, i, false);
        }
    }
}

fn paint_task_box(ui: &mut egui::Ui, pc: &mut Pc, r: Rect, id: Id, t: Task, text: &str) {
    let st = pc.style;
    let rs = ui.interact(r, id, Sense::click());
    rs.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, pc.text_ok, t.checked, text.trim())
    });
    let m = r.height() / 14.0;
    let fill = if t.checked {
        st.link
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect(
        r,
        3.0 * m,
        fill,
        Stroke::new(1.2 * m, if rs.hovered() { st.link } else { st.text }),
        egui::StrokeKind::Inside,
    );
    if t.checked {
        let s = Stroke::new(1.8 * m, Color32::WHITE);
        let c0 = r.center();
        ui.painter()
            .line_segment([c0 + vec2(-3.5, 0.0) * m, c0 + vec2(-1.0, 3.0) * m], s);
        ui.painter()
            .line_segment([c0 + vec2(-1.0, 3.0) * m, c0 + vec2(4.0, -3.5) * m], s);
    }
    crate::theme::focus_ring(ui, r.expand(3.0), &rs);
    pc.hits.push((r, format!("task:{}", t.offset)));
    if rs.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if rs.clicked() && pc.text_ok {
        if let Some(op) = iron_sheets_md::edit::toggle_task(pc.text, t.offset as usize) {
            pc.cmds.push(Command::ApplyEdit {
                path: pc.path.to_path_buf(),
                range: op.range,
                insert: op.insert,
                select: None,
            });
        }
    }
}

fn resize_image(pc: &mut Pc, b: &iron_sheets_md::model::Block, size: egui::Vec2) {
    use iron_sheets_app_core::editor::transaction::{Edit, Origin, Transaction};
    let start = |n| crate::command::nth_line_start(pc.text, n);
    let line = start(b.lines.start)..start(b.lines.end);
    let (w, h) = crate::image_grip::px(size);
    if let Some((range, insert)) = iron_sheets_md::live::image_resize_at(pc.text, line, w, h) {
        pc.cmds.push(Command::Apply(
            pc.path.to_path_buf(),
            Transaction {
                edits: vec![Edit { range, insert }],
                select: None,
                origin: Origin::Command,
            },
        ));
    }
}

fn restore_x(pc: &mut Pc, i: usize, area: egui::ScrollArea) -> egui::ScrollArea {
    if pc.embed.is_some() {
        return area;
    }
    match pc.pending_x.remove(&i) {
        Some(x) => area.horizontal_scroll_offset(x),
        None => area,
    }
}

fn set_hoff(pc: &mut Pc, i: usize, dx: f32, segs: usize) {
    if pc.embed.is_some() {
        let key = (pc.cur, pc.seg_off);
        if dx == 0.0 {
            pc.embed_hoff.remove(&key);
        } else {
            pc.embed_hoff.insert(key, (dx, segs));
        }
        return;
    }
    if dx == 0.0 {
        pc.hoff.remove(&i);
    } else {
        pc.hoff.insert(i, dx);
    }
}

const SPLIT_LINE_MAX: usize = 4096;

fn paint_code_text(ui: &egui::Ui, pos: Pos2, galley: &Arc<Galley>, lines: &[usize]) {
    if lines.is_empty() {
        ui.painter()
            .galley(pos, galley.clone(), Color32::PLACEHOLDER);
        return;
    }
    let clip = ui.clip_rect();
    let rows = &galley.rows;
    let a = rows.partition_point(|r| pos.y + r.rect().max.y < clip.min.y);
    let b = rows.partition_point(|r| pos.y + r.pos.y <= clip.max.y);
    let job = &galley.job;
    for k in a..b.min(lines.len()) {
        let start = lines[k];
        let end = lines.get(k + 1).map_or(job.text.len(), |e| e - 1);
        let mut line = egui::text::LayoutJob::default();
        line.wrap.max_width = f32::INFINITY;
        let first = job
            .sections
            .partition_point(|s| s.byte_range.end.0 <= start);
        for sec in job.sections[first..]
            .iter()
            .take_while(|s| s.byte_range.start.0 < end)
        {
            let r = sec.byte_range.start.0.max(start)..sec.byte_range.end.0.min(end);
            if let Some(t) = job.text.get(r) {
                layout::append_code(&mut line, t, &sec.format, end - start <= SPLIT_LINE_MAX);
            }
        }
        let g = layout_job(ui.ctx(), line);
        ui.painter()
            .galley(pos + vec2(0.0, rows[k].pos.y), g, Color32::PLACEHOLDER);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_code(
    ui: &mut egui::Ui,
    pc: &mut Pc,
    b: &Block,
    i: usize,
    r: Rect,
    galley: &Arc<Galley>,
    lang: &str,
    (text_w, lines): (f32, &[usize]),
) {
    let st = pc.style;
    let (tab_id, bw, body_h) = (pc.tab_id, r.width(), r.height());
    ui.painter().rect_filled(r, 4.0, st.code_bg);
    let mut dx = 0.0;
    if text_w + 2.0 * CODE_PAD > bw {
        let mut child = ui.new_child(UiBuilder::new().id_salt(("md-code", tab_id, i)).max_rect(r));
        let min = restore_x(pc, i, egui::ScrollArea::horizontal())
            .id_salt(("md-code-sa", tab_id, i))
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                let (rr, _) =
                    ui.allocate_exact_size(vec2(text_w + 2.0 * CODE_PAD, body_h), Sense::hover());
                plugin_under(ui, pc, rr.min);
                let at = rr.min + vec2(CODE_PAD, CODE_PAD);
                code_selection(ui, pc, at, galley);
                paint_code_text(ui, at, galley, lines);
                find_marks(ui, pc, at, galley);
                rr.min
            })
            .inner;
        dx = r.min.x - min.x;
    } else {
        plugin_under(ui, pc, r.min);
        let at = r.min + vec2(CODE_PAD, CODE_PAD);
        code_selection(ui, pc, at, galley);
        paint_code_text(ui, at, galley, lines);
        find_marks(ui, pc, at, galley);
    }
    set_hoff(pc, i, dx, 1);
    let copy_id = ui.scope_id().with(("md-code-copy", pc.tab_id, i));
    let just_copied = pc
        .copied
        .is_some_and(|(c, t)| c == copy_id && t.elapsed() < COPIED_FOR);
    let copy_btn = (ui.rect_contains_pointer(r) || just_copied)
        .then(|| copy_button(ui, pc, r, copy_id, just_copied, b));
    let lang_x = r.max.x - 6.0 - if copy_btn.is_some() { COPY_W } else { 0.0 };
    if !lang.is_empty() && text_w + 2.0 * CODE_PAD + 60.0 < bw {
        ui.painter().text(
            pos2(lang_x, r.min.y + 2.0),
            Align2::RIGHT_TOP,
            lang,
            egui::FontId::proportional(10.5),
            st.rule,
        );
    }
    if ui.rect_contains_pointer(r) && !copy_btn.unwrap_or(false) {
        ui.ctx().set_cursor_icon(CursorIcon::Text);
    }
}

fn gap_below(pc: &Pc, doc: &Document, i: usize) -> f32 {
    let size = pc.style.body_size;
    if i + 1 < doc.blocks.len() {
        layout::gap_at(doc, i + 1, size, 1.0)
    } else {
        layout::gap(iron_sheets_md::Spacing::Normal, size)
    }
}

fn held_error(
    ui: &egui::Ui,
    pc: &mut Pc,
    e: &layout::HeldErr,
    (x, content, limit): (f32, Rect, f32),
    hit: &str,
    id: Id,
) {
    let (size, below) = (e.line.size(), content.bottom());
    let mut r = Rect::from_min_size(pos2(x, below.min(limit - size.y)), size);
    if r.top() < below - 6.0 {
        r = error_badge(ui.painter(), content, size.y);
    } else {
        if r.top() < below - 3.0 {
            let fill = match pc.embed {
                Some(_) => pc.style.code_bg,
                None => ui.visuals().panel_fill,
            };
            ui.painter().rect_filled(r, 0.0, fill);
        }
        ui.painter()
            .galley(r.min, e.line.clone(), layout::ERROR_RED);
    }
    pc.hits.push((r, hit.into()));
    ui.interact(r, id, Sense::hover()).on_hover_text(&*e.full);
}

fn paint_diagram(
    ui: &mut egui::Ui,
    pc: &mut Pc,
    d: &DiagramBody,
    (at, first_line): (Pos2, u32),
    id: Id,
) {
    let at = at + vec2(d.dx, 0.0);
    let r = Rect::from_min_size(at, d.size + vec2(0.0, d.bar));
    let pic = Rect::from_min_max(at + vec2(0.0, d.bar), r.max);
    let mut tex = pc
        .images
        .tiles(&d.path)
        .or_else(|| same_shape(pc.images, d.slot, d.size));
    let (here, px) = ((d.slot, 0), pic.width() * ui.ctx().pixels_per_point());
    if ui.clip_rect().intersects(pic) {
        tex = pc.images.play(here, &d.path, tex, px, ui.ctx());
    }
    match (pc.images.zoom_poses(here, &d.path, pic, ui.ctx()), tex) {
        (Some(zoom), tex) => play::paint_zoom(ui.painter(), pic, &zoom, tex.as_ref()),
        (None, Some(t)) => t.paint(ui.painter(), pic),
        (None, None) => {
            ui.painter().rect_filled(pic, 2.0, pc.style.code_bg);
            pc.hits.push((pic, "diagram-blank".into()));
        }
    }
    plugin_under_at(ui, pc, at, 0.35);
    if d.bar > 0.0
        && let Some(state) = pc.images.bar(d.slot, &d.path)
    {
        let bar = Rect::from_min_max(at, pos2(r.max.x.max(at.x + d.bar * 6.0), pic.min.y));
        let look = play::Look {
            text: pc.style.text,
            fill: pc.style.rule,
        };
        if let Some(a) = play::bar(ui, bar, &state, id, &look, pc.hits) {
            pc.images.act(d.slot, &state, a);
            ui.ctx().request_repaint();
        }
    }
    pc.hits.push((r, "diagram".into()));
    for (k, s) in d.spots.iter().enumerate() {
        if let Some(tip) = s.link.as_ref().and_then(|_| diagram::spot_tip(s)) {
            let area = s.rect.translate(r.min.to_vec2());
            let rs = ui.interact(area, id.with(("diagram-spot", k)), Sense::click());
            rs.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, &tip));
            if rs.has_focus() {
                ui.painter().rect_stroke(
                    area,
                    2.0,
                    ui.visuals().selection.stroke,
                    egui::StrokeKind::Outside,
                );
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    follow_spot(ui, pc, d, s);
                }
            }
        }
    }
    let sel_color = pc.sel_color;
    pc.sel_color = sel_color.gamma_multiply(0.4);
    for (sh, k) in &d.shapes {
        let sh = sh.translate(r.min.to_vec2());
        let resp = ui
            .interact(sh, id.with(("diagram-node", *k)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        pc.hits.push((sh, "diagram-node".into()));
        if let Some(l) = d.texts[*k].1.links.first() {
            if resp.clicked() || resp.middle_clicked() {
                click_link(
                    pc,
                    l,
                    ui.input(|i| i.modifiers.command) || resp.middle_clicked(),
                );
            }
        }
    }
    for (k, (p, tb)) in d.texts.iter().enumerate() {
        pc.hits.push((
            Rect::from_min_size(r.min + *p, tb.size()),
            "diagram-text".into(),
        ));
        paint_tb(ui, pc, r.min + *p, tb, id.with(("diagram", k)), k);
    }
    pc.sel_color = sel_color;
    if pc.text_ok && pc.embed.is_none() {
        diagram_edges(ui, pc, d, r, first_line);
    }
    diagram_spots(ui, pc, d, r, first_line);
    let mut y = r.max.y + 4.0;
    if let Some(g) = &d.err {
        ui.painter()
            .galley(pos2(at.x, y), g.clone(), Color32::PLACEHOLDER);
        y += g.size().y + 4.0;
    }
    let sel = pc.sel.take();
    for (k, tb) in d.asks.iter().enumerate() {
        let p = pos2(at.x, y);
        pc.hits
            .push((Rect::from_min_size(p, tb.size()), "diagram-ask".into()));
        paint_tb(ui, pc, p, tb, id.with(("diagram-ask", k)), 0);
        for l in &tb.links {
            if let LinkAction::Remote { url, look } = &l.action {
                let load = look.auto_load(url, pc.note());
                pc.cmds.extend(load);
            }
        }
        y += tb.size().y + 4.0;
    }
    pc.sel = sel;
    if let Some(w) = view_buttons(ui, pc, pic, id) {
        pc.open_diagram = Some((d.slot, w));
    }
}

fn follow_spot(ui: &egui::Ui, pc: &mut Pc, d: &DiagramBody, s: &mermaid::Spot) {
    match &s.link {
        Some(mermaid::Link::Board(b)) => {
            let rect = s.rect.translate(vec2(0.0, -d.bar));
            let portal = diagram::portal(rect, d.size);
            pc.images.follow((d.slot, 0), &d.path, b, portal, ui.ctx());
            ui.ctx().request_repaint();
        }
        Some(l) => {
            if let Some(l) = diagram::link_span(l) {
                click_link(pc, &l, ui.input(|i| i.modifiers.command));
            }
        }
        None => {}
    }
}

fn diagram_spots(ui: &egui::Ui, pc: &mut Pc, d: &DiagramBody, r: Rect, first_line: u32) {
    const NEAR: f32 = 6.0;
    if d.spots.is_empty() {
        return;
    }
    for s in &d.spots {
        let kind = if s.link.is_some() { "link" } else { "spot" };
        pc.hits.push((
            s.rect.translate(r.min.to_vec2()),
            format!("diagram-{kind}:{}", s.tip),
        ));
    }
    let Some(p) = over_picture(ui, d, r) else {
        return;
    };
    let on_text = d
        .texts
        .iter()
        .any(|(o, tb)| Rect::from_min_size(r.min + *o, tb.size()).contains(p));
    let Some(k) = diagram::spot_at(&d.spots, p - r.min.to_vec2(), NEAR, on_text) else {
        return;
    };
    let s = &d.spots[k];
    if s.link.is_some() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        if s.route.is_empty() {
            ui.painter().rect_stroke(
                s.rect.translate(r.min.to_vec2()),
                2.0,
                Stroke::new(2.0, pc.style.link.gamma_multiply(0.8)),
                egui::StrokeKind::Outside,
            );
        }
    }
    if let Some(tip) = diagram::spot_tip(s) {
        let layer = ui.layer_id();
        let id = ui.scope_id().with(("diagram-tip", d.slot, k));
        egui::Tooltip::always_open(ui.ctx().clone(), layer, id, egui::PopupAnchor::Pointer).show(
            |ui| {
                crate::theme::tip_label(ui, tip);
            },
        );
    }
    if ui.input(|i| i.pointer.primary_clicked() && !i.modifiers.shift) {
        if s.link.is_some() {
            follow_spot(ui, pc, d, s);
        } else if let Some(line) = s.line
            && !on_text
            && s.route.is_empty()
            && pc.text_ok
            && pc.embed.is_none()
        {
            pc.cmds.push(Command::ScrollToLine(first_line + line));
        }
    }
}

fn diagram_edges(ui: &egui::Ui, pc: &mut Pc, d: &DiagramBody, r: Rect, first_line: u32) {
    const NEAR: f32 = 6.0;
    let path =
        |e: &DiagramEdge| -> Vec<Pos2> { e.points.iter().map(|p| r.min + p.to_vec2()).collect() };
    for e in &d.edges {
        if let Some(m) = diagram::path_middle(&path(e)) {
            pc.hits.push((
                Rect::from_center_size(m, vec2(2.0, 2.0)),
                format!("diagram-edge:{}", first_line + e.line),
            ));
        }
    }
    let Some(p) = over_picture(ui, d, r) else {
        return;
    };
    let on_text = d
        .shapes
        .iter()
        .any(|(s, _)| s.translate(r.min.to_vec2()).contains(p))
        || d.texts
            .iter()
            .any(|(o, tb)| Rect::from_min_size(r.min + *o, tb.size()).contains(p));
    let hit = d
        .edges
        .iter()
        .map(|e| (diagram::near_path(&path(e), p), e))
        .filter(|(dist, _)| *dist <= NEAR)
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let Some((_, e)) = hit.filter(|_| !on_text) else {
        return;
    };
    let linked = d
        .spots
        .iter()
        .any(|s| s.link.is_some() && s.route == e.points);
    ui.painter().add(egui::Shape::line(
        path(e),
        Stroke::new(3.0, pc.style.link.gamma_multiply(0.8)),
    ));
    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    if !linked && ui.input(|i| i.pointer.primary_clicked() && !i.modifiers.any()) {
        pc.cmds.push(Command::ScrollToLine(first_line + e.line));
    }
}

fn same_shape(
    images: &mut ImageCache,
    slot: u64,
    size: egui::Vec2,
) -> Option<crate::tiles::Tiled<egui::TextureHandle>> {
    let p = images.slot_path(slot)?;
    let t = images.tiles(&p)?;
    let [w, h] = t.size.map(|v| v as f32);
    let ratio = (w / h.max(1.0)) / (size.x / size.y.max(1.0));
    ((ratio - 1.0).abs() < 0.02).then_some(t)
}

#[cfg(feature = "excalidraw")]
fn paint_excalidraw(ui: &mut egui::Ui, pc: &mut Pc, e: &ExcalidrawBody, at: Pos2, id: Id) {
    let (bx, by) = (at.x, at.y);
    let r = Rect::from_min_size(at, e.size);
    if e.size.y > 0.0 {
        let tex = pc
            .images
            .tiles(&e.path)
            .or_else(|| same_shape(pc.images, e.slot, e.size));
        match tex {
            Some(t) => {
                pc.painted += 1;
                t.paint(ui.painter(), r);
            }
            None => {
                ui.painter().rect_filled(r, 4.0, pc.style.code_bg);
            }
        }
    }
    if let Some(g) = &e.err {
        let ey = if e.size.y > 0.0 {
            by + e.size.y + 4.0
        } else {
            by + 4.0
        };
        ui.painter()
            .galley(pos2(bx, ey), g.clone(), Color32::PLACEHOLDER);
    }
    let click_r = if e.size.y > 0.0 {
        r
    } else if let Some(g) = &e.err {
        Rect::from_min_size(pos2(bx, by), vec2(g.size().x.max(120.0), g.size().y + 8.0))
    } else {
        r
    };
    pc.hits.push((click_r, "excalidraw".into()));
    let resp = ui
        .interact(click_r, id.with("excalidraw"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tr("Click to open Excalidraw drawing"));
    if resp.clicked() || resp.middle_clicked() {
        let new_tab = ui.input(|i| i.modifiers.command) || resp.middle_clicked();
        pc.cmds.push(Command::OpenPath {
            path: e.target.clone(),
            new_tab,
            line: None,
        });
    }
}

#[cfg(feature = "pdf-view")]
fn paint_pdf(ui: &mut egui::Ui, pc: &mut Pc, p: &PdfBody, mut at: Pos2, id: Id) {
    if let Some((title, key)) = &p.title {
        let sel = pc.sel.take();
        paint_tb(ui, pc, at, title, id.with("title"), 0);
        pc.sel = sel;
        let th = title.size().y;
        let row = Rect::from_min_max(at + vec2(th * 1.2, 0.0), at + title.size());
        pc.hits
            .push((row, format!("pdf-embed-title:{}", title.galley.text())));
        let resp = ui
            .interact(row, id.with("pdf-title"), Sense::hover())
            .on_hover_text(tr("Ctrl+click to open"));
        if let Some(new_tab) = ctrl_open(ui, &resp) {
            pc.cmds.push(Command::OpenPdf {
                path: p.path.clone(),
                page: Some(p.page_1based),
                selection: p.selection,
                new_tab,
            });
        }
        let open = !(p.size.y == 0.0 && p.err.is_none());
        let arrow = Rect::from_min_size(at, vec2(th * 1.2, th));
        fold_toggle(ui, pc, arrow, id, (*key, &p.path, open));
        at.y += th + 4.0;
        if !open {
            return;
        }
    }
    let (bx, by) = (at.x, at.y);
    let r = Rect::from_min_size(at, p.size);
    if p.size.y > 0.0 {
        let bg = if p.invert {
            Color32::from_rgb(20, 20, 20)
        } else {
            Color32::WHITE
        };
        match &p.texture {
            Some(t) => {
                pc.painted += 1;
                ui.painter().rect_filled(r, 2.0, bg);
                ui.painter().image(
                    t.id(),
                    r,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            None => {
                let fill = crate::skeleton::fill(ui, false);
                ui.painter().rect_filled(r, 2.0, pc.style.code_bg);
                crate::skeleton::text_rows(
                    ui,
                    r,
                    r.left() + p.size.x * 0.1,
                    p.size.x * 0.8,
                    14.0,
                    fill,
                );
            }
        }
        ui.painter().rect_stroke(
            r,
            2.0,
            ui.visuals().widgets.noninteractive.bg_stroke,
            egui::StrokeKind::Outside,
        );
    }
    if let Some(g) = &p.err {
        let ey = if p.size.y > 0.0 {
            by + p.size.y + 4.0
        } else {
            by + 4.0
        };
        ui.painter()
            .galley(pos2(bx, ey), g.clone(), Color32::PLACEHOLDER);
    }
    let click_r = if p.size.y > 0.0 {
        r
    } else if let Some(g) = &p.err {
        Rect::from_min_size(pos2(bx, by), vec2(g.size().x.max(120.0), g.size().y + 8.0))
    } else {
        r
    };
    pc.hits.push((click_r, "pdf-embed".into()));
    let resp = ui
        .interact(click_r, id.with("pdf-embed"), Sense::hover())
        .on_hover_text(tr("Ctrl+click to open"));
    if let Some(new_tab) = ctrl_open(ui, &resp) {
        pc.cmds.push(Command::OpenPdf {
            path: p.path.clone(),
            page: Some(p.page_1based),
            selection: p.selection,
            new_tab,
        });
    }
}

#[cfg(feature = "pdf-view")]
pub(crate) fn ctrl_open(ui: &egui::Ui, resp: &egui::Response) -> Option<bool> {
    let on_top = ui
        .input(|i| i.pointer.interact_pos())
        .is_some_and(|p| ui.ctx().layer_id_at(p) == Some(resp.layer_id));
    if !resp.contains_pointer() || !on_top {
        return None;
    }
    let (cmd, shift, click, middle) = ui.input(|i| {
        (
            i.modifiers.command,
            i.modifiers.shift,
            i.pointer.primary_clicked(),
            i.pointer.button_clicked(egui::PointerButton::Middle),
        )
    });
    if cmd {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    ((cmd && click) || middle).then_some(shift || middle)
}

fn heading_fold(
    ui: &egui::Ui,
    pc: &mut Pc,
    d: &iron_sheets_app_core::docs::Doc,
    b: &Block,
    l: &BlockLayout,
    (top, x0, col_w): (f32, f32, f32),
) {
    use crate::editor::fold::{FOLD_W, arrow, clicked, ellipsis};
    use iron_sheets_app_core::fold::{FoldOp, has_body};
    let (BlockKind::Heading { .. }, true, Body::Text { tb, .. }) =
        (&b.kind, b.containers.is_empty(), &l.body)
    else {
        return;
    };
    let Some(li) = d.current_lines() else {
        return;
    };
    let text = d.text.as_str();
    let head = li.start_of(b.lines.start as usize).min(text.len());
    let (Some(row), Some(last)) = (tb.galley.rows.first(), tb.galley.rows.last()) else {
        return;
    };
    let by = top + l.head_h;
    let toggle = Rect::from_min_size(
        pos2(x0 - FOLD_W - 4.0, by + row.min_y()),
        vec2(FOLD_W, row.height()),
    );
    let block = Rect::from_min_max(pos2(toggle.left(), top), pos2(x0 + col_w, top + l.height));
    let folded = d.folds.shows_folded(text, d.version, head);
    if !folded
        && !(ui.rect_contains_pointer(block)
            && has_body(text, head)
            && d.folds.is_heading(text, d.version, head))
    {
        return;
    }
    let painter = ui.painter();
    let weak = ui.visuals().weak_text_color();
    let hot = ui.rect_contains_pointer(toggle);
    arrow(
        painter,
        toggle,
        !folded,
        if hot {
            ui.visuals().strong_text_color()
        } else {
            weak
        },
    );
    let id = ui.scope_id().with(("md-heading-fold", head));
    let mut hit = clicked(ui, toggle, id, folded);
    pc.hits.push((toggle, "heading-fold".into()));
    if folded {
        let at = pos2(
            x0 + l.indent + last.pos.x + last.size.x + 6.0,
            by + last.min_y(),
        );
        let r = ellipsis(
            painter,
            at,
            last.height(),
            weak,
            ui.visuals().faint_bg_color,
        );
        hit |= clicked(ui, r, id.with("more"), true);
    }
    if hit {
        pc.cmds
            .push(Command::Fold(FoldOp::At(pc.path.to_path_buf(), head)));
    }
}

fn fold_toggle(
    ui: &mut egui::Ui,
    pc: &mut Pc,
    arrow: Rect,
    id: Id,
    (key, file, open): (u64, &Path, bool),
) {
    pc.hits.push((arrow, "embed-fold".into()));
    let rs = ui.interact(arrow, id.with("toggle"), Sense::click());
    let name = file
        .file_name()
        .map(|f| f.to_string_lossy())
        .unwrap_or_default();
    let label = match open {
        true => fill(tr("Collapse {name}"), &[("name", &name)]),
        false => fill(tr("Expand {name}"), &[("name", &name)]),
    };
    rs.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    if rs.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if rs.clicked() {
        pc.toggle = Some((key, open));
    }
}

fn paint_embed(ui: &mut egui::Ui, pc: &mut Pc, e: &EmbedLayout, frame: Rect, id: Id) {
    let st = pc.style;
    ui.painter().rect_filled(frame, 4.0, st.code_bg);
    plugin_under(ui, pc, frame.min);
    ui.painter().rect_filled(
        Rect::from_min_size(frame.min, vec2(3.0, frame.height())),
        0.0,
        st.rule,
    );
    let x = frame.min.x + EMBED_PAD;
    let title_pos = pos2(x, frame.min.y + EMBED_PAD);
    let base = pc.seg_off;
    let sel = pc.sel.take();
    paint_tb(ui, pc, title_pos, &e.title, id.with("title"), 0);
    pc.sel = sel;
    if let Some(h) = e.toggle {
        let arrow = Rect::from_min_size(title_pos, vec2(e.title.size().y * 1.2, e.title.size().y));
        fold_toggle(ui, pc, arrow, id, (h, &e.path, e.open));
    }
    let y0 = title_pos.y + e.title.size().y + 4.0;
    let mut n = base;
    for (k, y, l) in &e.items {
        pc.seg_off = n;
        paint_block(
            ui,
            pc,
            &e.doc,
            *k,
            y0 + y,
            x,
            frame.width() - 2.0 * EMBED_PAD,
            l,
        );
        n += select::seg_count(l);
    }
    if let Some(m) = &e.more {
        let sel = pc.sel.take();
        paint_tb(ui, pc, pos2(x, y0 + e.more_y), m, id.with("more"), 0);
        pc.sel = sel;
    }
    pc.seg_off = base;
}

#[cfg(feature = "remote-images")]
fn remote_files(state: &AppState) -> rich::Remote {
    use iron_sheets_app_core::remote_images::RemoteImage;
    let images = state.remote_images.clone();
    Box::new(move |url| match images.get(url.trim())? {
        RemoteImage::Ready(p) => Some(p),
        _ => None,
    })
}

#[cfg(not(feature = "remote-images"))]
fn remote_files(_: &AppState) -> rich::Remote {
    Box::new(|_| None)
}

impl MarkdownPreview {
    #[cfg(feature = "collab")]
    fn peer_marks(
        &mut self,
        state: &AppState,
        path: &Path,
        docp: &Document,
        li: &iron_sheets_app_core::editor::buffer::LineIndex,
        text: &str,
    ) -> Vec<(usize, Option<Color32>)> {
        let m = &mut self.peers;
        m.marks = state.config.collab_scrollbar_marks;
        let Some(doc) = state.docs.get(path) else {
            return Vec::new();
        };
        let spot = |at: usize| caret_spot(docp, li, text, at.min(text.len()));
        let mut heads = Vec::new();
        for p in crate::editor::peers(&state.collab, path, doc) {
            let Some(head) = spot(p.sel.head) else {
                continue;
            };
            m.tags.push((p.id, p.name.to_string(), p.color, head.0));
            let r = p.sel.range();
            if !r.is_empty()
                && let (Some(a), Some(b)) = (spot(r.start), spot(r.end))
            {
                m.sels.push((a, b, p.color.gamma_multiply(0.3)));
            }
            if p.followed {
                m.follow = Some(head);
            }
            if state.config.collab_preview_carets {
                heads.push((p.sel.head, Some(p.color)));
            }
        }
        heads
    }

    #[cfg(feature = "plugins")]
    pub fn plugin_deco_computes(&self) -> usize {
        self.plugin_decos.computed
    }

    #[cfg(feature = "plugins")]
    pub fn forget_plugin_decos(&mut self) {
        self.plugin_decos.clear();
    }

    pub fn in_flight_decodes(&self) -> usize {
        self.core.images.in_flight()
    }

    pub fn in_flight_parses(&self) -> usize {
        self.worker.as_ref().map_or(0, ParseWorker::in_flight)
    }

    #[doc(hidden)]
    pub fn set_parse_paused(&mut self, paused: bool) {
        if self.worker.is_none() && paused {
            self.worker = ParseWorker::start();
        }
        if let Some(w) = &self.worker {
            w.set_paused(paused);
        }
    }

    pub fn texture_size(&mut self, path: &Path) -> Option<[usize; 2]> {
        self.core.images.texture(path).map(|t| t.resolution())
    }

    #[doc(hidden)]
    pub fn keep_textures(&mut self, n: usize) {
        self.core.images.keep_recent(n);
    }

    pub fn images_mut(&mut self) -> &mut ImageCache {
        &mut self.core.images
    }

    pub(crate) fn embeds_mut(&mut self) -> &mut EmbedCache {
        &mut self.core.embeds
    }

    pub fn file_changed(&mut self, path: &Path) {
        self.core.embeds.file_changed(path);
        if self.core.images.forget(path) {
            self.core.embeds.bump_resolution();
        }
    }

    pub(crate) fn files_changed(&mut self) {
        if self.core.images.forget_files() {
            self.core.embeds.bump_resolution();
        }
    }

    #[cfg(feature = "remote-images")]
    pub(crate) fn sync_remote(
        &mut self,
        images: &iron_sheets_app_core::remote_images::RemoteImages,
        config: &iron_sheets_core::config::AppConfig,
        dirs: &iron_sheets_core::paths::AppDirs,
    ) {
        if self.core.images.sync_remote(images, config, dirs) {
            self.core.embeds.bump_resolution();
        }
    }

    pub fn images_started(&self) -> usize {
        self.core.images.started()
    }

    pub fn parsed(&self, path: &Path) -> Option<(u64, &Document)> {
        self.docs
            .get(path)
            .filter(|d| d.parsed_version != HEAD_VERSION)
            .and_then(|d| Some((d.parsed_version, d.doc.as_deref()?)))
    }

    pub(crate) fn parsed_arc(&self, path: &Path) -> Option<(u64, Arc<Document>)> {
        self.docs
            .get(path)
            .filter(|d| d.parsed_version != HEAD_VERSION)
            .and_then(|d| Some((d.parsed_version, d.doc.clone()?)))
    }

    pub fn tops_of(&self, path: &Path) -> Option<&[f32]> {
        self.docs.get(path).map(|d| d.tops.as_slice())
    }

    pub fn selection_of(&self, path: &Path, tab_id: u64) -> (bool, Option<u32>) {
        self.docs
            .get(path)
            .and_then(|d| d.tabs.get(&tab_id))
            .map_or((false, None), |t| {
                (t.sel.is_some_and(|s| s.anchor != s.cursor), t.ctx_line)
            })
    }

    pub fn show(&mut self, ui: &mut egui::Ui, state: &mut AppState, tab_index: usize) {
        let Some(tab) = state.tabs.tabs.get(tab_index) else {
            return;
        };
        let (path, tab_id, split) = (
            tab.path.clone(),
            tab.id,
            tab.view == iron_sheets_core::config::ViewMode::Split,
        );
        let at = tab.pending_cursor.as_ref().map(|c| c.start);
        if let (Some(at), Some(d)) = (at, state.docs.get_mut(&path))
            && !d.folds.is_empty()
        {
            d.folds.reveal(&d.text, d.version, at);
        }
        let mut scroll = std::mem::take(&mut state.tabs.tabs[tab_index].preview_scroll);
        let paged = state.tabs.active == Some(tab_index)
            && ui.memory(|m| m.focused().is_none() && m.top_modal_layer().is_none())
            && !egui::Popup::is_any_open(ui.ctx())
            && key_scroll(ui, &mut scroll);
        let hover = self.show_doc(
            ui,
            state,
            &path,
            tab_id,
            None,
            &mut scroll,
            split && state.config.sync_scroll,
            None,
        );
        if paged {
            scroll.user_scrolled = true;
            scroll.touched = true;
        }
        if let Some(t) = state.tabs.tabs.get_mut(tab_index) {
            t.preview_scroll = scroll;
        }
        if let Some(h) = hover {
            if matches!(
                state.config.tree_hover_link,
                TreeHoverLink::Both | TreeHoverLink::Preview
            ) {
                state.ui.page_popup.tree_hover = Some((h.clone(), ui.ctx().cumulative_frame_nr()));
            }
            state.ui.page_popup.offer(h);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show_doc(
        &mut self,
        ui: &mut egui::Ui,
        state: &mut AppState,
        path: &Path,
        tab_id: u64,
        text: Option<(&str, u64)>,
        scroll: &mut PaneScroll,
        sync: bool,
        popup: Option<&mut Option<String>>,
    ) -> Option<popup::LinkHover> {
        let ctx = ui.ctx().clone();
        let path = path.to_path_buf();
        let own = text.is_none() && popup.is_none();
        let own_doc = own;
        if (state.config.preview_show_caret && popup.is_none())
            || (own
                && state
                    .docs
                    .get(&path)
                    .is_some_and(|d| d.kind == iron_sheets_core::FileKind::Markdown))
        {
            if let Some(d) = state.docs.get_mut(&path) {
                d.line_index();
            }
        }
        let Some((text, version)) =
            text.or_else(|| state.docs.get(&path).map(|d| (d.text.as_str(), d.version)))
        else {
            ui.label(tr("Document not loaded"));
            return None;
        };
        let hl_on = self.begin_frame(&ctx, state);

        let mut dv = self.docs.remove(&path).unwrap_or_default();
        dv.turn_to(tab_id);
        dv.used = self.frame;
        dv.web_tabs = cfg!(feature = "webview") && state.config.module_webview;
        dv.hold = state.config.mermaid_render == MermaidRender::OnSave
            && state
                .docs
                .get(&path)
                .is_some_and(iron_sheets_app_core::docs::Doc::is_dirty);
        let prefetched = if dv.doc.is_none() || dv.parsed_version != version {
            state.docs.prefetch.parsed(&path, text)
        } else {
            None
        };
        let tab = state.tabs.tabs.iter().find(|t| own && t.id == tab_id);
        let at_start = tab.is_some_and(|t| at_start(t, scroll));
        let sent_down = tab.is_some_and(sent_down);
        let callouts = dv
            .doc
            .as_ref()
            .filter(|_| dv.parsed_version != version && !self.core.embeds.open.is_empty())
            .map(|d| layout::callout_keys(d));
        let doc_changed = update_parse(
            &mut self.worker,
            &mut self.docs,
            &path,
            &mut dv,
            text,
            version,
            &ctx,
            &mut state.perf,
            &mut self.parse_count,
            prefetched,
            at_start,
        );
        if let (Some(old), Some(new)) = (callouts, dv.doc.as_ref().filter(|_| doc_changed)) {
            carry_fold(&old, &layout::callout_keys(new), &mut self.core.embeds.open);
        }
        let Some(docp) = dv.doc.clone() else {
            loading_skeleton(ui, state.config.animations_on(state.system_animations));
            self.docs.insert(path, dv);
            return None;
        };
        #[cfg(feature = "mermaid")]
        let kinds = mermaid::Kinds::of(&state.config);
        #[cfg(feature = "mermaid")]
        if doc_changed
            && docp.blocks.iter().any(
                |b| matches!(&b.kind, BlockKind::Code { lang, .. } if kinds.syntax(lang).is_some()),
            )
        {
            svgfonts::warm_fonts();
        }
        if doc_changed {
            dv.tabs.values_mut().for_each(|t| {
                t.hoff.clear();
                t.embed_hoff.clear();
            });
        }
        for t in dv.tabs.values_mut() {
            if t.sel_version != dv.parsed_version {
                t.sel = None;
            }
        }
        let style = &state.ui.theme.preview;
        let avail = ui.available_width() - ui.spacing().scroll.allocated_width();
        let max_w = if state.config.preview_full_width {
            f32::MAX
        } else {
            MAX_W
        };
        let col_w = (avail - 2.0 * MARGIN).clamp(120.0, max_w).floor();
        let left = MARGIN + ((avail - 2.0 * MARGIN - col_w) / 2.0).max(0.0);
        let c = &state.config;
        let auto = c.math_syntax == iron_sheets_core::config::MathSyntax::Auto;
        let badges = c.math_in_markdown && (auto || !c.math_badge_auto_only);
        let kinds = MathKind {
            tip: c.math_in_markdown && auto,
            block: badges && c.math_badge_block,
            inline: badges && c.math_badge_inline,
        };
        let vdict = state
            .modules
            .get::<iron_sheets_app_core::vlinks::VLinks>(iron_sheets_app_core::modules::VLINKS)
            .and_then(|m| m.dict())
            .cloned();
        let geom = Geom {
            width: col_w as u32,
            theme: state.ui.theme.generation
                ^ (u64::from(!state.config.math_in_markdown) << 48)
                ^ (state.config.math_syntax as u64) << 49
                ^ (u64::from(state.config.render_mermaid) << 52)
                ^ (u64::from(hl_on) << 53)
                ^ (u64::from(state.config.render_d2) << 54),
            epoch: self.epoch,
            dir: dir_hash(&path),
            vlinks: vdict
                .as_ref()
                .map_or(0, |d| d.key ^ path_hash(&path).rotate_left(17)),
        };
        let vh = if scroll.viewport_h > 0.0 {
            scroll.viewport_h
        } else {
            ui.available_height()
        };
        dv.ppp = ctx.pixels_per_point();
        let end_pad = if popup.is_none() && state.config.end_space.is_finite() {
            vh * state.config.end_space.clamp(0.0, 0.9)
        } else {
            0.0
        };
        if (dv.end_pad - end_pad).abs() > 0.5 {
            dv.total = (dv.total - dv.end_pad).max(0.0) + end_pad;
            dv.end_pad = end_pad;
        }
        let top_pad = if popup.is_none() && state.config.top_space.is_finite() {
            (vh * state.config.top_space.clamp(0.0, 0.9)).round_to_pixels(dv.ppp)
        } else {
            0.0
        };
        if (dv.top_pad - top_pad).abs() > 0.5 {
            let d = top_pad - dv.top_pad;
            dv.tops.iter_mut().for_each(|t| *t += d);
            dv.total = (dv.total + d).max(0.0);
            dv.top_pad = top_pad;
            dv.map_dirty = true;
        }
        let mut refold = false;
        if let Some(d) = state.docs.get(&path).filter(|_| own) {
            let key = if d.folds.is_empty() {
                (0, 0, 0)
            } else {
                (dv.parsed_version, d.version, d.folds.generation())
            };
            if key != dv.fold_key {
                dv.fold_key = key;
                let ranges = d.folds.hidden(&d.text, d.version);
                let hidden = d.current_lines().map_or_else(Vec::new, |li| {
                    hidden_blocks(&docp, li, &ranges, d.text.len())
                });
                refold = hidden != dv.hidden;
                dv.hidden = hidden;
            }
        }
        let doc_changed = doc_changed || dv.laid_version != dv.parsed_version;
        dv.laid_version = dv.parsed_version;
        let regeom = dv.geom != geom;
        refold |= dv.toggles != self.core.embeds.toggles;
        if refold && !doc_changed && dv.heights.len() == docp.blocks.len() && dv.geom == geom {
            rebuild_heights(&mut self.core, &mut dv, &docp, style, col_w, true, true);
        }
        if doc_changed || dv.heights.len() != docp.blocks.len() {
            let same = dv.geom == geom;
            dv.geom = geom;
            rebuild_heights(&mut self.core, &mut dv, &docp, style, col_w, false, same);
        } else if dv.geom != geom {
            let width_only = dv.geom
                == Geom {
                    width: dv.geom.width,
                    ..geom
                };
            let resting = dv.widened.is_none_or(|t| t.elapsed() >= RESIZE_REST);
            dv.geom = geom;
            dv.widened = width_only.then(Instant::now);
            dv.rough = width_only && !resting;
            if dv.rough {
                dv.exact.clear();
                dv.exact
                    .extend((0..docp.blocks.len()).map(|i| dv.hidden.get(i).is_some_and(|h| *h)));
            } else {
                rebuild_heights(&mut self.core, &mut dv, &docp, style, col_w, true, false);
            }
        } else if dv.rough {
            let rest = dv.widened.map_or(RESIZE_REST, |t| t.elapsed());
            if rest >= RESIZE_REST {
                dv.rough = false;
                rebuild_heights(&mut self.core, &mut dv, &docp, style, col_w, true, false);
            } else {
                ctx.request_repaint_after(RESIZE_REST.saturating_sub(rest));
            }
        }
        let regeom = regeom || dv.rough;
        self.carets.clear();
        self.hit = None;
        self.find_hit = None;
        let mut hit_reveal = None;
        #[cfg(feature = "collab")]
        {
            self.comment_bands.clear();
            self.peers.sels.clear();
            self.peers.tags.clear();
            self.peers.follow = None;
        }
        let lines = (dv.parsed_version == version)
            .then(|| state.docs.get(&path).and_then(|d| d.current_lines()))
            .flatten();
        if let Some(li) = lines {
            let own = state
                .tabs
                .tabs
                .iter()
                .find(|t| t.id == tab_id)
                .filter(|t| t.view != iron_sheets_core::config::ViewMode::Preview)
                .and_then(|t| t.cursor.as_ref())
                .map(|c| (c.start, None))
                .filter(|_| state.config.preview_show_caret && popup.is_none());
            #[cfg(feature = "collab")]
            let peers = self.peer_marks(state, &path, &docp, li, text);
            #[cfg(not(feature = "collab"))]
            let peers = std::iter::empty();
            for (at, color) in own.into_iter().chain(peers) {
                if let Some((i, src, at)) = caret_spot(&docp, li, text, at.min(text.len())) {
                    self.carets.push((i, src, at, color));
                }
            }
            let on =
                state.config.animations_on(state.system_animations) && state.config.anim_search_hit;
            if let Some(t) = state
                .tabs
                .tabs
                .iter_mut()
                .find(|t| t.id == tab_id)
                .filter(|_| own_doc)
            {
                let only = t.view == iron_sheets_core::config::ViewMode::Preview;
                if let Some(hit) = t.live_hit(version)
                    && let Some((i, src, at)) =
                        caret_spot(&docp, li, text, hit.range.start.min(text.len()))
                {
                    if only && hit.since.is_none() {
                        hit_reveal = Some(i);
                    }
                    let end = hit.range.end.clamp(at, src.end);
                    let p = crate::anim::hit_pulse_now(&ctx, hit, on);
                    self.hit = Some((i, src, at..end, p));
                }
                let found = self.find.as_ref().filter(|_| own_doc);
                if let Some((r, since)) =
                    found.and_then(|f| Some((f.source.clone()?, f.pulse_since)))
                    && let Some((i, src, at)) = caret_spot(&docp, li, text, r.start.min(text.len()))
                {
                    let p = since.map_or(0.0, |t| crate::anim::hit_pulse_since(&ctx, t, true));
                    let end = r.end.clamp(at, src.end);
                    self.find_hit = Some((i, src, at..end, p));
                }
            }
            #[cfg(feature = "collab")]
            if let Some(d) = state.docs.get(&path) {
                for (sid, c, r) in crate::collab::comment_ranges(&state.collab, &path, d) {
                    let end = r.end.min(text.len()).saturating_sub(1).max(r.start);
                    if let (Some(a), Some(b)) = (
                        caret_spot(&docp, li, text, r.start.min(text.len())),
                        caret_spot(&docp, li, text, end.min(text.len())),
                    ) {
                        self.comment_bands.push((
                            a.0..=b.0.max(a.0),
                            crate::collab::color32(c.thread[0].color),
                            (sid, c.id),
                            crate::collab::comment_tip(c),
                        ));
                    }
                }
            }
        }
        let index = state.indexer.index();
        self.refresh_embeds(&ctx, state, &path, &index);
        let docs = &state.docs;
        let config = &state.config;
        let math = &state.math;
        let state_math = math;
        let remote = remote_files(state);
        let style = &state.ui.theme.preview;
        #[cfg(all(feature = "webview", windows))]
        let inline = own
            .then(|| crate::webtab_win::Inline::new(ui, state, &path, tab_id))
            .flatten();
        #[cfg(all(feature = "webview", target_os = "linux"))]
        let inline = own
            .then(|| {
                let (web, rg) = (&mut state.web, state.runtime_gen);
                crate::webtab::Inline::new(ui, web, config, &state.dirs, rg, tab_id)
            })
            .flatten();
        #[cfg(feature = "pdf-view")]
        let pdf = &mut state.ui.pdf_preview;
        let perf = &mut state.perf;
        let commands = &mut state.commands;
        #[cfg(feature = "pdf-view")]
        pdf.poll(&ctx);
        let math: &dyn crate::services::MathRenderer = if config.math_in_markdown {
            &**math
        } else {
            &crate::services::NoMath
        };
        let lc = LayCtx {
            #[cfg(all(feature = "webview", any(windows, target_os = "linux")))]
            inline,
            ctx: &ctx,
            style,
            math,
            index: &index,
            docs,
            note: &path,
            ppp: ctx.pixels_per_point(),
            frame: self.frame,
            vlinks: vdict.as_deref(),
            #[cfg(feature = "plugins")]
            plugins: state
                .modules
                .get::<iron_sheets_app_core::plugins::PluginHost>(
                    iron_sheets_app_core::modules::PLUGINS,
                ),
        };

        let find_reveal = self
            .find
            .as_mut()
            .filter(|_| own)
            .and_then(|f| f.reveal.take());
        if let Some(b) = find_reveal {
            self.find_follow = Some((b, 10));
        }
        if let Some(blk) = find_reveal.or(hit_reveal)
            && let Some(&t) = dv.tops.get(blk)
        {
            let h = dv.heights.get(blk).copied().unwrap_or(0.0).min(vh / 2.0);
            if t < scroll.offset || t + h > scroll.offset + vh {
                scroll.force = Some((t - vh / 3.0).max(0.0));
            }
        }
        let off = scroll.force.unwrap_or(scroll.offset);
        let end = dv.tops.last().zip(dv.heights.last()).map(|(t, h)| t + h);
        if dv.parsed_version == HEAD_VERSION && (sent_down || end.is_none_or(|end| off + vh > end))
        {
            loading_skeleton(ui, state.config.animations_on(state.system_animations));
            self.docs.insert(path, dv);
            return None;
        }
        let scrolling = ctx.input(|i| i.smooth_scroll_delta != egui::Vec2::ZERO);
        let (r, anchor_force) = self.lay_out(
            &mut dv,
            &docp,
            &lc,
            #[cfg(feature = "pdf-view")]
            pdf,
            off,
            vh,
            scroll.force.is_some(),
            regeom,
            scrolling,
            perf,
        );
        update_scroll_map(
            &mut dv,
            &docp,
            scroll,
            sync,
            scrolling,
            off,
            vh,
            anchor_force,
        );
        scroll.content_h = dv.total;
        if scroll.hold_restored_line(user_input(&ctx)) {
            ctx.request_repaint();
        }

        let text_ok = own && dv.parsed_version == version;
        let pane_rect = ui.available_rect_before_wrap();
        let mut out = self.paint_visible(
            ui,
            &mut dv,
            &docp,
            &lc,
            scroll,
            tab_id,
            text,
            text_ok,
            (col_w, left),
            off,
            kinds,
            config.preview_full_width,
            own,
        );
        if popup.is_none() {
            stale_badge(ui, &ctx, &dv, pane_rect);
            #[cfg(feature = "collab")]
            {
                let spots: Vec<_> = self
                    .peers
                    .tags
                    .iter()
                    .filter_map(|(id, name, c, i)| {
                        let top = *dv.tops.get(*i)?;
                        let h = dv.heights.get(*i).copied().unwrap_or(0.0);
                        Some((
                            *id,
                            name.as_str(),
                            *c,
                            Rect::from_min_size(pos2(0.0, top), vec2(1.0, h)),
                        ))
                    })
                    .collect();
                crate::collab::edge_tags(ui, &spots, scroll, pane_rect, self.peers.marks);
            }
        }
        let window = popup.is_none();
        self.open_viewers(
            &path,
            out.opened.take().map(|(p, w)| (p, w && window)),
            out.open_diagram.take().map(|(d, w)| (d, w && window)),
        );
        if popup.is_some() {
            self.show_viewers(&ctx, state.config_gen, &mut out.cmds);
        }
        if let Some((sel, plain, layouts)) = out.copied.take() {
            let tools = self.rich_tools(state_math, config, &index, &path, remote);
            let source = rich::Source::Selection {
                doc: docp.clone(),
                sel,
                layouts,
            };
            self.rich.start(&ctx, source, plain, tools);
        }
        if let Some((h, default)) = out.toggled {
            let top = docp.blocks.iter().any(|b| {
                callout_key(b) == h
                    || (matches!(b.kind, BlockKind::Embed { .. }) && self.core.embeds.slot(b) == h)
            });
            self.core.embeds.toggle((h, default), top);
            rebuild_heights(&mut self.core, &mut dv, &docp, style, col_w, true, false);
            ctx.request_repaint();
        }
        if out.missing {
            ctx.request_repaint();
        }
        if out.pending_visible {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        if let Some(y) = out.scroll_to {
            scroll.force = Some(y);
            ctx.request_repaint();
        }
        commands.extend(out.cmds);
        #[cfg(feature = "plugins")]
        if let Some((plugin, item, text)) = out.plugin_ctx.take() {
            if let Some(host) = lc.plugins {
                host.send_context_menu(
                    &plugin,
                    &item.id,
                    Some(path.clone()),
                    None,
                    text,
                    iron_sheets_app_core::plugins::Surface::Preview,
                );
            }
            if !item.cmd.is_empty() {
                commands.push(Command::Plugin {
                    id: Arc::from(format!("{plugin}/{}", item.cmd)),
                    arg: item.arg,
                });
            }
        }
        if let Some(slot) = popup {
            follow_heading(&ctx, &dv, &docp, scroll, slot);
        }
        self.prefetch_images(
            &mut dv,
            &docp,
            &lc,
            #[cfg(feature = "pdf-view")]
            pdf,
            off,
            vh,
            r,
        );
        self.docs.insert(path, dv);
        if self.docs.len() > MAX_DOCS {
            if let Some(old) = self
                .docs
                .iter()
                .min_by_key(|(_, d)| d.used)
                .map(|(p, _)| p.clone())
            {
                self.docs.remove(&old);
            }
        }
        out.hover
    }

    fn rich_tools(
        &self,
        math: &Arc<dyn crate::services::MathRenderer>,
        config: &iron_sheets_core::config::AppConfig,
        index: &Arc<parking_lot::RwLock<iron_sheets_core::index::Index>>,
        note: &Path,
        remote: rich::Remote,
    ) -> rich::Tools {
        rich::Tools {
            note: note.to_path_buf(),
            index: index.clone(),
            math: config.math_in_markdown.then(|| math.clone()),
            hl: self.core.hl.clone(),
            diagrams: mermaid::Kinds::of(config),
            remote,
            soft_breaks: config.preview_soft_breaks,
        }
    }

    pub fn copy_note(&mut self, ctx: &Context, state: &AppState, path: &Path) -> bool {
        let doc = state.docs.get(path);
        let Some(d) = doc.filter(|d| !d.text.trim().is_empty()) else {
            return false;
        };
        let tools = self.rich_tools(
            &state.math,
            &state.config,
            &state.indexer.index(),
            path,
            remote_files(state),
        );
        self.rich
            .start(ctx, rich::Source::Note, d.text.clone(), tools);
        true
    }

    fn begin_frame(&mut self, ctx: &Context, state: &AppState) -> bool {
        self.frame += 1;
        self.frames_shown += 1;
        self.laid_this_frame = 0;
        let pass = ctx.cumulative_pass_nr();
        if self.pass != pass {
            self.pass = pass;
            self.pass_frames = [self.pass_frames[1], self.frame];
            self.hits.clear();
            self.block_rects.clear();
            if ctx.input(|i| i.pointer.primary_pressed()) {
                for t in self.docs.values_mut().flat_map(|d| d.tabs.values_mut()) {
                    t.sel_active = false;
                }
            }
        }
        let ppp = ctx.pixels_per_point();
        if (ppp - self.last_ppp).abs() > 1e-4 {
            self.last_ppp = ppp;
            self.epoch += 1;
        }
        let html = parse_rules();
        if self.inline_html.replace(html).is_some_and(|h| h != html) {
            self.docs.clear();
            self.core.embeds = Default::default();
            self.epoch += 1;
        }
        if self.core.nbsp_ratio == 0.0 {
            let fam = crate::theme::families().preview;
            let r = ctx.fonts_mut(|f| f.glyph_width(&egui::FontId::new(100.0, fam), NBSP)) / 100.0;
            self.core.nbsp_ratio = if r > 0.01 { r } else { 0.25 };
        }
        #[cfg(feature = "d2")]
        self.core.images.set_d2(&state.config);
        self.core.images.poll(ctx);
        if self.core.images.take_resized() {
            self.core.embeds.bump_resolution();
        }
        self.core.mermaid = mermaid::Kinds::of(&state.config);
        #[cfg(feature = "codehl")]
        let hl_on = state.modules.enabled(iron_sheets_app_core::modules::CODEHL);
        #[cfg(not(feature = "codehl"))]
        let hl_on = false;
        if hl_on != self.core.hl.is_some() {
            self.core.hl = hl_on.then(|| codehl::SyntectHighlighter::shared(&state.waker));
        }
        hl_on
    }

    fn refresh_embeds(
        &mut self,
        ctx: &Context,
        state: &AppState,
        path: &Path,
        index: &Arc<parking_lot::RwLock<iron_sheets_core::index::Index>>,
    ) {
        let e = &mut self.core.embeds;
        e.mode = state.config.embed_mode;
        e.max_depth = state.config.embed_max_depth;
        e.host = path_hash(path);
        e.on_save = state.config.mermaid_render == MermaidRender::OnSave;
        e.typ_source = state.config.typst_embed == iron_sheets_core::config::TypstEmbed::Source;
        e.max_rows = state.config.embed_max_rows;
        e.page_w = state.config.page_embed_width;
        e.page_h = state.config.page_embed_height;
        e.poll();
        let complete = !state.indexer.partial() && !state.indexer.status().scanning;
        let generations = index
            .try_read()
            .map(|ix| (ix.generation(), ix.name_generation()));
        if let Some((g, names)) = generations {
            if complete {
                e.set_names(names);
            }
            if e.refresh(&state.docs, g) {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn lay_out(
        &mut self,
        dv: &mut DocView,
        docp: &Document,
        lc: &LayCtx,
        #[cfg(feature = "pdf-view")] pdf: &mut crate::pdf::PdfPreview,
        off: f32,
        vh: f32,
        had_force: bool,
        regeom: bool,
        scrolling: bool,
        perf: &mut crate::perf::Perf,
    ) -> (Range<usize>, Option<f32>) {
        let size = lc.style.body_size;
        let n = docp.blocks.len();
        let budget = idle_budget(
            lc.docs
                .get(lc.note)
                .and_then(|d| d.edited_at.map(|t| t.elapsed())),
        );
        if dv.tops_dirty && (had_force || (off - dv.last_off).abs() > vh) {
            recompute_tops(dv, docp, size);
        }
        (dv.last_off, dv.last_vh) = (off, vh);
        let r = find_range(dv, off - 100.0, off + vh + 100.0);
        let anchor = r.start;
        let anchor_top = dv.tops.get(anchor).copied().unwrap_or(0.0);
        let t0 = Instant::now();
        let mut laid = 0usize;
        for i in r.clone() {
            if is_hidden(dv, i) {
                continue;
            }
            get_layout(
                &mut self.core,
                #[cfg(feature = "pdf-view")]
                pdf,
                dv,
                docp,
                i,
                lc,
                true,
                &mut laid,
            );
        }
        let mut remaining = 0usize;
        if r.end <= n {
            let order = (r.end..n).chain(if scrolling { 0..0 } else { 0..r.start }.rev());
            let mut over = false;
            for i in order {
                if dv.exact[i] {
                    continue;
                }
                if over || regeom || t0.elapsed() > budget {
                    over = true;
                    remaining += 1;
                    continue;
                }
                get_layout(
                    &mut self.core,
                    #[cfg(feature = "pdf-view")]
                    pdf,
                    dv,
                    docp,
                    i,
                    lc,
                    false,
                    &mut laid,
                );
                if dv.tops_dirty && i < r.end + NEAR {
                    dv.urgent = true;
                }
            }
            if scrolling {
                remaining += dv.exact[..r.start].iter().filter(|e| !**e).count();
            }
        }
        if laid > 0 {
            perf.record("md.layout", t0.elapsed());
        }
        self.laid_this_frame = laid;
        self.laid_total += laid;
        self.unlaid = remaining;
        if remaining > 0 {
            if budget.is_zero() {
                lc.ctx.request_repaint_after(TYPING_HOLD);
            } else {
                lc.ctx.request_repaint();
            }
        }
        if dv.tops_dirty && (dv.urgent || remaining == 0 || self.frame.is_multiple_of(8)) {
            recompute_tops(dv, docp, size);
        }
        let mut anchor_force = None;
        if !had_force && off > 1.0 {
            let d = dv.tops.get(anchor).copied().unwrap_or(0.0) - anchor_top;
            if d.abs() > STILL {
                anchor_force = Some(off + d);
            }
        }
        let over = |c: &FxHashMap<Key, Cached>| {
            c.len() > 600 || c.values().map(|e| e.bytes).sum::<usize>() > LCACHE_TEXT_BYTES
        };
        if over(&self.core.lcache) {
            let f = self.frame;
            self.core.lcache.retain(|_, e| e.used + 30 >= f);
            if over(&self.core.lcache) {
                let since = self.pass_frames[0];
                self.core.lcache.retain(|_, e| e.used >= since);
            }
        }
        (r, anchor_force)
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_visible(
        &mut self,
        ui: &mut egui::Ui,
        dv: &mut DocView,
        docp: &Document,
        lc: &LayCtx,
        scroll: &mut PaneScroll,
        tab_id: u64,
        text: &str,
        text_ok: bool,
        col: (f32, f32),
        off: f32,
        math: MathKind,
        full_width: bool,
        own: bool,
    ) -> Painted {
        let (col_w, left) = col;
        let caret_at = self.carets.clone();
        let ranges = [
            (self.hit.clone(), "search-hit"),
            (self.find_hit.clone(), "find-current"),
        ];
        #[cfg(feature = "collab")]
        let (psels, pfollow, mut pshown) = (
            std::mem::take(&mut self.peers.sels),
            self.peers.follow.clone(),
            self.peers.shown,
        );
        #[cfg(feature = "collab")]
        let bands = std::mem::take(&mut self.comment_bands);
        let find = self.find.as_ref().filter(|_| own);
        let find_cache = &mut self.find_cache;
        let mut follow = self
            .find_follow
            .take()
            .filter(|&(_, n)| find.is_some() && n > 0)
            .filter(|_| ui.input(|i| i.smooth_scroll_delta == egui::Vec2::ZERO))
            .map(|(b, n)| (b, n - 1));
        let mut out = Painted::default();
        let mut alt_line: Option<u32> = None;
        let mut toggle_width = false;
        let total = dv.total;
        let Core {
            lcache,
            textures,
            images,
            embeds,
            copied,
            ..
        } = &mut self.core;
        let hits = &mut self.hits;
        let block_rects = &mut self.block_rects;
        #[cfg(feature = "plugins")]
        let deco_cache = &mut self.plugin_decos;
        #[cfg(feature = "plugins")]
        let host = lc.plugins.filter(|_| own && text_ok);
        #[cfg(feature = "plugins")]
        let deco_src = host.filter(|h| h.decorates()).and_then(|host| {
            let d = lc.docs.get(lc.note)?;
            Some(plugin_decos::Source {
                host,
                path: lc.note,
                text,
                li: d.current_lines()?,
                doc: docp,
                version: d.version,
            })
        });
        #[cfg(feature = "plugins")]
        let mut psnap =
            host.filter(|h| h.wants_viewport())
                .map(|_| crate::editor::PluginEditorSnap {
                    tab_id,
                    pass: ui.ctx().cumulative_pass_nr(),
                    surface: iron_sheets_app_core::plugins::Surface::Preview,
                    scroll_offset: scroll.offset,
                    viewport_h: scroll.viewport_h,
                    content_h: total,
                    visible_lines: [usize::MAX, 0],
                    ..Default::default()
                });
        #[cfg(feature = "plugins")]
        let mut plugin_click = None;
        let (frame, pass) = (self.frame, self.pass);
        dv.tabs.retain(|id, t| *id == tab_id || t.used + 1 >= pass);
        let tv = dv.tabs.entry(tab_id).or_default();
        tv.used = pass;
        let mut sel = tv.sel;
        let mut ctx_line = tv.ctx_line;
        let auto_prev = std::mem::take(&mut tv.autoscroll);
        let mut auto_now = false;
        let mut sel_active = tv.sel_active;
        let mut stuck = tv.stuck;
        let sel_color = ui.visuals().selection.bg_fill;
        let tops = &dv.tops;
        let hidden = &dv.hidden;
        let fold_doc = lc
            .docs
            .get(lc.note)
            .filter(|d| own && text_ok && d.kind == iron_sheets_core::FileKind::Markdown);
        let pending_x = tv.pending_x.get_or_insert_with(|| {
            scroll
                .blocks_x
                .iter()
                .map(|&(i, x)| (i as usize, x))
                .collect()
        });
        let (hoff, embed_hoff) = (&mut tv.hoff, &mut tv.embed_hoff);
        let mut painted = 0usize;
        let diagram_open = self.diagram_full.is_some();
        let (hold, geom, folds) = (dv.hold, dv.geom, &dv.folds);
        let Painted {
            cmds,
            hover,
            scroll_to,
            missing,
            pending_visible,
            toggled,
            opened,
            open_diagram,
            copied: copied_sel,
            ..
        } = &mut out;
        #[cfg(feature = "plugins")]
        let pane_rect = ui.available_rect_before_wrap();
        scroll_pane(ui, (tab_id, "md_preview"), scroll, |ui| {
            ui.set_height(total);
            let origin = ui.max_rect().min;
            let clip = ui.clip_rect();
            let (y0, y1) = (clip.min.y - origin.y, clip.max.y - origin.y);
            let a = tops.partition_point(|t| *t < y0).saturating_sub(1);
            let b = tops.partition_point(|t| *t <= y1).max(a);
            let bg = ui.interact(
                Rect::from_x_y_ranges(ui.max_rect().x_range(), clip.y_range()).intersect(clip),
                ui.scope_id().with("md-select"),
                Sense::click_and_drag(),
            );
            let geo = select::Geo {
                doc: docp,
                tops,
                origin,
                x0: origin.x + left,
                hoff: &*hoff,
                embed_hoff: &*embed_hoff,
                stuck: stuck.filter(|(i, _)| {
                    docp.blocks
                        .get(*i)
                        .is_some_and(|b| matches!(b.kind, BlockKind::Table { .. }))
                }),
            };
            let mut layout_of = |i: usize| {
                let e = lcache.get_mut(&block_key(embeds, hold, geom, folds, docp, i))?;
                e.used = frame;
                Some(e.layout.clone())
            };
            let o = select::handle(ui, &bg, &mut sel, &geo, &mut layout_of, off);
            if o.line.is_some() {
                alt_line = o.line;
            }
            *scroll_to = o.scroll;
            auto_now = o.scroll.is_some();
            if o.ctx_line.is_some() {
                ctx_line = o.ctx_line;
            }
            if ui.input(|i| i.pointer.primary_pressed()) {
                sel_active = bg.contains_pointer();
                if sel_active && let Some(id) = ui.memory(egui::Memory::focused) {
                    ui.memory_mut(|m| m.surrender_focus(id));
                }
            }
            let copy = sel_active
                && !diagram_open
                && sel.is_some_and(|s| s.anchor != s.cursor)
                && ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)))
                && ui.memory(|m| m.focused().is_none());
            let mut pc = Pc {
                style: lc.style,
                web_tabs: dv.web_tabs,
                doc: docp,
                text,
                text_ok,
                path: lc.note,
                tab_id,
                tops,
                textures,
                images,
                cmds,
                hits,
                scroll_to,
                painted: 0,
                math,
                toggle: None,
                sel: sel.filter(|s| s.anchor != s.cursor).map(|s| s.ordered()),
                sel_color,
                cur: 0,
                seg_off: 0,
                embed: None,
                view_image: None,
                open_diagram: None,
                copied,
                hover,
                hoff,
                embed_hoff,
                pending_x,
                find,
                find_seen: (usize::MAX, 0),
                find_cache,
                find_cur: None,
                sticky: None,
                stuck: None,
                clicked: (bg.clicked(), bg.clicked_by(egui::PointerButton::Middle)),
                #[cfg(all(feature = "webview", any(windows, target_os = "linux")))]
                inline: lc.inline.as_ref(),
                #[cfg(feature = "plugins")]
                under: None,
            };
            for (i, &t) in tops.iter().enumerate().take(b).skip(a) {
                if hidden.get(i).is_some_and(|h| *h) {
                    continue;
                }
                let Some(l) = layout_of(i) else {
                    *missing = true;
                    continue;
                };
                if l.pending {
                    *pending_visible = true;
                }
                let (top, x0) = (origin.y + t, origin.x + left);
                block_rects.push((i, Rect::from_min_size(pos2(x0, top), vec2(col_w, l.height))));
                pc.cur = i;
                #[cfg(feature = "plugins")]
                let pdeco = deco_src
                    .as_ref()
                    .and_then(|s| deco_cache.get(s, i, &l, col_w));
                #[cfg(feature = "plugins")]
                {
                    pc.under = pdeco.clone().map(|d| (d, vec2(l.indent, l.head_h)));
                }
                paint_block(ui, &mut pc, docp, i, top, x0, col_w, &l);
                #[cfg(feature = "plugins")]
                if let Some(d) = pdeco {
                    pc.under = None;
                    let dx = pc.hoff.get(&i).copied().unwrap_or(0.0);
                    let body = Rect::from_min_max(
                        pos2(x0 + l.indent, top),
                        pos2(x0 + col_w, top + l.height),
                    );
                    let clip = match l.body {
                        Body::Code { .. } | Body::Table(_) => body.intersect(ui.clip_rect()),
                        _ => ui.clip_rect(),
                    };
                    plugin_decos::paint_over(
                        ui,
                        &d,
                        vec2(x0 - dx, top),
                        clip,
                        lc.style,
                        Id::NULL.with(("preview_deco", tab_id, i)),
                        pc.cmds,
                    );
                }
                #[cfg(feature = "plugins")]
                if let Some(snap) = psnap.as_mut() {
                    let block = &docp.blocks[i];
                    let rect = match &l.body {
                        Body::Code { text_w, .. } => {
                            let w = col_w - l.indent;
                            let w = match block.align {
                                iron_sheets_md::Align::Center | iron_sheets_md::Align::Right => {
                                    w.min(text_w + 2.0 * CODE_PAD)
                                }
                                _ => w,
                            };
                            let at = pos2(x0 + l.indent, top + l.head_h);
                            Rect::from_min_size(at, vec2(w, l.body_h))
                        }
                        _ => Rect::from_min_size(pos2(x0, top), vec2(col_w, l.height)),
                    };
                    plugin_decos::snap_block(
                        snap,
                        block,
                        rect,
                        ui.ctx().pointer_latest_pos().filter(|p| clip.contains(*p)),
                    );
                }
                if let Some(d) = fold_doc {
                    heading_fold(ui, &mut pc, d, &docp.blocks[i], &l, (top, x0, col_w));
                }
                #[cfg(feature = "collab")]
                for (r, c, ids, tip) in bands.iter().filter(|b| b.0.contains(&i)) {
                    let rect = Rect::from_min_size(pos2(x0, top), vec2(col_w, l.height));
                    ui.painter().rect_filled(
                        rect.expand2(vec2(4.0, 1.0)),
                        2.0,
                        c.gamma_multiply(0.12),
                    );
                    ui.painter().rect_filled(
                        Rect::from_min_size(pos2(x0 - 8.0, top), vec2(3.0, l.height)),
                        1.0,
                        *c,
                    );
                    if *r.start() == i
                        && let Some(clicked) = crate::collab::margin_marker(
                            ui,
                            egui::Id::NULL.with(("preview_comment", tab_id, ids.1)),
                            pos2(x0 + col_w - 12.0, top + 2.0),
                            *c,
                            tip,
                        )
                    {
                        pc.hits.push((rect, "preview-comment".into()));
                        if clicked {
                            pc.cmds.push(Command::Collab(
                                iron_sheets_app_core::collab::session::Op::ShowComment(
                                    ids.0, ids.1,
                                ),
                            ));
                        }
                    }
                }
                for (hit, kind) in &ranges {
                    let Some((_, src, r, p)) = hit.as_ref().filter(|h| h.0 == i) else {
                        continue;
                    };
                    let dx = pc.hoff.get(&i).copied().unwrap_or(0.0);
                    let body = (x0 + l.indent - dx, top + l.head_h, x0 + col_w);
                    for rect in hit_rects(pc.text, &docp.blocks[i], src.clone(), &l, body, r) {
                        ui.painter().rect_filled(
                            crate::anim::hit_rect(rect, *p),
                            2.0,
                            crate::anim::HIT_FILL,
                        );
                        pc.hits.push((rect, (*kind).into()));
                    }
                }
                #[cfg(feature = "collab")]
                for ((ia, sa, a), (ib, sb, b), c) in &psels {
                    if i < *ia || i > *ib {
                        continue;
                    }
                    let dx = pc.hoff.get(&i).copied().unwrap_or(0.0);
                    let body = (x0 + l.indent - dx, top + l.head_h, x0 + col_w);
                    let end_of = |s: &std::ops::Range<usize>| {
                        pc.text.get(s.clone()).map_or(s.start, |t| {
                            s.start + t.trim_end_matches(['\n', '\r']).len()
                        })
                    };
                    let part = match (i == *ia, i == *ib) {
                        (true, true) => Some((sa, *a..*b)),
                        (true, false) => Some((sa, *a..end_of(sa).max(*a))),
                        (false, true) => Some((sb, sb.start..*b)),
                        (false, false) => None,
                    };
                    let rects = match part {
                        Some((src, r)) => {
                            hit_rects(pc.text, &docp.blocks[i], src.clone(), &l, body, &r)
                        }
                        None => vec![Rect::from_min_size(pos2(x0, top), vec2(col_w, l.height))],
                    };
                    for r in rects {
                        ui.painter().rect_filled(r, 2.0, *c);
                    }
                }
                #[cfg(feature = "collab")]
                if let Some((_, src, at)) = pfollow
                    .as_ref()
                    .filter(|f| f.0 == i && pshown != Some((tab_id, f.2)))
                {
                    let dx = pc.hoff.get(&i).copied().unwrap_or(0.0);
                    let (lo, hi) = (x0 + l.indent, x0 + col_w);
                    let body = (lo - dx, top + l.head_h);
                    if let Some(caret::Mark::Caret(r)) =
                        caret::locate(pc.text, &docp.blocks[i], src.clone(), &l, body, *at)
                    {
                        if r.left() < lo || r.right() > hi {
                            pc.pending_x
                                .insert(i, (dx + r.center().x - (lo + hi) / 2.0).max(0.0));
                            ui.ctx().request_repaint();
                        }
                        pshown = Some((tab_id, *at));
                    }
                }
                for (_, src, at, color) in caret_at.iter().filter(|c| c.0 == i) {
                    let dx = pc.hoff.get(&i).copied().unwrap_or(0.0);
                    if let Some(r) = paint_caret(
                        &ui.painter().with_clip_rect(
                            Rect::from_min_size(pos2(x0, top), vec2(col_w, l.height)).expand(3.0),
                        ),
                        color.unwrap_or(ui.visuals().text_cursor.stroke.color),
                        pc.text,
                        &docp.blocks[i],
                        src.clone(),
                        &l,
                        (x0 + l.indent - dx, top + l.head_h),
                        *at,
                    ) {
                        #[cfg(feature = "plugins")]
                        if let Some(snap) = psnap.as_mut().filter(|_| color.is_none()) {
                            snap.caret_rect = Some([r.left(), r.top(), r.width(), r.height()]);
                        }
                        pc.hits.push((
                            r,
                            if color.is_some() {
                                "preview-peer-caret"
                            } else {
                                "preview-caret"
                            }
                            .into(),
                        ));
                    }
                }
            }
            #[cfg(feature = "plugins")]
            if let Some(snap) = psnap.as_mut() {
                snap.visible_lines[0] = snap.visible_lines[0].min(snap.visible_lines[1]);
                snap.editor_rect = [
                    pane_rect.left(),
                    pane_rect.top(),
                    pane_rect.width(),
                    pane_rect.height(),
                ];
            }
            if follow.is_some_and(|(f, _)| (a..b).contains(&f)) {
                follow = None;
                let covered = |r: Rect| {
                    pc.sticky
                        .is_some_and(|s| r.top() < s.bottom() && !s.contains(r.center()))
                };
                if let Some(r) = pc.find_cur
                    && (r.top() < clip.top() || r.bottom() > clip.bottom() || covered(r))
                {
                    *pc.scroll_to = Some((r.top() - origin.y - clip.height() / 3.0).max(0.0));
                }
            }
            painted = pc.painted;
            stuck = pc.stuck;
            *toggled = pc.toggle;
            *opened = pc.view_image.take();
            *open_diagram = pc.open_diagram.take();
            let sel_text = |s: &Sel| {
                select::selected_text(docp, s, |i| {
                    lcache
                        .get(&block_key(embeds, hold, geom, folds, docp, i))
                        .map(|e| e.layout.clone())
                })
            };
            let picked = copy_menu(
                ui,
                &bg,
                sel,
                copy,
                &mut alt_line,
                ctx_line,
                (full_width, &mut toggle_width),
                #[cfg(feature = "plugins")]
                (host, &mut plugin_click),
                sel_text,
            );
            *copied_sel = picked.map(|(s, plain)| {
                let l = rich::layouts(docp, &s, |i| {
                    lcache
                        .get(&block_key(embeds, hold, geom, folds, docp, i))
                        .map(|e| e.layout.clone())
                });
                (s, plain, l)
            });
        });
        #[cfg(feature = "plugins")]
        if own {
            out.plugin_ctx = plugin_click;
            self.plugin_snap = psnap;
        }
        let tv = dv.tabs.entry(tab_id).or_default();
        let mut blocks: Vec<(u32, f32)> = tv
            .pending_x
            .iter()
            .flatten()
            .chain(&tv.hoff)
            .map(|(i, x)| (*i as u32, *x))
            .collect();
        blocks.sort_by_key(|b| b.0);
        blocks.dedup_by_key(|b| b.0);
        if blocks != scroll.blocks_x {
            scroll.blocks_x = blocks;
        }
        if tv.sel != sel {
            tv.sel = sel;
            tv.sel_version = dv.parsed_version;
        }
        tv.ctx_line = ctx_line;
        tv.sel_active = sel_active;
        tv.stuck = stuck;
        tv.autoscroll = auto_now;
        if auto_prev {
            scroll.user_scrolled = true;
            scroll.touched = true;
        }
        if let Some(l) = alt_line {
            out.cmds.push(Command::ScrollToLine(l));
        }
        if toggle_width {
            out.cmds.push(Command::TogglePreviewFullWidth);
        }
        self.textures_painted = painted;
        self.find_follow = follow;
        #[cfg(feature = "collab")]
        {
            self.peers.shown = pshown.filter(|(t, _)| pfollow.is_some() || *t != tab_id);
            self.peers.sels = psels;
        }
        out
    }

    fn open_viewers(
        &mut self,
        path: &Path,
        opened: Option<(PathBuf, bool)>,
        open_diagram: Option<(u64, bool)>,
    ) {
        if let Some((p, window)) = opened {
            let w = ImageWin {
                path: p,
                note: path.to_path_buf(),
                view: Default::default(),
                tex: None,
                size: vec2(120.0, 40.0),
            };
            if window {
                self.image_win = Some(crate::viewer::shared(w));
            } else {
                self.image_full = Some(w);
            }
        }
        if let Some((slot, window)) = open_diagram {
            let view = diagram::DiagramView::new(slot, path.to_path_buf());
            if window {
                self.diagram_win = Some(crate::viewer::shared(view));
            } else {
                self.diagram_full = Some(view);
            }
        }
    }

    pub fn show_viewers(&mut self, ctx: &Context, config_gen: u64, cmds: &mut Vec<Command>) {
        self.viewers(ctx, config_gen, cmds);
        self.core.images.tidy(ctx);
    }

    fn viewers(&mut self, ctx: &Context, config_gen: u64, cmds: &mut Vec<Command>) {
        let open = self.image_full.is_some()
            || self.image_win.is_some()
            || self.diagram_full.is_some()
            || self.diagram_win.is_some();
        if open && self.pass != ctx.cumulative_pass_nr() {
            self.core.images.poll(ctx);
        }
        if let Some(d) = &mut self.diagram_full {
            if d.show_fullscreen(ctx, &mut self.core.images, cmds) {
                self.diagram_full = None;
            }
        }
        if let Some(d) = &self.diagram_win {
            if diagram::DiagramView::show_window(d, ctx, config_gen, &mut self.core.images, cmds) {
                self.diagram_win = None;
            }
        }
        for (k, open) in [self.diagram_full.is_some(), self.diagram_win.is_some()]
            .into_iter()
            .enumerate()
        {
            if !open {
                self.core.images.release_zoom(k);
            }
        }
        let ppp = ctx.pixels_per_point();
        let images = &mut self.core.images;
        if let Some(w) = &mut self.image_full {
            let size = image_size(images, &w.path, ppp);
            if crate::viewer::show_with(
                ctx,
                Id::NULL.with("md-image-viewer"),
                &mut w.view,
                size,
                1.0,
                &|_| true,
                |ui, r, _, _| paint_image(ui, images, &w.path, r),
            ) {
                self.image_full = None;
            }
        }
        if let Some(w) = &self.image_win {
            let spec = crate::aux_window::AuxSpec {
                id: "image-viewer",
                title: tr("Image"),
                default_size: vec2(900.0, 650.0),
                min_size: vec2(320.0, 240.0),
            };
            let sig = {
                let mut g = w.lock();
                let w = &mut g.item;
                w.size = image_size(images, &w.path, ppp);
                w.tex = feed_image(images, &w.path);
                std::hash::BuildHasher::hash_one(
                    &rustc_hash::FxBuildHasher,
                    (
                        config_gen,
                        w.tex.as_ref().map(egui::TextureHandle::id),
                        w.size.x.to_bits(),
                        w.size.y.to_bits(),
                    ),
                )
            };
            if crate::viewer::show_deferred(ctx, &spec, w, sig, cmds, ImageWin::draw) {
                self.image_win = None;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn prefetch_images(
        &mut self,
        dv: &mut DocView,
        docp: &Document,
        lc: &LayCtx,
        #[cfg(feature = "pdf-view")] pdf: &mut crate::pdf::PdfPreview,
        off: f32,
        vh: f32,
        r: Range<usize>,
    ) {
        let pr = find_range(dv, off - vh, off + 2.0 * vh);
        let t1 = Instant::now();
        for i in (r.end..pr.end).chain((pr.start..r.start).rev()) {
            if is_hidden(dv, i) {
                continue;
            }
            if t1.elapsed() > IDLE_BUDGET {
                lc.ctx.request_repaint();
                break;
            }
            let mut none = 0;
            let l = get_layout(
                &mut self.core,
                #[cfg(feature = "pdf-view")]
                pdf,
                dv,
                docp,
                i,
                lc,
                true,
                &mut none,
            );
            let imgs = &mut self.core.images;
            match &l.body {
                Body::Image { path, size } => {
                    imgs.hint(path, size.x * lc.ppp);
                    imgs.prefetch(path);
                }
                Body::Diagram(d) => imgs.prefetch(&d.path),
                #[cfg(feature = "excalidraw")]
                Body::Excalidraw(e) => imgs.prefetch(&e.path),
                Body::Text { tb, .. } => prefetch_slots(imgs, tb, lc.ppp),
                Body::Table(t) => {
                    let view = egui::Rangef::new(off, off + vh);
                    prefetch_rows(imgs, t, dv.tops[i] + l.head_h, view, lc.ppp);
                }
                _ => {}
            }
        }
    }
}

#[derive(Default)]
struct Painted {
    cmds: Vec<Command>,
    hover: Option<popup::LinkHover>,
    scroll_to: Option<f32>,
    missing: bool,
    pending_visible: bool,
    toggled: Option<(u64, bool)>,
    opened: Option<(PathBuf, bool)>,
    open_diagram: Option<(u64, bool)>,
    copied: Option<(Sel, String, FxHashMap<usize, Arc<BlockLayout>>)>,
    #[cfg(feature = "plugins")]
    plugin_ctx: Option<PluginCtx>,
}

#[cfg(feature = "plugins")]
type PluginCtx = (
    String,
    iron_sheets_app_core::plugins::ContextMenuItem,
    Option<String>,
);

const KEY_LINE: f32 = 40.0;

fn key_scroll(ui: &egui::Ui, scroll: &mut PaneScroll) -> bool {
    use egui::{Key, Modifiers};
    let page = (scroll.viewport_h - KEY_LINE).max(KEY_LINE);
    let steps = [
        (Modifiers::NONE, Key::ArrowUp, -KEY_LINE),
        (Modifiers::NONE, Key::ArrowDown, KEY_LINE),
        (Modifiers::NONE, Key::PageUp, -page),
        (Modifiers::SHIFT, Key::Space, -page),
        (Modifiers::NONE, Key::PageDown, page),
        (Modifiers::NONE, Key::Space, page),
        (Modifiers::NONE, Key::Home, f32::NEG_INFINITY),
        (Modifiers::NONE, Key::End, f32::INFINITY),
    ];
    let step = ui.input_mut(|i| {
        steps
            .into_iter()
            .find(|(m, k, _)| i.modifiers == *m && i.consume_key(*m, *k))
    });
    let Some((.., dy)) = step else {
        return false;
    };
    scroll.force = Some((scroll.offset + dy).clamp(0.0, scroll.max_offset()));
    true
}

pub(crate) fn user_input(ctx: &egui::Context) -> bool {
    ctx.input(|i| {
        i.smooth_scroll_delta != egui::Vec2::ZERO
            || i.pointer.any_down()
            || i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key { pressed: true, .. }
                        | egui::Event::Text(_)
                        | egui::Event::Paste(_)
                )
            })
    })
}

#[cfg(all(feature = "pdf", feature = "pdf-view"))]
pub(crate) fn typed_anywhere(ctx: &egui::Context) -> bool {
    use egui::{Event, ImeEvent};
    ctx.input(|i| {
        i.raw.events.iter().any(|e| {
            matches!(
                e,
                Event::Key { pressed: true, .. }
                    | Event::Text(_)
                    | Event::Paste(_)
                    | Event::Cut
                    | Event::Ime(ImeEvent::Commit(_))
            )
        })
    })
}

#[allow(clippy::too_many_arguments)]
fn update_scroll_map(
    dv: &mut DocView,
    docp: &Document,
    tab: &mut PaneScroll,
    sync: bool,
    scrolling: bool,
    off: f32,
    vh: f32,
    anchor_force: Option<f32>,
) {
    let follow = if sync { tab.follow } else { None };
    let mut map_rebuilt = false;
    if dv.map_dirty {
        let n = docp.blocks.len();
        let mut pts = Vec::with_capacity(n * 2 + 2);
        let cont = |k: usize| {
            k > 0
                && docp
                    .blocks
                    .get(k)
                    .is_some_and(|b| b.continues_line_of(&docp.blocks[k - 1]))
        };
        for (i, b) in docp.blocks.iter().enumerate() {
            let bottom = dv.tops[i] + dv.heights[i];
            if !cont(i) {
                pts.push((b.lines.start as f32, dv.tops[i]));
            }
            if !cont(i + 1) {
                pts.push((b.lines.end as f32, bottom));
            } else if !cont(i) && b.lines.end > b.lines.start + 1 {
                pts.push(((b.lines.end - 1) as f32, bottom));
            }
        }
        pts.push((docp.line_count as f32, (dv.total - dv.end_pad).max(TOP_PAD)));
        tab.map = ScrollMap::from_points(pts);
        dv.map_dirty = false;
        map_rebuilt = true;
    }
    let vh_changed = (tab.viewport_h - vh).abs() > 0.5;
    tab.viewport_h = vh;
    match follow {
        Some(f) => {
            if (map_rebuilt || vh_changed) && (tab.force.is_some() || !scrolling) {
                let max = (dv.total - vh).max(0.0);
                let target = tab.follow_offset(f, max);
                if (target - off).abs() > STILL || tab.force.is_some() {
                    tab.force = Some(target);
                }
            }
        }
        None => {
            if let Some(f) = anchor_force {
                tab.force = Some(f);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn copy_menu(
    ui: &mut egui::Ui,
    bg: &egui::Response,
    sel: Option<Sel>,
    copy: bool,
    alt_line: &mut Option<u32>,
    ctx_line: Option<u32>,
    width: (bool, &mut bool),
    #[cfg(feature = "plugins")] plugins: (
        Option<&iron_sheets_app_core::plugins::PluginHost>,
        &mut Option<PluginCtx>,
    ),
    text: impl Fn(&Sel) -> String,
) -> Option<(Sel, String)> {
    let has_sel = sel.is_some_and(|s| s.anchor != s.cursor);
    let mut menu_copy = false;
    crate::anim::context_menu(bg, egui::PopupCloseBehavior::CloseOnClick, |ui| {
        menu_copy = ui
            .add_enabled(has_sel, egui::Button::new(tr("Copy")))
            .clicked();
        if ui.button(tr("Show in source")).clicked() {
            *alt_line = alt_line.or(ctx_line);
        }
        let mut on = width.0;
        *width.1 = ui.checkbox(&mut on, tr("Full width")).clicked();
        #[cfg(feature = "plugins")]
        if let Some(host) = plugins.0 {
            let items: Vec<_> = host
                .context_menu_items()
                .into_iter()
                .filter(|(_, c)| {
                    c.shown_on(iron_sheets_app_core::plugins::Surface::Preview)
                        && (!c.when_selection || has_sel)
                })
                .collect();
            if !items.is_empty() {
                ui.separator();
            }
            for (p, c) in items {
                if ui.button(&c.label).clicked() {
                    let picked = sel.filter(|_| has_sel).map(|s| text(&s));
                    *plugins.1 = Some((p.to_string(), c.clone(), picked));
                }
            }
        }
    });
    if copy {
        ui.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Copy)));
    }
    sel.filter(|_| copy || menu_copy).map(|s| (s, text(&s)))
}

fn stale_badge(ui: &mut egui::Ui, ctx: &Context, dv: &DocView, pane_rect: Rect) {
    let Some((_, since)) = dv.submitted else {
        return;
    };
    let elapsed = since.elapsed();
    if elapsed < STALE_CUE_AFTER {
        ctx.request_repaint_after(STALE_CUE_AFTER.saturating_sub(elapsed));
        return;
    }
    let badge_rect = Rect::from_min_max(
        pos2(
            (pane_rect.right() - 160.0).max(pane_rect.left() + 8.0),
            pane_rect.top() + 8.0,
        ),
        pos2(
            (pane_rect.right() - 10.0).max(pane_rect.left() + 80.0),
            pane_rect.top() + 36.0,
        ),
    );
    let mut overlay = ui.new_child(
        UiBuilder::new()
            .max_rect(badge_rect)
            .layout(egui::Layout::right_to_left(egui::Align::Min)),
    );
    egui::Frame::popup(overlay.style()).show(&mut overlay, |ui| {
        ui.weak(tr("Updating preview…"));
    });
}

fn follow_heading(
    ctx: &Context,
    dv: &DocView,
    docp: &Document,
    scroll: &mut PaneScroll,
    slot: &mut Option<String>,
) {
    if let Some(i) = slot.as_deref().and_then(|h| docp.find_fragment(h)) {
        if scroll.user_scrolled {
            *slot = None;
        } else {
            scroll.force = Some((dv.tops[i] - 8.0).max(0.0));
            ctx.request_repaint();
            if dv.exact[..=i].iter().all(|e| *e) && !dv.tops_dirty {
                *slot = None;
            }
        }
    } else {
        *slot = None;
    }
}

#[cfg(test)]
mod tests {
    use super::{IDLE_BUDGET, TYPING_HOLD, common_ends, idle_budget, pixel_snap, text_weight};
    use egui::epaint::FontColorTransferFunction as Tf;
    use egui::{Rect, pos2, vec2};
    use std::time::Duration;

    #[test]
    fn a_link_to_a_heading_in_a_file_keeps_the_heading() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (a, b) = (dir.path().join("a.md"), dir.path().join("b.md"));
        std::fs::write(&b, "# B\n").expect("write");
        let heading_of = |u: &str| match super::url_command(&a, u, false) {
            Some(super::Command::OpenLink {
                note,
                heading,
                from,
                ..
            }) => {
                assert_eq!((note.as_str(), from.as_ref()), ("", Some(&b)), "{u}");
                heading
            }
            Some(super::Command::OpenPath { .. }) => None,
            other => panic!("{u}: {other:?}"),
        };
        assert_eq!(heading_of("b.md#my-heading").as_deref(), Some("my-heading"));
        assert_eq!(heading_of("./b.md#a%20b").as_deref(), Some("a b"));
        assert_eq!(heading_of("b.md#"), None);
        assert_eq!(heading_of("b.md"), None);
    }

    #[test]
    fn the_caret_on_a_line_of_html_items_lands_in_its_item() {
        let text = "<ul><li>One</li><li>Two</li></ul>\n";
        let doc = iron_sheets_md::parse(text);
        let li = iron_sheets_app_core::editor::buffer::LineIndex::new(text);
        let block = |at| super::caret_spot(&doc, &li, text, at).map(|s| s.0);
        assert_eq!(block(9), Some(0));
        assert_eq!(block(21), Some(1));
    }

    #[test]
    fn formula_pictures_are_limited_by_their_bytes() {
        let ctx = egui::Context::default();
        let mut textures = super::MathTextures::default();
        for key in 0..12 {
            ctx.run_ui(egui::RawInput::default(), |_| {})
                .textures_delta
                .clear();
            let bm = big_formula(key);
            let id = super::math_texture(&mut textures, &ctx, &bm);
            assert_eq!(id, super::math_texture(&mut textures, &ctx, &bm));
            let bytes = textures.values().map(|(t, _)| t.byte_size());
            assert!(bytes.sum::<usize>() <= super::MATH_TEXTURE_BYTES + (16 << 20));
        }
    }

    #[test]
    fn formula_pictures_on_screen_are_loaded_once() {
        let ctx = egui::Context::default();
        let mut textures = super::MathTextures::default();
        let shown: Vec<_> = (0..8).map(big_formula).collect();
        let mut frame = || {
            ctx.run_ui(egui::RawInput::default(), |_| {})
                .textures_delta
                .clear();
            let ids = shown
                .iter()
                .map(|bm| super::math_texture(&mut textures, &ctx, bm));
            ids.collect::<Vec<_>>()
        };
        let first = frame();
        assert_eq!(first, frame());
        assert_eq!(first, frame());
    }

    fn big_formula(key: u64) -> crate::services::MathBitmap {
        crate::services::MathBitmap {
            key,
            width: 2048,
            height: 2048,
            rgba_premul: vec![0; 16 << 20],
            size_pt: [1.0; 2],
            baseline_pt: 1.0,
            latex: false,
            glyphs: vec![],
            glyph_text: String::new(),
        }
    }

    #[test]
    fn math_gets_the_text_weight_and_whole_pixels() {
        let px = [128, 128, 128, 128, 64, 0, 0, 64, 0, 0, 0, 0, 9, 9, 9, 255];
        assert_eq!(text_weight(&px, Tf::Off), px);
        assert_eq!(
            text_weight(&px, Tf::TwoCoverageMinusCoverageSq),
            [192, 192, 192, 192, 112, 0, 0, 112, 0, 0, 0, 0, 9, 9, 9, 255]
        );
        let r = pixel_snap(Rect::from_min_size(pos2(10.3, 4.5), vec2(20.2, 7.9)), 2.0);
        assert_eq!((r.min, r.size()), (pos2(10.5, 4.5), vec2(20.0, 8.0)));
    }

    #[test]
    fn find_marks_do_not_keep_a_layout_that_is_gone() {
        use super::{Arc, FindCache, Galley, KEEP_LINES_FROM};
        let mut model = iron_sheets_app_core::editor::find_model::FindModel::default();
        (model.open, model.query) = (true, "a".into());
        let hl = model.highlighter().expect("a query");
        let one = || {
            let job = egui::text::LayoutJob {
                text: format!("a b a{}", " ".repeat(KEEP_LINES_FROM)),
                ..Default::default()
            };
            Arc::new(Galley::concat(Arc::new(job), &[], 1.0))
        };
        let mut c = FindCache::default();
        let shown = one();
        let marks = c.marks(&hl, &shown);
        assert_eq!(marks.ranges, [0..1, 4..5]);
        for _ in 0..20 {
            c.marks(&hl, &one());
        }
        assert!(c.map.len() <= 2, "{}", c.map.len());
        assert!(Arc::ptr_eq(&marks, &c.marks(&hl, &shown)));
    }

    #[test]
    fn find_marks_of_a_table_with_many_cells_are_kept() {
        use super::{Arc, FIND_CACHE_MAX, FindCache, Galley};
        let mut model = iron_sheets_app_core::editor::find_model::FindModel::default();
        (model.open, model.query) = (true, "a".into());
        let hl = model.highlighter().expect("a query");
        let cells = |n: usize| -> Vec<Arc<Galley>> {
            let empty = || Arc::new(Galley::concat(Arc::default(), &[], 1.0));
            std::iter::repeat_with(empty).take(n).collect()
        };
        let shown = cells(4 * FIND_CACHE_MAX);
        let mut c = FindCache::default();
        let first: Vec<_> = shown.iter().map(|g| c.marks(&hl, g)).collect();
        for (g, m) in shown.iter().zip(&first) {
            assert!(Arc::ptr_eq(m, &c.marks(&hl, g)), "searched once");
        }
        drop(shown);
        for g in cells(40 * FIND_CACHE_MAX) {
            c.marks(&hl, &g);
        }
        assert!(c.map.len() <= 8 * FIND_CACHE_MAX + 1, "{}", c.map.len());
    }

    #[test]
    fn idle_budget_waits_for_a_pause() {
        assert_eq!(idle_budget(None), IDLE_BUDGET);
        assert_eq!(idle_budget(Some(TYPING_HOLD)), IDLE_BUDGET);
        assert_eq!(idle_budget(Some(Duration::ZERO)), Duration::ZERO);
        assert_eq!(
            idle_budget(Some(TYPING_HOLD - Duration::from_millis(1))),
            Duration::ZERO
        );
    }

    #[test]
    fn common_ends_never_overlap() {
        assert_eq!(common_ends(&[1, 2, 3, 4], &[1, 2, 9, 3, 4]), (2, 2));
        assert_eq!(common_ends(&[1, 2, 3], &[1, 2, 3]), (3, 0));
        assert_eq!(common_ends(&[1, 1], &[1, 1, 1]), (2, 0));
        assert_eq!(common_ends(&[], &[5]), (0, 0));
        assert_eq!(common_ends(&[7, 8], &[]), (0, 0));
    }
}
