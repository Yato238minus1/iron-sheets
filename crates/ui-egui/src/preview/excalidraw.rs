use crate::preview::markdown::images::DEBOUNCE;
use crate::preview::{Held, PerTab};
use crate::state::AppState;
use crate::tiles::{self, Tiled};
use crate::viewer::{self, View};
use crossbeam_channel::{Receiver, TryRecvError, unbounded};
use egui::{ColorImage, Rect, Sense, TextureHandle, TextureOptions, Vec2};
use iron_sheets_app_core::command::Command;
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_app_core::tabs::Tabs;
use iron_sheets_core::FileKind;
use iron_sheets_core::config::ViewMode;
use iron_sheets_core::index::Index;
#[cfg(feature = "excalidraw")]
use iron_sheets_md::excalidraw::{ExcalidrawError, RenderOptions, render_to_svg};
use parking_lot::RwLock;
use rustc_hash::FxHashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::{Duration, Instant};

const MAX_SIDE: f32 = 2048.0;
const ZOOM_SIDE: f32 = crate::tiles::ZOOM_SIDE as f32;
const ZOOM_PIXELS: f32 = crate::tiles::ZOOM_PIXELS;
#[cfg(feature = "excalidraw")]
const MAX_EMBED_IMAGE_BYTES: u64 = 8 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(10);
const STACK: usize = 16 * 1024 * 1024;
const ZOOM_DEBOUNCE: Duration = Duration::from_millis(250);
const MAX_STUCK: isize = 2;
const MAX_EMBED_PIXELS: u64 = 16 * 1024 * 1024;
#[cfg(feature = "svg")]
const MAX_SVG_FILE_BYTES: u64 = 16 * 1024 * 1024;

const RUNNING: u8 = 0;
const ENDED: u8 = 1;
const TIMED_OUT: u8 = 2;

static STUCK: AtomicIsize = AtomicIsize::new(0);
static GENERATION: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum ScaleMode {
    #[default]
    Fit,
    Actual,
}

const TREE_FACTOR: usize = 8;
const LETTER_BYTES: usize = 300;
const LABEL_LETTERS: usize = 20;

pub(crate) struct Parsed {
    tree: resvg::usvg::Tree,
    origin: [f32; 2],
    bytes: usize,
    linked: bool,
    missing: Vec<String>,
}

type ParsedSlot = Arc<OnceLock<Parsed>>;

#[derive(Clone)]
#[cfg_attr(not(feature = "excalidraw"), allow(dead_code))]
pub(crate) struct RasterJob {
    pub path: PathBuf,
    pub source: Option<String>,
    pub dark: bool,
    pub w_pts: f32,
    pub ppp: f32,
    pub px_w: Option<f32>,
    pub index: Arc<RwLock<Index>>,
    pub svg: bool,
    pub parsed: ParsedSlot,
}

pub(crate) struct Rasterized {
    pub dims: [u32; 2],
    pub origin: [f32; 2],
    pub image: ColorImage,
}

#[cfg_attr(not(feature = "excalidraw"), allow(dead_code))]
pub(crate) enum RenderError {
    Empty,
    Failed { message: String, transient: bool },
}

#[cfg_attr(not(feature = "excalidraw"), allow(dead_code))]
enum EmbedMime {
    Png,
    Jpeg,
    Webp,
    Gif,
}

type EmbedMap = FxHashMap<String, (EmbedMime, Arc<Vec<u8>>)>;

#[cfg(feature = "excalidraw")]
fn sniff_mime(path: &Path, bytes: &[u8]) -> Option<EmbedMime> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        return Some(EmbedMime::Png);
    }
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some(EmbedMime::Jpeg);
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(EmbedMime::Webp);
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some(EmbedMime::Gif);
    }
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => Some(EmbedMime::Png),
        Some("jpg" | "jpeg") => Some(EmbedMime::Jpeg),
        Some("webp") => Some(EmbedMime::Webp),
        Some("gif") => Some(EmbedMime::Gif),
        _ => None,
    }
}

#[cfg(feature = "excalidraw")]
fn resolve_vault_embeds(
    index: &Arc<RwLock<Index>>,
    drawing_path: &Path,
    refs: &[iron_sheets_md::excalidraw::EmbeddedFileRef],
) -> EmbedMap {
    let mut resolved_paths: Vec<(String, PathBuf)> = Vec::new();
    if !refs.is_empty() {
        let ix = index.read();
        for r in refs {
            if let Some(p) = ix.resolve_file(&r.target, Some(drawing_path)) {
                resolved_paths.push((r.file_id.clone(), p));
            }
        }
    }
    let mut out = FxHashMap::default();
    for (id, p) in resolved_paths {
        let Ok(meta) = std::fs::metadata(&p) else {
            continue;
        };
        if !meta.is_file() || meta.len() > MAX_EMBED_IMAGE_BYTES {
            continue;
        }
        let Ok(bytes) = std::fs::read(&p) else {
            continue;
        };
        if let Some(mime) = sniff_mime(&p, &bytes) {
            out.insert(id, (mime, Arc::new(bytes)));
        }
    }
    out
}

fn usvg_options(
    fonts: Arc<resvg::usvg::fontdb::Database>,
    embeds: Arc<EmbedMap>,
) -> resvg::usvg::Options<'static> {
    let href = resvg::usvg::ImageHrefResolver {
        resolve_data: Box::new(|mime, data, _| {
            if !embed_ok(&data) {
                return None;
            }
            match mime.to_ascii_lowercase().as_str() {
                "image/png" => Some(resvg::usvg::ImageKind::PNG(data)),
                "image/jpeg" | "image/jpg" => Some(resvg::usvg::ImageKind::JPEG(data)),
                "image/webp" => Some(resvg::usvg::ImageKind::WEBP(data)),
                "image/gif" => Some(resvg::usvg::ImageKind::GIF(data)),
                _ => None,
            }
        }),
        resolve_string: Box::new(move |href, _| {
            let id = href.strip_prefix("vault-embed://")?;
            let (mime, bytes) = embeds.get(id)?;
            if !embed_ok(bytes) {
                return None;
            }
            Some(match mime {
                EmbedMime::Png => resvg::usvg::ImageKind::PNG(bytes.clone()),
                EmbedMime::Jpeg => resvg::usvg::ImageKind::JPEG(bytes.clone()),
                EmbedMime::Webp => resvg::usvg::ImageKind::WEBP(bytes.clone()),
                EmbedMime::Gif => resvg::usvg::ImageKind::GIF(bytes.clone()),
            })
        }),
    };
    resvg::usvg::Options {
        fontdb: fonts,
        image_href_resolver: href,
        ..Default::default()
    }
}

fn embed_ok(data: &[u8]) -> bool {
    image::ImageReader::new(std::io::Cursor::new(data))
        .with_guessed_format()
        .ok()
        .and_then(|r| r.into_dimensions().ok())
        .is_some_and(|(w, h)| u64::from(w) * u64::from(h) <= MAX_EMBED_PIXELS)
}

#[cfg(feature = "svg")]
fn root_size(src: &str) -> Option<[u32; 2]> {
    let doc = resvg::usvg::roxmltree::Document::parse(src).ok()?;
    let root = doc.root_element();
    if root.tag_name().name() != "svg" {
        return None;
    }
    let len = |name: &str| {
        let v = root.attribute(name)?.trim();
        v.strip_suffix("px")
            .unwrap_or(v)
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite() && *v > 0.0)
    };
    let vb = root.attribute("viewBox").and_then(|v| {
        let n: Vec<f32> = v
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|s| !s.is_empty())
            .map(|s| s.parse().ok())
            .collect::<Option<_>>()?;
        (n.len() == 4 && n[2] > 0.0 && n[3] > 0.0).then(|| (n[2], n[3]))
    });
    let side = |name: &str, from_vb: Option<f32>| match root.attribute(name) {
        Some(_) => len(name),
        None => from_vb,
    };
    let (w, h) = (
        side("width", vb.map(|v| v.0))?,
        side("height", vb.map(|v| v.1))?,
    );
    Some([w.ceil() as u32, h.ceil() as u32])
}

fn failed(message: impl Into<String>) -> RenderError {
    RenderError::Failed {
        message: message.into(),
        transient: false,
    }
}

fn rasterise_now(
    job: &RasterJob,
    fonts: Arc<resvg::usvg::fontdb::Database>,
) -> Result<Rasterized, RenderError> {
    if job.parsed.get().is_none() {
        let _ = job.parsed.set(parse(job, fonts)?);
    }
    let parsed = job
        .parsed
        .get()
        .ok_or_else(|| failed("the drawing was not read"))?;
    raster_tree(job, &parsed.tree, parsed.origin)
}

fn letters(group: &resvg::usvg::Group) -> usize {
    let nodes = group.children().iter();
    nodes
        .map(|n| match n {
            resvg::usvg::Node::Group(g) => letters(g),
            resvg::usvg::Node::Text(t) => {
                let text = t.chunks().iter().map(|c| c.text().chars().count());
                LABEL_LETTERS + text.sum::<usize>()
            }
            _ => 0,
        })
        .sum()
}

fn tree_bytes(tree: &resvg::usvg::Tree, source: usize) -> usize {
    source * TREE_FACTOR + letters(tree.root()) * LETTER_BYTES
}

fn parse(
    job: &RasterJob,
    fonts: Arc<resvg::usvg::fontdb::Database>,
) -> Result<Parsed, RenderError> {
    #[cfg(feature = "svg")]
    if job.svg {
        let source = job.source.as_deref().unwrap_or_default();
        if source.len() as u64 > MAX_SVG_FILE_BYTES {
            return Err(failed("SVG source too large (over 16 MB)"));
        }
        let opts = usvg_options(fonts, Arc::default());
        let tree = resvg::usvg::Tree::from_str(source, &opts).map_err(|e| failed(e.to_string()))?;
        return Ok(Parsed {
            bytes: tree_bytes(&tree, source.len()),
            tree,
            origin: [0.0, 0.0],
            linked: false,
            missing: Vec::new(),
        });
    }
    #[cfg(not(feature = "svg"))]
    let _ = job.svg;
    #[cfg(feature = "excalidraw")]
    return parse_drawing(job, fonts);
    #[cfg(not(feature = "excalidraw"))]
    {
        let _ = fonts;
        Err(failed("Excalidraw drawings are not in this build"))
    }
}

#[cfg(feature = "excalidraw")]
fn parse_drawing(
    job: &RasterJob,
    fonts: Arc<resvg::usvg::fontdb::Database>,
) -> Result<Parsed, RenderError> {
    let owned_source;
    let source = match job.source.as_deref() {
        Some(s) => s,
        None => {
            let loaded = iron_sheets_core::textio::load_text_bounded(
                &job.path,
                iron_sheets_md::excalidraw::MAX_INPUT_BYTES as u64,
            )
            .map_err(|e| RenderError::Failed {
                message: e.to_string(),
                transient: false,
            })?;
            owned_source = loaded.text;
            &owned_source
        }
    };

    let rendered = render_to_svg(
        source,
        &RenderOptions {
            dark: job.dark,
            roughness: true,
        },
    )
    .map_err(|e| match e {
        ExcalidrawError::EmptyScene => RenderError::Empty,
        other => RenderError::Failed {
            message: other.to_string(),
            transient: false,
        },
    })?;

    let missing = {
        let ix = job.index.read();
        let targets = rendered.embedded_files.iter().map(|r| &r.target);
        targets
            .filter(|t| ix.resolve_file(t, Some(&job.path)).is_none())
            .cloned()
            .collect()
    };
    let embeds = Arc::new(resolve_vault_embeds(
        &job.index,
        &job.path,
        &rendered.embedded_files,
    ));
    let pictures: usize = embeds.values().map(|(_, b)| b.len()).sum();
    let opts = usvg_options(fonts, embeds);
    let tree =
        resvg::usvg::Tree::from_str(&rendered.svg, &opts).map_err(|e| RenderError::Failed {
            message: e.to_string(),
            transient: false,
        })?;
    Ok(Parsed {
        bytes: tree_bytes(&tree, rendered.svg.len()) + pictures,
        tree,
        origin: rendered.origin,
        linked: !rendered.embedded_files.is_empty(),
        missing,
    })
}

fn raster_tree(
    job: &RasterJob,
    tree: &resvg::usvg::Tree,
    origin: [f32; 2],
) -> Result<Rasterized, RenderError> {
    let nw = tree.size().width().max(1.0);
    let nh = tree.size().height().max(1.0);
    let scale = match job.px_w {
        Some(px) => (px / nw)
            .min(ZOOM_SIDE / nw)
            .min(ZOOM_SIDE / nh)
            .min((ZOOM_PIXELS / (nw * nh)).sqrt()),
        None if job.w_pts > 0.0 => ((job.w_pts / nw).min(1.0) * job.ppp)
            .min(MAX_SIDE / nw)
            .min(MAX_SIDE / nh),
        None => job.ppp.min(MAX_SIDE / nw).min(MAX_SIDE / nh),
    };
    let (pw, ph) = (
        (nw * scale).ceil().max(1.0) as u32,
        (nh * scale).ceil().max(1.0) as u32,
    );
    let mut pm = resvg::tiny_skia::Pixmap::new(pw, ph).ok_or_else(|| RenderError::Failed {
        message: "drawing too large to rasterize".into(),
        transient: false,
    })?;
    resvg::render(
        tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pm.as_mut(),
    );
    let image =
        ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
    Ok(Rasterized {
        dims: [nw.ceil() as u32, nh.ceil() as u32],
        origin,
        image,
    })
}

fn has_text(svg: &str) -> bool {
    svg.contains("<text") || svg.contains(":text")
}

pub(crate) fn rasterise_job(job: &RasterJob) -> Result<Rasterized, RenderError> {
    let textless = job.svg && job.source.as_deref().is_some_and(|s| !has_text(s));
    let fonts = if textless || job.parsed.get().is_some() {
        Arc::default()
    } else {
        crate::preview::markdown::svgfonts::fonts()
    };
    let job = job.clone();
    guarded(move || rasterise_now(&job, fonts))
}

#[cfg(feature = "svg")]
pub(crate) fn svg_file_dims(path: &Path) -> Result<[u32; 2], String> {
    let source = load_svg(path)?;
    if let Some(size) = root_size(&source) {
        return Ok(size);
    }
    guarded(move || {
        let opts = usvg_options(Arc::default(), Arc::default());
        let tree =
            resvg::usvg::Tree::from_str(&source, &opts).map_err(|e| failed(e.to_string()))?;
        let s = tree.size();
        Ok([s.width().ceil() as u32, s.height().ceil() as u32])
    })
    .map_err(message)
}

#[cfg(feature = "svg")]
pub(crate) fn svg_file_image(path: &Path, px_w: Option<u32>) -> Result<ColorImage, String> {
    let job = RasterJob {
        path: path.to_path_buf(),
        source: Some(load_svg(path)?),
        dark: false,
        w_pts: 0.0,
        ppp: 1.0,
        px_w: px_w.map(|w| w as f32),
        index: Arc::default(),
        svg: true,
        parsed: Arc::default(),
    };
    rasterise_job(&job).map(|r| r.image).map_err(message)
}

#[cfg(feature = "svg")]
fn load_svg(path: &Path) -> Result<String, String> {
    iron_sheets_core::textio::load_text_bounded(path, MAX_SVG_FILE_BYTES)
        .map(|l| l.text)
        .map_err(|e| e.to_string())
}

#[cfg(feature = "svg")]
fn message(e: RenderError) -> String {
    match e {
        RenderError::Empty => "nothing to draw".into(),
        RenderError::Failed { message, .. } => message,
    }
}

fn guarded<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, RenderError> + Send + 'static,
) -> Result<T, RenderError> {
    if STUCK.load(Ordering::SeqCst) >= MAX_STUCK {
        return Err(RenderError::Failed {
            message: "too many drawings still rendering".into(),
            transient: true,
        });
    }
    let (tx, rx) = mpsc::channel();
    let state = Arc::new(AtomicU8::new(RUNNING));
    let st = state.clone();
    let spawned = std::thread::Builder::new()
        .name("iron-sheets-resvg".into())
        .stack_size(STACK)
        .spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
                .unwrap_or_else(|_| Err(failed("the renderer crashed")));
            let _ = tx.send(r);
            if st.swap(ENDED, Ordering::SeqCst) == TIMED_OUT {
                STUCK.fetch_sub(1, Ordering::SeqCst);
            }
        });
    if spawned.is_err() {
        return Err(RenderError::Failed {
            message: "could not start the render thread".into(),
            transient: true,
        });
    }
    match rx.recv_timeout(TIMEOUT) {
        Ok(r) => r,
        Err(_) => {
            if state
                .compare_exchange(RUNNING, TIMED_OUT, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
            {
                STUCK.fetch_add(1, Ordering::SeqCst);
            }
            Err(failed("rendering timed out"))
        }
    }
}

type ZoomRx = Receiver<Result<Tiled<ColorImage>, RenderError>>;

#[derive(Default)]
struct Drawing {
    path: Option<PathBuf>,
    doc_version: (u64, Option<std::time::SystemTime>),
    dark: bool,
    ppp: f32,
    generation: u64,
    hash: u64,
    retry: bool,
    natural_size: [f32; 2],
    origin: [f32; 2],
    base_tex: Option<TextureHandle>,
    rx: Option<Receiver<Result<Rasterized, RenderError>>>,
    empty: bool,
    error: Option<String>,
    parsed: ParsedSlot,
    refresh: bool,
    index_changes: u64,
}

#[derive(Default)]
struct DrawingView {
    path: Option<PathBuf>,
    generation: u64,
    mode: ScaleMode,
    view: View,
    zoom_tex: Option<(u32, Tiled<TextureHandle>)>,
    pending_zoom: Option<(u32, Instant)>,
    zoom_rx: Option<(u32, ZoomRx)>,
    zoom_failed: Option<u32>,
    shown_px: f32,
}

#[derive(Default)]
pub struct ExcalidrawPreview {
    drawings: PerTab<Drawing, PathBuf>,
    views: PerTab<DrawingView>,
}

impl Held for Drawing {
    fn bytes(&self) -> usize {
        let picture = self.base_tex.as_ref().map_or(0, |t| {
            let [w, h] = t.resolution();
            w * h * 4
        });
        picture + self.parsed.get().map_or(0, |p| p.bytes)
    }
}

impl Held for DrawingView {
    fn bytes(&self) -> usize {
        self.zoom_tex.as_ref().map_or(0, |(_, t)| t.bytes())
    }

    fn free(&mut self) {
        self.zoom_tex = None;
        self.zoom_rx = None;
    }
}

impl ExcalidrawPreview {
    pub fn retain(&mut self, tabs: &Tabs) {
        self.drawings.retain(|p| tabs.visits(p));
        self.views
            .retain(|id| tabs.tabs.iter().any(|t| t.id == *id));
    }

    pub fn files_changed(&mut self, path: Option<&Path>, removed: bool) {
        if self.drawings.0.is_empty() {
            return;
        }
        let picture = |p: &Path| {
            (removed && p.extension().is_none()) || FileKind::from_path(p) == FileKind::Image
        };
        if path.is_none_or(picture) {
            let drawings = self.drawings.0.iter_mut();
            for (_, d) in drawings.filter(|(p, _)| FileKind::from_path(p) != FileKind::Svg) {
                d.value.refresh = true;
            }
        }
    }

    pub fn in_flight(&self) -> usize {
        self.drawings
            .values()
            .map(Drawing::in_flight)
            .sum::<usize>()
            + self
                .views
                .values()
                .map(DrawingView::in_flight)
                .sum::<usize>()
    }

    pub fn size_of(&self, path: &Path) -> Option<[f32; 2]> {
        let d = &self.drawings.0.get(path)?.value;
        d.base_tex.as_ref().map(|_| d.natural_size)
    }

    pub fn textures(&self) -> usize {
        self.drawings
            .values()
            .filter(|d| d.base_tex.is_some())
            .count()
    }

    pub fn show(&mut self, ui: &mut egui::Ui, state: &mut AppState, tab_index: usize) {
        let Some((path, tab_id)) = state
            .tabs
            .tabs
            .get(tab_index)
            .map(|t| (t.path.clone(), t.id))
        else {
            return;
        };
        let mut d = self.drawings.take(&path);
        let mut v = self.views.take(&tab_id);
        show_drawing(ui, state, tab_index, &path, &mut d, &mut v);
        self.drawings.put(ui.ctx(), path, d);
        self.views.put(ui.ctx(), tab_id, v);
    }
}

impl Drawing {
    fn pictures_changed(&mut self, path: &Path, index: &RwLock<Index>) -> bool {
        self.rx.is_none()
            && (std::mem::take(&mut self.refresh) && self.parsed.get().is_none_or(|p| p.linked)
                || self.picture_found(path, index))
    }

    fn picture_found(&mut self, path: &Path, index: &RwLock<Index>) -> bool {
        let missing = self.parsed.get().map_or(&[][..], |p| &p.missing);
        if missing.is_empty() {
            return false;
        }
        let Some(ix) = index.try_read() else {
            return false;
        };
        std::mem::replace(&mut self.index_changes, ix.changes()) != ix.changes()
            && missing
                .iter()
                .any(|t| ix.resolve_file(t, Some(path)).is_some())
    }

    fn in_flight(&self) -> usize {
        usize::from(
            self.rx
                .as_ref()
                .is_some_and(crossbeam_channel::Receiver::is_empty),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn start_render_with_index(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        source: String,
        version: (u64, Option<std::time::SystemTime>),
        dark: bool,
        ppp: f32,
        px_w: Option<f32>,
        index: Arc<RwLock<Index>>,
    ) {
        let hash = text_hash(&source);
        if self.path.as_deref() != Some(path) || self.hash != hash || self.dark != dark {
            self.parsed = Arc::default();
        }
        self.path = Some(path.to_path_buf());
        self.hash = hash;
        self.doc_version = version;
        self.dark = dark;
        self.ppp = ppp;
        self.error = None;
        self.retry = false;
        self.empty = false;
        crate::preview::markdown::svgfonts::warm_fonts();
        let (tx, rx) = unbounded();
        self.rx = Some(rx);
        let ctx_c = ctx.clone();
        let p_c = path.to_path_buf();
        let svg = FileKind::from_path(path) == FileKind::Svg;
        let parsed = self.parsed.clone();
        let spawned = std::thread::Builder::new()
            .name("iron-sheets-excalidraw".into())
            .spawn(move || {
                let job = RasterJob {
                    path: p_c,
                    source: Some(source),
                    dark,
                    w_pts: 0.0,
                    ppp,
                    px_w,
                    index,
                    svg,
                    parsed,
                };
                let res = rasterise_job(&job);
                let _ = tx.send(res);
                crate::platform_egui::wake_root(&ctx_c);
            });
        if let Err(e) = spawned {
            self.rx = None;
            self.error = Some(fill(
                tr("Cannot start the renderer: {error}"),
                &[("error", &e.to_string())],
            ));
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.rx else { return };
        match rx.try_recv() {
            Ok(Ok(r)) => {
                self.generation = GENERATION.fetch_add(1, Ordering::Relaxed) + 1;
                self.natural_size = [r.dims[0] as f32, r.dims[1] as f32];
                self.origin = r.origin;
                self.base_tex =
                    Some(ctx.load_texture("excalidraw_preview", r.image, TextureOptions::LINEAR));
                self.empty = false;
                self.error = None;
                self.rx = None;
            }
            Ok(Err(RenderError::Empty)) => {
                self.generation = GENERATION.fetch_add(1, Ordering::Relaxed) + 1;
                self.base_tex = None;
                self.empty = true;
                self.error = None;
                self.rx = None;
            }
            Ok(Err(RenderError::Failed { message, transient })) => {
                self.error = Some(message);
                self.retry = transient;
                self.rx = None;
            }
            Err(TryRecvError::Disconnected) => {
                self.retry = true;
                self.error = Some(tr("Rendering failed unexpectedly").into());
                self.rx = None;
            }
            Err(TryRecvError::Empty) => {}
        }
    }

    fn error_banner(&self, ui: &mut egui::Ui, cmds: &mut Vec<Command>) -> bool {
        let mut retry_clicked = false;
        if let Some(err) = &self.error
            && self.base_tex.is_some()
        {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                if ui.button(tr("Retry")).clicked() {
                    retry_clicked = true;
                }
                if ui.button(tr("View source")).clicked() {
                    cmds.push(Command::SetViewMode(ViewMode::Source));
                }
                let msg = fill(
                    tr("Render error (showing previous): {error}"),
                    &[("error", &err.clone())],
                );
                let text = egui::RichText::new(&msg).color(ui.visuals().error_fg_color);
                ui.add(egui::Label::new(text).truncate()).on_hover_text(msg);
            });
            ui.separator();
        }
        retry_clicked
    }
}

fn show_drawing(
    ui: &mut egui::Ui,
    state: &mut AppState,
    tab_index: usize,
    path: &Path,
    d: &mut Drawing,
    v: &mut DrawingView,
) {
    if let Some(tab) = state.tabs.tabs.get_mut(tab_index) {
        tab.preview_scroll.force = None;
        tab.preview_scroll.content_h = 0.0;
        tab.preview_scroll.viewport_h = 0.0;
    }
    let Some((version, last_edit)) = state
        .docs
        .get(path)
        .map(|d| ((d.version, d.disk_mtime), d.last_edit))
    else {
        return;
    };
    let svg = FileKind::from_path(path) == FileKind::Svg;
    let dark = state.ui.theme.dark && !svg;
    let ppp = ui.ctx().pixels_per_point();
    let index = state.indexer.index();

    if d.pictures_changed(path, &index) {
        d.path = None;
    }
    let restyle = d.path.as_deref() != Some(path) || d.dark != dark || ppp > d.ppp + 0.01;
    let px_w = (svg && v.path.as_deref() == Some(path) && v.shown_px > 0.0)
        .then(|| tiles::zoom_bucket(v.shown_px, d.natural_size) as f32);
    if restyle || d.doc_version != version {
        let since = last_edit.elapsed();
        let same = !restyle
            && !d.retry
            && since >= DEBOUNCE
            && state
                .docs
                .get(path)
                .is_some_and(|doc| text_hash(&doc.text) == d.hash);
        if same {
            d.doc_version = version;
        } else if restyle || since >= DEBOUNCE {
            d.start_render_with_index(
                ui.ctx(),
                path,
                source(state, path),
                version,
                dark,
                ppp,
                px_w,
                index.clone(),
            );
        } else {
            ui.ctx()
                .request_repaint_after(DEBOUNCE.saturating_sub(since));
        }
    }
    d.poll(ui.ctx());
    if d.refresh && d.rx.is_none() {
        ui.ctx().request_repaint();
    }
    if v.path.as_deref() != Some(path) {
        *v = DrawingView {
            path: Some(path.to_path_buf()),
            ..Default::default()
        };
    }
    if v.generation != d.generation {
        v.generation = d.generation;
        v.zoom_tex = None;
        v.zoom_rx = None;
        v.pending_zoom = None;
        v.zoom_failed = None;
    }
    v.poll(ui.ctx());

    let mut cmds: Vec<Command> = Vec::new();
    let size = Vec2::from(d.natural_size).max(Vec2::splat(1.0));
    let max_fit = if svg { f32::INFINITY } else { 1.0 };
    #[cfg(all(feature = "excalidraw", feature = "typst"))]
    let mut math = std::mem::take(&mut state.ui.to_math);
    let (fit_clicked, actual_clicked, zoom_step) = v.toolbar(ui, path, &mut cmds, &mut |ui| {
        #[cfg(all(feature = "excalidraw", feature = "typst"))]
        if !svg {
            crate::to_math::toolbar_button(ui, &mut math, path);
        }
        #[cfg(not(all(feature = "excalidraw", feature = "typst")))]
        let _ = ui;
    });
    #[cfg(all(feature = "excalidraw", feature = "typst"))]
    if !svg {
        crate::to_math::mode_bar(ui, &ui.ctx().clone(), state, &mut math, path);
    }
    ui.separator();
    let mut retry_clicked = d.error_banner(ui, &mut cmds);

    let area = ui.available_rect_before_wrap();
    if area.width() <= 0.0 || area.height() <= 0.0 {
        #[cfg(all(feature = "excalidraw", feature = "typst"))]
        {
            state.ui.to_math = math;
        }
        state.commands.extend(cmds);
        return;
    }

    if fit_clicked {
        v.mode = ScaleMode::Fit;
        v.view = View::default();
    }
    if actual_clicked {
        v.mode = ScaleMode::Actual;
        let avail = (area.size() - Vec2::splat(48.0)).max(Vec2::splat(1.0));
        let fit_scale = (avail.x / size.x)
            .min(avail.y / size.y)
            .clamp(0.01, max_fit);
        v.view = View {
            zoom: (1.0 / fit_scale).clamp(1e-3, 64.0),
            pan: Vec2::ZERO,
        };
    }
    if let Some(factor) = zoom_step {
        v.mode = ScaleMode::Fit;
        v.view.zoom_at(area.center(), factor, area);
    }

    if d.empty {
        ui.vertical_centered(|ui| {
            ui.add_space((area.height() * 0.25).min(80.0));
            ui.label(egui::RichText::new(tr("Empty Excalidraw drawing")).heading());
            ui.add_space(6.0);
            ui.label(egui::RichText::new(tr("This drawing has no visible elements.")).weak());
            ui.add_space(10.0);
            if ui.button(tr("View source")).clicked() {
                cmds.push(Command::SetViewMode(ViewMode::Source));
            }
        });
    } else if let Some(err) = &d.error
        && d.base_tex.is_none()
    {
        let msg = fill(
            if svg {
                tr("Cannot show image: {error}")
            } else {
                tr("Cannot show drawing: {error}")
            },
            &[("error", &err.clone())],
        );
        ui.vertical_centered(|ui| {
            ui.add_space((area.height() * 0.25).min(80.0));
            ui.colored_label(ui.visuals().error_fg_color, msg);
            ui.add_space(10.0);
            ui.allocate_ui_with_layout(
                egui::vec2(160.0, 28.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    if ui.button(tr("Retry")).clicked() {
                        retry_clicked = true;
                    }
                    if ui.button(tr("View source")).clicked() {
                        cmds.push(Command::SetViewMode(ViewMode::Source));
                    }
                },
            );
        });
    } else if let Some(base) = &d.base_tex {
        let r = v.canvas(
            ui,
            state,
            path,
            tab_index,
            area,
            (size, max_fit),
            base,
            index,
            svg,
            &d.parsed,
            &|_p| {
                #[cfg(all(feature = "excalidraw", feature = "typst"))]
                return crate::to_math::pans(&math, path);
                #[cfg(not(all(feature = "excalidraw", feature = "typst")))]
                true
            },
        );
        #[cfg(all(feature = "excalidraw", feature = "typst"))]
        if !svg {
            crate::to_math::overlay(
                ui,
                state,
                &mut math,
                path,
                &r.0,
                &crate::to_math::Frame {
                    image: r.1,
                    origin: d.origin,
                    size,
                },
            );
        }
        #[cfg(not(all(feature = "excalidraw", feature = "typst")))]
        let _ = r;
    } else {
        let pulse =
            ui.style().animation_time > 0.0 && state.config.animations_on(state.system_animations);
        let fill = crate::skeleton::fill(ui, pulse);
        crate::skeleton::image_box(
            ui,
            area.shrink(12.0),
            fill,
            ui.visuals().widgets.noninteractive.bg_stroke,
            crate::theme::tokens::RADIUS,
        );
    }

    if retry_clicked {
        let idx = state.indexer.index();
        d.start_render_with_index(
            ui.ctx(),
            path,
            source(state, path),
            version,
            dark,
            ppp,
            px_w,
            idx,
        );
    }
    #[cfg(all(feature = "excalidraw", feature = "typst"))]
    {
        state.ui.to_math = math;
    }
    state.commands.extend(cmds);
}

impl DrawingView {
    fn in_flight(&self) -> usize {
        usize::from(self.zoom_rx.as_ref().is_some_and(|(_, r)| r.is_empty()))
    }

    #[allow(clippy::too_many_arguments)]
    fn start_zoom_render(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        source: String,
        dark: bool,
        ppp: f32,
        bucket: u32,
        index: Arc<RwLock<Index>>,
        svg: bool,
        parsed: ParsedSlot,
    ) {
        let (tx, rx) = unbounded();
        self.zoom_rx = Some((bucket, rx));
        let side = ctx.input(|i| i.max_texture_side);
        let ctx_c = ctx.clone();
        let p_c = path.to_path_buf();
        let spawned = std::thread::Builder::new()
            .name("iron-sheets-excalidraw-zoom".into())
            .spawn(move || {
                let job = RasterJob {
                    path: p_c,
                    source: Some(source),
                    dark,
                    w_pts: 0.0,
                    ppp,
                    px_w: Some(bucket as f32),
                    index,
                    svg,
                    parsed,
                };
                let res = rasterise_job(&job).map(|r| tiles::split(r.image, side));
                let _ = tx.send(res);
                crate::platform_egui::wake_root(&ctx_c);
            });
        if spawned.is_err() {
            self.zoom_rx = None;
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if let Some((bucket, rx)) = &self.zoom_rx {
            let bucket = *bucket;
            match rx.try_recv() {
                Ok(Ok(r)) => {
                    self.zoom_tex = Some((
                        bucket,
                        r.load(ctx, "excalidraw_zoom", TextureOptions::LINEAR),
                    ));
                    self.zoom_rx = None;
                }
                Ok(Err(RenderError::Failed {
                    transient: false, ..
                })) => {
                    self.zoom_rx = None;
                    self.zoom_failed = Some(bucket);
                }
                Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
                    self.zoom_rx = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
    }

    fn toolbar(
        &self,
        ui: &mut egui::Ui,
        path: &Path,
        cmds: &mut Vec<Command>,
        extra: &mut dyn FnMut(&mut egui::Ui),
    ) -> (bool, bool, Option<f32>) {
        let mut fit_clicked = false;
        let mut actual_clicked = false;
        let mut zoom_step: Option<f32> = None;
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            if crate::icons::toggle(
                ui,
                crate::icons::Icon::Fit,
                tr("Fit"),
                self.mode == ScaleMode::Fit && (self.view.zoom - 1.0).abs() < 0.02,
            )
            .on_hover_text(tr("Fit the drawing to the pane"))
            .clicked()
            {
                fit_clicked = true;
            }
            if crate::icons::toggle(
                ui,
                crate::icons::Icon::ActualSize,
                "100%",
                self.mode == ScaleMode::Actual,
            )
            .on_hover_text(tr("Actual size (100%)"))
            .clicked()
            {
                actual_clicked = true;
            }
            if crate::icons::button(ui, crate::icons::Icon::ZoomOut, tr("Zoom out")).clicked() {
                zoom_step = Some(0.8);
            }
            let pct = (self.view.zoom * 100.0).round() as u32;
            ui.label(egui::RichText::new(format!("{pct}%")).weak().monospace());
            let zoom_in = crate::icons::icon_button(ui, crate::icons::Icon::ZoomIn, "+")
                .on_hover_text(tr("Zoom in"));
            ui.ctx()
                .accesskit_node_builder(zoom_in.id, |b| b.set_description(tr("Zoom in")));
            if zoom_in.clicked() {
                zoom_step = Some(1.25);
            }
            ui.separator();
            if crate::icons::icon_button(ui, crate::icons::Icon::Source, tr("Source"))
                .on_hover_text(tr("Edit drawing source (Ctrl+E)"))
                .clicked()
            {
                cmds.push(Command::SetViewMode(ViewMode::Source));
            }
            if crate::icons::icon_button(ui, crate::icons::Icon::External, tr("Edit externally"))
                .on_hover_text(tr("Open in the default app"))
                .clicked()
            {
                cmds.push(Command::OpenExternal(path.to_path_buf()));
            }
            extra(ui);
        });
        (fit_clicked, actual_clicked, zoom_step)
    }

    #[allow(clippy::too_many_arguments)]
    fn canvas(
        &mut self,
        ui: &mut egui::Ui,
        state: &AppState,
        path: &Path,
        tab_index: usize,
        area: Rect,
        (size, max_fit): (Vec2, f32),
        base: &TextureHandle,
        index: Arc<RwLock<Index>>,
        svg: bool,
        parsed: &ParsedSlot,
        pans: &dyn Fn(egui::Pos2) -> bool,
    ) -> (egui::Response, Rect) {
        let ppp = ui.ctx().pixels_per_point();
        let frame_nr = ui.ctx().cumulative_frame_nr();
        ui.ctx().data_mut(|d| {
            d.insert_temp(crate::app::wheel_owner_id(), (area, frame_nr));
        });
        let bg = ui.interact(
            area,
            ui.scope_id().with(("exc-canvas", tab_index)),
            Sense::click_and_drag(),
        );
        let prev_view = self.view;
        viewer::pan_zoom(ui, &bg, &mut self.view, area, pans);
        if self.view != prev_view
            && (self.view.zoom - 1.0).abs() < 0.01
            && self.view.pan == Vec2::ZERO
        {
            self.mode = ScaleMode::Fit;
        }
        let r = self.view.rect(area, size, max_fit);
        let need_px = (r.width() * ppp).ceil();
        self.shown_px = need_px;
        if need_px > base.resolution()[0] as f32 * 1.15 {
            let bucket = tiles::zoom_bucket(need_px, size.into());
            let have_tex = self.zoom_tex.as_ref().is_some_and(|(b, _)| *b == bucket);
            let have_job = self.zoom_rx.as_ref().is_some_and(|(b, _)| *b == bucket)
                || self.zoom_failed == Some(bucket);
            if !have_tex && !have_job {
                if self.pending_zoom.as_ref().is_none_or(|(b, _)| *b != bucket) {
                    self.pending_zoom = Some((bucket, Instant::now()));
                }
                if let Some((_, since)) = self.pending_zoom {
                    let el = since.elapsed();
                    if el >= ZOOM_DEBOUNCE || self.view == View::default() {
                        self.pending_zoom = None;
                        self.start_zoom_render(
                            ui.ctx(),
                            path,
                            source(state, path),
                            state.ui.theme.dark && !svg,
                            ppp,
                            bucket,
                            index,
                            svg,
                            parsed.clone(),
                        );
                    } else {
                        ui.ctx()
                            .request_repaint_after(ZOOM_DEBOUNCE.saturating_sub(el));
                    }
                }
            } else {
                self.pending_zoom = None;
            }
        } else {
            self.pending_zoom = None;
        }

        let clipped = ui.painter().with_clip_rect(area);
        if let Some((_, t)) = &self.zoom_tex {
            t.paint(&clipped, r);
        } else {
            clipped.image(
                base.id(),
                r,
                Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
        (bg, r)
    }
}

fn text_hash(text: &str) -> u64 {
    std::hash::BuildHasher::hash_one(&rustc_hash::FxBuildHasher, text)
}

fn source(state: &AppState, path: &Path) -> String {
    state
        .docs
        .get(path)
        .map(|d| d.text.clone())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #[test]
    fn text_elements_with_a_namespace_prefix_count_as_text() {
        assert!(super::has_text("<svg><text>a</text></svg>"));
        assert!(super::has_text("<s:svg><s:text>a</s:text></s:svg>"));
        assert!(!super::has_text("<svg><rect/></svg>"));
    }

    use super::*;

    #[test]
    fn a_changed_picture_waits_for_the_drawing_that_is_being_made() {
        let index = RwLock::new(Index::default());
        let (_tx, rx) = crossbeam_channel::bounded(1);
        let mut d = Drawing {
            refresh: true,
            rx: Some(rx),
            ..Drawing::default()
        };
        let note = Path::new("a.excalidraw");
        assert!(!d.pictures_changed(note, &index), "started over");
        d.rx = None;
        assert!(d.pictures_changed(note, &index));
        assert!(!d.pictures_changed(note, &index), "once");
    }

    #[test]
    fn disconnected_channel_sets_error_and_clears_rx() {
        let ctx = egui::Context::default();
        let (tx, rx) = unbounded();
        let mut st = Drawing {
            path: Some(PathBuf::from("a.excalidraw")),
            rx: Some(rx),
            ..Default::default()
        };
        assert_eq!(st.in_flight(), 1);
        drop(tx);
        st.poll(&ctx);
        assert!(st.rx.is_none());
        assert_eq!(st.in_flight(), 0);
        assert!(
            st.error
                .as_deref()
                .is_some_and(|e| e.contains("failed unexpectedly"))
        );
    }

    #[test]
    fn empty_and_ready_results_clear_rx() {
        let ctx = egui::Context::default();
        let (tx, rx) = unbounded();
        let mut st = Drawing {
            path: Some(PathBuf::from("a.excalidraw")),
            rx: Some(rx),
            ..Default::default()
        };
        tx.send(Err(RenderError::Empty)).unwrap();
        st.poll(&ctx);
        assert!(st.empty && st.error.is_none() && st.rx.is_none() && st.in_flight() == 0);

        let (tx, rx) = unbounded();
        st.rx = Some(rx);
        tx.send(Ok(Rasterized {
            dims: [100, 80],
            origin: [0.0, 0.0],
            image: ColorImage::example(),
        }))
        .unwrap();
        st.poll(&ctx);
        assert!(!st.empty && st.base_tex.is_some() && st.rx.is_none() && st.in_flight() == 0);
    }

    #[cfg(feature = "excalidraw")]
    #[test]
    fn rasterise_job_renders_non_empty_drawing_and_rejects_empty() {
        let job = RasterJob {
            path: PathBuf::from("test.excalidraw"),
            source: Some(
                r##"{"type":"excalidraw","elements":[{"id":"r1","type":"rectangle","x":10,"y":10,"width":100,"height":60,"strokeColor":"#1e1e1e"}]}"##.into(),
            ),
            dark: false,
            w_pts: 0.0,
            ppp: 1.0,
            px_w: None,
            index: Arc::new(RwLock::new(Index::new())),
            svg: false,
            parsed: Arc::default(),
        };
        let out = rasterise_job(&job).unwrap_or_else(|_| panic!("expected valid raster"));
        assert!(out.dims[0] >= 100 && out.dims[1] >= 60);
        assert!(out.image.resolution()[0] >= 100);

        let empty_job = RasterJob {
            source: Some(r#"{"type":"excalidraw","elements":[]}"#.into()),
            parsed: Arc::default(),
            ..job
        };
        assert!(matches!(rasterise_job(&empty_job), Err(RenderError::Empty)));
    }

    #[cfg(feature = "excalidraw")]
    #[test]
    fn huge_extent_drawing_stays_within_the_side_caps() {
        let far = r##"{"type":"excalidraw","elements":[
            {"id":"a","type":"rectangle","x":-1000000,"y":-1000000,"width":10,"height":10,"strokeColor":"#1e1e1e"},
            {"id":"b","type":"rectangle","x":1000000,"y":1000000,"width":10,"height":10,"strokeColor":"#1e1e1e"}]}"##;
        let job = RasterJob {
            path: PathBuf::from("far.excalidraw"),
            source: Some(far.into()),
            dark: false,
            w_pts: 0.0,
            ppp: 1.0,
            px_w: None,
            index: Arc::new(RwLock::new(Index::new())),
            svg: false,
            parsed: Arc::default(),
        };
        let out = rasterise_job(&job).unwrap_or_else(|_| panic!("expected a raster"));
        assert!(
            out.image.resolution()[0] as f32 <= MAX_SIDE
                && out.image.resolution()[1] as f32 <= MAX_SIDE,
            "{:?}",
            out.image.resolution()
        );
        let zoom = rasterise_job(&RasterJob {
            px_w: Some(8192.0),
            ..job
        })
        .unwrap_or_else(|_| panic!("expected a raster"));
        assert!(
            zoom.image.resolution()[0] * zoom.image.resolution()[1]
                <= ZOOM_PIXELS as usize + 2 * ZOOM_SIDE as usize
        );
    }

    #[test]
    fn a_failed_zoom_render_is_not_retried_for_the_same_bucket() {
        let ctx = egui::Context::default();
        let (tx, rx) = unbounded();
        let mut v = DrawingView {
            zoom_rx: Some((512, rx)),
            ..Default::default()
        };
        tx.send(Err(failed("broken"))).unwrap();
        v.poll(&ctx);
        assert!(v.zoom_rx.is_none());
        assert_eq!(v.zoom_failed, Some(512));
    }

    #[test]
    fn a_transient_failure_is_not_kept_by_the_same_text_skip() {
        let ctx = egui::Context::default();
        let (tx, rx) = unbounded();
        let mut d = Drawing {
            rx: Some(rx),
            ..Default::default()
        };
        tx.send(Err(RenderError::Failed {
            message: "busy".into(),
            transient: true,
        }))
        .unwrap();
        d.poll(&ctx);
        assert!(d.retry && d.error.is_some());
        let (tx, rx) = unbounded();
        d.rx = Some(rx);
        tx.send(Err(failed("bad xml"))).unwrap();
        d.poll(&ctx);
        assert!(!d.retry);
    }

    #[test]
    fn a_transient_zoom_failure_is_retried() {
        let ctx = egui::Context::default();
        let (tx, rx) = unbounded();
        let mut v = DrawingView {
            zoom_rx: Some((512, rx)),
            ..Default::default()
        };
        tx.send(Err(RenderError::Failed {
            message: "busy".into(),
            transient: true,
        }))
        .unwrap();
        v.poll(&ctx);
        assert!(v.zoom_rx.is_none());
        assert_eq!(v.zoom_failed, None);
        let (tx, rx) = unbounded();
        v.zoom_rx = Some((512, rx));
        drop(tx);
        v.poll(&ctx);
        assert_eq!(
            v.zoom_failed, None,
            "a dropped worker is not a verdict on the document"
        );
    }

    fn jpeg(w: u16, h: u16) -> Vec<u8> {
        let mut out = Vec::new();
        let img = image::RgbImage::new(8, 8);
        let _ = image::DynamicImage::ImageRgb8(img).write_to(
            &mut std::io::Cursor::new(&mut out),
            image::ImageFormat::Jpeg,
        );
        let sof = out
            .windows(2)
            .position(|b| b == [0xff, 0xc0])
            .unwrap_or_else(|| panic!("no SOF0"));
        out[sof + 5..sof + 7].copy_from_slice(&h.to_be_bytes());
        out[sof + 7..sof + 9].copy_from_slice(&w.to_be_bytes());
        out
    }

    #[test]
    fn embedded_images_with_huge_dimensions_are_refused_before_decoding() {
        assert!(embed_ok(&jpeg(8, 8)));
        assert!(embed_ok(&jpeg(4000, 4000)));
        assert!(!embed_ok(&jpeg(16384, 16384)));
        assert!(!embed_ok(b"not an image"));
    }

    #[cfg(feature = "svg")]
    #[test]
    fn an_svg_source_over_the_cap_is_not_parsed() {
        let mut src =
            String::from(r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4">"#);
        src.push_str(&" ".repeat(MAX_SVG_FILE_BYTES as usize));
        src.push_str("</svg>");
        match rasterise_job(&svg_job(&src, None)) {
            Err(RenderError::Failed { message, .. }) => {
                assert!(message.contains("too large"), "{message}");
            }
            _ => panic!("an oversized source must fail"),
        }
    }

    #[cfg(feature = "svg")]
    #[test]
    fn root_size_matches_the_full_parse() {
        let opts = usvg_options(Arc::default(), Arc::default());
        for src in [
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="80"/>"#,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="120px" height="80.5"/>"#,
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 30 10"/>"#,
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0,0,30,10" width="300"/>"#,
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 30 10" height="50"/>"#,
        ] {
            let full = resvg::usvg::Tree::from_str(src, &opts).unwrap_or_else(|e| panic!("{e}"));
            let s = full.size();
            assert_eq!(
                root_size(src),
                Some([s.width().ceil() as u32, s.height().ceil() as u32]),
                "{src}"
            );
        }
        assert_eq!(
            root_size(r#"<svg xmlns="http://www.w3.org/2000/svg" width="50%" height="2cm"/>"#),
            None
        );
        assert_eq!(root_size("<html/>"), None);
        assert_eq!(root_size("<svg"), None);
    }

    #[cfg(feature = "svg")]
    fn svg_job(src: &str, px_w: Option<f32>) -> RasterJob {
        RasterJob {
            path: PathBuf::from("a.svg"),
            source: Some(src.into()),
            dark: false,
            w_pts: 0.0,
            ppp: 1.0,
            px_w,
            index: Arc::default(),
            svg: true,
            parsed: Arc::default(),
        }
    }

    #[cfg(feature = "svg")]
    fn alpha_at(img: &ColorImage, x: usize, y: usize) -> u8 {
        img[(x, y)].a()
    }

    #[cfg(feature = "svg")]
    #[test]
    fn a_zoom_draws_from_the_parsed_picture_and_an_edit_parses_again() {
        let src = r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"/>"#;
        let job = svg_job(src, None);
        assert!(rasterise_job(&job).is_ok());
        let zoom = RasterJob {
            source: Some("not read".into()),
            px_w: Some(80.0),
            ..job
        };
        let out = rasterise_job(&zoom).unwrap_or_else(|_| panic!("render"));
        assert_eq!(out.image.resolution()[0], 80);

        let ctx = egui::Context::default();
        let mut d = Drawing::default();
        let mut render = |text: &str, ppp| {
            let index = Arc::default();
            let path = Path::new("a.svg");
            d.start_render_with_index(&ctx, path, text.into(), (1, None), false, ppp, None, index);
            d.parsed.clone()
        };
        let first = render(src, 1.0);
        assert!(Arc::ptr_eq(&first, &render(src, 2.0)), "another scale");
        assert!(!Arc::ptr_eq(&first, &render("<svg/>", 2.0)), "another text");
    }

    #[cfg(feature = "svg")]
    #[test]
    fn svg_source_renders_at_the_asked_width() {
        let src = r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" fill="red"/></svg>"#;
        let out = rasterise_job(&svg_job(src, None)).unwrap_or_else(|_| panic!("render"));
        assert_eq!(out.dims, [40, 20]);
        assert_eq!(out.image.resolution(), [40, 20]);
        assert_eq!(alpha_at(&out.image, 20, 10), 255);
        let big = rasterise_job(&svg_job(src, Some(400.0))).unwrap_or_else(|_| panic!("render"));
        assert_eq!(big.image.resolution(), [400, 200]);
    }

    #[cfg(feature = "svg")]
    #[test]
    fn malformed_svg_fails_with_a_message_and_never_panics() {
        let bad = [
            "",
            "<svg",
            "<svg xmlns=\"http://www.w3.org/2000/svg\"><rect></svg>",
            "<html/>",
            "\u{feff}<<<>>>",
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"0\" height=\"0\"/>",
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1e30\" height=\"1e30\"><rect width=\"1e30\" height=\"1e30\"/></svg>",
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 NaN 5\"/>",
            "<!DOCTYPE svg [<!ENTITY a \"aaaaaaaaaa\"><!ENTITY b \"&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;\"><!ENTITY c \"&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;\"><!ENTITY d \"&c;&c;&c;&c;&c;&c;&c;&c;&c;&c;\"><!ENTITY e \"&d;&d;&d;&d;&d;&d;&d;&d;&d;&d;\"><!ENTITY f \"&e;&e;&e;&e;&e;&e;&e;&e;&e;&e;\"><!ENTITY g \"&f;&f;&f;&f;&f;&f;&f;&f;&f;&f;\">]><svg xmlns=\"http://www.w3.org/2000/svg\"><text>&g;</text></svg>",
        ];
        for src in bad {
            match rasterise_job(&svg_job(src, None)) {
                Err(RenderError::Failed { message, .. }) => assert!(!message.is_empty(), "{src}"),
                Err(RenderError::Empty) => panic!("svg is never Empty: {src}"),
                Ok(r) => assert!(
                    r.image.resolution()[0] <= MAX_SIDE as usize
                        && r.image.resolution()[1] <= MAX_SIDE as usize,
                    "{src}"
                ),
            }
        }
    }

    #[cfg(feature = "svg")]
    #[test]
    fn use_fan_out_is_bounded_in_time() {
        let mut src = String::from(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="100" height="100"><defs><rect id="l0" width="1" height="1"/>"#,
        );
        for i in 1..=12 {
            src.push_str(&format!(r#"<g id="l{i}">"#));
            for _ in 0..10 {
                src.push_str(&format!(r##"<use xlink:href="#l{}"/>"##, i - 1));
            }
            src.push_str("</g>");
        }
        src.push_str(r##"</defs><use xlink:href="#l12"/></svg>"##);
        let t = Instant::now();
        let _ = rasterise_job(&svg_job(&src, None));
        assert!(
            t.elapsed() < TIMEOUT + Duration::from_secs(2),
            "{:?}",
            t.elapsed()
        );
    }

    #[cfg(feature = "svg")]
    #[test]
    fn svg_does_not_load_files_or_urls_it_references() {
        let dir = std::env::temp_dir().join(format!("iron-sheets-svg-href-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let png = dir.join("pic.png");
        let mut img = image::RgbaImage::new(4, 4);
        img.pixels_mut()
            .for_each(|p| *p = image::Rgba([0, 0, 255, 255]));
        let _ = img.save(&png);
        for href in [
            png.to_string_lossy().into_owned(),
            "pic.png".into(),
            "http://127.0.0.1:9/x.png".into(),
        ] {
            let src = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><image href="{href}" width="4" height="4"/></svg>"#
            );
            let mut job = svg_job(&src, None);
            job.path = dir.join("a.svg");
            let out = rasterise_job(&job).unwrap_or_else(|_| panic!("render"));
            assert_eq!(alpha_at(&out.image, 2, 2), 0, "{href} was loaded");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(feature = "svg")]
    #[test]
    fn svg_files_probe_and_decode_for_markdown_images() {
        let dir = std::env::temp_dir().join(format!("iron-sheets-svg-file-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("x.svg");
        let _ = std::fs::write(
            &p,
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 30 10"><circle cx="5" cy="5" r="5"/></svg>"#,
        );
        assert_eq!(svg_file_dims(&p), Ok([30, 10]));
        let img = svg_file_image(&p, Some(300)).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(img.resolution(), [300, 100]);
        assert!(svg_file_dims(&dir.join("missing.svg")).is_err());
        let _ = std::fs::write(&p, "<svg");
        assert!(svg_file_image(&p, None).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(feature = "svg")]
    #[test]
    #[ignore = "timing, run with --profile perf -- --ignored --nocapture"]
    fn probe_time_of_a_200kb_svg() {
        let mut src = String::from(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1600 1200" width="1600" height="1200">"##,
        );
        let mut i = 0;
        while src.len() < 200 << 10 {
            src.push_str(&format!(
                "<g transform=\"translate({} {})\"><path d=\"M0 0 C 20 -30, 60 -30, 80 0 S 140 30, 160 0 Z\" fill=\"#a5d8ff\"/><text x=\"10\" y=\"60\">item {i}</text></g>\n",
                i % 1500,
                i % 1100
            ));
            i += 1;
        }
        src.push_str("</svg>");
        let t = Instant::now();
        let a = root_size(&src);
        let root = t.elapsed();
        let t = Instant::now();
        let opts = usvg_options(crate::preview::markdown::svgfonts::fonts(), Arc::default());
        let fonts = t.elapsed();
        let t = Instant::now();
        let full = resvg::usvg::Tree::from_str(&src, &opts).map(|t| t.size());
        eprintln!(
            "200 KB svg: root_size {root:?} {a:?}; full usvg parse {:?} {full:?} (font db {fonts:?})",
            t.elapsed()
        );
    }

    #[cfg(feature = "svg")]
    #[test]
    fn labels_count_in_the_memory_of_a_parsed_picture() {
        let label = r#"<g><text x="5" y="5">one label</text></g>"#;
        let svg = |body: &str| {
            format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9">{body}</svg>"#)
        };
        let fonts = crate::preview::markdown::svgfonts::fonts();
        if fonts.is_empty() {
            return;
        }
        let opts = usvg_options(fonts, Arc::default());
        let bytes = |s: &str| tree_bytes(&resvg::usvg::Tree::from_str(s, &opts).unwrap(), s.len());
        let (without, with) = (svg("<rect/>"), svg(&label.repeat(100)));
        assert!(bytes(&without) < 2000);
        assert!((500_000..2_000_000).contains(&bytes(&with)));
    }

    #[cfg(all(feature = "svg", target_os = "linux"))]
    #[test]
    #[ignore = "perf measurement"]
    fn memory_of_parsed_trees_and_time_of_labels() {
        let rss = || {
            let s = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
            let pages: f64 = s
                .split(' ')
                .nth(1)
                .and_then(|p| p.parse().ok())
                .unwrap_or(0.0);
            pages * 4096.0
        };
        let t = Instant::now();
        let fonts = crate::preview::markdown::svgfonts::fonts();
        eprintln!(
            "PERF svg font scan {:?}, {} faces, +{:.0} MB",
            t.elapsed(),
            fonts.len(),
            rss() / 1048576.0
        );
        let svg = |kb: usize, item: &dyn Fn(usize) -> String| {
            let mut s = String::from(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1600 1200">"##,
            );
            let mut i = 0;
            while s.len() < kb << 10 {
                s.push_str(&item(i));
                i += 1;
            }
            s + "</svg>"
        };
        let path = |i: usize| {
            let mut d = format!("M{} {}", i % 1500, i % 1100);
            for k in 0..200 {
                d.push_str(&format!(
                    " l{}.{} {}.{}",
                    (i + k) % 9,
                    k % 10,
                    k % 7,
                    i % 10
                ));
            }
            format!("<path d=\"{d}\" fill=\"none\" stroke=\"#123456\"/>\n")
        };
        let shape = |i: usize| {
            format!(
                "<rect x=\"{}\" y=\"{}\" width=\"30\" height=\"20\" fill=\"#a5d8ff\"/>\n",
                i % 1500,
                i % 1100
            )
        };
        let text = |i: usize| format!("<text x=\"10\" y=\"{}\">item {i}</text>\n", i % 1100);
        let long_text = |i: usize| {
            let words = "some longer words of a label ".repeat(10);
            format!("<text x=\"10\" y=\"{}\">{words}</text>\n", i % 1100)
        };
        let mixed = |i: usize| {
            format!(
                "<g transform=\"translate({} {})\" opacity=\"0.8\"><path d=\"M0 0 C 20 -30, 60 -30, 80 0 S 140 30, 160 0 L 160 40 Q 80 80 0 40 Z\" fill=\"#a5d8ff\"/><circle cx=\"30\" cy=\"20\" r=\"8\"/><text x=\"10\" y=\"60\">item {i}</text></g>\n",
                i % 1500,
                i % 1100
            )
        };
        let kinds: [(&str, &dyn Fn(usize) -> String); 5] = [
            ("long paths", &path),
            ("small shapes", &shape),
            ("mixed", &mixed),
            ("text", &text),
            ("long texts", &long_text),
        ];
        for (name, item) in kinds {
            let src = svg(500, item);
            let opts = usvg_options(fonts.clone(), Arc::default());
            let warm = resvg::usvg::Tree::from_str(&src, &opts).unwrap();
            let before = rss();
            let trees: Vec<_> = (0..6)
                .map(|_| resvg::usvg::Tree::from_str(&src, &opts).unwrap())
                .collect();
            let each = (rss() - before) / trees.len() as f64;
            eprintln!(
                "PERF svg tree, {name}: {} KB source, {:.1} MB each, factor {:.1}, {:.0} bytes a letter, counted as {:.1} MB",
                src.len() >> 10,
                each / 1048576.0,
                each / src.len() as f64,
                each / letters(warm.root()) as f64,
                tree_bytes(&warm, src.len()) as f64 / 1048576.0
            );
            drop(warm);
        }
        for (name, word) in [
            ("Latin", "Diagram"),
            ("Japanese", "\u{56f3}\u{8868}"),
            ("Korean", "\u{b3c4}\u{d45c}"),
        ] {
            let mut s =
                String::from(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 900 900">"##);
            for i in 0..100 {
                s.push_str(&format!("<text x=\"5\" y=\"{}\">{word} {i}</text>", i * 9));
            }
            s.push_str("</svg>");
            let opts = usvg_options(fonts.clone(), Arc::default());
            let t = Instant::now();
            let ok = resvg::usvg::Tree::from_str(&s, &opts).is_ok();
            eprintln!("PERF svg 100 {name} labels: {:?} ({ok})", t.elapsed());
        }
    }
}
