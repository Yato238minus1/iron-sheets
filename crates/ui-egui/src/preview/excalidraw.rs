use crate::preview::PerTab;
use crate::preview::markdown::images::DEBOUNCE;
use crate::state::AppState;
use crate::tiles::{self, Tiled};
use crate::viewer::{self, View};
use crossbeam_channel::{Receiver, TryRecvError, unbounded};
use egui::{ColorImage, Rect, Sense, TextureHandle, TextureOptions, Vec2};
use iron_sheets_app_core::command::Command;
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_core::config::ViewMode;
use iron_sheets_core::index::Index;
use iron_sheets_md::excalidraw::{ExcalidrawError, RenderOptions, render_to_svg};
use parking_lot::RwLock;
use rustc_hash::FxHashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

const MAX_SIDE: f32 = 2048.0;
const ZOOM_SIDE: f32 = crate::tiles::ZOOM_SIDE as f32;
const ZOOM_PIXELS: f32 = crate::tiles::ZOOM_PIXELS;
const MAX_EMBED_IMAGE_BYTES: u64 = 8 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(10);
const STACK: usize = 16 * 1024 * 1024;
const ZOOM_DEBOUNCE: Duration = Duration::from_millis(250);
const MAX_STUCK: isize = 2;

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

#[derive(Clone)]
pub(crate) struct RasterJob {
    pub path: PathBuf,
    pub source: Option<String>,
    pub dark: bool,
    pub w_pts: f32,
    pub ppp: f32,
    pub px_w: Option<f32>,
    pub index: Arc<RwLock<Index>>,
}

pub(crate) struct Rasterized {
    pub dims: [u32; 2],
    pub origin: [f32; 2],
    pub image: ColorImage,
}

pub(crate) enum RenderError {
    Empty,
    Failed { message: String, transient: bool },
}

enum EmbedMime {
    Png,
    Jpeg,
    Webp,
    Gif,
}

type EmbedMap = FxHashMap<String, (EmbedMime, Arc<Vec<u8>>)>;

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
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => Some(EmbedMime::Png),
        Some("jpg" | "jpeg") => Some(EmbedMime::Jpeg),
        Some("webp") => Some(EmbedMime::Webp),
        Some("gif") => Some(EmbedMime::Gif),
        _ => None,
    }
}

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
        resolve_data: Box::new(|mime, data, _| match mime.to_ascii_lowercase().as_str() {
            "image/png" => Some(resvg::usvg::ImageKind::PNG(data)),
            "image/jpeg" | "image/jpg" => Some(resvg::usvg::ImageKind::JPEG(data)),
            "image/webp" => Some(resvg::usvg::ImageKind::WEBP(data)),
            "image/gif" => Some(resvg::usvg::ImageKind::GIF(data)),
            _ => None,
        }),
        resolve_string: Box::new(move |href, _| {
            let id = href.strip_prefix("vault-embed://")?;
            let (mime, bytes) = embeds.get(id)?;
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

fn rasterise_now(
    job: &RasterJob,
    fonts: Arc<resvg::usvg::fontdb::Database>,
) -> Result<Rasterized, RenderError> {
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

    let embeds = Arc::new(resolve_vault_embeds(
        &job.index,
        &job.path,
        &rendered.embedded_files,
    ));
    let opts = usvg_options(fonts, embeds);
    let tree =
        resvg::usvg::Tree::from_str(&rendered.svg, &opts).map_err(|e| RenderError::Failed {
            message: e.to_string(),
            transient: false,
        })?;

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
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pm.as_mut(),
    );
    let image =
        ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
    Ok(Rasterized {
        dims: [nw.ceil() as u32, nh.ceil() as u32],
        origin: rendered.origin,
        image,
    })
}

pub(crate) fn rasterise_job(job: &RasterJob) -> Result<Rasterized, RenderError> {
    let fonts = crate::preview::markdown::svgfonts::fonts();
    if STUCK.load(Ordering::SeqCst) >= MAX_STUCK {
        return Err(RenderError::Failed {
            message: "too many drawings still rendering".into(),
            transient: true,
        });
    }
    let (tx, rx) = mpsc::channel();
    let state = Arc::new(AtomicU8::new(RUNNING));
    let (job_c, st) = (job.clone(), state.clone());
    let spawned = std::thread::Builder::new()
        .name("iron-sheets-excalidraw-resvg".into())
        .stack_size(STACK)
        .spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                rasterise_now(&job_c, fonts)
            }))
            .unwrap_or_else(|_| {
                Err(RenderError::Failed {
                    message: "Excalidraw renderer crashed".into(),
                    transient: false,
                })
            });
            let _ = tx.send(r);
            if st.swap(ENDED, Ordering::SeqCst) == TIMED_OUT {
                STUCK.fetch_sub(1, Ordering::SeqCst);
            }
        });
    if spawned.is_err() {
        return Err(RenderError::Failed {
            message: "could not start Excalidraw render thread".into(),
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
            Err(RenderError::Failed {
                message: "Excalidraw render timed out".into(),
                transient: false,
            })
        }
    }
}

type ZoomRx = Receiver<Result<Tiled<ColorImage>, RenderError>>;

#[derive(Default)]
struct Drawing {
    path: Option<PathBuf>,
    doc_version: u64,
    dark: bool,
    ppp: f32,
    generation: u64,
    natural_size: [f32; 2],
    origin: [f32; 2],
    base_tex: Option<TextureHandle>,
    rx: Option<Receiver<Result<Rasterized, RenderError>>>,
    empty: bool,
    error: Option<String>,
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
}

#[derive(Default)]
pub struct ExcalidrawPreview {
    drawings: PerTab<Drawing, PathBuf>,
    views: PerTab<DrawingView>,
}

impl ExcalidrawPreview {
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
    fn in_flight(&self) -> usize {
        usize::from(self.rx.as_ref().is_some_and(|r| r.is_empty()))
    }

    #[allow(clippy::too_many_arguments)]
    fn start_render_with_index(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        source: String,
        version: u64,
        dark: bool,
        ppp: f32,
        index: Arc<RwLock<Index>>,
    ) {
        self.path = Some(path.to_path_buf());
        self.doc_version = version;
        self.dark = dark;
        self.ppp = ppp;
        self.generation = GENERATION.fetch_add(1, Ordering::Relaxed) + 1;
        self.error = None;
        self.empty = false;
        crate::preview::markdown::svgfonts::warm_fonts();
        let (tx, rx) = unbounded();
        self.rx = Some(rx);
        let ctx_c = ctx.clone();
        let p_c = path.to_path_buf();
        let spawned = std::thread::Builder::new()
            .name("iron-sheets-excalidraw".into())
            .spawn(move || {
                let job = RasterJob {
                    path: p_c,
                    source: Some(source),
                    dark,
                    w_pts: 0.0,
                    ppp,
                    px_w: None,
                    index,
                };
                let res = rasterise_job(&job);
                let _ = tx.send(res);
                ctx_c.request_repaint();
            });
        if let Err(e) = spawned {
            self.rx = None;
            self.error = Some(fill(
                tr("Cannot start Excalidraw renderer: {error}"),
                &[("error", &e.to_string())],
            ));
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.rx else { return };
        match rx.try_recv() {
            Ok(Ok(r)) => {
                self.natural_size = [r.dims[0] as f32, r.dims[1] as f32];
                self.origin = r.origin;
                self.base_tex =
                    Some(ctx.load_texture("excalidraw_preview", r.image, TextureOptions::LINEAR));
                self.empty = false;
                self.error = None;
                self.rx = None;
            }
            Ok(Err(RenderError::Empty)) => {
                self.base_tex = None;
                self.empty = true;
                self.error = None;
                self.rx = None;
            }
            Ok(Err(RenderError::Failed { message, .. })) => {
                self.error = Some(message);
                self.rx = None;
            }
            Err(TryRecvError::Disconnected) => {
                self.error = Some(tr("Excalidraw rendering failed unexpectedly").into());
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
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    fill(
                        tr("Render error (showing previous): {error}"),
                        &[("error", &err.clone())],
                    ),
                );
                if ui.button(tr("Retry")).clicked() {
                    retry_clicked = true;
                }
                if ui.button(tr("View source")).clicked() {
                    cmds.push(Command::SetViewMode(ViewMode::Source));
                }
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
    let Some((version, last_edit)) = state.docs.get(path).map(|d| (d.version, d.last_edit)) else {
        return;
    };
    let dark = state.ui.theme.dark;
    let ppp = ui.ctx().pixels_per_point();
    let index = state.indexer.index();

    let restyle = d.path.as_deref() != Some(path) || d.dark != dark || (d.ppp - ppp).abs() > 0.01;
    if restyle || d.doc_version != version {
        let since = last_edit.elapsed();
        if restyle || since >= DEBOUNCE {
            d.start_render_with_index(
                ui.ctx(),
                path,
                source(state, path),
                version,
                dark,
                ppp,
                index.clone(),
            );
        } else {
            ui.ctx().request_repaint_after(DEBOUNCE - since);
        }
    }
    d.poll(ui.ctx());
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
    }
    v.poll(ui.ctx());

    let mut cmds: Vec<Command> = Vec::new();
    let size = Vec2::from(d.natural_size).max(Vec2::splat(1.0));
    #[cfg(feature = "typst")]
    let mut math = std::mem::take(&mut state.ui.to_math);
    let (fit_clicked, actual_clicked, zoom_step) = v.toolbar(ui, path, &mut cmds, &mut |ui| {
        #[cfg(feature = "typst")]
        crate::to_math::toolbar_button(ui, &mut math, path);
        #[cfg(not(feature = "typst"))]
        let _ = ui;
    });
    #[cfg(feature = "typst")]
    crate::to_math::mode_bar(ui, &ui.ctx().clone(), state, &mut math, path);
    ui.separator();
    let mut retry_clicked = d.error_banner(ui, &mut cmds);

    let area = ui.available_rect_before_wrap();
    if area.width() <= 0.0 || area.height() <= 0.0 {
        #[cfg(feature = "typst")]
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
        let fit_scale = (avail.x / size.x).min(avail.y / size.y).clamp(0.01, 1.0);
        v.view = View {
            zoom: (1.0 / fit_scale).clamp(0.1, 64.0),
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
            tr("Cannot show drawing: {error}"),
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
        let r = v.canvas(ui, state, path, tab_index, area, size, base, index, &|_p| {
            #[cfg(feature = "typst")]
            return crate::to_math::pans(&math, path);
            #[cfg(not(feature = "typst"))]
            true
        });
        #[cfg(feature = "typst")]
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
        #[cfg(not(feature = "typst"))]
        let _ = r;
    } else {
        let pulse = ui.style().animation_time > 0.0 && state.config.animations;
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
        d.start_render_with_index(ui.ctx(), path, source(state, path), version, dark, ppp, idx);
    }
    #[cfg(feature = "typst")]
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
                };
                let res = rasterise_job(&job).map(|r| tiles::split(r.image, side));
                let _ = tx.send(res);
                ctx_c.request_repaint();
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
        size: Vec2,
        base: &TextureHandle,
        index: Arc<RwLock<Index>>,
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
        let r = self.view.rect(area, size, 1.0);
        let need_px = (r.width() * ppp).ceil();
        if need_px > base.resolution()[0] as f32 * 1.15 {
            let bucket = tiles::zoom_bucket(need_px, size.into());
            let have_tex = self.zoom_tex.as_ref().is_some_and(|(b, _)| *b == bucket);
            let have_job = self.zoom_rx.as_ref().is_some_and(|(b, _)| *b == bucket);
            if !have_tex && !have_job {
                if self.pending_zoom.as_ref().is_none_or(|(b, _)| *b != bucket) {
                    self.pending_zoom = Some((bucket, Instant::now()));
                }
                if let Some((_, since)) = self.pending_zoom {
                    let el = since.elapsed();
                    if el >= ZOOM_DEBOUNCE {
                        self.pending_zoom = None;
                        self.start_zoom_render(
                            ui.ctx(),
                            path,
                            source(state, path),
                            state.ui.theme.dark,
                            ppp,
                            bucket,
                            index,
                        );
                    } else {
                        ui.ctx().request_repaint_after(ZOOM_DEBOUNCE - el);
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

fn source(state: &AppState, path: &Path) -> String {
    state
        .docs
        .get(path)
        .map(|d| d.text.clone())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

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
        };
        let out = rasterise_job(&job).unwrap_or_else(|_| panic!("expected valid raster"));
        assert!(out.dims[0] >= 100 && out.dims[1] >= 60);
        assert!(out.image.resolution()[0] >= 100);

        let empty_job = RasterJob {
            source: Some(r#"{"type":"excalidraw","elements":[]}"#.into()),
            ..job
        };
        assert!(matches!(rasterise_job(&empty_job), Err(RenderError::Empty)));
    }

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
}
