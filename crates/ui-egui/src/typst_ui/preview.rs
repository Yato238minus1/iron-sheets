use crate::scrollsync::ScrollMap;
use crate::scrollsync_egui::scroll_pane;
use crate::state::AppState;
use crate::tiles::{Tiled, grid};
use crossbeam_channel::{Receiver, Sender, unbounded};
use egui::{Color32, Rect, Sense, TextureHandle, TextureOptions, pos2, vec2};
use iron_sheets_app_core::i18n::{fill, tr, trn};
use iron_sheets_typst::{DocSnapshot, Engine, ExportFormat, PageState, PdfStandardChoice};
use rustc_hash::FxHashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MARGIN: f32 = 12.0;
const GAP: f32 = 10.0;
const DEBOUNCE: Duration = Duration::from_millis(60);
const ONE_HUNDRED: f32 = 96.0 / 72.0;
const MAX_UPLOADS_PER_FRAME: usize = 2;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Zoom {
    Fit,
    Scale(f32),
}

struct PageTex {
    tiles: Tiled<TextureHandle>,
    version: u64,
    ppp_bits: u32,
}

struct TabView {
    path: PathBuf,
    fed_version: Option<u64>,
    zoom: Zoom,
    last_scale: f32,
    tex: FxHashMap<u32, PageTex>,
    diag_open: bool,
    jump_waiting: Option<Instant>,
    map_key: Option<(u64, u32, u32)>,
    #[cfg(all(feature = "pdf", feature = "pdf-view"))]
    sync: Option<(u64, crate::pdf::SyncIo)>,
    md_lines: Option<Vec<u32>>,
    x: f32,
    force_x: Option<f32>,
}

impl TabView {
    fn to_src(&self, line: u32, column: u32) -> (u32, u32) {
        match &self.md_lines {
            Some(m) => (m.get(line as usize).or(m.last()).copied().unwrap_or(0), 0),
            None => (line, column),
        }
    }

    fn new(path: PathBuf) -> TabView {
        TabView {
            path,
            fed_version: None,
            zoom: Zoom::Fit,
            last_scale: ONE_HUNDRED,
            tex: FxHashMap::default(),
            diag_open: true,
            jump_waiting: None,
            map_key: None,
            #[cfg(all(feature = "pdf", feature = "pdf-view"))]
            sync: None,
            md_lines: None,
            x: 0.0,
            force_x: None,
        }
    }
}

type Picked = (u64, Option<PathBuf>, ExportFormat);

struct Export {
    tx: Sender<Picked>,
    rx: Receiver<Picked>,
    dialog_open: bool,
    waiting: Vec<(u64, PathBuf, ExportFormat)>,
    sent: Vec<u64>,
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
            .map_err(|_| tr("Pages: a number or a range like 2-5").to_string())?;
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
                    if let Some(l) = state.docs.prefetch.take(path) {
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
                if e.shown != Some(v) {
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

fn root_for(workspace: &iron_sheets_core::workspace::Workspace, path: &Path) -> Option<PathBuf> {
    workspace
        .root_of(path)
        .and_then(|i| workspace.roots.get(i).cloned())
        .or_else(|| path.parent().map(Path::to_path_buf))
}

pub struct MdSource<'a> {
    pub index: &'a iron_sheets_core::index::Index,
    pub math: iron_sheets_core::config::MathSyntax,
}

fn feed(
    engine: &Engine,
    view: &mut TabView,
    tab_id: u64,
    doc: &crate::docs::Doc,
    root: Option<PathBuf>,
    md: Option<MdSource<'_>>,
) {
    let text = match md {
        Some(md) => {
            let (source, lines) = markdown_source(&doc.text, &doc.path, root.as_deref(), &md);
            view.md_lines = Some(lines);
            source
        }
        None => {
            view.md_lines = None;
            doc.text.clone()
        }
    };
    engine.set_document(tab_id, Some(doc.path.clone()), root, text, doc.version);
    view.fed_version = Some(doc.version);
}

pub fn markdown_source(
    text: &str,
    path: &Path,
    root: Option<&Path>,
    md: &MdSource<'_>,
) -> (String, Vec<u32>) {
    use iron_sheets_core::config::MathSyntax;
    let dir = path.parent().unwrap_or(Path::new(""));
    let resolve = |target: &str| -> Option<String> {
        let found = md
            .index
            .resolve(target, Some(path))
            .and_then(|id| md.index.get(id))
            .map(|m| m.path.clone())
            .or_else(|| md.index.resolve_file(target, Some(path)))
            .or_else(|| Some(dir.join(target)).filter(|p| p.is_file()))?;
        let rel = std::path::absolute(&found).ok()?;
        let rel = rel.strip_prefix(root?).ok()?;
        let mut out = String::new();
        for c in rel.components() {
            let std::path::Component::Normal(c) = c else {
                return None;
            };
            out.push('/');
            out.push_str(&c.to_string_lossy());
        }
        Some(out)
    };
    let auto = md.math == MathSyntax::Auto;
    let latex = |src: &str| -> Result<String, String> {
        if auto && !iron_sheets_md::looks_like_latex(src) {
            Ok(src.to_string())
        } else {
            iron_sheets_typst::latex_to_typst(src)
        }
    };
    let out = iron_sheets_md::typst_out::to_typst(
        text,
        &iron_sheets_md::typst_out::Hooks {
            resolve: &resolve,
            latex_math: md.math != MathSyntax::Typst,
            latex: &latex,
        },
    );
    let mut lines = Vec::new();
    let mut k = 0usize;
    let mut at = 0usize;
    for line in out.source.split_inclusive('\n') {
        while k + 1 < out.lines.len() && out.lines[k + 1].1 <= at {
            k += 1;
        }
        lines.push(out.lines.get(k).filter(|e| e.1 <= at).map_or(0, |e| e.0));
        at += line.len();
    }
    lines.push(lines.last().copied().unwrap_or(0));
    (out.source, lines)
}

impl TypstPreview {
    pub fn texture_count(&self) -> usize {
        self.views
            .values()
            .flat_map(|v| v.tex.values())
            .map(|t| t.tiles.parts.len())
            .sum()
    }

    pub fn show(&mut self, ui: &mut egui::Ui, state: &mut AppState, tab_index: usize) {
        let ctx = ui.ctx().clone();
        let state_animations = state.config.animations;
        let AppState {
            tabs,
            docs,
            typst,
            workspace,
            status,
            indexer,
            config,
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
        if self.views.get(&tab_id).is_some_and(|v| v.path != tab.path) {
            self.views.remove(&tab_id);
            engine.close_document(tab_id);
        }
        let view = self
            .views
            .entry(tab_id)
            .or_insert_with(|| TabView::new(tab.path.clone()));

        if view.fed_version != Some(doc.version) {
            let since = doc.last_edit.elapsed();
            if view.fed_version.is_none() || since >= DEBOUNCE {
                let index = indexer.index();
                let guard = (doc.kind == iron_sheets_core::FileKind::Markdown)
                    .then(|| index.try_read())
                    .flatten();
                let md = guard.as_deref().map(|index| MdSource {
                    index,
                    math: config.math_syntax,
                });
                if doc.kind != iron_sheets_core::FileKind::Markdown || md.is_some() {
                    feed(
                        engine,
                        view,
                        tab_id,
                        doc,
                        root_for(workspace, &tab.path),
                        md,
                    );
                } else {
                    ctx.request_repaint_after(DEBOUNCE);
                }
            } else {
                ctx.request_repaint_after(DEBOUNCE - since);
            }
        }
        let fed = view.fed_version;

        let mut new_cursor = take_jump(&ctx, engine, view, tab_id, &doc.text, status);

        let snap = engine.document(tab_id);
        #[cfg(all(feature = "pdf", feature = "pdf-view"))]
        let (pdf, own_pages) = match engine.pdf(tab_id).filter(|_| snap.is_some()) {
            Some((v, Ok(bytes))) => (Some((v, bytes)), false),
            Some((_, Err(_))) => (None, true),
            None => (None, false),
        };
        #[cfg(not(all(feature = "pdf", feature = "pdf-view")))]
        let own_pages = true;
        toolbar(ui, view, snap.as_deref(), fed, own_pages);

        let frame = ui.ctx().cumulative_frame_nr();
        let rect = ui.max_rect();
        ui.ctx()
            .data_mut(|d| d.insert_temp(crate::app::wheel_owner_id(), (rect, frame)));
        if ui.rect_contains_pointer(ui.max_rect()) {
            let z = ui.input(|i| i.zoom_delta());
            if (z - 1.0).abs() > 1e-3 {
                view.zoom = Zoom::Scale((view.last_scale * z).clamp(0.1, 8.0));
            }
        }

        if let Some(s) = &snap {
            if !s.diagnostics.is_empty() {
                diagnostics_strip(ui, view, s, tab_id, &doc.text, &mut new_cursor);
            }
        }

        let Some(snap) = snap else {
            page_skeleton(ui, state_animations);
            if let Some(c) = new_cursor {
                tab.pending_cursor = Some(c);
            }
            return;
        };
        #[cfg(all(feature = "pdf", feature = "pdf-view"))]
        if let Some(pdf) = pdf {
            let mut io = match view.sync.take() {
                Some((v, io)) if v == snap.version => io,
                _ => {
                    let anchors = snap
                        .anchors
                        .iter()
                        .map(|a| (view.to_src(a.line, 0).0 as f32, a.page as usize, a.y_pt))
                        .collect();
                    let lines = doc.text.bytes().filter(|&b| b == b'\n').count() as f32 + 1.0;
                    crate::pdf::SyncIo::new(Default::default(), anchors, lines)
                }
            };
            std::mem::swap(&mut io.scroll, &mut tab.preview_scroll);
            if let Some(c) = new_cursor {
                tab.pending_cursor = Some(c);
            }
            let mut viewer = std::mem::take(&mut state.ui.pdf_preview);
            viewer.show_memory(ui, state, tab_index, pdf, &mut io);
            state.ui.pdf_preview = viewer;
            if let Some(tab) = state.tabs.tabs.get_mut(tab_index) {
                std::mem::swap(&mut io.scroll, &mut tab.preview_scroll);
            }
            if let Some((page, [x, y])) = io.click.take() {
                state.typst.jump_from_click(tab_id, page as u32, x, y);
                if let Some(v) = self.views.get_mut(&tab_id) {
                    v.jump_waiting = Some(Instant::now());
                }
                ctx.request_repaint_after(Duration::from_millis(50));
            }
            if let Some(v) = self.views.get_mut(&tab_id) {
                v.sync = Some((snap.version, io));
            }
            return;
        }
        if !own_pages {
            page_skeleton(ui, state_animations);
            if let Some(c) = new_cursor {
                tab.pending_cursor = Some(c);
            }
            return;
        }
        let mut click: Option<(u32, f32, f32)> = None;
        let mut map: Option<ScrollMap> = None;
        if let Some(x) = tab.preview_scroll.force_x.take() {
            view.force_x = Some(x);
        }
        scroll_pane(ui, (tab_id, "typ_preview"), &mut tab.preview_scroll, |ui| {
            map = draw_pages(ui, &ctx, engine, view, &snap, tab_id, &doc.text, &mut click);
        });
        tab.preview_scroll.x = view.x;
        if let Some(m) = map {
            tab.preview_scroll.map = m;
        }
        if let Some((page, x, y)) = click {
            engine.jump_from_click(tab_id, page, x, y);
            view.jump_waiting = Some(Instant::now());
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        if let Some(c) = new_cursor {
            tab.pending_cursor = Some(c);
        }
    }
}

fn page_skeleton(ui: &mut egui::Ui, animations: bool) {
    let pulse = ui.style().animation_time > 0.0 && animations;
    let fill = crate::skeleton::fill(ui, pulse);
    let area = ui.available_rect_before_wrap();
    crate::skeleton::page(ui, area, MARGIN, fill);
}

fn take_jump(
    ctx: &egui::Context,
    engine: &Engine,
    view: &mut TabView,
    tab_id: u64,
    text: &str,
    status: &mut crate::state::Status,
) -> Option<Range<usize>> {
    let t0 = view.jump_waiting?;
    if let Some((line, col)) = engine.take_jump(tab_id) {
        let (line, col) = view.to_src(line, col);
        let off = line_col_to_byte(text, line, col);
        view.jump_waiting = None;
        return Some(off..off);
    }
    if t0.elapsed() > Duration::from_secs(3) {
        view.jump_waiting = None;
        status.info(tr("No source location at that position"));
    } else {
        ctx.request_repaint_after(Duration::from_millis(50));
    }
    None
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
            ui.weak(trn("{n} page", "{n} pages", s.pages.len()));
            if !s.ok {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    trn(
                        "compile failed: {n} error",
                        "compile failed: {n} errors",
                        errors,
                    ),
                );
            } else {
                ui.weak(format!("{:.0} ms", s.compile_ms));
            }
        }
        if fed.is_some_and(|f| snap.is_none_or(|s| s.version != f)) {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak(tr("compiling..."));
            });
        }
    });
}

fn diagnostics_strip(
    ui: &mut egui::Ui,
    view: &mut TabView,
    s: &DocSnapshot,
    tab_id: u64,
    text: &str,
    new_cursor: &mut Option<Range<usize>>,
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
                            let place = match &d.file {
                                None => {
                                    let (l, c) = view.to_src(d.line, d.column);
                                    format!("{}:{}", l + 1, c + 1)
                                }
                                Some(f) => format!(
                                    "{}:{}:{}",
                                    f.file_name()
                                        .map(|n| n.to_string_lossy().into_owned())
                                        .unwrap_or_default(),
                                    d.line + 1,
                                    d.column + 1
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
                            if resp.clicked() && d.file.is_none() {
                                let (line, col) = view.to_src(d.line, d.column);
                                let off = line_col_to_byte(text, line, col);
                                *new_cursor = Some(off..off);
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
fn draw_pages(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    engine: &Arc<Engine>,
    view: &mut TabView,
    snap: &DocSnapshot,
    tab_id: u64,
    text: &str,
    click: &mut Option<(u32, f32, f32)>,
) -> Option<ScrollMap> {
    let avail_w = ui.available_width();
    let max_w = snap.pages.iter().map(|p| p[0]).fold(1.0f32, f32::max);
    let max_h = snap.pages.iter().map(|p| p[1]).fold(1.0f32, f32::max);
    let scale = match view.zoom {
        Zoom::Fit => ((avail_w - 2.0 * MARGIN) / max_w).clamp(0.05, 8.0),
        Zoom::Scale(s) => s,
    };
    view.last_scale = scale;
    let mut tops = Vec::with_capacity(snap.pages.len());
    let mut y = MARGIN;
    for p in &snap.pages {
        tops.push(y);
        y += p[1] * scale + GAP;
    }
    let total_h = (y - GAP + MARGIN).max(MARGIN * 2.0);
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

    let geo = PageGeo {
        tops: &tops,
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

    let key = (snap.version, scale.to_bits(), total_h.to_bits());
    if view.map_key == Some(key) {
        return None;
    }
    view.map_key = Some(key);
    Some(page_map(snap, &tops, scale, total_h, text))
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
            let cur = view.tex.get(&p).map(|t| (t.version, t.ppp_bits));
            let new = (img.version, img.pixels_per_pt.to_bits());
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
                            version: img.version,
                            ppp_bits: img.pixels_per_pt.to_bits(),
                        },
                    );
                } else {
                    pending = true;
                }
            }
            if snap.ok && img.version < snap.version {
                pending = true;
            }
        }
        PageState::Pending => pending = true,
    }
    pending
}

fn page_map(snap: &DocSnapshot, tops: &[f32], scale: f32, total_h: f32, text: &str) -> ScrollMap {
    let n_lines = text.bytes().filter(|&b| b == b'\n').count() + 1;
    let mut pts: Vec<(f32, f32)> = Vec::with_capacity(snap.anchors.len() + 2);
    for a in &snap.anchors {
        let Some(top) = tops.get(a.page as usize) else {
            continue;
        };
        if pts.last().is_some_and(|l| l.0 >= a.line as f32) {
            continue;
        }
        pts.push((a.line as f32, top + a.y_pt * scale));
    }
    if pts.first().is_none_or(|p| p.0 > 0.0) {
        pts.insert(0, (0.0, 0.0));
    }
    let last_line = pts.last().map_or(0.0, |p| p.0);
    pts.push((((n_lines as f32).max(last_line + 1.0)), total_h));
    ScrollMap::from_points(pts)
}

pub fn poll(state: &mut AppState, ctx: &egui::Context) {
    let mut me = std::mem::take(&mut state.ui.typst_preview);
    let engine = state.typst.clone();
    me.views.retain(|id, v| {
        let keep = state
            .tabs
            .tabs
            .iter()
            .any(|t| t.id == *id && t.path == v.path);
        if !keep {
            engine.close_document(*id);
        }
        keep
    });
    while let Ok((id, path, format)) = me.export.rx.try_recv() {
        me.export.dialog_open = false;
        if let Some(p) = path {
            me.export.waiting.push((id, p, format));
        }
    }
    let mut waiting = std::mem::take(&mut me.export.waiting);
    waiting.retain(|(id, path, format)| {
        let fed = me.views.get(id).and_then(|v| v.fed_version);
        let (Some(fed), true) = (fed, state.tabs.tabs.iter().any(|t| t.id == *id)) else {
            state
                .status
                .error(tr("Export cancelled: the note was closed"));
            return false;
        };
        match engine.document(*id) {
            Some(snap) if snap.version >= fed && snap.ok => {
                engine.export(*id, path.clone(), format.clone());
                me.export.sent.push(*id);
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
    let mut sent = std::mem::take(&mut me.export.sent);
    sent.retain(|id| match engine.take_export_result(*id) {
        Some(Ok(p)) => {
            state.status.info(fill(
                tr("Exported: {path}"),
                &[("path", &p.display().to_string())],
            ));
            false
        }
        Some(Err(e)) => {
            state
                .status
                .error(fill(tr("Export failed: {error}"), &[("error", &e)]));
            false
        }
        None => true,
    });
    me.export.sent = sent;
    if !me.export.waiting.is_empty() || !me.export.sent.is_empty() {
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
                    ui.label(tr("Standard"));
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
                        });
                    ui.end_row();
                }
                if f.fmt == Fmt::Png {
                    ui.label(tr("Resolution (ppi)"));
                    ui.add(
                        egui::DragValue::new(&mut f.ppi)
                            .range(18.0..=1200.0)
                            .speed(4.0),
                    );
                    ui.end_row();
                }
                if f.fmt == Fmt::Svg {
                    ui.label(tr("Pages"));
                    ui.checkbox(&mut f.merged, tr("One file with all pages"));
                    ui.end_row();
                }
                if matches!(f.fmt, Fmt::Pdf | Fmt::Png | Fmt::Svg) {
                    ui.label(tr("Page range"));
                    ui.add(
                        egui::TextEdit::singleline(&mut f.pages)
                            .hint_text(tr("all, or e.g. 2-5"))
                            .desired_width(120.0),
                    );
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
    let busy = me.export.sent.contains(&tab_id) || me.export.waiting.iter().any(|w| w.0 == tab_id);
    if me.export.dialog_open || busy {
        if busy {
            state
                .status
                .info(tr("An export of this note is still running"));
        }
        state.ui.typst_preview = me;
        return;
    }
    let view = me
        .views
        .entry(tab_id)
        .or_insert_with(|| TabView::new(path.clone()));
    if view.fed_version != Some(doc.version)
        || view.md_lines.is_some() != (doc.kind == iron_sheets_core::FileKind::Markdown)
    {
        let index = state.indexer.index();
        let is_md = doc.kind == iron_sheets_core::FileKind::Markdown;
        let guard = is_md.then(|| index.try_read()).flatten();
        if is_md && guard.is_none() {
            state
                .status
                .error(tr("The index is busy: export again in a moment"));
            state.ui.typst_preview = me;
            return;
        }
        let md = guard.as_deref().map(|index| MdSource {
            index,
            math: state.config.math_syntax,
        });
        feed(
            &state.typst,
            view,
            tab_id,
            doc,
            root_for(&state.workspace, &path),
            md,
        );
    }
    me.export.dialog_open = true;
    let (tx, ctx2) = (me.export.tx.clone(), waker.clone());
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document".into());
    let dir = path.parent().map(Path::to_path_buf);
    let ext = format.extension();
    let fallback = free_path(&path, ext);
    let name = fallback.as_deref().and_then(Path::file_name).map_or_else(
        || format!("{stem}.{ext}"),
        |n| n.to_string_lossy().into_owned(),
    );
    let spawned = std::thread::Builder::new()
        .name("iron-sheets-pdf-pick".into())
        .spawn(move || {
            let started = Instant::now();
            let mut d = rfd::FileDialog::new()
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
    use super::{free_path, line_col_to_byte, parse_pages};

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
