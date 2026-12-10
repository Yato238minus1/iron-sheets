mod codehl;
mod embed;
pub mod features;
pub(crate) mod fold;
mod gutter;
pub mod highlight;
mod live;
mod live_table;
pub use iron_sheets_app_core::editor::{find_model, floor_boundary, wiki_model};
mod paragraphs;
mod view;
pub(crate) use view::request_plain_paste;

use crate::command::Command;
use crate::state::AppState;
use crate::theme::EditorStyle;
use features::EditorFrame;
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_core::FileKind;
use iron_sheets_md::WindowHighlighter;
use rustc_hash::FxHashMap;
use std::hash::BuildHasher;
#[cfg(feature = "git")]
use std::sync::Arc;

struct Cached {
    key: (u64, u32, u64, u8),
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
}

fn empty_entry() -> Cached {
    Cached {
        key: (0, 0, u64::MAX, 0),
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
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayoutStats {
    pub rows: usize,
    pub chars: usize,
    pub placeholders: usize,
    pub overlapping: usize,
}

#[derive(Default)]
pub struct EditorState {
    cache: FxHashMap<u64, Cached>,
    focused: Option<(u64, u64)>,
    pub passive: bool,
    caret: crate::caret::Caret,
    live_tex: FxHashMap<u64, egui::TextureHandle>,
    pub live_painted: usize,
    pub math_labels: Vec<(egui::Rect, String)>,
    embeds: FxHashMap<u64, embed::Slot>,
    #[cfg(feature = "pdf-view")]
    pdf_embeds: FxHashMap<u64, (std::path::PathBuf, u64)>,
    focused_embed: Option<std::path::PathBuf>,
    pub clip_html: Option<fn() -> Option<String>>,
    ghost: Option<Ghost>,
    pub last_caret_pos: Option<egui::Pos2>,
    pub(crate) larp_tw_was_active: bool,
}

struct Ghost {
    frame: u64,
    tab: u64,
    at: usize,
    text: String,
    paths: Vec<std::path::PathBuf>,
    os: bool,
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
        let edit = Command::ApplyEdit {
            path: g.doc,
            range: g.at..g.at,
            insert: g.text,
            select: None,
        };
        Some((g.paths, edit))
    }

    pub fn drop_ghost(&self) -> Option<(u64, usize, &str)> {
        self.ghost.as_ref().map(|g| (g.tab, g.at, g.text.as_str()))
    }

    fn live_ghost(&self, tab: u64, frame: u64) -> Option<&Ghost> {
        self.ghost
            .as_ref()
            .filter(|g| g.tab == tab && g.frame + 1 >= frame)
    }

    pub fn focused_embed(&self) -> Option<&std::path::Path> {
        self.focused_embed.as_deref()
    }

    pub fn commands_ran(&mut self) {
        self.focused_embed = None;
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
    code.map_or(0, |c| c.epoch())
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
    let text_key = hint.map_or_else(
        || hash_str(text),
        |h| h.version.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
    );
    let key = (
        text_key
            ^ (highlight::limit() as u64).rotate_left(40)
            ^ (path as u64).rotate_left(56)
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
            entry.big.get_or_insert_with(Default::default).update_with(
                entry.lines.text(),
                text,
                known,
            )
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
        (highlight::limit() | ((highlight::big_partial() as usize) << 62))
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
    if let Some(mut f) = view::show(ui, state, tab_index) {
        state.ui.editor.last_caret_pos = f.cursor_rect.map(|r| r.center());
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
        for t in tabs.tabs.iter_mut() {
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
    } else {
        state.ui.editor.last_caret_pos = None;
    }
    state.ui.editor_features = feats;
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
        .filter(|d| d.kind == FileKind::Markdown && !d.read_only)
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
    let os = ctx.input(|i| {
        i.raw
            .hovered_files
            .iter()
            .filter_map(|h| h.path.clone())
            .filter(|p| roots.iter().any(|r| p.starts_with(r)))
            .collect::<Vec<_>>()
    });
    let dragged = match &tree {
        Some(t) => vec![t.clone()],
        None => os,
    };
    let pointer = ctx.pointer_latest_pos().filter(|p| area.contains(*p));
    let mut ghost = None;
    if let (Some(p), false) = (pointer, dragged.is_empty()) {
        if tree.is_some() {
            state.ui.files.accept_drop(&ctx);
        }
        let links = match old.as_ref().filter(|g| g.paths == dragged) {
            Some(g) => Some((g.paths.clone(), g.text.clone())),
            None => state.indexer.index().try_read().map(|ix| {
                let (mut paths, mut links) = (Vec::new(), Vec::new());
                for d in &dragged {
                    if let Some(l) = wiki_model::dropped_link(&ix, d) {
                        paths.push(d.clone());
                        links.push(l);
                    }
                }
                (paths, links.join(" "))
            }),
        };
        let shown = old.as_ref().map(|g| (g.at, g.text.as_str()));
        if let (Some((paths, text)), Some(at)) = (
            links.filter(|l| !l.0.is_empty()),
            canvas
                .drop_byte(p, shown)
                .map(|b| floor_boundary(&doc.text, b).min(doc.text.len())),
        ) {
            if let Some(r) = canvas.caret_rect(at) {
                ui.painter().with_clip_rect(area).line_segment(
                    [r.center_top(), r.center_bottom()],
                    egui::Stroke::new(2.0, ui.visuals().selection.stroke.color),
                );
            }
            ghost = Some(Ghost {
                frame: ctx.cumulative_frame_nr(),
                tab: tab_id,
                at,
                text,
                paths,
                os: tree.is_none(),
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
        .map(|ix| wiki_model::dropped_link(&ix, &dropped));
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
    state.commands.push(Command::ApplyEdit {
        path,
        range: b..b,
        insert: link,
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
    fn floors_inside_multibyte() {
        let t = "aé字";
        assert_eq!(floor_boundary(t, 2), 1);
        assert_eq!(floor_boundary(t, 5), 3);
        assert_eq!(floor_boundary(t, 99), t.len());
    }
}
