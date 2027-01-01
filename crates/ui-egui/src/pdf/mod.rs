pub mod render;
pub mod state;
pub mod text;

use crate::icons::Icon;
use crate::state::AppState;
use egui::{Color32, Key, Rect, Sense, TextureHandle, TextureOptions, pos2, vec2};
use iron_sheets_app_core::command::Command;
use iron_sheets_app_core::i18n::{fill, tr, trn};
use iron_sheets_app_core::tabs::PdfTarget;
use iron_sheets_app_core::tr_noop;
use iron_sheets_core::links::format_pdf_wikilink;
use render::{PdfError, PdfMeta, PdfWorker, RenderKey, SearchJobSpec, WantedRender, WorkerMsg};
use rustc_hash::{FxHashMap, FxHashSet};
use state::{
    LruCache, MAX_PAGE_TEXTS, MAX_PAGE_TEXTURES, MAX_THUMB_TEXTURES, MAX_ZOOM, MIN_ZOOM,
    PAGE_MARGIN, PageLayout, THUMB_LABEL_H, THUMB_STRIP_WIDTH, THUMB_WIDTH, ZOOM_DEBOUNCE_MS,
    ZoomMode, bucket_scale, compute_page_layout, compute_thumb_layout, current_page_index,
    effective_zoom, match_scroll_offset, page_position, page_scroll_offset, position_offset,
    visible_page_range, zoom_anchor, zoom_bucket,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use text::{PageText, PdfSearchMatch, TextPos, TextSelection, search_text};

type VersionKey = (u64, Option<SystemTime>);
type MemoryPdf = (u64, Arc<Vec<u8>>);

const EMBED_SLOT_BIT: u64 = 1 << 62;
const EMBED_SLOT_KEEP_FRAMES: u64 = 300;
const KEY_LINE_STEP: f32 = 40.0;
const REREAD_AGAIN: Duration = Duration::from_secs(1);
const TEXTURE_BYTES: usize = 192 << 20;
const MIN_PAGE_TEXTURES: usize = 16;
const MIN_HIDDEN_PAGES: usize = 2;
const HIDDEN_AFTER_FRAMES: u64 = 30;
const PAGE_FAILED: &str = tr_noop!("This page cannot be drawn");

pub enum PdfEmbedStatus {
    Loading,
    Ready {
        page_idx: usize,
        page_count: usize,
        size: egui::Vec2,
        zoom_bucket: u16,
        invert: bool,
        doc_gen: u64,
        texture: Option<TextureHandle>,
    },
    Encrypted,
    Failed(String),
}

enum PdfDocState {
    Loading,
    Ready(PdfMeta),
    Encrypted,
    Failed(String),
}

struct PdfDoc {
    version_key: VersionKey,
    generation: u64,
    sized: u64,
    meta_requested: bool,
    state: PdfDocState,
    page_textures: LruCache<RenderKey, TextureHandle>,
    thumb_textures: LruCache<RenderKey, TextureHandle>,
    page_texts: LruCache<usize, Arc<PageText>>,
    stale: LruCache<usize, TextureHandle>,
    reread: Reread,
    embeds: LruCache<RenderKey, ()>,
    failed: Failed,
    seen: std::cell::Cell<u64>,
    shown_at: u64,
}

#[derive(Default)]
struct Failed {
    drawings: FxHashSet<RenderKey>,
    texts: FxHashSet<usize>,
    read_again: bool,
}

impl Failed {
    fn drawing(&self, page: usize) -> bool {
        (self.drawings.iter()).any(|k| k.page_idx == page && !k.is_thumb)
    }

    fn retry(&mut self, page: usize) {
        self.drawings.retain(|k| k.page_idx != page);
        self.texts.remove(&page);
        self.read_again = true;
    }
}

enum Reread {
    No,
    Asked,
    At(Instant),
    Last,
}

#[derive(Default)]
pub struct SyncIo {
    pub scroll: crate::scrollsync::PaneScroll,
    pub lines: crate::scrollsync::PageLines,
    pub caret: Option<f32>,
    pub caret_y: Option<f32>,
    pub click: Option<(usize, [f32; 2])>,
    pub moved: bool,
    map_key: Option<(u64, u32, u64)>,
}

struct Extra<'a> {
    stale: &'a LruCache<usize, TextureHandle>,
    failed: &'a mut Failed,
    sync: Option<&'a mut SyncIo>,
    doc_gen: u64,
    sized: bool,
    #[cfg(feature = "collab")]
    talk: &'a mut crate::collab::PdfCollab,
}

impl PdfDoc {
    fn new(version_key: VersionKey, generation: u64) -> Self {
        Self {
            version_key,
            generation,
            sized: 0,
            meta_requested: false,
            state: PdfDocState::Loading,
            page_textures: LruCache::new(MAX_PAGE_TEXTURES),
            thumb_textures: LruCache::new(MAX_THUMB_TEXTURES),
            page_texts: LruCache::new(MAX_PAGE_TEXTS),
            stale: LruCache::new(MAX_PAGE_TEXTURES),
            reread: Reread::No,
            embeds: LruCache::new(MAX_PAGE_TEXTURES),
            failed: Failed::default(),
            seen: std::cell::Cell::new(0),
            shown_at: 0,
        }
    }

    fn keep_only_embeds(&mut self) {
        let embeds = &self.embeds;
        self.page_textures.retain(|k| embeds.contains(k));
        self.stale
            .retain(|p| embeds.peek_iter().any(|(k, ())| k.page_idx == *p));
        self.thumb_textures.clear();
        self.page_texts.clear();
    }

    fn keep_as_stale(&mut self) {
        let mut best: FxHashMap<usize, (u16, TextureHandle)> = FxHashMap::default();
        for (k, t) in self.page_textures.peek_iter() {
            if !k.is_thumb && best.get(&k.page_idx).is_none_or(|b| b.0 < k.zoom_bucket) {
                best.insert(k.page_idx, (k.zoom_bucket, t.clone()));
            }
        }
        for (i, (_, t)) in best {
            self.stale.insert(i, t);
        }
        self.stale
            .trim(MIN_PAGE_TEXTURES, TEXTURE_BYTES, TextureHandle::byte_size);
        self.page_textures.clear();
        self.thumb_textures.clear();
        self.page_texts.clear();
    }

    fn read_again(&mut self, generation: u64) {
        self.generation = generation;
        self.meta_requested = false;
        self.failed = Failed::default();
        self.keep_as_stale();
        if matches!(self.state, PdfDocState::Ready(_)) {
            self.reread = Reread::Asked;
        } else {
            self.state = PdfDocState::Loading;
        }
    }

    fn wants_meta(&mut self) -> bool {
        if matches!(self.reread, Reread::At(t) if t <= Instant::now()) {
            self.reread = Reread::Last;
            self.meta_requested = false;
        }
        !std::mem::replace(&mut self.meta_requested, true)
    }

    fn sized(&self) -> bool {
        self.sized == self.generation
    }
}

#[derive(Default)]
pub struct PdfFindState {
    pub open: bool,
    pub query: String,
    pub case: bool,
    pub focus_field: bool,
    pub refocus_field: bool,
    pub search_id: u64,
    pub started_search_id: u64,
    pub doc_gen: u64,
    pub matches: Vec<PdfSearchMatch>,
    pub current: usize,
    pub scanning: bool,
    pub scanned_pages: usize,
    pub total_pages: usize,
    pub pending_jump: bool,
    pub pending_scroll_match: Option<PdfSearchMatch>,
    waits_for_text: bool,
    stay: bool,
    pub has_text: bool,
    pub failed_pages: usize,
}

impl PdfFindState {
    pub fn open(&mut self, prefill: Option<&str>) {
        if !self.open
            && let Some(s) = prefill.filter(|s| !s.is_empty() && !s.contains('\n'))
            && self.query != s
        {
            self.query = s.to_string();
            self.restart_search();
        }
        self.open = true;
        self.focus_field = true;
        if !self.query.is_empty()
            && (self.started_search_id != self.search_id || self.search_id == 0)
        {
            self.restart_search();
        }
    }

    pub fn close(&mut self) {
        self.open = false;
        self.focus_field = false;
        self.refocus_field = false;
        self.matches.clear();
        self.current = 0;
        self.scanning = false;
        self.scanned_pages = 0;
        self.pending_jump = false;
        self.pending_scroll_match = None;
        self.started_search_id = 0;
    }

    pub fn restart_search(&mut self) {
        self.search_id = self.search_id.wrapping_add(1).max(1);
        self.started_search_id = 0;
        self.matches.clear();
        self.current = 0;
        self.scanning = false;
        self.scanned_pages = 0;
        self.pending_jump = true;
        self.stay = false;
        self.pending_scroll_match = None;
        self.has_text = false;
        self.failed_pages = 0;
    }

    pub fn no_text(&self) -> bool {
        !self.query.is_empty()
            && !self.scanning
            && !self.has_text
            && self.failed_pages == 0
            && self.started_search_id != 0
            && self.total_pages > 0
            && self.scanned_pages >= self.total_pages
    }

    pub fn go(&mut self, step: isize) {
        let n = self.matches.len();
        if n == 0 {
            return;
        }
        self.current = (self.current as isize + step).rem_euclid(n as isize) as usize;
        self.pending_jump = false;
        self.scroll_to_current();
    }

    fn scroll_to_current(&mut self) {
        self.pending_scroll_match = self.matches.get(self.current).cloned();
        self.waits_for_text = false;
    }

    fn user_moved(&mut self) {
        self.stay = true;
        self.pending_scroll_match = None;
    }

    pub fn label(&self) -> String {
        if self.query.is_empty() {
            "- / -".to_string()
        } else if self.matches.is_empty() {
            if self.scanning {
                format!("0 / 0 ({}/{})", self.scanned_pages, self.total_pages)
            } else {
                "0 / 0".to_string()
            }
        } else if self.scanning {
            format!(
                "{} / {} ({}/{})",
                self.current + 1,
                self.matches.len(),
                self.scanned_pages,
                self.total_pages
            )
        } else {
            format!("{} / {}", self.current + 1, self.matches.len())
        }
    }

    fn jump(&mut self, from: usize, unread: usize, wrap: bool) {
        let next = (self.matches.iter())
            .position(|m| (from..unread).contains(&m.page_idx))
            .or((wrap && !self.matches.is_empty()).then_some(0));
        if let Some(i) = next.filter(|_| self.pending_jump) {
            self.current = i;
            self.pending_jump = false;
            if !self.stay {
                self.scroll_to_current();
            }
        }
    }

    fn merge(&mut self, items: Vec<render::SearchPageResult>, current_page: usize) {
        let place = |m: &PdfSearchMatch| (m.page_idx, m.char_range.start);
        let active = self.matches.get(self.current).map(place);
        let before = self.matches.len();
        for item in items {
            self.has_text |= item.has_text;
            let page_idx = item.page_idx;
            let found = item.matches.into_iter();
            self.matches.extend(found.map(|char_range| PdfSearchMatch {
                page_idx,
                char_range,
            }));
        }
        if self.matches.len() == before {
            return;
        }
        self.matches.sort_by_key(place);
        if self.pending_jump {
            self.jump(current_page, usize::MAX, true);
        } else if let Some(at) = active {
            self.current = self.matches.partition_point(|m| place(m) < at);
        }
    }
}

pub struct PdfTabState {
    pub zoom: ZoomMode,
    pub last_eff_zoom: f32,
    pub current_page: usize,
    pub page_input: String,
    pub page_input_editing: bool,
    pub show_thumbs: bool,
    pub dark_invert: bool,
    pub pending_scroll_page: Option<usize>,
    pub pending_thumb_scroll: Option<usize>,
    pub pending_target: Option<PdfTarget>,
    pub pending_selection: Option<(usize, usize, usize)>,
    pub pending_scroll_selection: Option<(usize, std::ops::Range<usize>)>,
    pub pending_zoom: Option<(u16, Instant)>,
    pub active_bucket: Option<u16>,
    pub selection: Option<TextSelection>,
    pub selection_doc_gen: u64,
    pub last_viewport: Option<Rect>,
    pub last_page_rects: Vec<(usize, Rect)>,
    pub find: PdfFindState,
    pub shown: Option<PathBuf>,
    pub pending_offset: Option<f32>,
    pub pos: Option<f32>,
    pub pending_pos: Option<f32>,
    pub pending_x: Option<f32>,
    zoom_at: Option<egui::Vec2>,
    bar_w: f32,
}

impl Default for PdfTabState {
    fn default() -> Self {
        Self {
            zoom: ZoomMode::FitWidth,
            last_eff_zoom: 1.0,
            current_page: 0,
            page_input: "1".to_string(),
            page_input_editing: false,
            show_thumbs: false,
            dark_invert: false,
            pending_scroll_page: None,
            pending_thumb_scroll: None,
            pending_target: None,
            pending_selection: None,
            pending_scroll_selection: None,
            pending_zoom: None,
            active_bucket: None,
            selection: None,
            selection_doc_gen: 0,
            last_viewport: None,
            last_page_rects: Vec::new(),
            find: PdfFindState::default(),
            shown: None,
            pending_offset: None,
            pos: None,
            pending_pos: None,
            pending_x: None,
            zoom_at: None,
            bar_w: 0.0,
        }
    }
}

#[derive(Default)]
pub struct PdfPreview {
    docs: FxHashMap<PathBuf, PdfDoc>,
    tabs: FxHashMap<u64, PdfTabState>,
    embed_slots: FxHashMap<u64, (PathBuf, u64)>,
    dark_invert_by_path: FxHashMap<PathBuf, bool>,
    pub professional: bool,
    worker: Option<PdfWorker>,
    worker_error: Option<String>,
    next_gen: u64,
    pub prune_again: bool,
    frame: u64,
    typ_wanted: FxHashSet<PathBuf>,
    typ_failed: FxHashMap<PathBuf, String>,
    spots: FxHashMap<PathBuf, (egui::Pos2, ZoomMode)>,
    #[cfg(feature = "collab")]
    talk_marks: crate::collab::PdfMarksCache,
}

pub fn page_label(page: usize, count: Option<usize>) -> String {
    match count {
        Some(m) => fill(
            tr("Page {n} of {m}"),
            &[
                ("n", &page.clamp(1, m.max(1)).to_string()),
                ("m", &m.to_string()),
            ],
        ),
        None => fill(tr("Page {n}"), &[("n", &page.max(1).to_string())]),
    }
}

pub fn placeholder_size(height: Option<f32>, max_w: f32) -> egui::Vec2 {
    let [w, h] = state::compute_embed_size([612.0, 792.0], Some(height.unwrap_or(180.0)), max_w);
    vec2(w, h)
}

pub fn is_embedded_pdf(path: &Path) -> bool {
    use iron_sheets_core::FileKind;
    let kind = FileKind::from_path(path);
    iron_sheets_core::kind::is_on(iron_sheets_core::kind::PDF)
        && (kind == FileKind::Pdf
            || (kind == FileKind::Typst && cfg!(all(feature = "typst", feature = "pdf"))))
}

fn typ_key(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push("\u{0}typst");
    PathBuf::from(s)
}

impl PdfPreview {
    fn switch_file(&mut self, old: PdfTabState, path: &Path, restore: bool) -> PdfTabState {
        if let (Some(p), Some(vp)) = (&old.shown, old.last_viewport) {
            if self.spots.len() >= iron_sheets_app_core::tabs::SPOTS_MAX {
                self.spots.clear();
            }
            self.spots.insert(p.clone(), (vp.min, old.zoom));
        }
        let spot = self.spots.get(path).copied();
        PdfTabState {
            zoom: spot.map_or(old.zoom, |s| s.1),
            show_thumbs: old.show_thumbs,
            dark_invert: old.dark_invert,
            shown: Some(path.to_path_buf()),
            pending_offset: restore.then(|| spot.map_or(0.0, |s| s.0.y)),
            pending_x: restore.then(|| spot.map_or(0.0, |s| s.0.x)),
            ..PdfTabState::default()
        }
    }

    pub fn take_typ_wanted(&mut self) -> Vec<PathBuf> {
        self.typ_wanted.drain().collect()
    }

    pub fn set_typ_failed(&mut self, path: &Path, error: Option<String>) {
        match error {
            Some(e) => self.typ_failed.insert(path.to_path_buf(), e),
            None => self.typ_failed.remove(path),
        };
    }

    pub fn has_typ(&self, path: &Path) -> bool {
        self.docs.contains_key(&typ_key(path))
    }

    pub fn feed_typ(
        &mut self,
        path: &Path,
        version: u64,
        bytes: Arc<Vec<u8>>,
        ctx: &egui::Context,
    ) {
        let key = typ_key(path);
        self.feed_memory(&key, (version + 1, None), bytes, ctx);
    }

    fn feed_memory(
        &mut self,
        path: &Path,
        version_key: (u64, Option<std::time::SystemTime>),
        bytes: Arc<Vec<u8>>,
        ctx: &egui::Context,
    ) {
        if self
            .docs
            .get(path)
            .is_some_and(|d| d.version_key == version_key)
        {
            return;
        }
        if self.ensure_worker().is_none() {
            return;
        }
        if let Some(w) = &self.worker {
            w.set_bytes(path, Some(bytes));
        }
        self.next_gen = self.next_gen.wrapping_add(1);
        let generation = self.next_gen;
        match self.docs.get_mut(path) {
            Some(doc) => {
                doc.version_key = version_key;
                doc.read_again(generation);
                doc.meta_requested = true;
                if let Some(w) = &self.worker {
                    w.invalidate(path, generation);
                    w.request_meta(path, generation, ctx);
                }
            }
            None => {
                let mut d = PdfDoc::new(version_key, generation);
                d.meta_requested = true;
                d.seen.set(self.frame);
                self.docs.insert(path.to_path_buf(), d);
                if let Some(w) = &self.worker {
                    w.request_meta(path, generation, ctx);
                }
            }
        }
    }

    fn ensure_worker(&mut self) -> Option<&PdfWorker> {
        if self.worker.is_none() && self.worker_error.is_none() {
            match PdfWorker::spawn() {
                Ok(w) => self.worker = Some(w),
                Err(e) => {
                    self.worker_error = Some(fill(
                        tr("Cannot start PDF renderer: {error}"),
                        &[("error", &e.to_string())],
                    ));
                }
            }
        }
        self.worker.as_ref()
    }

    pub fn in_flight(&self) -> usize {
        self.worker.as_ref().map_or(0, PdfWorker::in_flight)
    }

    pub fn invalidate(&mut self, path: &Path) {
        if let Some(doc) = self.docs.get_mut(&typ_key(path)) {
            doc.failed = Failed::default();
        }
        if iron_sheets_core::FileKind::from_path(path) != iron_sheets_core::FileKind::Pdf {
            return;
        }
        if let Some(doc) = self.docs.get_mut(path) {
            self.next_gen = self.next_gen.wrapping_add(1);
            doc.read_again(self.next_gen);
            if let Some(w) = &self.worker {
                w.invalidate(path, doc.generation);
            }
        }
    }

    pub fn last_viewport(&self, tab: u64) -> Option<Rect> {
        self.tabs.get(&tab).and_then(|t| t.last_viewport)
    }

    pub fn embed_invert(&self, path: &Path) -> bool {
        !self.professional && self.dark_invert_by_path.get(path).copied().unwrap_or(false)
    }

    pub fn embed_is_current(
        &self,
        path: &Path,
        doc_gen: u64,
        page_idx: usize,
        zoom_bucket: u16,
        invert: bool,
    ) -> bool {
        let Some(doc) = self.docs.get(path) else {
            return false;
        };
        doc.seen.set(self.frame);
        if doc.generation != doc_gen {
            return false;
        }
        let key = RenderKey {
            page_idx,
            zoom_bucket,
            invert,
            is_thumb: false,
        };
        doc.page_textures.contains(&key)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn request_embed(
        &mut self,
        slot_id: u64,
        path: &Path,
        page_1based: usize,
        height: Option<f32>,
        max_w: f32,
        dark_invert: bool,
        ctx: &egui::Context,
    ) -> PdfEmbedStatus {
        self.poll(ctx);
        if let Some(err) = &self.worker_error {
            return PdfEmbedStatus::Failed(err.clone());
        }
        let typ;
        let path =
            if iron_sheets_core::FileKind::from_path(path) == iron_sheets_core::FileKind::Typst {
                self.typ_wanted.insert(path.to_path_buf());
                if let Some(e) = self.typ_failed.get(path) {
                    return PdfEmbedStatus::Failed(e.clone());
                }
                typ = typ_key(path);
                if !self.docs.contains_key(&typ) {
                    let frame = ctx.cumulative_frame_nr_for(egui::ViewportId::ROOT);
                    self.embed_slots
                        .insert(slot_id | EMBED_SLOT_BIT, (typ, frame));
                    return PdfEmbedStatus::Loading;
                }
                typ.as_path()
            } else {
                path
            };
        if self.ensure_worker().is_none() {
            return PdfEmbedStatus::Failed(self.worker_error.clone().unwrap_or_default());
        }
        let slot_key = slot_id | EMBED_SLOT_BIT;
        let frame = ctx.cumulative_frame_nr_for(egui::ViewportId::ROOT);
        self.embed_slots
            .insert(slot_key, (path.to_path_buf(), frame));
        if !self.docs.contains_key(path) {
            self.next_gen = self.next_gen.wrapping_add(1);
            let generation = self.next_gen;
            let mut doc = PdfDoc::new((0, None), generation);
            doc.meta_requested = true;
            doc.seen.set(frame);
            self.docs.insert(path.to_path_buf(), doc);
            if let Some(w) = &self.worker {
                w.request_meta(path, generation, ctx);
            }
            return PdfEmbedStatus::Loading;
        }
        let Some(doc) = self.docs.get_mut(path) else {
            return PdfEmbedStatus::Loading;
        };
        if doc.wants_meta()
            && let Some(w) = &self.worker
        {
            w.request_meta(path, doc.generation, ctx);
        }
        doc.seen.set(frame);
        let doc_gen = doc.generation;
        match &doc.state {
            PdfDocState::Loading => PdfEmbedStatus::Loading,
            PdfDocState::Encrypted => PdfEmbedStatus::Encrypted,
            PdfDocState::Failed(e) => PdfEmbedStatus::Failed(e.clone()),
            PdfDocState::Ready(meta) => {
                let total = meta.page_sizes_pt.len();
                if total == 0 {
                    return PdfEmbedStatus::Failed(tr("PDF has no pages").into());
                }
                let page_idx = page_1based.max(1).clamp(1, total) - 1;
                let size_pt = meta.page_sizes_pt[page_idx];
                let [sw, sh] = state::compute_embed_size(size_pt, height, max_w);
                let eff_zoom =
                    (sw / (size_pt[0].max(1.0) * state::BASE_DPI_SCALE)).clamp(0.1, MAX_ZOOM);
                let bucket = zoom_bucket(eff_zoom, ctx.pixels_per_point());
                let key = RenderKey {
                    page_idx,
                    zoom_bucket: bucket,
                    invert: dark_invert,
                    is_thumb: false,
                };
                doc.embeds.insert(key, ());
                let exact = doc.page_textures.get(&key).cloned();
                let texture = if let Some(t) = exact {
                    if let Some(w) = &self.worker {
                        w.sync_wanted(slot_key, path, doc_gen, Vec::new(), 0, ctx);
                    }
                    Some(t)
                } else {
                    let max_side = ctx.input(|i| i.max_texture_side) as u32;
                    let failed = doc.failed.drawings.contains(&key);
                    let ask = doc.sized() && !failed;
                    if let Some(w) = self.worker.as_ref().filter(|_| ask) {
                        w.sync_wanted(
                            slot_key,
                            path,
                            doc_gen,
                            vec![WantedRender {
                                key,
                                scale: bucket_scale(bucket),
                                priority: 0,
                            }],
                            max_side,
                            ctx,
                        );
                    }
                    let old = find_fallback_texture(&doc.page_textures, page_idx, dark_invert)
                        .or(doc.stale.peek(&page_idx));
                    if failed && old.is_none() {
                        return PdfEmbedStatus::Failed(tr(PAGE_FAILED).into());
                    }
                    old.cloned()
                };
                PdfEmbedStatus::Ready {
                    page_idx,
                    page_count: total,
                    size: vec2(sw, sh),
                    zoom_bucket: bucket,
                    invert: dark_invert,
                    doc_gen,
                    texture,
                }
            }
        }
    }

    pub fn prune_tabs(&mut self, open_tab_ids: &[u64], open_paths: &[&Path]) {
        let mut removed = Vec::new();
        let spots = &mut self.spots;
        self.tabs.retain(|id, st| {
            let keep = open_tab_ids.contains(&(id & !EMBED_SLOT_BIT));
            if !keep {
                removed.push(*id);
                if let (Some(p), Some(vp)) = (st.shown.take(), st.last_viewport) {
                    if spots.len() >= iron_sheets_app_core::tabs::SPOTS_MAX {
                        spots.clear();
                    }
                    spots.insert(p, (vp.min, st.zoom));
                }
            }
            keep
        });
        if let Some(w) = &self.worker {
            for id in removed {
                w.clear_tab(id);
            }
        }
        use iron_sheets_core::FileKind;
        let hosts = open_paths
            .iter()
            .map(|p| FileKind::from_path(p))
            .any(|k| k.is_note() || k == FileKind::Html);
        let few = hosts && self.docs.len() <= 8;
        let recent = if hosts { EMBED_SLOT_KEEP_FRAMES } else { 2 };
        self.prune_again = false;
        let (worker, tabs, frame) = (&self.worker, &self.tabs, self.frame);
        let next_gen = self.next_gen.wrapping_add(1);
        let again = &mut self.prune_again;
        self.docs.retain(|p, doc| {
            if open_paths.contains(&p.as_path())
                || tabs.values().any(|t| t.shown.as_ref() == Some(p))
            {
                return true;
            }
            let seen = doc.seen.get();
            let on_screen = seen > 0 && seen + recent >= frame;
            let keep = on_screen || (few && !doc.embeds.is_empty());
            if keep {
                *again |= !hosts;
                doc.keep_only_embeds();
            } else if let Some(w) = worker {
                w.forget(p, next_gen);
            }
            keep
        });
    }

    fn free_hidden_pages(&mut self) {
        let last = |d: &PdfDoc| d.shown_at.max(d.seen.get());
        let hidden = |d: &&mut PdfDoc| last(d) + HIDDEN_AFTER_FRAMES < self.frame;
        let mut docs: Vec<&mut PdfDoc> = self.docs.values_mut().filter(hidden).collect();
        docs.sort_by_key(|d| std::cmp::Reverse(last(d)));
        let mut left = TEXTURE_BYTES;
        for d in docs {
            let size = TextureHandle::byte_size;
            d.page_textures.trim(MIN_HIDDEN_PAGES, left, size);
            let held = |c: &LruCache<RenderKey, _>| c.peek_iter().map(|(_, t)| size(t)).sum();
            let pages: usize = held(&d.page_textures);
            left = left.saturating_sub(pages);
            d.stale.trim(0, left, size);
            d.thumb_textures.trim(0, left, size);
            let rest = d.stale.peek_iter().map(|(_, t)| size(t)).sum::<usize>();
            left = left.saturating_sub(rest + held(&d.thumb_textures));
        }
    }

    pub fn prune_embeds(&mut self, frame: u64) {
        let mut removed = Vec::new();
        self.embed_slots.retain(|id, (_, last)| {
            let keep = *last + EMBED_SLOT_KEEP_FRAMES >= frame;
            if !keep {
                removed.push(*id);
            }
            keep
        });
        if let Some(w) = &self.worker {
            for id in removed {
                w.clear_tab(id);
            }
        }
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        self.frame = ctx.cumulative_frame_nr_for(egui::ViewportId::ROOT);
        let Some(w) = &self.worker else {
            return;
        };
        for msg in w.drain() {
            match msg {
                WorkerMsg::Meta {
                    path,
                    generation,
                    res,
                } => {
                    let Some(doc) = self.docs.get_mut(&path) else {
                        continue;
                    };
                    if doc.generation != generation {
                        continue;
                    }
                    let cut = match (&doc.state, &res) {
                        (PdfDocState::Ready(old), Ok(new)) => {
                            iron_sheets_core::FileKind::from_path(&path)
                                == iron_sheets_core::FileKind::Pdf
                                && new.page_sizes_pt.len() < old.page_sizes_pt.len()
                        }
                        (_, res) => res.is_err(),
                    };
                    if cut && matches!(doc.reread, Reread::Asked) {
                        doc.reread = Reread::At(Instant::now() + REREAD_AGAIN);
                        ctx.request_repaint_after_for(REREAD_AGAIN, egui::ViewportId::ROOT);
                        continue;
                    }
                    doc.reread = Reread::No;
                    doc.sized = generation;
                    let pages = res.as_ref().map_or(0, |m| m.page_sizes_pt.len());
                    doc.stale.retain(|p| *p < pages);
                    doc.state = match res {
                        Ok(meta) => PdfDocState::Ready(meta),
                        Err(PdfError::Encrypted) => PdfDocState::Encrypted,
                        Err(PdfError::Failed(e)) => PdfDocState::Failed(e),
                    };
                }
                WorkerMsg::Page {
                    path,
                    generation,
                    key,
                    res,
                } => {
                    let Some(doc) = self.docs.get_mut(&path) else {
                        continue;
                    };
                    if doc.generation != generation {
                        continue;
                    }
                    if !key.is_thumb {
                        doc.stale.retain(|p| *p != key.page_idx);
                    }
                    if res.is_err() {
                        doc.failed.drawings.insert(key);
                    }
                    if let Ok(image) = res {
                        let name = format!(
                            "pdf_{}_{}_{}_{}",
                            key.page_idx, key.zoom_bucket, key.invert, key.is_thumb
                        );
                        let tex = ctx.load_texture(name, image, TextureOptions::LINEAR);
                        if key.is_thumb {
                            doc.thumb_textures.insert(key, tex);
                        } else {
                            doc.page_textures.insert(key, tex);
                            doc.page_textures.trim(
                                MIN_PAGE_TEXTURES,
                                TEXTURE_BYTES,
                                TextureHandle::byte_size,
                            );
                        }
                        self.free_hidden_pages();
                    }
                }
                WorkerMsg::PageText {
                    path,
                    generation,
                    page_idx,
                    res,
                } => {
                    let Some(doc) = self.docs.get_mut(&path) else {
                        continue;
                    };
                    if doc.generation != generation {
                        continue;
                    }
                    if let Ok(pt) = res {
                        doc.page_texts.insert(page_idx, pt);
                        continue;
                    }
                    doc.failed.texts.insert(page_idx);
                    for tab in self.tabs.values_mut() {
                        if tab.shown.as_ref() != Some(&path) {
                            continue;
                        }
                        let waits = &mut tab.find.pending_scroll_match;
                        waits.take_if(|m| m.page_idx == page_idx);
                    }
                }
                WorkerMsg::SearchChunk {
                    tab_id,
                    path,
                    generation,
                    search_id,
                    items,
                    failed,
                    scanned,
                    total,
                    done,
                } => {
                    let Some(doc) = self.docs.get_mut(&path) else {
                        continue;
                    };
                    if doc.generation != generation {
                        continue;
                    }
                    let tab_matches = self.tabs.get(&tab_id).is_some_and(|t| {
                        t.find.open && t.find.doc_gen == generation && t.find.search_id == search_id
                    });
                    if tab_matches && let Some(tab_st) = self.tabs.get_mut(&tab_id) {
                        tab_st.find.merge(items, tab_st.current_page);
                        tab_st.find.failed_pages += failed;
                        tab_st.find.scanned_pages = scanned;
                        tab_st.find.total_pages = total;
                        tab_st.find.scanning = !done;
                        if done {
                            tab_st.find.jump(tab_st.current_page, usize::MAX, true);
                            tab_st.find.pending_jump = false;
                        }
                    }
                }
            }
        }
    }

    #[doc(hidden)]
    pub fn fail_page(&mut self, path: &Path, page: usize, drawing: bool) {
        let Some(doc) = self.docs.get_mut(path) else {
            return;
        };
        doc.page_texts.retain(|p| *p != page);
        doc.failed.texts.insert(page);
        for textures in [&mut doc.page_textures, &mut doc.thumb_textures] {
            let of_page = textures.peek_iter().map(|(k, _)| *k);
            let keys = of_page.filter(|k| drawing && k.page_idx == page);
            doc.failed.drawings.extend(keys);
            textures.retain(|k| !doc.failed.drawings.contains(k));
        }
    }

    pub fn page_count(&self, path: &Path) -> Option<usize> {
        match self.docs.get(path).map(|d| &d.state) {
            Some(PdfDocState::Ready(m)) => Some(m.page_sizes_pt.len()),
            _ => None,
        }
    }

    pub fn embed_page_count(&self, path: &Path) -> Option<usize> {
        match iron_sheets_core::FileKind::from_path(path) {
            iron_sheets_core::FileKind::Typst => self.page_count(&typ_key(path)),
            _ => self.page_count(path),
        }
    }

    pub fn cached_page_textures(&self, path: &Path) -> usize {
        self.docs.get(path).map_or(0, |d| {
            d.page_textures.len() + d.thumb_textures.len() + d.stale.len()
        })
    }

    pub fn typ_page_textures(&self, path: &Path) -> usize {
        self.cached_page_textures(&typ_key(path))
    }

    pub fn cached_page_texts(&self, path: &Path) -> usize {
        self.docs.get(path).map_or(0, |d| d.page_texts.len())
    }

    pub fn page_text(&self, path: &Path, page_idx: usize) -> Option<Arc<PageText>> {
        self.docs
            .get(path)
            .and_then(|d| d.page_texts.peek(&page_idx).cloned())
    }

    pub fn tab_page_rect(&self, tab_id: u64, page_idx: usize) -> Option<Rect> {
        self.tabs.get(&tab_id).and_then(|t| {
            t.last_page_rects
                .iter()
                .find(|(idx, _)| *idx == page_idx)
                .map(|(_, r)| *r)
        })
    }

    pub fn tab_selection(&self, tab_id: u64) -> Option<TextSelection> {
        self.tabs.get(&tab_id).and_then(|t| t.selection)
    }

    pub fn tab_find_state(&self, tab_id: u64) -> Option<(usize, usize, bool)> {
        self.tabs.get(&tab_id).filter(|t| t.find.open).map(|t| {
            let cur = if t.find.matches.is_empty() {
                0
            } else {
                t.find.current + 1
            };
            (cur, t.find.matches.len(), t.find.scanning)
        })
    }

    pub fn is_encrypted(&self, path: &Path) -> bool {
        matches!(
            self.docs.get(path).map(|d| &d.state),
            Some(PdfDocState::Encrypted)
        )
    }

    pub fn error(&self, path: &Path) -> Option<&str> {
        match self.docs.get(path).map(|d| &d.state) {
            Some(PdfDocState::Failed(e)) => Some(e.as_str()),
            _ => None,
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, state: &mut AppState, tab_index: usize) {
        self.show_with(ui, state, tab_index, None);
    }

    pub fn adopt(
        &mut self,
        tab: u64,
        path: &Path,
        at: iron_sheets_core::workspace::PdfView,
        thumbs: bool,
    ) {
        let st = self.tabs.entry(tab).or_default();
        st.shown = Some(path.to_path_buf());
        st.zoom = at.zoom;
        st.dark_invert = at.invert;
        st.show_thumbs = thumbs;
        st.pending_offset = None;
        st.pending_pos = Some(at.page);
        st.pending_x = Some(at.x);
    }

    pub fn shows_thumbs(&self, tab: u64) -> bool {
        self.tabs.get(&tab).is_some_and(|t| t.show_thumbs)
    }

    pub fn forget(&mut self, path: &Path) {
        if self.docs.remove(path).is_some()
            && let Some(w) = &self.worker
        {
            w.forget(path, self.next_gen.wrapping_add(1));
        }
    }

    pub fn prune(&mut self, tabs: &iron_sheets_app_core::tabs::Tabs, frame: u64) {
        if self.docs.is_empty() {
            return;
        }
        let ids: Vec<u64> = tabs.tabs.iter().map(|t| t.id).collect();
        let paths: Vec<&Path> = tabs.tabs.iter().map(|t| t.path.as_path()).collect();
        self.prune_embeds(frame);
        self.prune_tabs(&ids, &paths);
    }

    pub fn show_memory(
        &mut self,
        ui: &mut egui::Ui,
        state: &mut AppState,
        tab_index: usize,
        path: &Path,
        pdf: MemoryPdf,
        sync: &mut SyncIo,
    ) {
        self.show_with(ui, state, tab_index, Some((path, pdf, sync)));
    }

    fn show_with(
        &mut self,
        ui: &mut egui::Ui,
        state: &mut AppState,
        tab_index: usize,
        memory: Option<(&Path, MemoryPdf, &mut SyncIo)>,
    ) {
        let (tab_id, path, is_active, pending_pdf, saved) = {
            let Some(tab) = state.tabs.tabs.get_mut(tab_index) else {
                return;
            };
            (
                tab.id,
                memory
                    .as_ref()
                    .map_or_else(|| tab.path.clone(), |m| m.0.to_path_buf()),
                state.tabs.active == Some(tab_index),
                tab.pending_pdf.take(),
                tab.pdf,
            )
        };
        let mut memory = memory.map(|(_, pdf, sync)| (pdf, sync));
        let modal_open =
            state.settings.open || state.palette.open || state.dialogs.current.is_some();
        let version_key = match &memory {
            Some(((v, _), _)) => (*v + 1, None),
            None => state
                .docs
                .get(&path)
                .map_or((0, None), |d| (d.version, d.disk_mtime)),
        };
        let animations = state.config.animations_on(state.system_animations);

        let frame = ui.ctx().cumulative_frame_nr_for(egui::ViewportId::ROOT);
        self.prune(&state.tabs, frame);

        self.poll(ui.ctx());

        let existing = self.tabs.remove(&tab_id);
        let restored = saved.filter(|_| existing.is_none());
        let mut tab_st = existing.unwrap_or_default();
        let restore = pending_pdf.is_none() && memory.is_none();
        if tab_st.shown.as_ref() != Some(&path) {
            tab_st = self.switch_file(tab_st, &path, restore);
        }
        if let Some(v) = restored {
            tab_st.zoom = v.zoom;
            tab_st.dark_invert = v.invert;
            if restore {
                tab_st.pending_offset = None;
                tab_st.pending_pos = Some(v.page);
                tab_st.pending_x = Some(v.x);
            }
        }
        if let Some(target) = pending_pdf {
            tab_st.pending_target = Some(target);
        }
        let mut retry_requested = false;
        let mut read_again = false;
        let mut commands = Vec::new();
        let mut copy_page_link = false;
        let mut copy_sel_link = false;

        if self.worker_error.is_none() {
            let _ = self.ensure_worker();
        }

        if let (Some(((_, bytes), _)), Some(w)) = (&memory, &self.worker)
            && self
                .docs
                .get(&path)
                .is_none_or(|d| d.version_key != version_key)
        {
            w.set_bytes(&path, Some(bytes.clone()));
        }
        if !self.docs.contains_key(&path) {
            self.next_gen = self.next_gen.wrapping_add(1);
            let generation = self.next_gen;
            let mut d = PdfDoc::new(version_key, generation);
            d.meta_requested = true;
            self.docs.insert(path.clone(), d);
            if let Some(w) = &self.worker {
                w.request_meta(&path, generation, ui.ctx());
            }
        } else if let Some(doc) = self.docs.get_mut(&path) {
            if doc.version_key != version_key {
                if doc.version_key == (0, None) {
                    doc.version_key = version_key;
                } else {
                    self.next_gen = self.next_gen.wrapping_add(1);
                    doc.version_key = version_key;
                    doc.read_again(self.next_gen);
                    if let Some(w) = &self.worker {
                        w.invalidate(&path, doc.generation);
                    }
                }
            }
            if doc.wants_meta()
                && let Some(w) = &self.worker
            {
                w.request_meta(&path, doc.generation, ui.ctx());
            }
        }

        let preview_only = state
            .tabs
            .tabs
            .get(tab_index)
            .is_some_and(|t| t.view == iron_sheets_core::config::ViewMode::Preview);
        if is_active && state.find_request && (memory.is_none() || preview_only) {
            state.find_request = false;
            let prefill = self
                .docs
                .get(&path)
                .and_then(|doc| collect_selected_text(tab_st.selection, &doc.page_texts));
            tab_st.find.open(prefill.as_deref());
        }

        let page_count = self.page_count(&path);

        let professional = state.config.professional;
        self.professional = professional;
        let failed = self.worker_error.is_some()
            || self
                .docs
                .get(&path)
                .is_some_and(|d| matches!(d.state, PdfDocState::Failed(_)));
        ui.add_enabled_ui(!failed, |ui| {
            toolbar(
                ui,
                tab_id,
                &path,
                &mut tab_st,
                page_count,
                &mut commands,
                (&mut copy_page_link, &mut copy_sel_link),
                professional,
            );
        });
        let chosen_invert = tab_st.dark_invert;
        tab_st.dark_invert = chosen_invert && !professional;
        self.dark_invert_by_path.insert(path.clone(), chosen_invert);
        ui.separator();

        if tab_st.find.open {
            find_bar(
                ui,
                tab_id,
                is_active,
                &state.keymap,
                modal_open,
                &mut tab_st.find,
            );
            ui.separator();
        }

        #[cfg(feature = "collab")]
        let mut talk = if memory.is_none() {
            crate::collab::pdf_collab(state, &path, &mut self.talk_marks)
        } else {
            crate::collab::PdfCollab::default()
        };
        if let Some(err) = &self.worker_error {
            draw_failed(ui, err, &path, &mut retry_requested, &mut commands);
        } else {
            let doc_gen = self.docs.get(&path).map_or(0, |d| d.generation);
            let doc_state_tag = self.docs.get(&path).map(|d| match &d.state {
                PdfDocState::Loading => 0,
                PdfDocState::Ready(_) => 1,
                PdfDocState::Encrypted => 2,
                PdfDocState::Failed(_) => 3,
            });
            match doc_state_tag {
                Some(0) | None => {
                    draw_loading_placeholder(ui, animations);
                }
                Some(2) => {
                    draw_encrypted(ui, &path, &mut commands);
                }
                Some(3) => {
                    let msg = self
                        .docs
                        .get(&path)
                        .and_then(|d| match &d.state {
                            PdfDocState::Failed(m) => Some(m.clone()),
                            _ => None,
                        })
                        .unwrap_or_default();
                    draw_failed(ui, &msg, &path, &mut retry_requested, &mut commands);
                }
                Some(1) => {
                    if let Some(doc) = self.docs.get_mut(&path) {
                        doc.shown_at = self.frame;
                        if tab_st.selection_doc_gen != doc_gen {
                            tab_st.selection = None;
                            tab_st.pending_selection = None;
                            tab_st.pending_scroll_selection = None;
                            tab_st.selection_doc_gen = doc_gen;
                        }
                        let page_sizes = match &doc.state {
                            PdfDocState::Ready(m) => m.page_sizes_pt.clone(),
                            _ => Vec::new(),
                        };
                        if doc.sized()
                            && let Some(target) = tab_st.pending_target.take()
                            && !page_sizes.is_empty()
                        {
                            let total = page_sizes.len();
                            let page_idx = target.page.unwrap_or(1).clamp(1, total) - 1;
                            tab_st.current_page = page_idx;
                            if !tab_st.page_input_editing {
                                tab_st.page_input = (page_idx + 1).to_string();
                            }
                            tab_st.pending_scroll_page = Some(page_idx);
                            if tab_st.show_thumbs {
                                tab_st.pending_thumb_scroll = Some(page_idx);
                            }
                            tab_st.pending_selection =
                                target.selection.map(|(a, b)| (page_idx, a, b));
                            tab_st.pending_scroll_selection = None;
                        }
                        if doc.sized() {
                            sync_find_with_doc(
                                tab_id,
                                &path,
                                doc_gen,
                                page_sizes.len(),
                                tab_st.current_page,
                                &mut tab_st.find,
                                &doc.page_texts,
                                self.worker.as_ref(),
                                ui.ctx(),
                            );
                        }
                        let mut extra = Extra {
                            stale: &doc.stale,
                            sync: memory.as_mut().map(|m| &mut *m.1),
                            doc_gen,
                            sized: doc.sized(),
                            failed: &mut doc.failed,
                            #[cfg(feature = "collab")]
                            talk: &mut talk,
                        };
                        let again = ui.ctx().will_discard().then_some((
                            tab_st.pending_offset,
                            tab_st.pending_pos,
                            tab_st.pending_x,
                        ));
                        show_ready_pdf(
                            ui,
                            tab_id,
                            &path,
                            doc_gen,
                            &page_sizes,
                            &mut tab_st,
                            &mut doc.page_textures,
                            &mut doc.thumb_textures,
                            &mut doc.page_texts,
                            self.worker.as_ref(),
                            animations,
                            is_active && !modal_open,
                            &mut copy_page_link,
                            &mut copy_sel_link,
                            &mut extra,
                        );
                        read_again = std::mem::take(&mut doc.failed.read_again);
                        if let Some((offset, pos, x)) = again {
                            tab_st.pending_offset = offset;
                            tab_st.pending_pos = pos;
                            tab_st.pending_x = x;
                        }
                    }
                }
                _ => {}
            }
        }

        if read_again {
            self.invalidate(&path);
        }
        if retry_requested {
            self.worker_error = None;
            let _ = self.ensure_worker();
            self.next_gen = self.next_gen.wrapping_add(1);
            let generation = self.next_gen;
            let mut d = PdfDoc::new(version_key, generation);
            d.state = PdfDocState::Loading;
            self.docs.insert(path.clone(), d);
            if let Some(w) = &self.worker {
                w.invalidate(&path, generation);
                w.request_meta(&path, generation, ui.ctx());
            }
        }

        if copy_page_link || copy_sel_link {
            let target = state.indexer.index().try_read().map_or_else(
                || {
                    path.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                },
                |ix| ix.wiki_target(&path),
            );
            let target = match path.extension().and_then(|e| e.to_str()) {
                Some(ext)
                    if iron_sheets_core::FileKind::from_path(&path)
                        == iron_sheets_core::FileKind::Typst
                        && !target.ends_with(&format!(".{ext}")) =>
                {
                    format!("{target}.{ext}")
                }
                _ => target,
            };
            let link = if copy_sel_link {
                tab_st.selection.filter(|s| !s.is_empty()).and_then(|sel| {
                    let (a, b) = sel.ordered();
                    let end_char = if b.page_idx == a.page_idx {
                        b.char_idx
                    } else {
                        self.docs
                            .get(&path)
                            .and_then(|d| d.page_texts.peek(&a.page_idx))
                            .map_or(a.char_idx, |pt| pt.chars.len())
                    };
                    (a.char_idx < end_char).then(|| {
                        format_pdf_wikilink(&target, a.page_idx + 1, Some((a.char_idx, end_char)))
                    })
                })
            } else {
                Some(format_pdf_wikilink(&target, tab_st.current_page + 1, None))
            };
            if let Some(link) = link {
                ui.ctx().copy_text(link.clone());
                state
                    .status
                    .info(fill(tr("Copied {link}"), &[("link", &link)]));
            }
        }

        if let Some(tab) = state.tabs.tabs.get_mut(tab_index) {
            tab.pdf = Some(iron_sheets_core::workspace::PdfView {
                zoom: tab_st.zoom,
                page: tab_st
                    .pending_pos
                    .or(tab_st.pos)
                    .or(saved.map(|v| v.page))
                    .unwrap_or(0.0),
                invert: chosen_invert,
                x: tab_st
                    .pending_x
                    .or(tab_st.last_viewport.map(|v| v.min.x))
                    .or(saved.map(|v| v.x))
                    .unwrap_or(0.0),
            });
        }
        tab_st.dark_invert = chosen_invert;
        self.tabs.insert(tab_id, tab_st);
        #[cfg(feature = "collab")]
        commands.append(&mut talk.out);
        state.commands.extend(commands);
    }
}

#[allow(clippy::too_many_arguments)]
fn toolbar(
    ui: &mut egui::Ui,
    tab_id: u64,
    path: &Path,
    tab_st: &mut PdfTabState,
    page_count: Option<usize>,
    commands: &mut Vec<Command>,
    (copy_page_link, copy_sel_link): (&mut bool, &mut bool),
    professional: bool,
) {
    let avail = ui.available_width();
    let compact = tab_st.bar_w > avail;
    ui.horizontal(|ui| {
        ui.add_space(4.0);
        ui.spacing_mut().item_spacing.x = 4.0;

        if crate::icons::toggle(ui, Icon::List, tr("Thumbnails"), tab_st.show_thumbs)
            .on_hover_text(tr("Toggle page thumbnails"))
            .clicked()
        {
            tab_st.show_thumbs = !tab_st.show_thumbs;
            tab_st.pending_scroll_page = Some(tab_st.current_page);
            if tab_st.show_thumbs {
                tab_st.pending_thumb_scroll = Some(tab_st.current_page);
            }
        }

        ui.separator();

        let total = page_count.unwrap_or(0);
        let can_prev = total > 0 && tab_st.current_page > 0;
        let can_next = total > 0 && tab_st.current_page + 1 < total;

        let prev_resp = ui
            .add_enabled_ui(can_prev, |ui| {
                crate::icons::button(ui, Icon::Up, tr("Previous page"))
            })
            .inner;
        if prev_resp.clicked() && can_prev {
            let target = tab_st.current_page - 1;
            tab_st.current_page = target;
            tab_st.page_input = (target + 1).to_string();
            tab_st.pending_scroll_page = Some(target);
            tab_st.pending_thumb_scroll = Some(target);
        }

        let input_id = ui.scope_id().with(("pdf_page_input", tab_id));
        let was_editing = tab_st.page_input_editing;
        let page_edit = ui.add_enabled(
            total > 0,
            egui::TextEdit::singleline(&mut tab_st.page_input)
                .id(input_id)
                .desired_width(36.0)
                .align(egui::Align2::CENTER_CENTER),
        );
        crate::theme::name_field(&page_edit, tr("Page number"));
        tab_st.page_input_editing = page_edit.has_focus();
        let enter_pressed = page_edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if enter_pressed || (page_edit.lost_focus() && was_editing) {
            if let Ok(n) = tab_st.page_input.trim().parse::<usize>() {
                if total > 0 {
                    let target = n.clamp(1, total) - 1;
                    tab_st.current_page = target;
                    tab_st.page_input = (target + 1).to_string();
                    tab_st.pending_scroll_page = Some(target);
                    tab_st.pending_thumb_scroll = Some(target);
                }
            } else {
                tab_st.page_input = (tab_st.current_page + 1).to_string();
            }
        }

        let total_label = if total > 0 {
            format!("/ {total}")
        } else {
            "/ —".to_string()
        };
        ui.label(egui::RichText::new(total_label).weak().monospace());

        let next_resp = ui
            .add_enabled_ui(can_next, |ui| {
                crate::icons::button(ui, Icon::Down, tr("Next page"))
            })
            .inner;
        if next_resp.clicked() && can_next {
            let target = tab_st.current_page + 1;
            tab_st.current_page = target;
            tab_st.page_input = (target + 1).to_string();
            tab_st.pending_scroll_page = Some(target);
            tab_st.pending_thumb_scroll = Some(target);
        }

        ui.separator();

        if crate::icons::toggle(
            ui,
            Icon::FitWidth,
            tr("Fit width"),
            tab_st.zoom == ZoomMode::FitWidth,
        )
        .on_hover_text(tr("Fit page width to pane"))
        .clicked()
        {
            tab_st.zoom = ZoomMode::FitWidth;
            tab_st.pending_zoom = None;
        }

        let actual = matches!(tab_st.zoom, ZoomMode::Scale(z) if (z - 1.0).abs() < 0.01);
        let (mut fit_h, mut one) = (false, false);
        if !compact {
            fit_h = crate::icons::toggle(
                ui,
                Icon::FitHeight,
                tr("Fit height"),
                tab_st.zoom == ZoomMode::FitHeight,
            )
            .on_hover_text(tr("Fit page height to pane"))
            .clicked();
            one = crate::icons::toggle(ui, Icon::ActualSize, "100%", actual)
                .on_hover_text(tr("Actual size (100%)"))
                .clicked();
        }

        if crate::icons::button(ui, Icon::ZoomOut, tr("Zoom out")).clicked() {
            let z = (tab_st.last_eff_zoom * 0.8).clamp(MIN_ZOOM, MAX_ZOOM);
            tab_st.zoom = ZoomMode::Scale(z);
            tab_st.pending_zoom = None;
        }

        let pct = (tab_st.last_eff_zoom * 100.0).round() as u32;
        ui.label(egui::RichText::new(format!("{pct}%")).weak().monospace());

        if crate::icons::button(ui, Icon::ZoomIn, tr("Zoom in")).clicked() {
            let z = (tab_st.last_eff_zoom * 1.25).clamp(MIN_ZOOM, MAX_ZOOM);
            tab_st.zoom = ZoomMode::Scale(z);
            tab_st.pending_zoom = None;
        }

        ui.separator();

        let can_copy_page = total > 0;
        let can_copy_sel = total > 0 && tab_st.selection.is_some_and(|s| !s.is_empty());
        let (mut invert, mut find, mut external) = (false, false, false);
        if compact {
            ui.menu_button("\u{2026}", |ui| {
                fit_h = ui
                    .selectable_label(
                        tab_st.zoom == ZoomMode::FitHeight,
                        tr("Fit page height to pane"),
                    )
                    .clicked();
                one = ui
                    .selectable_label(actual, tr("Actual size (100%)"))
                    .clicked();
                if !professional {
                    invert = ui
                        .selectable_label(
                            tab_st.dark_invert,
                            tr("Invert page colors for dark mode"),
                        )
                        .clicked();
                }
                find = ui
                    .selectable_label(tab_st.find.open, tr("Find in PDF"))
                    .clicked();
                *copy_page_link |= ui
                    .add_enabled(can_copy_page, egui::Button::new(tr("Copy link to page")))
                    .clicked();
                *copy_sel_link |= ui
                    .add_enabled(
                        can_copy_sel,
                        egui::Button::new(tr("Copy link to selection")),
                    )
                    .clicked();
                external = ui.button(tr("Open externally")).clicked();
            })
            .response
            .on_hover_text(tr("More"));
        } else {
            invert = !professional
                && crate::icons::toggle(ui, Icon::Contrast, tr("Invert"), tab_st.dark_invert)
                    .on_hover_text(tr("Invert page colors for dark mode"))
                    .clicked();
            find = crate::icons::toggle(ui, Icon::Search, tr("Find"), tab_st.find.open)
                .on_hover_text(tr("Find in PDF"))
                .clicked();
            *copy_page_link |= ui
                .add_enabled_ui(can_copy_page, |ui| {
                    crate::icons::button(ui, Icon::Link, tr("Copy link to page"))
                })
                .inner
                .clicked()
                && can_copy_page;
            *copy_sel_link |= ui
                .add_enabled_ui(can_copy_sel, |ui| {
                    crate::icons::button(ui, Icon::Copy, tr("Copy link to selection"))
                })
                .inner
                .clicked()
                && can_copy_sel;
            external = crate::icons::icon_button(ui, Icon::External, tr("Open externally"))
                .on_hover_text(tr("Open in the default app"))
                .clicked();
            tab_st.bar_w = ui.min_rect().width();
            if tab_st.bar_w > avail {
                ui.ctx().request_discard("pdf toolbar overflow");
            }
        }
        if fit_h {
            tab_st.zoom = ZoomMode::FitHeight;
            tab_st.pending_zoom = None;
        }
        if one {
            tab_st.zoom = ZoomMode::Scale(1.0);
            tab_st.pending_zoom = None;
        }
        if invert {
            tab_st.dark_invert = !tab_st.dark_invert;
        }
        if find {
            if tab_st.find.open {
                tab_st.find.close();
            } else {
                tab_st.find.open(None);
            }
        }
        if external {
            commands.push(Command::OpenExternal(path.to_path_buf()));
        }
    });
}

fn find_bar(
    ui: &mut egui::Ui,
    tab_id: u64,
    is_active: bool,
    keymap: &crate::keymap::Keymap,
    modal_open: bool,
    find: &mut PdfFindState,
) {
    let field_id = ui.scope_id().with(("pdf_find_query", tab_id));
    let mut nav: isize = 0;
    let mut close = false;
    let mut bar_had_focus = false;
    let shift = ui.input(|i| i.modifiers.shift);

    ui.horizontal_wrapped(|ui| {
        ui.add_space(4.0);
        ui.spacing_mut().item_spacing.x = 4.0;

        let r = egui::TextEdit::singleline(&mut find.query)
            .id(field_id)
            .hint_text(tr("Find"))
            .desired_width(180.0)
            .show(ui);
        crate::theme::name_field(&r.response, tr("Find in PDF"));
        bar_had_focus |= r.response.has_focus() || r.response.lost_focus();

        if find.focus_field {
            find.focus_field = false;
            r.response.request_focus();
            if let Some(mut st) = egui::text_edit::TextEditState::load(ui.ctx(), field_id) {
                let len = find.query.chars().count();
                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(len),
                )));
                st.store(ui.ctx(), field_id);
            }
        } else if find.refocus_field {
            find.refocus_field = false;
            r.response.request_focus();
        }

        if r.response.changed() {
            find.restart_search();
        }

        if r.response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            find.refocus_field = true;
            nav = if shift { -1 } else { 1 };
        }

        let aa = ui
            .selectable_label(find.case, "Aa")
            .on_hover_text(tr("Match case"));
        bar_had_focus |= aa.has_focus() || aa.lost_focus();
        if aa.clicked() {
            find.case = !find.case;
            find.restart_search();
            aa.request_focus();
        }

        let label = find.label();
        if find.failed_pages > 0 && !find.scanning {
            let failed = trn(
                "{n} page unreadable",
                "{n} pages unreadable",
                find.failed_pages,
            );
            ui.label(
                egui::RichText::new(format!("{label} · {failed}"))
                    .color(ui.visuals().error_fg_color),
            );
            if ui.button(tr("Retry")).clicked() {
                find.restart_search();
            }
        } else if find.no_text() {
            ui.label(egui::RichText::new(tr("No text in this PDF")).weak())
                .on_hover_text(tr("No text layer (scanned PDF): nothing to search"));
        } else if find.scanning {
            ui.label(egui::RichText::new(label).weak().monospace());
        } else {
            ui.label(egui::RichText::new(label).monospace());
        }

        let prev = crate::icons::button(ui, Icon::Up, tr("Previous"));
        bar_had_focus |= prev.has_focus() || prev.lost_focus();
        if prev.clicked() {
            nav = -1;
            prev.request_focus();
        }

        let next = crate::icons::button(ui, Icon::Down, tr("Next"));
        bar_had_focus |= next.has_focus() || next.lost_focus();
        if next.clicked() {
            nav = 1;
            next.request_focus();
        }

        let close_btn = crate::icons::button(ui, Icon::Close, tr("Close"));
        bar_had_focus |= close_btn.has_focus() || close_btn.lost_focus();
        if close_btn.clicked() {
            close = true;
        }
    });

    if is_active && !modal_open {
        ui.input_mut(|i| {
            if crate::keys_egui::editor_pressed(keymap, i, "editor.find_prev") {
                nav = -1;
            } else if crate::keys_egui::editor_pressed(keymap, i, "editor.find_next") {
                nav = 1;
            }
        });
        let esc = (bar_had_focus || ui.memory(|m| m.focused().is_none()))
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        if esc {
            close = true;
        }
    }

    if nav != 0 {
        find.go(nav);
    }
    if close {
        find.close();
    }
}

#[allow(clippy::too_many_arguments)]
fn sync_find_with_doc(
    tab_id: u64,
    path: &Path,
    doc_gen: u64,
    total_pages: usize,
    current_page: usize,
    find: &mut PdfFindState,
    page_texts: &LruCache<usize, Arc<PageText>>,
    worker: Option<&PdfWorker>,
    ctx: &egui::Context,
) {
    if find.doc_gen != doc_gen {
        find.doc_gen = doc_gen;
        if find.open && !find.query.is_empty() {
            let stay = find.stay || !find.pending_jump;
            find.restart_search();
            find.stay = stay;
        }
    }
    if !find.open || find.query.is_empty() {
        if !find.matches.is_empty() || find.scanning || find.started_search_id != 0 {
            find.matches.clear();
            find.current = 0;
            find.scanning = false;
            find.scanned_pages = 0;
            find.started_search_id = 0;
        }
        if let Some(w) = worker {
            w.sync_search(tab_id, None, ctx);
        }
        return;
    }
    if find.started_search_id == find.search_id {
        return;
    }

    find.started_search_id = find.search_id;
    find.matches.clear();
    find.current = 0;
    find.total_pages = total_pages;
    find.has_text = false;
    find.failed_pages = 0;

    let mut missing_pages = Vec::new();
    for page_idx in 0..total_pages {
        if let Some(pt) = page_texts.peek(&page_idx) {
            find.has_text |= pt.has_text();
            for char_range in search_text(&pt.text, &find.query, find.case) {
                find.matches.push(PdfSearchMatch {
                    page_idx,
                    char_range,
                });
            }
        } else {
            missing_pages.push(page_idx);
        }
    }
    find.scanned_pages = total_pages.saturating_sub(missing_pages.len());
    find.scanning = !missing_pages.is_empty();

    let after = missing_pages.partition_point(|p| *p < current_page);
    missing_pages.rotate_left(after);
    let unread = missing_pages.first().filter(|p| **p >= current_page);
    find.jump(
        current_page,
        unread.copied().unwrap_or(usize::MAX),
        missing_pages.is_empty(),
    );

    if let Some(w) = worker {
        if missing_pages.is_empty() {
            w.sync_search(tab_id, None, ctx);
        } else {
            w.sync_search(
                tab_id,
                Some(SearchJobSpec {
                    path: path.to_path_buf(),
                    generation: doc_gen,
                    search_id: find.search_id,
                    query: find.query.clone(),
                    case_sensitive: find.case,
                    missing_pages,
                    total_pages,
                }),
                ctx,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn show_ready_pdf(
    ui: &mut egui::Ui,
    tab_id: u64,
    path: &Path,
    doc_gen: u64,
    page_sizes: &[[f32; 2]],
    tab_st: &mut PdfTabState,
    page_textures: &mut LruCache<RenderKey, TextureHandle>,
    thumb_textures: &mut LruCache<RenderKey, TextureHandle>,
    page_texts: &mut LruCache<usize, Arc<PageText>>,
    worker: Option<&PdfWorker>,
    animations: bool,
    is_active: bool,
    copy_page_link: &mut bool,
    copy_sel_link: &mut bool,
    extra: &mut Extra,
) {
    let ppp = ui.ctx().pixels_per_point();
    let max_side = ui.ctx().input(|i| i.max_texture_side) as u32;
    let mut wanted = Vec::new();
    let mut wanted_text = Vec::new();
    let thumb_bucket = zoom_bucket(0.25, ppp);

    if let Some((sel_page, s0, s1)) = tab_st.pending_selection {
        if let Some(pt) = page_texts.peek(&sel_page) {
            tab_st.pending_selection = None;
            let n = pt.chars.len();
            let a = s0.min(n);
            let b = s1.min(n);
            if a < b {
                tab_st.selection = Some(TextSelection {
                    anchor: TextPos {
                        page_idx: sel_page,
                        char_idx: a,
                    },
                    cursor: TextPos {
                        page_idx: sel_page,
                        char_idx: b,
                    },
                });
                tab_st.pending_scroll_selection = Some((sel_page, a..b));
            }
        } else if extra.failed.texts.contains(&sel_page) {
            tab_st.pending_selection = None;
        } else {
            wanted_text.push((sel_page, 0));
        }
    }

    if tab_st.show_thumbs {
        let avail_h = ui.available_height().max(48.0);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                vec2(THUMB_STRIP_WIDTH, avail_h),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    let thumb_layout = compute_thumb_layout(page_sizes);
                    egui::ScrollArea::vertical()
                        .id_salt((tab_id, "pdf_thumbs"))
                        .auto_shrink([false, false])
                        .show_viewport(ui, |ui, vp| {
                            let (strip_rect, _) = ui.allocate_exact_size(
                                vec2(THUMB_STRIP_WIDTH - 8.0, thumb_layout.total_height),
                                Sense::hover(),
                            );
                            if let Some(tp) = tab_st.pending_thumb_scroll.take()
                                && let Some(&span) = thumb_layout.pages.get(tp)
                            {
                                let top = span.y;
                                let bottom = span.y + span.h + THUMB_LABEL_H;
                                if top < vp.min.y + 4.0 || bottom > vp.max.y - 4.0 {
                                    let target = Rect::from_min_size(
                                        pos2(strip_rect.left(), strip_rect.top() + span.y),
                                        vec2(THUMB_WIDTH, span.h + THUMB_LABEL_H),
                                    );
                                    ui.scroll_to_rect(target.expand(8.0), None);
                                }
                            }
                            let vis =
                                visible_page_range(&thumb_layout.pages, vp.min.y, vp.max.y, 2);
                            for i in vis {
                                let span = thumb_layout.pages[i];
                                let x = strip_rect.left()
                                    + ((strip_rect.width() - THUMB_WIDTH) * 0.5).max(0.0);
                                let thumb_rect = Rect::from_min_size(
                                    pos2(x, strip_rect.top() + span.y),
                                    vec2(span.w, span.h),
                                );
                                let hit_rect = Rect::from_min_size(
                                    thumb_rect.min,
                                    vec2(span.w, span.h + THUMB_LABEL_H),
                                );
                                let page_label =
                                    fill(tr("Page {n}"), &[("n", &(i + 1).to_string())]);
                                let resp = ui
                                    .interact(
                                        hit_rect,
                                        ui.scope_id().with(("pdf_thumb", tab_id, i)),
                                        Sense::click(),
                                    )
                                    .on_hover_text(&page_label);
                                resp.widget_info(|| {
                                    egui::WidgetInfo::labeled(egui::Role::Button, true, &page_label)
                                });
                                let thumb_key = RenderKey {
                                    page_idx: i,
                                    zoom_bucket: thumb_bucket,
                                    invert: tab_st.dark_invert,
                                    is_thumb: true,
                                };
                                let bg = if tab_st.dark_invert {
                                    Color32::from_rgb(20, 20, 20)
                                } else {
                                    Color32::WHITE
                                };
                                ui.painter().rect_filled(thumb_rect, 2.0, bg);
                                if let Some(tex) = thumb_textures.get(&thumb_key) {
                                    ui.painter().image(
                                        tex.id(),
                                        thumb_rect,
                                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                        Color32::WHITE,
                                    );
                                } else if extra.failed.drawings.contains(&thumb_key) {
                                    draw_page_failed(ui, thumb_rect, bg);
                                } else {
                                    wanted.push(WantedRender {
                                        key: thumb_key,
                                        scale: bucket_scale(thumb_bucket),
                                        priority: 2,
                                    });
                                }
                                let is_cur = i == tab_st.current_page;
                                let stroke = if is_cur {
                                    ui.visuals().selection.stroke
                                } else {
                                    ui.visuals().widgets.noninteractive.bg_stroke
                                };
                                ui.painter().rect_stroke(
                                    thumb_rect,
                                    2.0,
                                    stroke,
                                    egui::StrokeKind::Outside,
                                );
                                let label_pos = pos2(
                                    thumb_rect.center().x,
                                    thumb_rect.bottom() + THUMB_LABEL_H * 0.5,
                                );
                                ui.painter().text(
                                    label_pos,
                                    egui::Align2::CENTER_CENTER,
                                    format!("{}", i + 1),
                                    egui::FontId::monospace(11.0),
                                    if is_cur {
                                        ui.visuals().strong_text_color()
                                    } else {
                                        ui.visuals().weak_text_color()
                                    },
                                );
                                if resp.clicked() {
                                    tab_st.current_page = i;
                                    tab_st.page_input = (i + 1).to_string();
                                    tab_st.pending_scroll_page = Some(i);
                                }
                            }
                        });
                },
            );
            ui.separator();
            draw_main_pages(
                ui,
                tab_id,
                page_sizes,
                tab_st,
                page_textures,
                page_texts,
                &mut wanted,
                &mut wanted_text,
                ppp,
                animations,
                is_active,
                copy_page_link,
                copy_sel_link,
                extra,
            );
        });
    } else {
        draw_main_pages(
            ui,
            tab_id,
            page_sizes,
            tab_st,
            page_textures,
            page_texts,
            &mut wanted,
            &mut wanted_text,
            ppp,
            animations,
            is_active,
            copy_page_link,
            copy_sel_link,
            extra,
        );
    }

    if let Some(w) = worker.filter(|_| extra.sized) {
        w.sync_wanted(tab_id, path, doc_gen, wanted, max_side, ui.ctx());
        w.sync_wanted_text(tab_id, path, doc_gen, wanted_text, ui.ctx());
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_main_pages(
    ui: &mut egui::Ui,
    tab_id: u64,
    page_sizes: &[[f32; 2]],
    tab_st: &mut PdfTabState,
    page_textures: &mut LruCache<RenderKey, TextureHandle>,
    page_texts: &mut LruCache<usize, Arc<PageText>>,
    wanted: &mut Vec<WantedRender>,
    wanted_text: &mut Vec<(usize, u8)>,
    ppp: f32,
    animations: bool,
    is_active: bool,
    copy_page_link: &mut bool,
    copy_sel_link: &mut bool,
    extra: &mut Extra,
) {
    let pane_rect = ui.max_rect();
    let frame_nr = ui.ctx().cumulative_frame_nr();
    ui.ctx().data_mut(|d| {
        d.insert_temp(crate::app::wheel_owner_id(), (pane_rect, frame_nr));
    });
    let carried = tab_st.zoom_at.take();
    let z = ui.input(egui::InputState::zoom_delta);
    if ui.rect_contains_pointer(pane_rect) && (z - 1.0).abs() > 1e-3 {
        let next = (tab_st.last_eff_zoom * z).clamp(MIN_ZOOM, MAX_ZOOM);
        if let (Some(vp), Some(p)) = (tab_st.last_viewport, ui.input(|i| i.pointer.hover_pos())) {
            let pane_w = ui.available_width().max(64.0);
            let from = carried.unwrap_or(vp.min.to_vec2());
            let at = zoom_anchor(
                page_sizes,
                (tab_st.last_eff_zoom, next),
                from,
                p - pane_rect.min,
                pane_w,
            );
            let old = compute_page_layout(page_sizes, tab_st.last_eff_zoom);
            tab_st.pending_offset = Some(at.y.min((old.total_height - vp.height()).max(0.0)));
            tab_st.pending_x = Some(at.x.min((old.max_width.max(pane_w) - vp.width()).max(0.0)));
            tab_st.zoom_at = Some(at);
        }
        tab_st.zoom = ZoomMode::Scale(next);
        let b = zoom_bucket(next, ppp);
        tab_st.pending_zoom = Some((b, Instant::now()));
    } else if let Some(at) = carried {
        tab_st.pending_offset = Some(at.y);
        tab_st.pending_x = Some(at.x);
    }

    let pane_w = ui.available_width().max(64.0);
    let max_page = page_sizes
        .iter()
        .fold([1.0f32; 2], |m, s| [m[0].max(s[0]), m[1].max(s[1])]);
    let eff_zoom = effective_zoom(
        tab_st.zoom,
        vec2(pane_w, ui.available_height().max(64.0)),
        max_page,
    );
    tab_st.last_eff_zoom = eff_zoom;

    let target_bucket = zoom_bucket(eff_zoom, ppp);
    if tab_st.active_bucket == Some(target_bucket) {
        tab_st.pending_zoom = None;
    } else if !matches!(tab_st.zoom, ZoomMode::Scale(_))
        && tab_st.active_bucket.is_some_and(|b| b != target_bucket)
        && tab_st.pending_zoom.is_none_or(|(b, _)| b != target_bucket)
    {
        tab_st.pending_zoom = Some((target_bucket, Instant::now()));
    }
    let active_bucket = match tab_st.pending_zoom {
        Some((b, since)) => {
            let el = since.elapsed();
            let wait = Duration::from_millis(ZOOM_DEBOUNCE_MS);
            if el >= wait {
                tab_st.pending_zoom = None;
                tab_st.active_bucket = Some(b);
                b
            } else {
                ui.ctx().request_repaint_after(wait.saturating_sub(el));
                tab_st.active_bucket.unwrap_or(target_bucket)
            }
        }
        None => {
            tab_st.active_bucket = Some(target_bucket);
            target_bucket
        }
    };

    let layout = compute_page_layout(page_sizes, eff_zoom);
    let horizontal = layout.max_width > pane_w + 1.0;
    if is_active && ui.memory(|m| m.focused().is_none()) && !egui::Popup::is_any_open(ui.ctx()) {
        key_nav(ui, tab_st, layout.pages.len(), horizontal);
    }

    let mut scroll = egui::ScrollArea::both()
        .id_salt((tab_id, "pdf_pages"))
        .auto_shrink([false, false]);

    let mut forced = None;
    let jumped_page = tab_st.pending_scroll_page.take();
    if jumped_page.is_some() {
        tab_st.find.user_moved();
    }
    let waits = tab_st.find.waits_for_text;
    if let Some((sel_page, range)) = tab_st.pending_scroll_selection.take()
        && let Some(&span) = layout.pages.get(sel_page)
    {
        let (vp_top, vp_bottom) = if jumped_page == Some(sel_page) || tab_st.last_viewport.is_none()
        {
            let vp_h = tab_st
                .last_viewport
                .map_or_else(|| ui.available_height().max(1.0), |v| v.height());
            (span.y, span.y + vp_h)
        } else {
            tab_st
                .last_viewport
                .map_or((0.0, 0.0), |v| (v.min.y, v.max.y))
        };
        let off = if let Some(pt) = page_texts.peek(&sel_page)
            && let Some(r_pt) = pt.rects_for_char_range(range).into_iter().next()
        {
            match_scroll_offset(
                span,
                r_pt,
                pt.page_size_pt,
                vp_top,
                vp_bottom,
                layout.total_height,
            )
            .or_else(|| {
                (jumped_page == Some(sel_page))
                    .then(|| page_scroll_offset(&layout.pages, sel_page, PAGE_MARGIN))
            })
        } else {
            Some(page_scroll_offset(&layout.pages, sel_page, PAGE_MARGIN))
        };
        if let Some(off) = off {
            forced = Some(off);
        }
    } else if let Some(target_page) = jumped_page {
        let off = page_scroll_offset(&layout.pages, target_page, PAGE_MARGIN);
        forced = Some(off);
    } else if let Some(m) =
        (tab_st.find.pending_scroll_match).take_if(|m| !waits || page_texts.contains(&m.page_idx))
        && let Some(&span) = layout.pages.get(m.page_idx)
    {
        let (vp_top, vp_bottom) = tab_st
            .last_viewport
            .map_or((0.0, 0.0), |v| (v.min.y, v.max.y));
        let text = page_texts.peek(&m.page_idx);
        let page = m.page_idx;
        if text.is_none() && !extra.failed.texts.contains(&page) {
            tab_st.find.pending_scroll_match = Some(m.clone());
            tab_st.find.waits_for_text = true;
        }
        let scrolled = if let Some(pt) = text
            && let Some(r_pt) = pt.rects_for_char_range(m.char_range).into_iter().next()
        {
            match_scroll_offset(
                span,
                r_pt,
                pt.page_size_pt,
                vp_top,
                vp_bottom,
                layout.total_height,
            )
        } else if tab_st.last_viewport.is_some_and(|v| match text {
            Some(_) => span.y >= v.min.y && span.y + span.h <= v.max.y,
            None => span.y < v.max.y && span.y + span.h > v.min.y,
        }) {
            None
        } else {
            Some(page_scroll_offset(&layout.pages, page, PAGE_MARGIN))
        };
        if let Some(off) = scrolled {
            forced = Some(off);
        }
        tab_st.current_page = page;
        if !tab_st.page_input_editing {
            tab_st.page_input = (page + 1).to_string();
        }
        if tab_st.show_thumbs {
            tab_st.pending_thumb_scroll = Some(page);
        }
    }
    let walked = forced.is_some() || tab_st.pending_offset.is_some();
    if let Some(off) = tab_st.pending_offset.take().or_else(|| {
        tab_st
            .pending_pos
            .take()
            .map(|p| position_offset(&layout.pages, p))
    }) {
        forced = forced.or(Some(
            off.min((layout.total_height - ui.available_height()).max(0.0)),
        ));
    }

    let place = |(page, y): crate::scrollsync::PageSpot| {
        let span = layout.pages.get(page)?;
        Some(span.y + y * eff_zoom * state::BASE_DPI_SCALE)
    };
    let mut new_pages = false;
    if let Some(s) = extra.sync.as_deref_mut() {
        if extra.sized && forced.is_none() && s.scroll.follow.is_none() {
            let at = s.scroll.offset;
            s.lines.choose(at..at + s.scroll.viewport_h, place);
        }
        let key = (extra.doc_gen, eff_zoom.to_bits(), s.lines.revision());
        if extra.sized && s.map_key != Some(key) {
            let zoomed =
                s.map_key.is_some_and(|k| k.0 == key.0 && k.1 != key.1) && !s.scroll.map.is_empty();
            let whole = s.scroll.part == crate::scrollsync::Part::Whole;
            let line = s.scroll.map.line_for_y(s.scroll.offset);
            let along = s.scroll.offset / s.scroll.content_h.max(1.0);
            let new = s.map_key.is_some_and(|k| (k.0, k.2) != (key.0, key.2));
            new_pages = new && forced.is_none() && s.scroll.follow.is_none();
            s.map_key = Some(key);
            s.lines.fit(&mut s.scroll, layout.total_height, place);
            s.scroll.content_h = layout.total_height;
            if forced.is_none() {
                let max = (layout.total_height - ui.available_height()).max(0.0);
                let place = s.scroll.refollow(max);
                if place.is_some() {
                    s.scroll.force = None;
                }
                let top = zoomed.then(|| match whole {
                    true => s.scroll.map.y_for_line(line),
                    false => along * layout.total_height,
                });
                forced = place.or(top.filter(|_| s.scroll.force.is_none()));
            }
        }
        if extra.sized {
            s.caret_y = (s.caret.take()).map(|line| s.lines.place(line, &s.scroll.map, place));
        }
    }
    let stale = extra.stale;
    let failed = &mut *extra.failed;
    #[cfg(feature = "collab")]
    let talk = &mut *extra.talk;
    let mut click = None;
    let force_x = tab_st.pending_x.take();
    let mut body = |ui: &mut egui::Ui, vp: Rect| {
        tab_st.last_viewport = Some(vp);
        tab_st.pos = Some(page_position(&layout.pages, vp.min.y));
        tab_st.last_page_rects.clear();
        let content_w = if horizontal { layout.max_width } else { pane_w };
        let (content_rect, _) =
            ui.allocate_exact_size(vec2(content_w, layout.total_height), Sense::hover());
        let bg = ui.interact(
            ui.clip_rect(),
            ui.scope_id().with((tab_id, "pdf_select")),
            Sense::click_and_drag(),
        );

        let vis_paint = visible_page_range(&layout.pages, vp.min.y, vp.max.y, 0);
        let vis_render = visible_page_range(&layout.pages, vp.min.y, vp.max.y, 1);
        (tab_st.find.pending_scroll_match).take_if(|m| !vis_paint.contains(&m.page_idx));

        let cur = current_page_index(&layout.pages, vp.min.y, vp.max.y);
        if tab_st.current_page != cur {
            tab_st.current_page = cur;
            if !tab_st.page_input_editing {
                tab_st.page_input = (cur + 1).to_string();
            }
        } else if !tab_st.page_input_editing {
            let expected = (cur + 1).to_string();
            if tab_st.page_input != expected {
                tab_st.page_input = expected;
            }
        }

        if bg.hovered()
            && !bg.dragged()
            && let Some(pos) = ui.input(|i| i.pointer.hover_pos())
            && pointer_over_text(
                pos,
                vis_paint.clone(),
                &layout,
                content_rect,
                content_w,
                page_sizes,
                page_texts,
            )
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        }

        if ui.input(|i| i.pointer.primary_pressed())
            && bg.contains_pointer()
            && let Some(id) = ui.memory(egui::Memory::focused)
        {
            ui.memory_mut(|m| m.surrender_focus(id));
        }

        if bg.drag_started_by(egui::PointerButton::Primary) {
            if let Some(pos) = ui.input(|i| i.pointer.press_origin().or(i.pointer.interact_pos())) {
                tab_st.selection = hit_test_pages(
                    pos,
                    vis_paint.clone(),
                    &layout,
                    content_rect,
                    content_w,
                    page_sizes,
                    page_texts,
                )
                .map(|p| TextSelection {
                    anchor: p,
                    cursor: p,
                });
            }
        } else if bg.dragged_by(egui::PointerButton::Primary) {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos())
                && let Some(hit) = hit_test_pages(
                    pos,
                    vis_paint.clone(),
                    &layout,
                    content_rect,
                    content_w,
                    page_sizes,
                    page_texts,
                )
            {
                match &mut tab_st.selection {
                    Some(sel) => sel.cursor = hit,
                    None => {
                        tab_st.selection = Some(TextSelection {
                            anchor: hit,
                            cursor: hit,
                        });
                    }
                }
            }
        } else if bg.clicked() {
            if bg.triple_clicked() {
                if let Some(pos) = ui.input(|i| i.pointer.interact_pos())
                    && let Some(hit) = hit_test_pages(
                        pos,
                        vis_paint.clone(),
                        &layout,
                        content_rect,
                        content_w,
                        page_sizes,
                        page_texts,
                    )
                    && let Some(pt) = page_texts.peek(&hit.page_idx)
                {
                    let range = pt.line_range_at(hit.char_idx);
                    if range.start < range.end {
                        tab_st.selection = Some(TextSelection {
                            anchor: TextPos {
                                page_idx: hit.page_idx,
                                char_idx: range.start,
                            },
                            cursor: TextPos {
                                page_idx: hit.page_idx,
                                char_idx: range.end,
                            },
                        });
                    }
                }
            } else if bg.double_clicked() {
                if let Some(pos) = ui.input(|i| i.pointer.interact_pos())
                    && let Some(hit) = hit_test_pages(
                        pos,
                        vis_paint.clone(),
                        &layout,
                        content_rect,
                        content_w,
                        page_sizes,
                        page_texts,
                    )
                    && let Some(pt) = page_texts.peek(&hit.page_idx)
                {
                    let range = pt.word_range_at(hit.char_idx);
                    if range.start < range.end {
                        tab_st.selection = Some(TextSelection {
                            anchor: TextPos {
                                page_idx: hit.page_idx,
                                char_idx: range.start,
                            },
                            cursor: TextPos {
                                page_idx: hit.page_idx,
                                char_idx: range.end,
                            },
                        });
                    }
                }
            } else {
                tab_st.selection = None;
                if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                    click = vis_paint.clone().find_map(|i| {
                        let r = page_screen_rect(&layout, content_rect, content_w, i);
                        r.contains(pos)
                            .then(|| (i, PageText::screen_to_pt(pos, r, page_sizes[i])))
                    });
                }
            }
        }

        let paper_bg = if tab_st.dark_invert {
            Color32::from_rgb(20, 20, 20)
        } else {
            Color32::WHITE
        };
        let border = ui.visuals().widgets.noninteractive.bg_stroke;
        let sel_col = ui.visuals().selection.bg_fill.gamma_multiply(0.45);
        let match_col = Color32::from_rgba_unmultiplied(255, 210, 0, 85);
        let active_match_col = Color32::from_rgba_unmultiplied(255, 140, 0, 125);

        for i in vis_paint.clone() {
            let page_rect = page_screen_rect(&layout, content_rect, content_w, i);
            tab_st.last_page_rects.push((i, page_rect));
            let span = layout.pages[i];
            ui.painter().rect_filled(page_rect, 2.0, paper_bg);

            let key = RenderKey {
                page_idx: i,
                zoom_bucket: active_bucket,
                invert: tab_st.dark_invert,
                is_thumb: false,
            };
            if let Some(tex) = page_textures.get(&key) {
                ui.painter().image(
                    tex.id(),
                    page_rect,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else if let Some(fallback) =
                find_fallback_texture(page_textures, i, tab_st.dark_invert).or(stale.peek(&i))
            {
                ui.painter().image(
                    fallback.id(),
                    page_rect,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else if failed.drawing(i) {
                let end = draw_page_failed(ui, page_rect, paper_bg);
                let at = Rect::from_center_size(
                    end + vec2(0.0, 20.0),
                    vec2(130.0, ui.spacing().interact_size.y),
                );
                ui.push_id(("pdf_retry", tab_id, i), |ui| {
                    if ui.put(at, egui::Button::new(tr("Retry"))).clicked() {
                        failed.retry(i);
                    }
                });
            } else {
                let pulse = ui.style().animation_time > 0.0 && animations;
                let skel_fill = crate::skeleton::fill(ui, pulse);
                crate::skeleton::text_rows(
                    ui,
                    page_rect,
                    page_rect.left() + span.w * 0.1,
                    span.w * 0.8,
                    16.0,
                    skel_fill,
                );
            }

            if let Some(pt) = page_texts.get(&i) {
                if tab_st.find.open && !tab_st.find.matches.is_empty() {
                    let start = tab_st.find.matches.partition_point(|m| m.page_idx < i);
                    for (idx, m) in tab_st.find.matches.iter().enumerate().skip(start) {
                        if m.page_idx > i {
                            break;
                        }
                        let col = if idx == tab_st.find.current {
                            active_match_col
                        } else {
                            match_col
                        };
                        for r_pt in pt.rects_for_char_range(m.char_range.clone()) {
                            let r_scr = PageText::rect_to_screen(r_pt, page_rect, pt.page_size_pt);
                            ui.painter().rect_filled(r_scr, 1.5, col);
                        }
                    }
                }
                if let Some(sel) = tab_st.selection.filter(|s| !s.is_empty())
                    && let Some(range) = sel.page_char_range(i, pt.chars.len())
                {
                    for r_pt in pt.rects_for_char_range(range) {
                        let r_scr = PageText::rect_to_screen(r_pt, page_rect, pt.page_size_pt);
                        ui.painter().rect_filled(r_scr, 1.0, sel_col);
                    }
                }
            } else if failed.texts.contains(&i)
                && !failed.drawing(i)
                && ui.rect_contains_pointer(page_rect)
            {
                let seen = page_rect.intersect(ui.clip_rect()).shrink(8.0);
                let mut note = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt(("pdf_text_failed", tab_id, i))
                        .max_rect(seen)
                        .layout(egui::Layout::right_to_left(egui::Align::Min)),
                );
                egui::Frame::popup(note.style()).show(&mut note, |ui| {
                    if ui.button(tr("Retry")).clicked() {
                        failed.retry(i);
                    }
                    ui.label(tr("The text of this page cannot be read"));
                });
            }

            #[cfg(feature = "collab")]
            for m in talk.marks.iter().filter(|m| m.page == i) {
                let r = PageText::rect_to_screen(m.rect, page_rect, page_sizes[i]);
                let c = crate::collab::color32(m.color);
                ui.painter().rect_filled(
                    r,
                    1.0,
                    c.gamma_multiply(if m.highlight { 0.35 } else { 0.2 }),
                );
                if !m.highlight {
                    ui.painter().line_segment(
                        [r.left_bottom(), r.right_bottom()],
                        egui::Stroke::new(1.5, c),
                    );
                }
                if m.first
                    && crate::collab::margin_marker(
                        ui,
                        egui::Id::NULL.with(("pdf_comment", tab_id, m.id)),
                        pos2(page_rect.right() - 14.0, r.top()),
                        c,
                        &m.tip,
                    ) == Some(true)
                {
                    talk.out.push(Command::Collab(
                        iron_sheets_app_core::collab::session::Op::ShowComment(m.session, m.id),
                    ));
                }
            }
            ui.painter()
                .rect_stroke(page_rect, 2.0, border, egui::StrokeKind::Outside);
        }

        let has_sel = tab_st.selection.is_some_and(|s| !s.is_empty());
        let mut menu_copy = false;
        #[cfg(feature = "collab")]
        let mut mark: Option<bool> = None;
        crate::anim::context_menu(&bg, egui::PopupCloseBehavior::CloseOnClick, |ui| {
            menu_copy = ui
                .add_enabled(has_sel, egui::Button::new(tr("Copy")))
                .clicked();
            ui.separator();
            if ui.button(tr("Copy link to page")).clicked() {
                *copy_page_link = true;
            }
            if ui
                .add_enabled(has_sel, egui::Button::new(tr("Copy link to selection")))
                .clicked()
            {
                *copy_sel_link = true;
            }
            #[cfg(feature = "collab")]
            if talk.can {
                ui.separator();
                if ui
                    .add_enabled(has_sel, egui::Button::new(tr("Highlight")))
                    .on_hover_text(tr("Everyone in the share who has this PDF sees it"))
                    .clicked()
                {
                    mark = Some(true);
                }
                if ui
                    .add_enabled(has_sel, egui::Button::new(tr("Comment")))
                    .clicked()
                {
                    mark = Some(false);
                }
            }
        });
        #[cfg(feature = "collab")]
        if let (Some(highlight), Some(sel)) = (mark, tab_st.selection) {
            let rects = crate::collab::pdf_rects(sel, |p| page_texts.peek(&p).cloned());
            talk.out.push(Command::Collab(
                iron_sheets_app_core::collab::session::Op::CommentPdf(
                    talk.path.clone(),
                    rects,
                    highlight,
                ),
            ));
        }
        let key_copy =
            is_active && has_sel && !ui.ctx().text_edit_focused() && consume_copy_input(ui);
        if (menu_copy || key_copy)
            && let Some(text) = collect_selected_text(tab_st.selection, page_texts)
        {
            ui.ctx().copy_text(text);
        }
        if is_active
            && has_sel
            && !tab_st.find.open
            && ui.memory(|m| m.focused().is_none())
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            tab_st.selection = None;
        }

        for i in vis_render {
            let is_vis = vis_paint.contains(&i);
            let key = RenderKey {
                page_idx: i,
                zoom_bucket: active_bucket,
                invert: tab_st.dark_invert,
                is_thumb: false,
            };
            if page_textures.get(&key).is_none() && !failed.drawings.contains(&key) {
                wanted.push(WantedRender {
                    key,
                    scale: bucket_scale(active_bucket),
                    priority: u8::from(!is_vis),
                });
            }
            if !page_texts.contains(&i) && !failed.texts.contains(&i) {
                wanted_text.push((i, u8::from(!is_vis)));
            }
        }
    };
    let by_hand = ui.input(|i| {
        let wheel = |e: &egui::Event| matches!(e, egui::Event::MouseWheel { .. });
        i.pointer.any_down() || i.raw.events.iter().any(wheel)
    });
    match extra.sync.as_deref_mut() {
        Some(s) => {
            if forced.is_some() {
                s.scroll.force = forced;
            }
            crate::scrollsync_egui::scroll_pane_viewport(
                ui,
                (tab_id, "pdf_pages"),
                &mut s.scroll,
                true,
                force_x,
                |ui| {
                    let vp = ui.clip_rect().translate(-ui.min_rect().min.to_vec2());
                    body(ui, vp);
                },
            );
            if by_hand && s.scroll.user_scrolled {
                tab_st.find.user_moved();
            }
            s.scroll.user_scrolled |= (walked && s.scroll.paged) || (new_pages && s.moved);
            s.moved |= s.scroll.user_scrolled;
            let at = s.scroll.offset;
            if extra.sized
                && s.scroll.user_scrolled
                && s.lines.choose(at..at + s.scroll.viewport_h, place)
            {
                s.map_key = Some((extra.doc_gen, eff_zoom.to_bits(), s.lines.revision()));
                s.lines.fit(&mut s.scroll, layout.total_height, place);
            }
            s.click = click;
        }
        None => {
            if let Some(off) = forced {
                scroll = scroll.vertical_scroll_offset(off);
            }
            if let Some(x) = force_x {
                scroll = scroll.horizontal_scroll_offset(x);
            }
            let rubber = ui.spacing().scroll.kinetic.rubber_band;
            ui.spacing_mut().scroll.kinetic.rubber_band &= forced.is_none();
            let out = scroll.show_viewport(ui, body);
            ui.spacing_mut().scroll.kinetic.rubber_band = rubber;
            let end = (out.content_size.y - out.inner_rect.height()).max(0.0);
            let shown = tab_st.last_viewport.map_or(0.0, |v| v.min.y);
            if by_hand && (out.state.clamped_offset().y - shown.clamp(0.0, end)).abs() > 0.5 {
                tab_st.find.user_moved();
            }
        }
    }
}

fn key_nav(ui: &egui::Ui, tab_st: &mut PdfTabState, pages: usize, horizontal: bool) {
    let Some(vp) = tab_st.last_viewport else {
        return;
    };
    let with = |m: egui::Modifiers, k| ui.input_mut(|i| i.modifiers == m && i.consume_key(m, k));
    let pressed = |k| with(egui::Modifiers::NONE, k);
    let (cur, last) = (tab_st.current_page, pages.saturating_sub(1));
    let page = if pressed(Key::Home) {
        Some(0)
    } else if pressed(Key::End) {
        Some(last)
    } else if pressed(Key::PageUp) || pressed(Key::ArrowLeft) {
        Some(cur.saturating_sub(1))
    } else if pressed(Key::PageDown) || pressed(Key::ArrowRight) {
        Some((cur + 1).min(last))
    } else {
        None
    };
    if let Some(p) = page {
        tab_st.current_page = p;
        tab_st.page_input = (p + 1).to_string();
        tab_st.pending_scroll_page = Some(p);
        tab_st.pending_thumb_scroll = Some(p);
        return;
    }
    let step = |m, back: Key, fwd: Key| {
        if with(m, back) {
            -KEY_LINE_STEP
        } else if with(m, fwd) {
            KEY_LINE_STEP
        } else {
            0.0
        }
    };
    let dy = step(egui::Modifiers::NONE, Key::ArrowUp, Key::ArrowDown);
    if dy != 0.0 {
        tab_st.pending_offset = Some((vp.min.y + dy).max(0.0));
        tab_st.find.user_moved();
    }
    let dx = if horizontal {
        step(egui::Modifiers::SHIFT, Key::ArrowLeft, Key::ArrowRight)
    } else {
        0.0
    };
    if dx != 0.0 {
        tab_st.pending_x = Some((vp.min.x + dx).max(0.0));
    }
}

fn page_screen_rect(
    layout: &PageLayout,
    content_rect: Rect,
    content_w: f32,
    page_idx: usize,
) -> Rect {
    let span = layout.pages[page_idx];
    let x = content_rect.left() + ((content_w - span.w) * 0.5).max(0.0);
    Rect::from_min_size(pos2(x, content_rect.top() + span.y), vec2(span.w, span.h))
}

fn pointer_over_text(
    pos: egui::Pos2,
    vis_paint: std::ops::Range<usize>,
    layout: &PageLayout,
    content_rect: Rect,
    content_w: f32,
    page_sizes: &[[f32; 2]],
    page_texts: &LruCache<usize, Arc<PageText>>,
) -> bool {
    for i in vis_paint {
        let page_rect = page_screen_rect(layout, content_rect, content_w, i);
        if page_rect.contains(pos) {
            return page_texts.peek(&i).is_some_and(|pt| {
                let pt_xy = PageText::screen_to_pt(pos, page_rect, page_sizes[i]);
                pt.point_on_text(pt_xy)
            });
        }
    }
    false
}

fn hit_test_pages(
    pos: egui::Pos2,
    vis_paint: std::ops::Range<usize>,
    layout: &PageLayout,
    content_rect: Rect,
    content_w: f32,
    page_sizes: &[[f32; 2]],
    page_texts: &LruCache<usize, Arc<PageText>>,
) -> Option<TextPos> {
    let mut best_page: Option<(f32, usize, Rect)> = None;
    for i in vis_paint {
        let r = page_screen_rect(layout, content_rect, content_w, i);
        let dy = if pos.y < r.top() {
            r.top() - pos.y
        } else if pos.y > r.bottom() {
            pos.y - r.bottom()
        } else {
            0.0
        };
        if best_page.is_none_or(|(best_dy, _, _)| dy < best_dy) {
            best_page = Some((dy, i, r));
        }
    }
    let (_, page_idx, page_rect) = best_page?;
    let pt = page_texts.peek(&page_idx)?;
    let pt_xy = PageText::screen_to_pt(pos, page_rect, page_sizes[page_idx]);
    let char_idx = pt.hit_test(pt_xy)?;
    Some(TextPos { page_idx, char_idx })
}

fn collect_selected_text(
    selection: Option<TextSelection>,
    page_texts: &LruCache<usize, Arc<PageText>>,
) -> Option<String> {
    let sel = selection.filter(|s| !s.is_empty())?;
    let (a, b) = sel.ordered();
    let mut out = String::new();
    for page_idx in a.page_idx..=b.page_idx {
        let Some(pt) = page_texts.peek(&page_idx) else {
            continue;
        };
        if let Some(range) = sel.page_char_range(page_idx, pt.chars.len()) {
            let slice = pt.slice_for_char_range(range);
            if !slice.is_empty() {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(slice);
            }
        }
    }
    (!out.is_empty()).then_some(out)
}

fn consume_copy_input(ui: &egui::Ui) -> bool {
    ui.input_mut(|i| {
        let mut hit = false;
        i.events.retain(|e| {
            if matches!(e, egui::Event::Copy) {
                hit = true;
                false
            } else if let egui::Event::Key {
                key: Key::C | Key::Insert,
                pressed: true,
                modifiers,
                ..
            } = e
                && (modifiers.command || modifiers.ctrl)
                && !modifiers.alt
                && !modifiers.shift
            {
                hit = true;
                false
            } else {
                true
            }
        });
        hit
    })
}

fn find_fallback_texture(
    cache: &LruCache<RenderKey, TextureHandle>,
    page_idx: usize,
    invert: bool,
) -> Option<&TextureHandle> {
    cache
        .peek_iter()
        .filter(|(k, _)| k.page_idx == page_idx && k.invert == invert && !k.is_thumb)
        .max_by_key(|(k, _)| k.zoom_bucket)
        .map(|(_, tex)| tex)
}

fn draw_page_failed(ui: &egui::Ui, page: Rect, paper: Color32) -> egui::Pos2 {
    let color = match paper == Color32::WHITE {
        true => Color32::from_gray(60),
        false => Color32::from_gray(200),
    };
    let clip = page.intersect(ui.clip_rect());
    let seen = if clip.height() > 80.0 { clip } else { page };
    let font = egui::TextStyle::Body.resolve(ui.style());
    let width = (seen.width() - 8.0).max(16.0);
    let mut job = egui::text::LayoutJob::simple(tr(PAGE_FAILED).into(), font, color, width);
    job.halign = egui::Align::Center;
    let text = ui.painter().layout_job(job);
    let half = vec2(0.0, text.size().y / 2.0);
    let painter = ui.painter().with_clip_rect(clip);
    painter.galley(seen.center() - half, text, color);
    seen.center() + half
}

fn draw_loading_placeholder(ui: &mut egui::Ui, animations: bool) {
    let pulse = ui.style().animation_time > 0.0 && animations;
    let fill = crate::skeleton::fill(ui, pulse);
    let area = ui.available_rect_before_wrap();
    let w = (area.width() - 2.0 * PAGE_MARGIN).clamp(48.0, 720.0);
    let r = Rect::from_min_size(
        pos2(
            area.left() + (area.width() - w) * 0.5,
            area.top() + PAGE_MARGIN,
        ),
        vec2(w, w * 842.0 / 595.0),
    );
    ui.painter()
        .rect_filled(r.intersect(area), 2.0, ui.visuals().extreme_bg_color);
    crate::skeleton::text_rows(
        ui,
        r.intersect(area),
        r.left() + w * 0.1,
        w * 0.8,
        16.0,
        fill,
    );
    ui.allocate_rect(area, Sense::hover());
}

fn draw_encrypted(ui: &mut egui::Ui, path: &Path, commands: &mut Vec<Command>) {
    ui.vertical_centered(|ui| {
        ui.add_space(36.0);
        ui.label(egui::RichText::new(tr("Encrypted PDF")).heading());
        ui.add_space(8.0);
        ui.label(tr("Password-protected PDF files are not supported."));
        ui.add_space(12.0);
        if ui.button(tr("Open in default app")).clicked() {
            commands.push(Command::OpenExternal(path.to_path_buf()));
        }
    });
}

fn draw_failed(
    ui: &mut egui::Ui,
    error: &str,
    path: &Path,
    retry_requested: &mut bool,
    commands: &mut Vec<Command>,
) {
    let msg = fill(tr("Cannot open PDF: {error}"), &[("error", error)]);
    ui.vertical_centered(|ui| {
        ui.add_space(36.0);
        ui.colored_label(ui.visuals().error_fg_color, msg);
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let total_w = 180.0;
            ui.add_space(((ui.available_width() - total_w) * 0.5).max(0.0));
            if ui.button(tr("Retry")).clicked() {
                *retry_requested = true;
            }
            if ui.button(tr("Open in default app")).clicked() {
                commands.push(Command::OpenExternal(path.to_path_buf()));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_shown_for_another_file_is_not_pruned() {
        let mut p = PdfPreview::default();
        for i in 0..10 {
            let path = PathBuf::from(format!("{i}.typ"));
            p.docs.insert(path, PdfDoc::new((1, None), 1));
        }
        p.tabs.insert(
            7,
            PdfTabState {
                shown: Some("3.typ".into()),
                ..PdfTabState::default()
            },
        );
        p.prune_tabs(&[7], &[Path::new("chapter.typ")]);
        assert_eq!(p.docs.keys().collect::<Vec<_>>(), [Path::new("3.typ")]);
    }

    #[test]
    fn a_closed_document_keeps_only_the_pages_a_note_embeds() {
        let ctx = egui::Context::default();
        let mut p = PdfPreview::default();
        let path = Path::new("a.pdf");
        let mut doc = PdfDoc::new((1, None), 1);
        let key = |page_idx| RenderKey {
            page_idx,
            zoom_bucket: 100,
            invert: false,
            is_thumb: false,
        };
        for i in 0..5 {
            let image = egui::ColorImage::filled([4, 4], Color32::WHITE);
            let t = ctx.load_texture("page", image, egui::TextureOptions::LINEAR);
            doc.page_textures.insert(key(i), t);
        }
        doc.embeds.insert(key(2), ());
        p.docs.insert(path.into(), doc);
        p.prune_tabs(&[1], &[path]);
        assert_eq!(p.docs[path].page_textures.len(), 5, "open in a tab");
        p.prune_tabs(&[2], &[Path::new("note.md")]);
        assert_eq!(p.docs[path].page_textures.len(), 1);
        assert!(p.docs[path].page_textures.contains(&key(2)));
        p.prune_tabs(&[3], &[Path::new("picture.png")]);
        assert!(p.docs.is_empty(), "no note is open that could embed it");
    }

    #[test]
    fn no_text_needs_every_page_read() {
        let mut f = PdfFindState {
            query: "x".into(),
            started_search_id: 1,
            total_pages: 2,
            scanned_pages: 2,
            ..Default::default()
        };
        assert!(f.no_text());
        f.failed_pages = 1;
        assert!(!f.no_text(), "an unreadable page may hold text");
        f.failed_pages = 0;
        f.has_text = true;
        assert!(!f.no_text());
        f.has_text = false;
        f.scanning = true;
        assert!(!f.no_text(), "not before the scan ends");
    }

    #[test]
    fn worker_loads_multipage_pdf_and_reports_inflight() {
        let dir = std::env::temp_dir().join(format!("iron_sheets_pdf_t1_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let pdf_path = dir.join("sample.pdf");
        let bytes = render::test_pdf_bytes(
            &[("Alpha", (0.2, 0.4, 0.8)), ("Beta", (0.8, 0.3, 0.2))],
            [612.0, 792.0],
        );
        std::fs::write(&pdf_path, bytes).expect("write pdf");

        let ctx = egui::Context::default();
        let mut preview = PdfPreview::default();
        preview
            .docs
            .insert(pdf_path.clone(), PdfDoc::new((0, None), 1));
        let worker = preview.ensure_worker().expect("spawn worker");
        worker.request_meta(&pdf_path, 1, &ctx);

        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(30) {
            preview.poll(&ctx);
            if preview.page_count(&pdf_path) == Some(2) && preview.in_flight() == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(preview.page_count(&pdf_path), Some(2));
        assert_eq!(preview.in_flight(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn worker_reports_encrypted_and_corrupt_states() {
        let dir = std::env::temp_dir().join(format!("iron_sheets_pdf_t2_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let enc_path = dir.join("locked.pdf");
        let bad_path = dir.join("broken.pdf");
        std::fs::write(&enc_path, render::encrypted_test_pdf_bytes()).expect("write enc");
        std::fs::write(&bad_path, b"corrupt pdf bytes").expect("write bad");

        let ctx = egui::Context::default();
        let mut preview = PdfPreview::default();
        preview
            .docs
            .insert(enc_path.clone(), PdfDoc::new((0, None), 1));
        preview
            .docs
            .insert(bad_path.clone(), PdfDoc::new((0, None), 2));
        let worker = preview.ensure_worker().expect("spawn worker");
        worker.request_meta(&enc_path, 1, &ctx);
        worker.request_meta(&bad_path, 2, &ctx);

        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(30) {
            preview.poll(&ctx);
            if preview.is_encrypted(&enc_path)
                && preview.error(&bad_path).is_some()
                && preview.in_flight() == 0
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(preview.is_encrypted(&enc_path));
        assert!(preview.error(&bad_path).is_some());
        assert_eq!(preview.in_flight(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn answered(p: &mut PdfPreview, ctx: &egui::Context, msg: WorkerMsg) {
        p.ensure_worker().expect("worker").answer(msg);
        p.poll(ctx);
    }

    fn page_key(page_idx: usize) -> RenderKey {
        RenderKey {
            page_idx,
            zoom_bucket: 400,
            invert: false,
            is_thumb: false,
        }
    }

    fn found(page_idx: usize) -> PdfSearchMatch {
        PdfSearchMatch {
            page_idx,
            char_range: 0..3,
        }
    }

    #[test]
    fn a_failed_page_text_ends_the_jump_only_in_its_own_file() {
        let ctx = egui::Context::default();
        let mut p = PdfPreview::default();
        for (tab, file) in [(1, "a.pdf"), (2, "b.pdf")] {
            p.docs.insert(file.into(), PdfDoc::new((0, None), 1));
            let mut st = PdfTabState {
                shown: Some(file.into()),
                ..PdfTabState::default()
            };
            st.find.pending_scroll_match = Some(found(4));
            p.tabs.insert(tab, st);
        }
        let failed = WorkerMsg::PageText {
            path: "a.pdf".into(),
            generation: 1,
            page_idx: 4,
            res: Err("broken".into()),
        };
        answered(&mut p, &ctx, failed);
        let waits = |t| p.tabs[&t].find.pending_scroll_match.is_some();
        assert_eq!([waits(1), waits(2)], [false, true]);
    }

    #[test]
    fn next_ends_the_jump_of_a_search_that_still_reads() {
        let mut f = PdfFindState::default();
        f.restart_search();
        f.matches = (0..3).map(found).collect();
        f.go(1);
        let more = render::SearchPageResult {
            page_idx: 9,
            matches: vec![0..3, 5..8],
            has_text: true,
        };
        f.merge(vec![more], 0);
        assert_eq!(f.current, 1);
        assert_eq!(f.pending_scroll_match.map(|m| m.page_idx), Some(1));
    }

    #[test]
    fn an_old_page_goes_with_the_answer_for_its_new_version() {
        let ctx = egui::Context::default();
        let mut p = PdfPreview::default();
        let mut doc = PdfDoc::new((0, None), 1);
        for i in 0..3 {
            let old = ctx.load_texture("old", egui::ColorImage::example(), Default::default());
            doc.stale.insert(i, old);
        }
        p.docs.insert("a.pdf".into(), doc);
        for (i, res) in [Ok(egui::ColorImage::example()), Err("broken".into())]
            .into_iter()
            .enumerate()
        {
            let msg = WorkerMsg::Page {
                path: "a.pdf".into(),
                generation: 1,
                key: page_key(i),
                res,
            };
            answered(&mut p, &ctx, msg);
        }
        let left = |p: &PdfPreview| {
            let stale = &p.docs[Path::new("a.pdf")].stale;
            (0..3).filter(|i| stale.contains(i)).collect::<Vec<_>>()
        };
        assert_eq!(left(&p), [2]);
        let msg = WorkerMsg::Meta {
            path: "a.pdf".into(),
            generation: 1,
            res: Err(PdfError::Failed("broken".into())),
        };
        answered(&mut p, &ctx, msg);
        assert!(left(&p).is_empty());
    }

    #[test]
    fn a_failed_page_is_remembered_until_a_retry_or_a_new_version() {
        let ctx = egui::Context::default();
        let mut p = PdfPreview::default();
        let path = Path::new("a.pdf");
        let mut doc = PdfDoc::new((0, None), 1);
        doc.meta_requested = true;
        doc.sized = 1;
        doc.state = PdfDocState::Ready(PdfMeta {
            page_sizes_pt: vec![[100.0, 100.0]; 3],
        });
        p.docs.insert(path.into(), doc);
        p.ensure_worker();
        let ask = |p: &mut PdfPreview| p.request_embed(1, path, 1, None, 100.0, false, &ctx);
        let PdfEmbedStatus::Ready { zoom_bucket, .. } = ask(&mut p) else {
            panic!("not ready");
        };
        p.worker = None;
        let key = RenderKey {
            page_idx: 0,
            zoom_bucket,
            invert: false,
            is_thumb: false,
        };
        let draw = WorkerMsg::Page {
            path: path.into(),
            generation: 1,
            key,
            res: Err("broken".into()),
        };
        answered(&mut p, &ctx, draw);
        let text = WorkerMsg::PageText {
            path: path.into(),
            generation: 1,
            page_idx: 0,
            res: Err("broken".into()),
        };
        answered(&mut p, &ctx, text);
        assert!(matches!(ask(&mut p), PdfEmbedStatus::Failed(_)));
        assert_eq!(p.in_flight(), 0, "not asked for again");
        let doc = p.docs.get_mut(path).expect("doc");
        assert!(doc.failed.texts.contains(&0) && doc.failed.drawing(0));
        doc.failed.retry(1);
        assert!(doc.failed.drawing(0), "another page");
        doc.failed.retry(0);
        assert!(doc.failed.texts.is_empty() && !doc.failed.drawing(0));
        doc.failed.drawings.insert(key);
        p.invalidate(path);
        assert!(!p.docs[path].failed.drawing(0), "a new version");
        let mut typ = PdfDoc::new((0, None), 1);
        typ.failed.drawings.insert(key);
        let note = Path::new("a.typ");
        p.docs.insert(typ_key(note), typ);
        p.invalidate(note);
        assert!(!p.docs[&typ_key(note)].failed.drawing(0), "a Typst embed");
    }

    #[test]
    fn pages_of_hidden_documents_share_one_limit() {
        let ctx = egui::Context::default();
        let mut p = PdfPreview::default();
        let names = ["a.pdf", "b.pdf", "c.pdf", "d.pdf", "e.pdf", "f.pdf"];
        for name in names {
            for _ in 0..=HIDDEN_AFTER_FRAMES {
                ctx.run_ui(Default::default(), |_| {})
                    .textures_delta
                    .clear();
            }
            let now = ctx.cumulative_frame_nr_for(egui::ViewportId::ROOT);
            let mut doc = PdfDoc::new((0, None), 1);
            doc.shown_at = now;
            p.docs.insert(name.into(), doc);
            for i in 0..16 {
                let msg = WorkerMsg::Page {
                    path: name.into(),
                    generation: 1,
                    key: page_key(i),
                    res: Ok(egui::ColorImage::filled([1024, 1024], Color32::TRANSPARENT)),
                };
                answered(&mut p, &ctx, msg);
            }
        }
        let kept = names.map(|n| p.docs[Path::new(n)].page_textures.len());
        assert_eq!(kept, [2, 2, 16, 16, 16, 16], "the longest hidden give way");
    }

    #[test]
    fn four_views_of_one_file_keep_all_their_large_pages() {
        let ctx = egui::Context::default();
        let mut p = PdfPreview::default();
        p.docs.insert("a.pdf".into(), PdfDoc::new((0, None), 1));
        for i in 0..20 {
            let msg = WorkerMsg::Page {
                path: "a.pdf".into(),
                generation: 1,
                key: page_key(i),
                res: Ok(egui::ColorImage::filled([2048, 2048], Color32::TRANSPARENT)),
            };
            answered(&mut p, &ctx, msg);
        }
        let kept = &p.docs[Path::new("a.pdf")].page_textures;
        assert!((4..20).all(|i| kept.contains(&page_key(i))));
        assert_eq!(kept.len(), 16, "and no more than that");
    }
}
