use super::live;
use super::view::{self, Nested};
use crate::command::Command;
#[cfg(feature = "pdf-view")]
use crate::preview::markdown::layout::wiki_size;
use crate::preview::markdown::{d2_file, mermaid};
use crate::state::AppState;
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_app_core::tabs::Tab;
use iron_sheets_core::FileKind;
use iron_sheets_core::config::{EmbedMode, MermaidRender, ViewMode};
#[cfg(feature = "pdf-view")]
use iron_sheets_core::links::parse_pdf_fragment;
use std::ops::Range;
use std::path::{Path, PathBuf};

pub const MAX_DEPTH: u32 = 4;
pub const MAX_EDIT_BYTES: usize = 300 * 1024;
const PAD: f32 = 6.0;
const DEFAULT_ROWS: f32 = 4.0;
const SLOT_BIT: u64 = 1 << 63;
const KEEP_FRAMES: u64 = 600;

#[derive(Clone, Debug)]
pub struct EmbedBox {
    pub rect: egui::Rect,
    pub block: Range<usize>,
    pub name: Range<usize>,
    pub heading: Option<Range<usize>>,
    pub wiki: bool,
    pub key: u64,
    pub nth: usize,
}

pub(super) fn default_height(row_h: f32) -> f32 {
    2.0 * PAD + (1.0 + DEFAULT_ROWS) * row_h
}

pub(super) struct Slot {
    pub(super) tab: Tab,
    caret: crate::caret::Caret,
    used: u64,
    section: Option<(u64, Range<usize>)>,
    error: Option<String>,
}

impl Slot {
    fn new(id: u64, path: PathBuf) -> Slot {
        Slot {
            tab: Tab::new(id, path),
            caret: Default::default(),
            used: 0,
            section: None,
            error: None,
        }
    }
}

pub(super) fn frame_nr(ctx: &egui::Context) -> u64 {
    ctx.cumulative_frame_nr_for(egui::ViewportId::ROOT)
}

pub(super) fn is_slot(id: u64) -> bool {
    id & SLOT_BIT != 0
}

pub(super) fn prune(state: &mut AppState, frame: u64) {
    let editor = &mut state.ui.editor;
    #[cfg(feature = "pdf-view")]
    editor
        .pdf_embeds
        .retain(|_, (_, used)| *used + KEEP_FRAMES >= frame);
    let mut gone = Vec::new();
    editor.embeds.retain(|_, s| {
        let keep = s.used + KEEP_FRAMES >= frame;
        if !keep {
            gone.push(s.tab.path.clone());
        }
        keep
    });
    if gone.is_empty() {
        return;
    }
    let embeds = &editor.embeds;
    editor
        .cache
        .retain(|id, _| !is_slot(*id) || embeds.contains_key(id));
    let tabs = &state.tabs;
    for p in gone {
        state.docs.close_if_unused(&p, |p| {
            tabs.is_open(p) || embeds.values().any(|s| s.tab.path == p)
        });
    }
}

impl super::EditorState {
    pub fn embed_changed(&mut self, path: Option<&Path>) {
        for s in self.embeds.values_mut() {
            if path.is_none_or(|p| s.tab.path == p) {
                s.error = None;
            }
        }
    }
}

pub(super) struct Parent<'a> {
    pub id: u64,
    pub chain: &'a [PathBuf],
    pub mode: ViewMode,
}

enum Act {
    Do(Command),
    Retry,
}

enum Shown {
    Line(String, bool, Option<(&'static str, Act)>),
    Loading,
    #[cfg(feature = "pdf-view")]
    Pdf(PathBuf),
    Diagram(PathBuf),
    View(PathBuf, Nested),
}

pub(super) fn show(
    ui: &mut egui::Ui,
    state: &mut AppState,
    parent: &Parent<'_>,
    f: &mut view::Frame,
) -> Option<Range<usize>> {
    let boxes = std::mem::take(&mut f.embeds);
    let mut back = None;
    let mut entered = false;
    let depth = parent.chain.len() as u32;
    let row_h = state.ui.theme.editor.line_height;
    let frame = frame_nr(ui.ctx());
    let host = parent.chain.last()?;
    let len = state.docs.get(host).map_or(0, |d| d.text.len());
    for b in boxes {
        let Some((name, heading)) = state.docs.get(host).and_then(|d| {
            Some((
                d.text.get(b.name.clone())?.to_string(),
                b.heading
                    .as_ref()
                    .map(|h| d.text.get(h.clone()).map(str::to_string))
                    .unwrap_or_default(),
            ))
        }) else {
            continue;
        };
        let (target, heading) = match b.wiki {
            true => (name, heading),
            false => (
                iron_sheets_md::embed::note_path(&name).unwrap_or(name),
                heading.map(|h| iron_sheets_md::embed::percent_decode(&h)),
            ),
        };
        let name = iron_sheets_md::embed::shown(&target).to_string();
        let id = slot_id(parent.id, b.key, b.nth);
        let shown = what_shows(
            ui.ctx(),
            state,
            id,
            frame,
            host,
            parent.chain,
            depth,
            &target,
            heading.as_deref(),
        );
        #[cfg(feature = "pdf-view")]
        let label = if let Shown::Pdf(path) = &shown {
            let page = crate::pdf::page_label(
                parse_pdf_fragment(heading.as_deref().unwrap_or(""))
                    .page
                    .unwrap_or(1),
                state.ui.pdf_preview.embed_page_count(path),
            );
            format!("\u{BB} {name} \u{203A} {page}")
        } else {
            match &heading {
                Some(h) => format!("\u{BB} {name} \u{203A} {h}"),
                None => format!("\u{BB} {name}"),
            }
        };
        #[cfg(not(feature = "pdf-view"))]
        let label = match &heading {
            Some(h) => format!("\u{BB} {name} \u{203A} {h}"),
            None => format!("\u{BB} {name}"),
        };
        let visuals = ui.visuals().clone();
        let painter = ui.painter_at(f.viewport);
        painter.rect(
            b.rect,
            4.0,
            visuals.faint_bg_color,
            visuals.widgets.noninteractive.bg_stroke,
            egui::StrokeKind::Inside,
        );
        let file = match &shown {
            Shown::View(p, _) | Shown::Diagram(p) => p.file_name(),
            #[cfg(feature = "pdf-view")]
            Shown::Pdf(p) => p.file_name(),
            _ => None,
        }
        .map_or_else(|| name.clone(), |f| f.to_string_lossy().into_owned());
        let open = fold(ui, &painter, &state.config, id, b.rect, row_h, &file);
        let title = egui::Rect::from_min_size(
            b.rect.min + egui::vec2(PAD + row_h, PAD),
            egui::vec2(b.rect.width() - 2.0 * PAD - row_h, row_h),
        );
        let font = state.ui.theme.editor.font_id.clone();
        let link = ui
            .interact(
                title,
                egui::Id::NULL.with(("embed_title", id)),
                egui::Sense::click(),
            )
            .on_hover_text(tr("Click: edit the embed line; Ctrl+click: open the note"));
        if link.clicked() {
            if ui.input(|i| i.modifiers.command) {
                state.commands.push(Command::OpenLink {
                    note: target.clone(),
                    heading: heading.clone(),
                    from: Some(host.clone()),
                    new_tab: true,
                });
            } else {
                back = Some(b.block.start..b.block.start);
            }
        }
        let suffix = match &shown {
            Shown::View(_, n) if n.read_only => "  (read-only)",
            Shown::Loading => "  (loading)",
            _ => "",
        };
        painter.text(
            title.left_center(),
            egui::Align2::LEFT_CENTER,
            format!("{label}{suffix}"),
            font.clone(),
            visuals.weak_text_color(),
        );
        let pane = egui::Rect::from_min_max(
            egui::pos2(b.rect.left() + PAD, title.bottom()),
            egui::pos2(b.rect.right() - PAD, b.rect.bottom() - PAD),
        );
        let enter = f
            .enter
            .as_ref()
            .filter(|e| e.0 == b.block.start)
            .map(|e| e.1);
        let h = match shown {
            _ if !open => 2.0 * PAD + row_h,
            Shown::Line(text, error, button) => {
                let color = if error {
                    visuals.error_fg_color
                } else {
                    visuals.weak_text_color()
                };
                let line = egui::Rect::from_min_size(pane.min, egui::vec2(pane.width(), row_h));
                let g = painter.layout_no_wrap(text, font, color);
                let w = g.size().x;
                painter.galley(
                    line.left_center() - egui::vec2(0.0, g.size().y / 2.0),
                    g,
                    color,
                );
                if let Some((label, cmd)) = button {
                    let r = egui::Rect::from_min_size(
                        line.min + egui::vec2(w + 12.0, 0.0),
                        egui::vec2(70.0, row_h),
                    );
                    if ui.put(r, egui::Button::new(label).small()).clicked() {
                        match cmd {
                            Act::Do(c) => state.commands.push(c),
                            Act::Retry => drop(state.ui.editor.embeds.remove(&id)),
                        }
                    }
                }
                2.0 * PAD + 2.0 * row_h
            }
            Shown::Loading => {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
                b.rect.height()
            }
            #[cfg(feature = "pdf-view")]
            Shown::Pdf(path) => {
                let mut frag = parse_pdf_fragment(heading.as_deref().unwrap_or(""));
                let sized = state
                    .docs
                    .get(host)
                    .and_then(|d| d.text.get(b.block.clone()))
                    .and_then(|t| t.split_once('|'))
                    .and_then(|(_, a)| wiki_size(a.trim_end().trim_end_matches(']')))
                    .is_some();
                if state.config.page_embed_height > 0 && !sized {
                    frag.height = frag.height.or(Some(state.config.page_embed_height as f32));
                }
                let page_1based = frag.page.unwrap_or(1);
                let invert = state.ui.pdf_preview.embed_invert(&path);
                let page_w =
                    pane.width() * state.config.page_embed_width.clamp(10, 100) as f32 / 100.0;
                let status = state.ui.pdf_preview.request_embed(
                    id,
                    &path,
                    page_1based,
                    frag.height,
                    page_w.max(48.0),
                    invert,
                    ui.ctx(),
                );
                match status {
                    crate::pdf::PdfEmbedStatus::Loading => {
                        let egui::Vec2 { x: pw, y: ph } =
                            crate::pdf::placeholder_size(frag.height, page_w.max(48.0));
                        let ph_rect = egui::Rect::from_min_size(pane.min, egui::vec2(pw, ph));
                        let fill_c = crate::skeleton::fill(ui, false);
                        painter.rect_filled(ph_rect, 2.0, visuals.faint_bg_color);
                        crate::skeleton::text_rows(
                            ui,
                            ph_rect.intersect(f.viewport),
                            ph_rect.left() + pw * 0.1,
                            pw * 0.8,
                            14.0,
                            fill_c,
                        );
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_millis(50));
                        2.0 * PAD + row_h + ph
                    }
                    crate::pdf::PdfEmbedStatus::Encrypted => {
                        let line =
                            egui::Rect::from_min_size(pane.min, egui::vec2(pane.width(), row_h));
                        let g = painter.layout_no_wrap(
                            tr("Encrypted PDF").into(),
                            font,
                            visuals.error_fg_color,
                        );
                        let w = g.size().x;
                        painter.galley(
                            line.left_center() - egui::vec2(0.0, g.size().y / 2.0),
                            g,
                            visuals.error_fg_color,
                        );
                        let r = egui::Rect::from_min_size(
                            line.min + egui::vec2(w + 12.0, 0.0),
                            egui::vec2(140.0, row_h),
                        );
                        if ui
                            .put(r, egui::Button::new(tr("Open externally")).small())
                            .clicked()
                        {
                            state.commands.push(Command::OpenExternal(path));
                        }
                        2.0 * PAD + 2.0 * row_h
                    }
                    crate::pdf::PdfEmbedStatus::Failed(msg) => {
                        let line =
                            egui::Rect::from_min_size(pane.min, egui::vec2(pane.width(), row_h));
                        let txt = fill(tr("Cannot open PDF: {error}"), &[("error", &msg)]);
                        let g = painter.layout_no_wrap(txt, font, visuals.error_fg_color);
                        let w = g.size().x;
                        painter.galley(
                            line.left_center() - egui::vec2(0.0, g.size().y / 2.0),
                            g,
                            visuals.error_fg_color,
                        );
                        let r = egui::Rect::from_min_size(
                            line.min + egui::vec2(w + 12.0, 0.0),
                            egui::vec2(70.0, row_h),
                        );
                        if ui.put(r, egui::Button::new(tr("Retry")).small()).clicked() {
                            state.ui.pdf_preview.invalidate(&path);
                        }
                        2.0 * PAD + 2.0 * row_h
                    }
                    crate::pdf::PdfEmbedStatus::Ready {
                        page_idx,
                        size,
                        invert,
                        texture,
                        ..
                    } => {
                        let img_rect = egui::Rect::from_min_size(pane.min, size);
                        let paper_bg = if invert {
                            egui::Color32::from_rgb(20, 20, 20)
                        } else {
                            egui::Color32::WHITE
                        };
                        painter.rect_filled(img_rect, 2.0, paper_bg);
                        if let Some(tex) = texture {
                            painter.image(
                                tex.id(),
                                img_rect,
                                egui::Rect::from_min_max(
                                    egui::pos2(0.0, 0.0),
                                    egui::pos2(1.0, 1.0),
                                ),
                                egui::Color32::WHITE,
                            );
                            state.ui.editor.live_painted += 1;
                        } else {
                            let fill_c = crate::skeleton::fill(ui, false);
                            crate::skeleton::text_rows(
                                ui,
                                img_rect.intersect(f.viewport),
                                img_rect.left() + size.x * 0.1,
                                size.x * 0.8,
                                14.0,
                                fill_c,
                            );
                            ui.ctx()
                                .request_repaint_after(std::time::Duration::from_millis(50));
                        }
                        painter.rect_stroke(
                            img_rect,
                            2.0,
                            visuals.widgets.noninteractive.bg_stroke,
                            egui::StrokeKind::Outside,
                        );
                        let mut child = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(img_rect)
                                .id_salt(("pdf_embed", id)),
                        );
                        child.set_clip_rect(pane.intersect(f.viewport));
                        let resp = child
                            .interact(
                                img_rect,
                                egui::Id::NULL.with(("pdf_embed_click", id)),
                                egui::Sense::click(),
                            )
                            .on_hover_text(tr("Ctrl+click to open"));
                        if let Some(new_tab) = crate::preview::markdown::ctrl_open(ui, &resp) {
                            state.commands.push(Command::OpenPdf {
                                path,
                                page: Some(page_idx + 1),
                                selection: frag.selection,
                                new_tab,
                            });
                        } else if resp.clicked() {
                            back = Some(b.block.start..b.block.start);
                        }
                        2.0 * PAD + row_h + size.y
                    }
                }
            }
            Shown::Diagram(path) => {
                let editor = &mut state.ui.editor;
                let slot = editor.embeds.remove(&id).filter(|s| s.tab.path == path);
                let mut slot = slot.unwrap_or_else(|| Slot::new(id, path.clone()));
                slot.used = frame;
                editor.embeds.insert(id, slot);
                2.0 * PAD + row_h + diagram(ui, &painter, state, id, &path, pane)
            }
            Shown::View(path, nested) => {
                let mut slot = state
                    .ui
                    .editor
                    .embeds
                    .remove(&id)
                    .filter(|s| s.tab.path == path)
                    .unwrap_or_else(|| Slot::new(id, path.clone()));
                slot.used = frame;
                slot.tab.view = parent.mode;
                let r = nested
                    .range
                    .clone()
                    .unwrap_or(0..state.docs.get(&path).map_or(0, |d| d.text.len()));
                if let Some(at_end) = enter {
                    let at = if at_end { r.end } else { r.start };
                    slot.tab.pending_cursor = Some(at..at);
                    entered = true;
                }
                let focus = view::focus_id(slot.tab.id, slot.tab.nav_gen);
                let has_focus = ui.memory(|m| m.has_focus(focus));
                if has_focus
                    && slot.tab.sel.ranges().len() == 1
                    && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
                {
                    back = Some(b.block.start..b.block.start);
                }
                if has_focus {
                    state.ui.editor.focused_embed = Some(path.clone());
                }
                let mut child =
                    ui.new_child(egui::UiBuilder::new().max_rect(pane).id_salt(("embed", id)));
                child.set_clip_rect(pane.intersect(f.viewport));
                std::mem::swap(&mut state.ui.editor.caret, &mut slot.caret);
                let painted = state.ui.editor.live_painted;
                let nf = view::show_tab(&mut child, state, &mut slot.tab, false, Some(&nested));
                state.ui.editor.live_painted = painted;
                std::mem::swap(&mut state.ui.editor.caret, &mut slot.caret);
                let mut span = row_h;
                if let Some(mut nf) = nf {
                    span = nf.span.max(row_h);
                    let chain: Vec<PathBuf> = parent.chain.iter().cloned().chain([path]).collect();
                    if let Some(r) = show(
                        &mut child,
                        state,
                        &Parent {
                            id,
                            chain: &chain,
                            mode: parent.mode,
                        },
                        &mut nf,
                    ) {
                        slot.tab.pending_cursor = Some(r);
                    }
                    if let Some(down) = nf.leave {
                        let at = if down {
                            (b.block.end + 1).min(len)
                        } else {
                            b.block.start.saturating_sub(1)
                        };
                        if down
                            && b.block.end >= len
                            && state
                                .docs
                                .get(host)
                                .is_some_and(|d| !d.read_only && !d.text.ends_with('\n'))
                        {
                            state.commands.push(view::append_line(host, len));
                        }
                        back = Some(at..at);
                    }
                }
                state.ui.editor.embeds.insert(id, slot);
                2.0 * PAD + row_h + span.min(state.config.embed_max_rows.max(1) as f32 * row_h)
            }
        };
        if state
            .ui
            .editor
            .cache
            .get_mut(&parent.id)
            .and_then(|e| e.live.as_mut())
            .is_some_and(|l| l.set_embed_height(b.key, b.nth, h, open))
        {
            ui.ctx().request_repaint();
        }
    }
    match f.enter.take() {
        Some((_, _, sel)) if !entered => Some(sel.head..sel.head),
        _ => back,
    }
}

fn diagram(
    ui: &egui::Ui,
    painter: &egui::Painter,
    state: &mut AppState,
    id: u64,
    path: &Path,
    pane: egui::Rect,
) -> f32 {
    let Some(doc) = state.docs.get(path) else {
        return 0.0;
    };
    let style = &state.ui.theme.editor;
    let v = ui.visuals();
    let said = |text: &str, color| {
        let g = painter.layout(text.into(), style.font_id.clone(), color, pane.width());
        let h = g.size().y;
        painter.galley(pane.min, g, color);
        h
    };
    if let Some(why) = d2_file::undrawn(&doc.text) {
        return said(why, v.weak_text_color());
    }
    let hold = state.config.mermaid_render == MermaidRender::OnSave && doc.is_dirty();
    let index = state.indexer.index();
    let images = state.ui.md_preview.images_mut();
    let look = live::diagram_look(
        images,
        (id, hold),
        (mermaid::Syntax::D2, &doc.text),
        (path, &index),
        (v.dark_mode, pane.width(), ui.pixels_per_point()),
        (style, style.line_height),
    );
    let h = match &look {
        live::Look::Failed(e) => said(e, v.error_fg_color),
        live::Look::Waiting(size) => {
            painter.rect_filled(
                egui::Rect::from_min_size(pane.min, *size),
                4.0,
                v.faint_bg_color,
            );
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
            size.y
        }
        live::Look::Diagram(_, size, ..) => size.y,
        _ => 0.0,
    };
    let spot = live::DiagramSpot {
        left: pane.min,
        width: pane.width(),
        row_h: style.line_height,
        id: egui::Id::NULL.with(("embed_diagram", id)),
        note: path,
    };
    let (painted, note) =
        live::paint_diagram(ui, painter, images, &look, &spot, &mut state.commands);
    images.poll(ui.ctx());
    state.ui.editor.live_painted += usize::from(painted);
    if let Some(note) = note.filter(|_| ui.rect_contains_pointer(pane)) {
        ui.interact(pane, spot.id.with("note"), egui::Sense::hover())
            .on_hover_text(note);
    }
    h
}

fn fold(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    config: &iron_sheets_core::config::AppConfig,
    id: u64,
    rect: egui::Rect,
    row_h: f32,
    file: &str,
) -> bool {
    let key = egui::Id::NULL.with(("embed_fold", id));
    let open = ui
        .data(|d| d.get_temp::<bool>(key))
        .unwrap_or(config.embed_mode != EmbedMode::Collapsed);
    let r = egui::Rect::from_min_size(rect.min + egui::vec2(PAD, PAD), egui::vec2(row_h, row_h));
    let label = match open {
        true => fill(tr("Collapse {name}"), &[("name", file)]),
        false => fill(tr("Expand {name}"), &[("name", file)]),
    };
    let resp = ui
        .interact(r, key.with(0), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    let color = ui.style().interact(&resp).fg_stroke.color;
    let rot = if open {
        0.0
    } else {
        -std::f32::consts::FRAC_PI_2
    };
    painter.add(egui::Shape::rotated_triangle(
        egui::Rect::from_center_size(r.center(), egui::vec2(row_h, row_h) * 0.45),
        rot,
        color,
    ));
    if resp.clicked() {
        ui.data_mut(|d| d.insert_temp(key, !open));
        ui.ctx().request_repaint();
        return !open;
    }
    open
}

fn slot_id(parent: u64, key: u64, nth: usize) -> u64 {
    std::hash::BuildHasher::hash_one(&rustc_hash::FxBuildHasher, (parent, key, nth)) | SLOT_BIT
}

#[allow(clippy::too_many_arguments)]
fn what_shows(
    ctx: &egui::Context,
    state: &mut AppState,
    id: u64,
    frame: u64,
    host: &Path,
    chain: &[PathBuf],
    depth: u32,
    name: &str,
    heading: Option<&str>,
) -> Shown {
    if depth > MAX_DEPTH {
        return Shown::Line(
            tr("Embed depth limit: open the note to see it").into(),
            false,
            None,
        );
    }
    let found = match state.indexer.index().try_read() {
        Some(ix) => ix
            .resolve(name, Some(host))
            .and_then(|n| ix.get(n))
            .map(|m| m.path.clone())
            .or_else(|| ix.resolve_file(name, Some(host))),
        None => match state.ui.editor.embeds.get(&id) {
            Some(s) => Some(s.tab.path.clone()),
            None => {
                #[cfg(feature = "pdf-view")]
                if let Some((p, _)) = state.ui.editor.pdf_embeds.get(&id) {
                    Some(p.clone())
                } else {
                    return Shown::Loading;
                }
                #[cfg(not(feature = "pdf-view"))]
                return Shown::Loading;
            }
        },
    };
    let embeds = state.ui.md_preview.embeds_mut();
    embeds.poll();
    let (found, waiting) = embeds.relative_first(host, name, found, &state.docs, ctx);
    if waiting {
        return Shown::Loading;
    }
    let Some(path) = found else {
        if state.indexer.partial() || state.indexer.status().scanning {
            return Shown::Loading;
        }
        return Shown::Line(
            fill(
                tr("\"{name}\" not found"),
                &[("name", iron_sheets_md::embed::shown(name))],
            ),
            true,
            Some((
                tr("Create"),
                Act::Do(Command::CreateLinkedNote {
                    note: name.to_string(),
                    from: Some(host.to_path_buf()),
                    new_tab: true,
                }),
            )),
        );
    };
    let d2 = FileKind::from_path(&path) == FileKind::D2;
    let drawn = d2 && mermaid::Kinds::of(&state.config).d2;
    let source = (d2 && !drawn)
        || crate::preview::markdown::embed::typ_source(
            &path,
            state.config.typst_embed == iron_sheets_core::config::TypstEmbed::Source,
        );
    #[cfg(feature = "pdf-view")]
    if !source && crate::pdf::is_embedded_pdf(&path) {
        state.ui.editor.pdf_embeds.insert(id, (path.clone(), frame));
        return Shown::Pdf(path);
    }
    if FileKind::from_path(&path) != FileKind::Markdown && !d2 && !source {
        return Shown::Line(
            tr("Not a Markdown note: Ctrl+click the title to open it").into(),
            false,
            None,
        );
    }
    if chain.contains(&path) {
        return Shown::Line(
            tr("Embed cycle: this note is already shown above").into(),
            false,
            None,
        );
    }
    if state.docs.get(&path).is_none() {
        if let Some(e) = state.ui.editor.embeds.get_mut(&id).and_then(|s| {
            s.used = frame;
            s.error.clone()
        }) {
            return Shown::Line(
                fill(tr("Cannot read the note: {error}"), &[("error", &e)]),
                true,
                Some((tr("Retry"), Act::Retry)),
            );
        }
        match state.docs.take_open(&path) {
            Some(Ok(_)) => {}
            Some(Err(e)) => {
                let mut s = Slot::new(id, path);
                s.error = Some(e.to_string());
                s.used = frame;
                state.ui.editor.embeds.insert(id, s);
                return Shown::Loading;
            }
            None => {
                if state.docs.prefetch.is_idle() {
                    state.docs.prefetch.request_open(&path, state.waker.clone());
                }
                return Shown::Loading;
            }
        }
    }
    let Some(doc) = state.docs.get(&path) else {
        return Shown::Loading;
    };
    if drawn {
        return Shown::Diagram(path);
    }
    let read_only = source
        || depth > state.config.embed_edit_depth.min(MAX_DEPTH)
        || doc.text.len() > MAX_EDIT_BYTES;
    let Some(h) = heading.filter(|_| !source) else {
        return Shown::View(
            path,
            Nested {
                read_only,
                range: None,
            },
        );
    };
    let slot = state.ui.editor.embeds.get_mut(&id);
    let known = slot
        .as_ref()
        .and_then(|s| s.section.clone())
        .filter(|_| slot.as_ref().is_some_and(|s| s.tab.path == path));
    let range = match known {
        Some((v, r)) if v == doc.version => Some(r),
        k => {
            let at = k.and_then(|(v, r)| {
                doc.map_selections(
                    v,
                    &iron_sheets_app_core::editor::selection::Selections::caret(r.start),
                )
            });
            iron_sheets_md::live::heading_section(&doc.text, h, at.map(|s| s.primary().head))
        }
    };
    if let Some(s) = slot {
        s.section = range.clone().map(|r| (doc.version, r));
    }
    match range {
        Some(r) => Shown::View(
            path,
            Nested {
                read_only,
                range: Some(r),
            },
        ),
        None => Shown::Line(
            fill(
                tr("Heading \"{heading}\" not found in {name}"),
                &[("heading", h), ("name", name)],
            ),
            true,
            None,
        ),
    }
}
