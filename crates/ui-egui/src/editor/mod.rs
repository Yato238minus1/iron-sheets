mod codehl;
mod embed;
pub mod features;
pub(crate) mod fold;
mod gutter;
pub mod highlight;
mod live;
mod live_table;
mod minimap;
pub use iron_sheets_app_core::editor::{find_model, floor_boundary, wiki_model};
mod paragraphs;
mod view;
pub use view::paste_pending;
#[cfg(feature = "collab")]
pub(crate) use view::peers;
pub(crate) use view::request_plain_paste;

use crate::command::Command;
use crate::state::AppState;
use crate::theme::EditorStyle;
use features::EditorFrame;
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_app_core::tabs::Tab;
use iron_sheets_core::FileKind;
use iron_sheets_core::config::ViewMode;
use iron_sheets_core::typst_paths;
use iron_sheets_md::WindowHighlighter;
use rustc_hash::FxHashMap;
use std::hash::BuildHasher;
#[cfg(feature = "git")]
use std::sync::Arc;

const LIST_HEIGHT: f32 = 300.0;

pub(crate) fn show_beside_caret(
    ui: &egui::Ui,
    id: egui::Id,
    caret: egui::Rect,
    add: impl FnOnce(&mut egui::Ui),
) -> egui::InnerResponse<()> {
    let ctx = ui.ctx();
    let room = ctx.content_rect();
    let below = room.bottom() - caret.bottom();
    let above = caret.top() - room.top();
    let (space, at, pivot) = if below < LIST_HEIGHT && above > below {
        (
            above,
            caret.left_top() - egui::vec2(0.0, 2.0),
            egui::Align2::LEFT_BOTTOM,
        )
    } else {
        (
            below,
            caret.left_bottom() + egui::vec2(0.0, 2.0),
            egui::Align2::LEFT_TOP,
        )
    };
    let before = ctx.memory(|m| m.area_rect(id)).map(|r| r.height());
    let shown = egui::Area::new(id)
        .order(egui::Order::Foreground)
        .pivot(pivot)
        .fixed_pos(at)
        .constrain(true)
        .show(ctx, |ui| {
            ui.set_max_height((space - 16.0).max(0.0));
            add(ui);
        });
    if before != Some(shown.response.rect.height()) {
        ctx.request_repaint();
    }
    shown
}

struct Cached {
    key: (u64, u32, u64, u8),
    text_key: u64,
    lines: paragraphs::LineCache,
    ver: Option<(u64, u64, usize, u32, u64, u8, usize)>,
    big: Option<WindowHighlighter>,
    path: u8,
    code_epoch: u64,
    deco_gen: u64,
    view: view::TabView,
    live: Option<live::Live>,
    lang: Option<String>,
    chunks: (usize, Vec<usize>),
    mini: minimap::Mini,
}

fn empty_entry() -> Cached {
    Cached {
        key: (0, 0, u64::MAX, 0),
        text_key: 0,
        lines: Default::default(),
        ver: None,
        big: None,
        path: 0,
        code_epoch: 0,
        deco_gen: 0,
        view: Default::default(),
        live: None,
        lang: None,
        chunks: (usize::MAX, Vec::new()),
        mini: Default::default(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayoutStats {
    pub rows: usize,
    pub chars: usize,
    pub placeholders: usize,
    pub overlapping: usize,
}

#[cfg(feature = "plugins")]
#[derive(Clone, Debug, Default)]
pub struct PluginEditorSnap {
    pub tab_id: u64,
    pub pass: u64,
    pub surface: iron_sheets_app_core::plugins::Surface,
    pub caret_rect: Option<[f32; 4]>,
    pub editor_rect: [f32; 4],
    pub scroll_offset: f32,
    pub viewport_h: f32,
    pub content_h: f32,
    pub visible_lines: [usize; 2],
    pub visible_headings: Vec<iron_sheets_app_core::plugins::VisibleHeading>,
    pub visible_code_blocks: Vec<iron_sheets_app_core::plugins::VisibleCodeBlock>,
    pub visible_callouts: Vec<iron_sheets_app_core::plugins::VisibleCallout>,
    pub hovered_link: Option<iron_sheets_app_core::plugins::HoveredLink>,
}

type Shown = (u64, u64, ViewMode, (ViewMode, ViewMode), (bool, bool));

fn shown(t: &Tab) -> Shown {
    (t.id, t.nav_gen, t.view, t.split_modes, t.split_shown)
}

#[derive(Default)]
pub struct EditorState {
    run: Option<(egui::Id, &'static str, Shown)>,
    cache: FxHashMap<u64, Cached>,
    focused: Option<(u64, u64)>,
    pub(crate) keys_on_tab: Option<u64>,
    last_typed_in: Option<egui::Id>,
    pub passive: bool,
    pub beside_preview: bool,
    caret: crate::caret::Caret,
    live_tex: crate::preview::markdown::MathTextures,
    pub live_painted: usize,
    pub math_labels: Vec<(egui::Rect, String)>,
    embeds: FxHashMap<u64, embed::Slot>,
    #[cfg(feature = "pdf-view")]
    pdf_embeds: FxHashMap<u64, (std::path::PathBuf, u64)>,
    focused_embed: Option<std::path::PathBuf>,
    pub clip_html: Option<fn() -> Option<String>>,
    ghost: Option<Ghost>,
    #[cfg(feature = "plugins")]
    pub plugin_snap: Option<PluginEditorSnap>,
    #[cfg(feature = "plugins")]
    link_hover: Option<(String, std::time::Instant)>,
}

fn paint_ghost(ui: &egui::Ui, area: egui::Rect, caret: egui::Rect, text: &str) {
    let painter = ui.painter().with_clip_rect(area);
    let v = ui.visuals();
    let font = egui::FontId::monospace((caret.height() * 0.75).max(6.0));
    let galley = painter.layout_no_wrap(text.to_string(), font, v.text_color());
    let x = ghost_x(caret.center().x, galley.size().x, area.x_range());
    let pos = egui::pos2(x, caret.center().y - galley.size().y / 2.0);
    let frame = egui::Rect::from_min_size(pos, galley.size()).expand(2.0);
    painter.rect_filled(frame, 2.0, v.extreme_bg_color.gamma_multiply(0.8));
    painter.galley(pos, galley, v.text_color());
    painter.line_segment(
        [caret.center_top(), caret.center_bottom()],
        egui::Stroke::new(2.0, v.selection.stroke.color),
    );
}

fn ghost_x(caret: f32, w: f32, area: egui::Rangef) -> f32 {
    let right = caret + 3.0;
    if right + w + 2.0 > area.max {
        (caret - 3.0 - w).max(area.min + 2.0)
    } else {
        right
    }
}

struct Ghost {
    links: String,
    version: u64,
    frame: u64,
    tab: u64,
    at: usize,
    text: String,
    paths: Vec<std::path::PathBuf>,
    os: bool,
    external: bool,
    doc: std::path::PathBuf,
}

impl EditorState {
    pub fn caret(&self) -> &crate::caret::Caret {
        &self.caret
    }

    pub fn prune(&mut self, tab_ids: &[u64]) {
        if self.cache.len() > tab_ids.len() + self.embeds.len() {
            self.cache
                .retain(|id, _| tab_ids.contains(id) || embed::is_slot(*id));
        }
    }

    pub fn take_os_drop(
        &mut self,
        ctx: &egui::Context,
        dropped: &[std::path::PathBuf],
    ) -> Option<(Vec<std::path::PathBuf>, Command)> {
        let frame = ctx.cumulative_frame_nr();
        let g = self.ghost.take_if(|g| {
            g.os && g.frame + 1 >= frame && g.paths.iter().any(|p| dropped.contains(p))
        })?;
        let edit = if g.external {
            Command::DropExternal {
                doc: g.doc,
                at: g.at,
                paths: g.paths.clone(),
                copy: None,
            }
        } else {
            Command::ApplyEdit {
                path: g.doc,
                range: g.at..g.at,
                insert: g.text,
                select: None,
            }
        };
        Some((g.paths, edit))
    }

    pub fn shows_tree_ghost(&self, frame: u64) -> bool {
        self.ghost
            .as_ref()
            .is_some_and(|g| !g.os && g.frame + 1 >= frame)
    }

    pub fn drop_ghost(&self) -> Option<(u64, usize, &str)> {
        self.ghost.as_ref().map(|g| (g.tab, g.at, g.text.as_str()))
    }

    pub fn focused_embed(&self) -> Option<&std::path::Path> {
        self.focused_embed.as_deref()
    }

    pub(crate) fn run_key(
        &mut self,
        key: &'static str,
        focus: Option<egui::Id>,
        tab: &Tab,
        right: Option<&Tab>,
    ) {
        let id = |t: &Tab| view::focus_id(t.id, t.nav_gen);
        let to = (self.embeds.values().map(|s| &s.tab))
            .chain(right)
            .find(|t| focus == Some(id(t)))
            .or(right.filter(|t| focus != Some(id(tab)) && self.last_typed_in == Some(id(t))))
            .unwrap_or(tab);
        self.run = Some((id(to), key, shown(tab)));
    }

    pub fn commands_ran(&mut self, tab: Option<&Tab>) -> Option<&'static str> {
        self.focused_embed = None;
        let lost = self.run.take_if(|r| tab.map(shown) != Some(r.2))?;
        Some(lost.1)
    }

    pub fn embed_views(&self) -> Vec<(u64, &std::path::Path, Option<std::ops::Range<usize>>)> {
        self.embeds
            .iter()
            .map(|(id, s)| (*id, s.tab.path.as_path(), s.tab.cursor.clone()))
            .collect()
    }

    pub fn cached_tabs(&self) -> usize {
        self.cache.len()
    }

    pub fn caret_rect(&self, tab_id: u64, byte: usize) -> Option<egui::Rect> {
        let c = self.cache.get(&tab_id)?;
        c.view.caret_rect(&c.lines, c.live.as_ref(), byte)
    }

    pub fn byte_at(&self, tab_id: u64, version: u64, pos: egui::Pos2) -> Option<usize> {
        let c = self
            .cache
            .get(&tab_id)
            .filter(|c| c.ver.is_some_and(|v| v.1 == version))?;
        view::Canvas {
            lines: &c.lines,
            text: c.lines.text()?,
            origin: c.view.origin(),
            live: c.live.as_ref(),
        }
        .byte_at(pos)
    }

    pub fn access_builds(&self, ctx: &egui::Context) -> usize {
        ctx.data(|d| d.get_temp::<usize>(view::access_builds_id()))
            .unwrap_or(0)
    }

    pub fn layout_text(&self, tab_id: u64) -> Option<&str> {
        self.cache.get(&tab_id)?.lines.text()
    }

    #[doc(hidden)]
    pub fn unit_colors(&self, tab_id: u64, byte: usize) -> Vec<egui::Color32> {
        let Some(c) = self.cache.get(&tab_id) else {
            return Vec::new();
        };
        let i = c.lines.unit_of_byte(byte);
        let mut v: Vec<egui::Color32> = c
            .lines
            .paragraph(i)
            .map(|(_, g)| g.job.sections.iter().map(|s| s.format.color).collect())
            .unwrap_or_default();
        v.dedup();
        v
    }

    pub fn hint_patches(&self, tab_id: u64) -> Option<(usize, usize)> {
        Some(self.cache.get(&tab_id)?.lines.hint_patches())
    }

    pub fn stats(&self, tab_id: u64) -> Option<LayoutStats> {
        Some(self.cache.get(&tab_id)?.lines.unit_stats())
    }
}

fn hash_str(s: &str) -> u64 {
    rustc_hash::FxBuildHasher.hash_one(s)
}

enum LazySections<'a> {
    Big(highlight::BigSource<'a>),
    Inc(highlight::IncrementalSource<'a>),
}

impl paragraphs::Sections for LazySections<'_> {
    fn base_format(&self) -> egui::text::TextFormat {
        match self {
            LazySections::Big(s) => s.base_format(),
            LazySections::Inc(s) => s.base_format(),
        }
    }

    fn sections(
        &self,
        text: &str,
        start: usize,
        end: usize,
        out: &mut Vec<egui::text::LayoutSection>,
    ) {
        match self {
            LazySections::Big(s) => s.sections(text, start, end, out),
            LazySections::Inc(s) => s.sections(text, start, end, out),
        }
    }

    fn line_factor(&self, text: &str, start: usize) -> f32 {
        match self {
            LazySections::Big(s) => s.line_factor(text, start),
            LazySections::Inc(s) => s.line_factor(text, start),
        }
    }

    fn wrap_factor(&self) -> f32 {
        match self {
            LazySections::Big(s) => s.wrap_factor(),
            LazySections::Inc(s) => s.wrap_factor(),
        }
    }

    fn pending(&self) -> bool {
        match self {
            LazySections::Big(s) => s.pending(),
            LazySections::Inc(s) => s.pending(),
        }
    }

    fn substitute(&self, unit: &str, secs: &mut Vec<egui::text::LayoutSection>) -> Option<String> {
        match self {
            LazySections::Big(_) => None,
            LazySections::Inc(s) => s.substitute(unit, secs),
        }
    }

    fn state(&self, start: usize, end: usize) -> u64 {
        match self {
            LazySections::Big(_) => 0,
            LazySections::Inc(s) => s.state(start, end),
        }
    }

    fn context(&self, text: &str, start: usize, end: usize) -> u64 {
        match self {
            LazySections::Big(s) => s.context(text, start, end),
            LazySections::Inc(s) => s.context(text, start, end),
        }
    }

    fn replaced(&self, start: usize, end: usize) -> Option<f32> {
        match self {
            LazySections::Big(_) => None,
            LazySections::Inc(s) => s.replaced(start, end),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn lazy_sections<'a>(
    path: u8,
    big: Option<&'a WindowHighlighter>,
    kind: FileKind,
    style: &EditorStyle,
    code: Option<&'a dyn crate::services::CodeHighlighter>,
    decos: Option<highlight::Decos<'a>>,
    live: Option<&'a live::Live>,
    (lang, chunks): (Option<&'a str>, Option<&'a (usize, Vec<usize>)>),
) -> Option<LazySections<'a>> {
    match path {
        1 | 2 => Some(LazySections::Big(
            highlight::big_source(big, style)
                .with_code(code)
                .with_decos(decos),
        )),
        3 => Some(LazySections::Inc(
            highlight::incremental_source_lazy(kind, style, code)
                .with_decos(decos)
                .with_live(live)
                .with_lang(lang, chunks),
        )),
        _ => None,
    }
}

fn style_epoch(
    code: Option<&crate::preview::markdown::codehl::SyntectHighlighter>,
    decos: Option<highlight::Decos>,
) -> u64 {
    code.map_or(
        0,
        super::preview::markdown::codehl::SyntectHighlighter::epoch,
    )
    .wrapping_add(decos.map_or(0, |d| d.reg.epoch()))
    .wrapping_add(highlight::math_epoch())
}

fn deco_generation(decos: Option<highlight::Decos>) -> u64 {
    decos.map_or(0, |d| d.reg.generation())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct EditHint {
    prefix: usize,
    suffix: usize,
    version: u64,
}

#[allow(clippy::too_many_arguments)]
fn relayout(
    entry: &mut Cached,
    ui: &egui::Ui,
    text: &str,
    wrap: f32,
    kind: FileKind,
    style: &EditorStyle,
    generation: u64,
    view: &paragraphs::View,
    code: Option<&crate::preview::markdown::codehl::SyntectHighlighter>,
    decos: Option<highlight::Decos>,
    hint: Option<EditHint>,
    same_text: bool,
) -> Option<f32> {
    let path = if highlight::is_big(text.len()) {
        if highlight::big_highlighted(kind) {
            2
        } else {
            1
        }
    } else {
        3
    };
    let code = code.filter(|_| path != 1);
    let text_key = match hint {
        Some(h) => h.version.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
        None if same_text => entry.text_key,
        None => hash_str(text),
    };
    entry.text_key = text_key;
    let key = (
        text_key
            ^ (highlight::limit() as u64).rotate_left(40)
            ^ u64::from(path).rotate_left(56)
            ^ deco_generation(decos).rotate_left(8),
        wrap.round().to_bits(),
        generation,
        kind as u8,
    );
    if entry.key == key {
        return None;
    }
    if entry.key.2 != generation || entry.path != path || entry.deco_gen != deco_generation(decos) {
        entry.deco_gen = deco_generation(decos);
        entry.lines.clear();
        entry.code_epoch = style_epoch(code, decos);
    }
    entry.path = path;
    let code_hl = code.map(|c| c as &dyn crate::services::CodeHighlighter);
    if let Some(h) = hint {
        entry.lines.set_edit_hint(h.prefix, h.suffix);
    }
    let known = hint.map(|h| (h.prefix, h.suffix));
    let l = if path == 3 {
        entry.big = None;
        let (src, mut dirty) = highlight::incremental_source(text, kind, style, code_hl);
        if kind == FileKind::Other && entry.lang.is_some() && code_hl.is_some() {
            let (p, sfx) = known.unwrap_or_else(|| {
                iron_sheets_md::diff_texts(entry.lines.text().unwrap_or(""), text)
            });
            entry.chunks = (text.len(), codehl::chunk_starts(text));
            let starts = &entry.chunks.1;
            let end = text.len().saturating_sub(sfx).max(p);
            dirty = codehl::chunk_at(starts, text.len(), p).start
                ..codehl::chunk_at(starts, text.len(), end).end;
        }
        if let Some(l) = entry.live.as_mut() {
            src.find_blocks(text, l, ui.fonts_mut(|f| f.row_height(&style.font_id)));
        }
        let src = src
            .with_decos(decos)
            .with_live(entry.live.as_ref())
            .with_lang(entry.lang.as_deref(), Some(&entry.chunks));
        entry.lines.layout_big(ui, text, wrap, &src, dirty, view)
    } else {
        let dirty = if path == 2 {
            let hl = entry.big.get_or_insert_with(Default::default);
            let d = hl.update_with(entry.lines.text(), text, known);
            highlight::grow_big_math(hl, text, d)
        } else {
            0..0
        };
        if path == 1 {
            entry.big = None;
        }
        let src = highlight::big_source(entry.big.as_ref(), style)
            .with_code(code_hl)
            .with_decos(decos);
        entry.lines.layout_big(ui, text, wrap, &src, dirty, view)
    };
    entry.key = key;
    Some(l.shift)
}

const PREFETCH_SCREENS: f32 = 3.0;
const PREFETCH_BUDGET: std::time::Duration = std::time::Duration::from_millis(2);

const BOTTOM_SLACK: f32 = 60.0;

#[allow(clippy::too_many_arguments)]
fn layout_version(
    doc: &iron_sheets_app_core::docs::Doc,
    nav_gen: u64,
    generation: u64,
    kind: FileKind,
    epoch: u64,
    wrap: f32,
) -> (u64, u64, usize, u32, u64, u8, usize) {
    (
        nav_gen,
        doc.version,
        doc.text.len(),
        wrap.round().to_bits(),
        generation,
        kind as u8,
        (highlight::limit() | (usize::from(highlight::big_partial()) << 62))
            ^ (epoch as usize).rotate_left(20),
    )
}

#[cfg(feature = "git")]
fn diff_marks(
    ui: &egui::Ui,
    modules: &iron_sheets_app_core::modules::Registry,
    path: &std::path::Path,
    doc: &iron_sheets_app_core::docs::Doc,
) -> Arc<[gutter::DiffMark]> {
    let Some(git) =
        modules.get::<iron_sheets_app_core::git::GitModule>(iron_sheets_app_core::modules::GIT)
    else {
        return Arc::from([]);
    };
    let (marks, repaint_after) = git.diff_marks(
        path,
        doc.version,
        doc.text.len(),
        doc.is_dirty(),
        doc.last_edit,
        || doc.text.clone(),
    );
    if let Some(d) = repaint_after {
        ui.ctx().request_repaint_after(d);
    }
    marks
}

const FLASH_SECS: f64 = 1.2;
const QUIET_SECS: f64 = 1.0;

fn quiet_cursor_id(tab_id: u64) -> egui::Id {
    egui::Id::NULL.with(("quiet_cursor", tab_id))
}

pub(crate) fn live_mode(
    config: &iron_sheets_core::config::AppConfig,
    tab: &iron_sheets_app_core::tabs::Tab,
    kind: FileKind,
) -> bool {
    use iron_sheets_core::config::ViewMode;
    tab.view == ViewMode::Live && config.view_allowed(kind, ViewMode::Live)
}

pub(crate) fn surface_bit(live: bool) -> u8 {
    use iron_sheets_app_core::modules::{SURFACE_LIVE, SURFACE_SOURCE};
    if live { SURFACE_LIVE } else { SURFACE_SOURCE }
}

#[cfg(feature = "typst")]
pub(crate) fn quiet_cursor(ctx: &egui::Context, tab_id: u64, at: usize) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| d.insert_temp(quiet_cursor_id(tab_id), (at, now)));
}

fn take_quiet(ctx: &egui::Context, tab_id: u64, at: usize) -> bool {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| d.remove_temp::<(usize, f64)>(quiet_cursor_id(tab_id)))
        .is_some_and(|(want, t0)| want == at && now - t0 < QUIET_SECS)
}

fn flash_id(path: &std::path::Path) -> egui::Id {
    egui::Id::NULL.with(("flash_line", path))
}

#[cfg(feature = "typst")]
pub(crate) fn flash_line(ctx: &egui::Context, path: &std::path::Path, line: u32) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| d.insert_temp(flash_id(path), (line, now)));
    ctx.request_repaint();
}

pub(crate) fn flash_of(ctx: &egui::Context, path: &std::path::Path) -> Option<(u32, f32)> {
    let (line, t0) = ctx.data(|d| d.get_temp::<(u32, f64)>(flash_id(path)))?;
    let age = ctx.input(|i| i.time) - t0;
    if !(0.0..FLASH_SECS).contains(&age) {
        ctx.data_mut(|d| d.remove_temp::<(u32, f64)>(flash_id(path)));
        return None;
    }
    ctx.request_repaint();
    Some((line, 1.0 - (age / FLASH_SECS) as f32))
}

pub fn show(ui: &mut egui::Ui, state: &mut AppState, tab_index: usize) {
    if state
        .tabs
        .tabs
        .get(tab_index)
        .and_then(|t| state.docs.get(&t.path))
        .is_none()
    {
        return;
    }
    let mut feats = std::mem::take(&mut state.ui.editor_features);
    feats.before(ui, state, tab_index);
    let full = ui.available_rect_before_wrap();
    let mini = minimap::width(state, full.width());
    let body = full.with_max_x(full.right() - mini.unwrap_or(0.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
        show_body(ui, state, tab_index, &mut feats);
    });
    if let Some(w) = mini {
        let strip = full.with_min_x(full.right() - w);
        let tab_id = state.tabs.tabs[tab_index].id;
        let hits = feats.find_hits(tab_id);
        minimap::show(ui, strip, state, tab_index, hits);
    }
    state.ui.editor_features = feats;
}

fn show_body(
    ui: &mut egui::Ui,
    state: &mut AppState,
    tab_index: usize,
    feats: &mut features::EditorFeatures,
) {
    if let Some(mut f) = view::show(ui, state, tab_index) {
        let embeds: Vec<egui::Rect> = f.embeds.iter().map(|b| b.rect).collect();
        if !f.embeds.is_empty() || f.enter.is_some() {
            let tab = &state.tabs.tabs[tab_index];
            let chain = [tab.path.clone()];
            let parent = embed::Parent {
                id: tab.id,
                chain: &chain,
                mode: tab.view,
            };
            if let Some(r) = embed::show(ui, state, &parent, &mut f) {
                state.tabs.tabs[tab_index].pending_cursor = Some(r);
            }
        }
        #[cfg(feature = "pdf-view")]
        let has_pdf_embeds = !state.ui.editor.pdf_embeds.is_empty();
        #[cfg(not(feature = "pdf-view"))]
        let has_pdf_embeds = false;
        if !state.ui.editor.embeds.is_empty() || has_pdf_embeds {
            embed::prune(state, embed::frame_nr(ui.ctx()));
        }
        let AppState { tabs, docs, .. } = &mut *state;
        for t in &mut tabs.tabs {
            if let Some(d) = docs.get(&t.path) {
                t.follow(d);
            }
        }
        let tab_id = state.tabs.tabs[tab_index].id;
        let (lines, live) = state
            .ui
            .editor
            .cache
            .get_mut(&tab_id)
            .map(|e| (std::mem::take(&mut e.lines), e.live.take()))
            .unwrap_or_default();
        let canvas = view::Canvas {
            lines: &lines,
            text: lines.text().unwrap_or(""),
            origin: f.origin,
            live: live.as_ref(),
        };
        let frame = EditorFrame {
            at: &canvas,
            origin: f.origin,
            cursor_rect: f.cursor_rect,
            response: f.response.clone(),
            viewport: f.viewport,
            hunk_click: f.hunk_click,
            embeds,
        };
        feats.after(ui, state, tab_index, &frame, &canvas, f.visible.clone());
        tree_drop(ui, state, tab_index, &frame, &canvas);
        #[cfg(feature = "git")]
        crate::git_hunk::after_editor(state, tab_index, &frame);
        drop(frame);
        if let Some(e) = state.ui.editor.cache.get_mut(&tab_id) {
            e.lines = lines;
            e.live = live;
        }
    }
}

fn tree_drop(
    ui: &mut egui::Ui,
    state: &mut AppState,
    ti: usize,
    f: &EditorFrame<'_>,
    canvas: &view::Canvas<'_>,
) {
    let Some(tab_id) = state.tabs.tabs.get(ti).map(|t| t.id) else {
        return;
    };
    let old = state.ui.editor.ghost.take_if(|g| g.tab == tab_id);
    let Some(doc) = state
        .tabs
        .tabs
        .get(ti)
        .and_then(|t| state.docs.get(&t.path))
        .filter(|d| matches!(d.kind, FileKind::Markdown | FileKind::Typst) && !d.read_only)
    else {
        return;
    };
    let (path, area) = (doc.path.clone(), f.response.rect);
    let ctx = ui.ctx().clone();
    let tree = state
        .ui
        .files
        .dragged_path(&ctx)
        .map(std::path::Path::to_path_buf);
    let roots = &state.workspace.roots;
    let (os, external): (Vec<_>, Vec<_>) = ctx.input(|i| {
        i.raw
            .hovered_files
            .iter()
            .filter_map(|h| h.path.clone())
            .partition(|p| roots.iter().any(|r| p.starts_with(r)))
    });
    let external = tree.is_none() && os.is_empty() && !external.is_empty();
    let dragged = match &tree {
        Some(t) => vec![t.clone()],
        None if external => ctx.input(|i| {
            i.raw
                .hovered_files
                .iter()
                .filter_map(|h| h.path.clone())
                .collect()
        }),
        None => os,
    };
    let pointer = ctx.pointer_latest_pos().filter(|p| area.contains(*p));
    let mut ghost = None;
    if let (Some(p), false) = (pointer, dragged.is_empty()) {
        if tree.is_some() {
            state.ui.files.accept_drop(&ctx);
        }
        let links = match old.as_ref().filter(|g| g.paths == dragged) {
            Some(g) => Some((g.paths.clone(), g.links.clone())),
            None if external => {
                let names: Vec<String> = dragged
                    .iter()
                    .filter_map(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .collect();
                Some((dragged.clone(), names.join(" ")))
            }
            None => state.indexer.index().try_read().map(|ix| {
                let (mut paths, mut links) = (Vec::new(), Vec::new());
                for d in &dragged {
                    if let Some(l) = wiki_model::dropped_link(&ix, d, &path) {
                        paths.push(d.clone());
                        links.push(l);
                    }
                }
                (paths, links.join(" "))
            }),
        };
        if let (Some((paths, links)), Some(at)) = (
            links.filter(|l| !l.0.is_empty()),
            canvas
                .byte_at(p)
                .map(|b| floor_boundary(&doc.text, b).min(doc.text.len())),
        ) {
            let same = old
                .as_ref()
                .filter(|g| g.at == at && g.version == doc.version && g.links == links);
            let text = match same {
                Some(g) => g.text.clone(),
                None if doc.kind == FileKind::Typst && !external => {
                    typst_paths::placed(&doc.text, at..at, &links, paths.len())
                }
                None => links.clone(),
            };
            if let Some(r) = canvas.caret_rect(at) {
                paint_ghost(ui, area, r, &text);
            }
            ghost = Some(Ghost {
                frame: ctx.cumulative_frame_nr(),
                tab: tab_id,
                at,
                version: doc.version,
                links,
                text,
                paths,
                os: tree.is_none(),
                external,
                doc: path.clone(),
            });
        }
    }
    let shown = |g: &Option<Ghost>| g.as_ref().map(|g| (g.at, g.text.clone()));
    if shown(&ghost) != shown(&old) {
        ctx.request_repaint();
    }
    if ghost.is_some() || old.is_some() {
        state.ui.editor.ghost = ghost;
    }
    let Some(dropped) = state.ui.files.take_drop(&ctx, area) else {
        return;
    };
    if let Some(g) = old.filter(|g| g.paths.contains(&dropped)) {
        state.ui.editor.ghost = None;
        state.commands.push(Command::ApplyEdit {
            path,
            range: g.at..g.at,
            insert: g.text,
            select: None,
        });
        return;
    }
    let link = state
        .indexer
        .index()
        .try_read()
        .map(|ix| wiki_model::dropped_link(&ix, &dropped, &path));
    let Some(link) = link else {
        return state
            .status
            .error(tr("The index is busy: drop the file again"));
    };
    let Some(link) = link else {
        let name = dropped
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        return state.status.error(fill(
            tr("Cannot link \"{name}\": rename it without # | ^ [ ]"),
            &[("name", &name)],
        ));
    };
    let Some(d) = state.docs.get(&path) else {
        return;
    };
    let Some(p) = ctx.pointer_latest_pos() else {
        return;
    };
    let Some(b) =
        f.at.byte_at(p, &d.text)
            .or_else(|| d.text.is_empty().then_some(0))
    else {
        return;
    };
    let insert = match d.kind {
        FileKind::Typst => typst_paths::placed(&d.text, b..b, &link, 1),
        _ => link,
    };
    state.commands.push(Command::ApplyEdit {
        path,
        range: b..b,
        insert,
        select: None,
    });
}

#[cfg(test)]
mod boundary_tests {
    use super::*;

    #[test]
    fn lazy_sections_report_pending_code_colours() {
        use iron_sheets_app_core::services::{CodeHighlighter, CodeHl};
        use paragraphs::Sections;
        struct Waiting;
        impl CodeHighlighter for Waiting {
            fn get(&self, _: &str, _: &str) -> CodeHl {
                CodeHl::Pending(None)
            }
        }
        let style = EditorStyle::from_model(&iron_sheets_app_core::theme_model::editor_colors(
            false, 14.0,
        ));
        let text = "```rs\nfn a() {}\n```\n";
        let line = text.find("fn").unwrap_or(0);
        let mut out = Vec::new();
        let src = lazy_sections(
            3,
            None,
            FileKind::Markdown,
            &style,
            Some(&Waiting),
            None,
            None,
            (None, None),
        )
        .expect("source");
        src.sections(text, line, line + "fn a() {}".len(), &mut out);
        assert!(
            src.pending(),
            "pending code colours must reach the paragraph cache"
        );
    }

    #[test]
    fn a_changed_highlight_does_not_lay_out_an_unchanged_note_again() {
        let style = EditorStyle::from_model(&iron_sheets_app_core::theme_model::editor_colors(
            false, 14.0,
        ));
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let mut entry = empty_entry();
            let mut lay = |text: &str, hint, same_text| {
                let (kind, view) = (FileKind::Markdown, paragraphs::View::all());
                relayout(
                    &mut entry, ui, text, 300.0, kind, &style, 1, &view, None, None, hint,
                    same_text,
                )
                .is_some()
            };
            assert!(lay("one\ntwo\n", None, false));
            let typed = EditHint {
                prefix: 3,
                suffix: 5,
                version: 7,
            };
            assert!(lay("onex\ntwo\n", Some(typed), false));
            assert!(!lay("onex\ntwo\n", None, true), "only colours changed");
            assert!(lay("other\n", None, false));
        });
        out.textures_delta.clear();
    }

    #[test]
    fn floors_inside_multibyte() {
        let t = "aé字";
        assert_eq!(floor_boundary(t, 2), 1);
        assert_eq!(floor_boundary(t, 5), 3);
        assert_eq!(floor_boundary(t, 99), t.len());
    }
}

#[cfg(test)]
mod ghost_tests {
    use super::ghost_x;

    #[test]
    fn the_ghost_sits_right_of_the_caret_and_flips_left_at_the_edge() {
        let area = egui::Rangef::new(0.0, 500.0);
        assert_eq!(ghost_x(100.0, 80.0, area), 103.0);
        assert_eq!(ghost_x(480.0, 80.0, area), 397.0);
        assert_eq!(
            ghost_x(50.0, 600.0, area),
            2.0,
            "wider than the pane: starts at its left edge"
        );
    }
}
