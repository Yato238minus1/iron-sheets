use crate::command::Command;
use crate::state::AppState;
use crate::theme::{RowKind, focus_ring, row_text_color, selected_bg};
use egui::{Id, Sense, WidgetInfo, pos2, vec2};
use iron_sheets_app_core::command::CopyHow;
use iron_sheets_app_core::docs::DocStore;
use iron_sheets_app_core::i18n::{fill, tr, trn};
use iron_sheets_app_core::sidebar::tree_select::{self, Marks};
use iron_sheets_core::FileKind;
use iron_sheets_core::config::by_others;
use iron_sheets_core::tree::{SortKey, TreeEntry, TreeRow, TreeSort};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const INDENT: f32 = 14.0;
pub const PAD: f32 = 4.0;
pub const CHEVRON_W: f32 = 14.0;
const DRAG_START: f32 = 8.0;
const FREE_ROWS: f32 = 3.0;
const LINK_W: f32 = 16.0;
const TYPE_AHEAD_SECS: f64 = 1.0;

#[derive(Default)]
pub struct FilesPanel {
    pub salt: u64,
    pub open_right: Option<PathBuf>,
    name_tag: bool,
    marked: Marks,
    anchor: Option<PathBuf>,
    marks_gen: u64,
    gen_seen: u64,
    folder_tip: Option<(PathBuf, Vec<String>)>,
    pub last_active: Option<PathBuf>,
    pub clicked_dir: Option<PathBuf>,
    pending_focus: Option<(PathBuf, u8)>,
    trashing: Option<Trashing>,
    pending_reveal: Option<PathBuf>,
    visible: std::ops::Range<usize>,
    scroll_y: f32,
    in_view: Vec<(usize, u16, PathBuf)>,
    hover: Option<(PathBuf, std::time::Instant)>,
    dates: RowDates,
    scroll_top: bool,
    anim: Option<TreeAnim>,
    drag: Option<Drag>,
    press: Option<egui::Pos2>,
    released: Option<(PathBuf, egui::Pos2, u64)>,
    accepted: u64,
    os_rect: Option<(egui::Rect, u64)>,
    root_labels_key: (Vec<PathBuf>, BTreeMap<PathBuf, String>),
    root_labels: Vec<(String, String)>,
    root_drag: Option<(PathBuf, u64)>,
    link: LinkMark,
    twins: (Option<u64>, Vec<String>, FxHashSet<usize>),
    ahead: TypeAhead,
}

#[derive(Default)]
struct TypeAhead {
    text: String,
    at: f64,
}

impl TypeAhead {
    fn live(&self, now: f64) -> bool {
        !self.text.is_empty() && now - self.at < TYPE_AHEAD_SECS
    }

    fn push(&mut self, typed: &str, now: f64) {
        if !self.live(now) {
            self.text.clear();
        }
        for c in typed.chars().filter(|c| !c.is_control()) {
            if !(self.text.is_empty() && c.is_whitespace()) {
                self.text.extend(c.to_lowercase());
                self.at = now;
            }
        }
    }

    fn find<'a>(
        &self,
        n: usize,
        from: usize,
        name: impl Fn(usize) -> Option<&'a str>,
    ) -> Option<usize> {
        let first = self.text.chars().next()?;
        let repeated = self.text.chars().all(|c| c == first);
        let (needle, start) = if repeated {
            (&self.text[..first.len_utf8()], from + 1)
        } else {
            (self.text.as_str(), from)
        };
        let starts = |s: &str| {
            let mut have = s.chars().flat_map(char::to_lowercase);
            needle.chars().all(|c| have.next() == Some(c))
        };
        (0..n)
            .map(|k| (start + k) % n)
            .find(|&k| name(k).is_some_and(starts))
    }
}

struct Trashing {
    path: PathBuf,
    next: Option<PathBuf>,
    row: Id,
}

#[derive(Default)]
struct LinkMark {
    key: Option<u64>,
    target: Option<PathBuf>,
    rows_gen: Option<u64>,
    row: Option<PathBuf>,
}

impl FilesPanel {
    pub fn salted(salt: u64) -> Self {
        FilesPanel {
            salt,
            ..Default::default()
        }
    }

    pub fn visible_rows(&self) -> usize {
        self.visible.len()
    }

    pub fn scroll_y(&self) -> f32 {
        self.scroll_y
    }

    pub fn drag_name_tag(&self) -> bool {
        self.drag.is_some() && self.name_tag
    }

    pub fn link_row(&self) -> Option<&Path> {
        self.link.row.as_deref()
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn dragged_file(&self, ctx: &egui::Context) -> bool {
        self.dragged_path(ctx).is_some()
    }

    pub fn dragged_path(&self, ctx: &egui::Context) -> Option<&Path> {
        self.drag
            .as_ref()
            .filter(|d| !d.is_dir && !d.cancelled && d.frame == ctx.cumulative_frame_nr())
            .map(|d| d.path.as_path())
    }

    pub fn takes_os_drop(&self, ctx: &egui::Context) -> bool {
        let frame = ctx.cumulative_frame_nr();
        matches!(
            (self.os_rect, ctx.pointer_latest_pos()),
            (Some((r, f)), Some(p)) if f + 1 >= frame && r.contains(p)
        )
    }

    pub fn accept_drop(&mut self, ctx: &egui::Context) {
        self.accepted = ctx.cumulative_frame_nr();
    }

    pub fn take_drop(&mut self, ctx: &egui::Context, area: egui::Rect) -> Option<PathBuf> {
        let (_, p, f) = self.released.as_ref()?;
        if *f != ctx.cumulative_frame_nr() || !area.contains(*p) {
            return None;
        }
        self.released.take().map(|(path, ..)| path)
    }
}

struct Drag {
    path: PathBuf,
    name: String,
    extra: Vec<TreeEntry>,
    is_dir: bool,
    cancelled: bool,
    frame: u64,
    hinted: bool,
}

impl Drag {
    fn items(&self) -> impl Iterator<Item = (&Path, &str)> + Clone {
        std::iter::once((self.path.as_path(), self.name.as_str())).chain(
            self.extra
                .iter()
                .map(|e| (e.path.as_path(), e.name.as_str())),
        )
    }

    fn can_drop(&self, dir: &Path) -> bool {
        self.items().all(|(p, _)| !dir.starts_with(p))
            && self
                .items()
                .any(|(p, _)| iron_sheets_app_core::sidebar::moves::can_drop(p, dir))
    }
}

struct TreeAnim {
    path: PathBuf,
    t0: f64,
    opening: bool,
}

struct Block {
    s: usize,
    k: usize,
    shown: f32,
    hidden: f32,
}

fn block_of(rows: &[TreeRow], path: &std::path::Path) -> Option<(usize, usize)> {
    let i = rows
        .iter()
        .position(|r| !r.skeleton && r.entry.path == path)?;
    let d = rows[i].depth;
    Some((i, rows[i + 1..].iter().take_while(|r| r.depth > d).count()))
}

pub fn finish_close(state: &mut AppState) {
    if let Some(a) = state.ui.files.anim.take() {
        if !a.opening {
            state.tree.set_expanded(&a.path, false);
        }
    }
}

fn start_toggle(state: &mut AppState, path: &std::path::Path, now: f64, dur: f64) {
    if let Some(a) = state
        .ui
        .files
        .anim
        .as_mut()
        .filter(|a| a.path == path && dur > 0.0)
    {
        let p = crate::anim::ease_out(((now - a.t0) / dur) as f32);
        let q = 1.0 - p.cbrt();
        a.t0 = now - f64::from(q) * dur;
        a.opening = !a.opening;
        return;
    }
    finish_close(state);
    let opening = !state.tree.is_expanded(path);
    if dur <= 0.0 {
        state.tree.toggle(path);
        if opening {
            let _ = state.tree.rows();
        }
        return;
    }
    if opening {
        state.tree.set_expanded(path, true);
    }
    let k = block_of(state.tree.rows(), path).map_or(0, |(_, k)| k);
    if k == 0 {
        return state.tree.set_expanded(path, opening);
    }
    state.ui.files.anim = Some(TreeAnim {
        path: path.to_path_buf(),
        t0: now,
        opening,
    });
}

const HOVER_PREFETCH: std::time::Duration = std::time::Duration::from_millis(150);

struct TreeFrame {
    n: usize,
    row_h: f32,
    now: f64,
    dur: f64,
    block: Option<Block>,
    anim_arrow: Option<(PathBuf, f32)>,
    active: Option<PathBuf>,
    active_dir: Option<PathBuf>,
    roots: Vec<PathBuf>,
    root_labels: Vec<(String, String)>,
    font_gen: u64,
    has_focus_dir: bool,
    has_clip: bool,
    tree_rect: egui::Rect,
    drag_ptr: Option<egui::Pos2>,
    os_ptr: Option<egui::Pos2>,
    os_drop: Vec<PathBuf>,
    os_dirs_only: bool,
    sort: TreeSort,
    link_row: Option<PathBuf>,
    new_dir: Option<PathBuf>,
    hide_exts: Vec<String>,
    ellipsis: f32,
    indent: f32,
    folder_tips: bool,
    trust: (bool, Vec<String>),
    shared: PathBuf,
    rename_key: String,
    #[cfg(feature = "git")]
    git_snap: Option<std::sync::Arc<iron_sheets_app_core::git::GitSnapshot>>,
    #[cfg(feature = "collab")]
    collab: crate::collab::Marks,
}

type Focused = (usize, PathBuf, u16, bool, bool, Nav, bool);

#[derive(Default)]
struct TreeOut {
    go: Option<Vec<PathBuf>>,
    focused: Option<Focused>,
    out: Vec<Command>,
    toggles: Vec<PathBuf>,
    drop_target: Option<(PathBuf, std::ops::Range<usize>)>,
    root_slot: Option<usize>,
    pending: Option<(PathBuf, u8)>,
    reveal_active: bool,
    escape_to_editor: bool,
    keyboard: bool,
    tip_dir: Option<PathBuf>,
    mark: Option<(TreeEntry, bool)>,
    clear_marks: bool,
    trash: Option<(usize, TreeEntry, Id)>,
    copy: Option<Vec<PathBuf>>,
    paste: Option<PathBuf>,
    beside: Option<PathBuf>,
    typed: String,
}

pub fn show(ui: &mut egui::Ui, state: &mut AppState) {
    let take_focus = std::mem::take(&mut state.focus_sidebar);
    if ui.rect_contains_pointer(ui.max_rect()) && ui.input(|i| i.pointer.any_pressed()) {
        state.ui.trees.recent = state.ui.files.salt;
    }
    if state.workspace.roots.is_empty() {
        return empty_workspace(ui, state, take_focus);
    }
    if state.ui.files.gen_seen != state.runtime_gen {
        finish_close(state);
        state.ui.files = FilesPanel {
            salt: state.ui.files.salt,
            gen_seen: state.runtime_gen,
            ..Default::default()
        };
    }
    let go = header(ui, state);
    let active = state.active_path();
    if active != state.ui.files.last_active {
        state.ui.files.last_active = active.clone();
        state.ui.files.clicked_dir = None;
        if state.reveal_request.is_none() && state.config.tree_follow_active {
            state.reveal_request = active.clone();
        }
    }
    let row_h = ui.text_style_height(&egui::TextStyle::Body) + 4.0;
    let pitch = row_h + ui.spacing().item_spacing.y;
    focus_after_trash(ui.ctx(), state);
    let revealed = take_reveal(state);
    let mut scroll_to = follow_rows(state, pitch);
    let visible = &state.ui.files.visible;
    if let Some(r) = revealed.filter(|r| *r < visible.start || r + 1 >= visible.end) {
        scroll_to = Some((r as f32 - 3.0).max(0.0) * pitch);
    }
    let ctx = ui.ctx().clone();
    let frame = ctx.cumulative_frame_nr();
    drag_upkeep(&mut state.ui.files, &ctx, frame);
    drag_out(state, &ctx);
    let dragging = state.ui.files.drag.as_ref().is_some_and(|d| !d.cancelled)
        || state.ui.files.root_drag.is_some();
    let drag_ptr = ctx.pointer_latest_pos().filter(|_| dragging);
    let os_take = state.ui.files.takes_os_drop(&ctx);
    let (os_hover, os_dirs_only, os_drop) = ctx.input(|i| {
        let hovered: Vec<&std::path::Path> = i
            .raw
            .hovered_files
            .iter()
            .filter_map(|h| h.path.as_deref())
            .collect();
        (
            !i.raw.hovered_files.is_empty(),
            !hovered.is_empty() && hovered.iter().all(|p| p.is_dir()),
            i.raw
                .dropped_files
                .iter()
                .filter(|_| os_take)
                .map(|f| f.path().to_path_buf())
                .collect::<Vec<_>>(),
        )
    });
    let os_ptr = ctx
        .pointer_latest_pos()
        .filter(|_| os_hover || !os_drop.is_empty());
    crate::theme::clear_rows(&ctx, "files");
    let active_dir = state.ui.files.clicked_dir.clone().or_else(|| {
        active
            .as_ref()
            .and_then(|a| a.parent().map(std::path::Path::to_path_buf))
    });
    if take_focus && state.ui.files.pending_focus.is_none() {
        if let Some(p) = focus_target(state, active.as_ref()) {
            state.ui.files.pending_focus = Some((p, 4));
        }
    }
    let mut pending = state.ui.files.pending_focus.take();
    if let Some((_, left)) = pending.as_mut() {
        *left = left.saturating_sub(1);
    }
    let now = ui.input(|i| i.time);
    let dur = if crate::anim::enabled(crate::anim::Group::Tree) {
        f64::from(ui.style().animation_time)
    } else {
        0.0
    };
    if state
        .ui
        .files
        .anim
        .as_ref()
        .is_some_and(|a| now - a.t0 >= dur)
    {
        finish_close(state);
    }
    let (block, anim_arrow) = place_anim(state, &ctx, now, dur);
    let n = state.tree.rows().len();
    let mut area = egui::ScrollArea::vertical()
        .id_salt("file_tree")
        .auto_shrink(false);
    if std::mem::take(&mut state.ui.files.scroll_top) {
        scroll_to = Some(0.0);
    }
    if let Some(y) = scroll_to {
        area = area.vertical_scroll_offset(y);
    }
    let roots = state.workspace.roots.clone();
    let f = TreeFrame {
        rename_key: state
            .keymap
            .index_of("file.rename")
            .map(|i| state.keymap.hint(i).to_string())
            .unwrap_or_default(),
        n,
        row_h,
        now,
        dur,
        block,
        anim_arrow,
        root_labels: root_labels(state, &roots),
        new_dir: state
            .tree
            .focus()
            .map(PathBuf::from)
            .or_else(|| roots.first().cloned()),
        roots,
        active,
        active_dir,
        font_gen: state.ui.theme.generation,
        has_focus_dir: state.tree.focus().is_some(),
        has_clip: !state.ui.tree_clip.is_empty(),
        tree_rect: ui.available_rect_before_wrap(),
        drag_ptr,
        os_ptr,
        os_drop,
        os_dirs_only,
        sort: state.workspace.tree_sort,
        link_row: link_mark(state, &ctx),
        hide_exts: state.config.tree_hide_exts.clone(),
        ellipsis: state.config.tree_ellipsis_pct.min(100) as f32 / 100.0,
        indent: state.config.tree_indent.clamp(4, 40) as f32,
        folder_tips: state.config.tree_folder_tips,
        trust: (
            state.config.trust_remote,
            state.config.trusted_folders.clone(),
        ),
        shared: state.dirs.shared_dir(),
        #[cfg(feature = "collab")]
        collab: crate::collab::marks(state),
        #[cfg(feature = "git")]
        git_snap: iron_sheets_app_core::git::GitModule::of(state)
            .map(|g| std::sync::Arc::clone(g.snapshot())),
    };
    let mut o = TreeOut {
        go,
        pending,
        ..Default::default()
    };
    let rubber = ui.spacing().scroll.kinetic.rubber_band;
    ui.spacing_mut().scroll.kinetic.rubber_band &= scroll_to.is_none();
    let shown = area.show_viewport(ui, |ui, viewport| {
        viewport_ui(ui, viewport, state, &f, &mut o)
    });
    ui.spacing_mut().scroll.kinetic.rubber_band = rubber;
    let rows = state.tree.rows().iter().enumerate();
    let in_view = rows.skip(shown.inner.start).take(shown.inner.len());
    let in_view = in_view.filter(|(_, r)| f.block.is_none() && !r.skeleton && r.note.is_none());
    state.ui.files.in_view = in_view
        .map(|(i, r)| (i, r.depth, r.entry.path.clone()))
        .collect();
    state.ui.files.scroll_y = shown.state.clamped_offset().y;
    state.ui.files.visible = shown.inner;
    state.ui.files.os_rect = Some((f.tree_rect, frame));
    let in_text = state.ui.editor.shows_tree_ghost(frame);
    drag_end(
        &mut state.ui.files,
        &ctx,
        frame,
        o.drop_target.take(),
        in_text,
        &mut o.out,
        state.config.update_links == iron_sheets_core::config::UpdateLinks::Ask,
    );
    if let Some((path, _)) = state.ui.files.root_drag.clone() {
        if ctx.input(|i| i.pointer.primary_down()) {
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            ctx.request_repaint();
        } else {
            state.ui.files.root_drag = None;
            let from = state.workspace.roots.iter().position(|r| *r == path);
            if let (Some(from), Some(slot)) = (from, o.root_slot) {
                let to = if slot > from { slot - 1 } else { slot };
                o.out.push(Command::MoveRoot { from, to });
            }
        }
    }
    if o.reveal_active {
        state.reveal_request = f.active.clone();
    }
    state.ui.files.pending_focus = o.pending.filter(|(_, left)| *left > 0);
    if let Some(focused) = o.focused {
        key_nav(state, focused, &o.typed, now, &mut o.toggles);
    }
    for p in o.toggles {
        start_toggle(state, &p, now, dur);
        ctx.request_repaint();
    }
    apply_marks(state, &ctx, o.clear_marks, o.mark.take());
    clip(state, &ctx, o.copy.take(), o.paste.take(), &mut o.out);
    if let Some((i, e, row)) = o.trash.take() {
        let items = state.ui.files.marked.picked(&e);
        let next = row_after_trash(state.tree.rows(), i, &items);
        if let Some(c) = trash_cmd(items, &f.roots) {
            let path = e.path;
            state.ui.files.trashing = Some(Trashing { path, next, row });
            o.out.push(c);
        }
    }
    if let Some(dirs) = o.go {
        state.ui.files.marked = Marks::default();
        state.tree.set_focuses(dirs);
        state.ui.files.scroll_top = true;
    }
    if o.keyboard {
        state.ui.trees.recent = state.ui.files.salt;
    }
    if o.escape_to_editor {
        state.focus_editor = true;
    }
    if o.beside.is_some() {
        state.ui.files.open_right = o.beside;
    }
    state.commands.extend(o.out);
}

fn apply_marks(
    state: &mut AppState,
    ctx: &egui::Context,
    clear: bool,
    mark: Option<(TreeEntry, bool)>,
) {
    if clear {
        state.ui.files.marked = Marks::default();
    }
    let Some((e, range)) = mark else {
        return;
    };
    let rows = state.tree.rows();
    let files = &mut state.ui.files;
    if range {
        let a = files.anchor.get_or_insert_with(|| e.path.clone());
        files.marked.set(tree_select::range(rows, a, &e.path));
    } else {
        if files.marked.list().is_empty() {
            if let Some(r) = files.anchor.as_ref().and_then(|a| {
                rows.iter()
                    .find(|r| !r.skeleton && !r.is_root && r.entry.path == *a && *a != e.path)
            }) {
                files.marked.toggle(&r.entry);
            }
        }
        files.marked.toggle(&e);
        files.anchor = Some(e.path);
    }
    ctx.request_repaint();
}

fn clip(
    state: &mut AppState,
    ctx: &egui::Context,
    copy: Option<Vec<PathBuf>>,
    paste: Option<PathBuf>,
    out: &mut Vec<Command>,
) {
    if let Some(paths) = copy.filter(|p| !p.is_empty()) {
        let text: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
        ctx.copy_text(text.join("\n"));
        state.status.info(trn(
            "Copied {n} item: paste it into a folder of the tree",
            "Copied {n} items: paste them into a folder of the tree",
            paths.len(),
        ));
        state.ui.tree_clip = paths;
    }
    if let Some(dir) = paste {
        if state.ui.tree_clip.is_empty() {
            state.status.info(tr(
                "Nothing to paste: copy files or folders in the tree first",
            ));
        } else {
            out.push(Command::CopyInto {
                dir,
                paths: state.ui.tree_clip.clone(),
                how: CopyHow::Paste,
            });
        }
    }
}

fn dir_of(e: &TreeEntry) -> PathBuf {
    if e.is_dir {
        e.path.clone()
    } else {
        e.path
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_default()
    }
}

fn trash_cmd(items: Vec<TreeEntry>, roots: &[PathBuf]) -> Option<Command> {
    let mut paths: Vec<PathBuf> = items
        .into_iter()
        .map(|e| e.path)
        .filter(|p| !roots.contains(p))
        .collect();
    match paths.len() {
        0 => None,
        1 => paths.pop().map(|path| Command::Trash { path }),
        _ => Some(Command::TrashMany(paths)),
    }
}

fn move_cmd(items: &[TreeEntry], roots: &[PathBuf]) -> Option<Command> {
    let paths: Vec<PathBuf> = items
        .iter()
        .map(|e| e.path.clone())
        .filter(|p| !roots.contains(p))
        .collect();
    (!paths.is_empty()).then_some(Command::MoveTo(paths))
}

fn empty_workspace(ui: &mut egui::Ui, state: &mut AppState, take_focus: bool) {
    ui.add_space(8.0);
    ui.label(tr("No folders in this workspace yet."));
    let add_btn = ui.button(tr("Add folder..."));
    if take_focus {
        add_btn.request_focus();
    }
    if add_btn.clicked() {
        state.commands.push(Command::AddRootDialog);
    }
    if state
        .tabs
        .active_tab()
        .is_none_or(iron_sheets_app_core::tabs::Tab::is_blank)
    {
        return;
    }
    if ui.button(tr("Add folder by path...")).clicked() {
        state.commands.push(Command::AddRootByPath);
    }
}

fn link_mark(state: &mut AppState, ctx: &egui::Context) -> Option<PathBuf> {
    use std::hash::{Hash, Hasher};
    let frame = ctx.cumulative_frame_nr();
    let hovered = state
        .ui
        .page_popup
        .tree_hover
        .as_ref()
        .filter(|(_, f)| frame.saturating_sub(*f) <= 1)
        .map(|(h, _)| (h.note.clone(), h.from.clone()));
    let caret = || {
        let t = state
            .tabs
            .active_tab()
            .filter(|_| state.config.tree_highlight_link)?;
        let doc = state
            .docs
            .get(&t.path)
            .filter(|d| d.kind == FileKind::Markdown)?;
        let head = t.sel.primary().head;
        Some((t.id, doc.version, head, t.path.clone(), doc))
    };
    let src = match hovered {
        Some((note, from)) => Some((None, Some(note), from)),
        None => caret().map(|(id, v, head, from, doc)| (Some((id, v, head, doc)), None, from)),
    };
    let Some((at, note, from)) = src else {
        state.ui.files.link = LinkMark::default();
        return None;
    };
    let idx = state.indexer.index();
    let Some(g) = idx.try_read() else {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
        return state.ui.files.link.row.clone();
    };
    let mut h = std::hash::DefaultHasher::new();
    (&note, &from, g.generation()).hash(&mut h);
    if let Some((id, v, head, _)) = &at {
        (id, v, head).hash(&mut h);
    }
    let key = Some(h.finish());
    let m = &mut state.ui.files.link;
    if m.key != key {
        m.key = key;
        let note = note.or_else(|| {
            at.and_then(|(_, _, head, doc)| crate::editor::features::note_link_at(&doc.text, head))
        });
        let target = note.and_then(|note| {
            let from = Some(from.as_path());
            g.resolve(&note, from)
                .and_then(|id| g.get(id))
                .map(|meta| meta.path.clone())
                .or_else(|| g.resolve_file(&note, from))
        });
        if target != m.target {
            m.target = target;
            m.rows_gen = None;
        }
    }
    drop(g);
    let rows_gen = Some(state.tree.rows_gen());
    let m = &mut state.ui.files.link;
    if m.rows_gen != rows_gen {
        m.rows_gen = rows_gen;
        m.row = m
            .target
            .as_deref()
            .and_then(|t| link_row(state.tree.rows(), t));
    }
    m.row.clone()
}

fn link_row(rows: &[TreeRow], target: &Path) -> Option<PathBuf> {
    rows.iter()
        .filter(|r| !r.skeleton && target.starts_with(&r.entry.path))
        .max_by_key(|r| r.depth)
        .map(|r| r.entry.path.clone())
}

fn follow_rows(state: &mut AppState, pitch: f32) -> Option<f32> {
    let _ = state.tree.rows();
    let rows_gen = state.tree.rows_gen();
    let files = &mut state.ui.files;
    if files.marks_gen == rows_gen {
        return None;
    }
    files.marks_gen = rows_gen;
    let rows = state.tree.rows();
    files.marked.keep_shown(rows);
    if files.scroll_y <= 0.0 {
        return None;
    }
    let was = files
        .in_view
        .iter()
        .map(|(i, d, p)| ((*d, p.as_os_str()), *i));
    let was: FxHashMap<_, _> = was.collect();
    let shift = rows.iter().enumerate().filter_map(|(i, r)| {
        let was = was.get(&(r.depth, r.entry.path.as_os_str()))?;
        Some((*was, i as isize - *was as isize))
    });
    let mut shift: Vec<(usize, isize)> = shift.collect();
    shift.sort_unstable();
    let shared = |s: isize| s == 0 || shift.iter().filter(|(_, o)| *o == s).count() > 1;
    let top = shift.iter().find(|(_, s)| shared(*s)).or(shift.first());
    let shift = top?.1;
    let visible = &mut files.visible;
    *visible = visible.start.saturating_add_signed(shift)..visible.end.saturating_add_signed(shift);
    (shift != 0).then_some((files.scroll_y + shift as f32 * pitch).max(0.0))
}

fn take_reveal(state: &mut AppState) -> Option<usize> {
    if let Some(p) = state.reveal_request.take() {
        state.ui.files.pending_reveal = Some(p);
    }
    let p = state.ui.files.pending_reveal.clone()?;
    if let Some(r) = state.tree.reveal(&p) {
        state.ui.files.pending_reveal = None;
        if state
            .tree
            .rows()
            .get(r)
            .is_some_and(|row| row.entry.is_dir && row.entry.path == p)
        {
            state.ui.files.clicked_dir = Some(p.clone());
            state.ui.files.pending_focus = Some((p, 4));
        }
        return Some(r);
    } else if !state.tree.has_pending_loads() {
        state.ui.files.pending_reveal = None;
    }
    None
}

fn drag_upkeep(files: &mut FilesPanel, ctx: &egui::Context, frame: u64) {
    if let Some(o) = ctx.input(|i| i.pointer.press_origin()) {
        files.press = Some(o);
    }
    files.root_drag = files
        .root_drag
        .take()
        .filter(|(_, f)| *f + 1 >= frame)
        .map(|(p, _)| (p, frame));
    if files.root_drag.is_some()
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        files.root_drag = None;
    }
    if files
        .drag
        .as_ref()
        .is_some_and(|d| d.frame + 1 < frame && !ctx.input(|i| i.pointer.primary_down()))
    {
        files.drag = None;
    }
    if let Some(d) = files.drag.as_mut() {
        d.frame = frame;
        d.cancelled |= ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    }
}

fn drag_out(state: &mut AppState, ctx: &egui::Context) {
    let Some(d) = state
        .ui
        .files
        .drag
        .as_mut()
        .filter(|d| !d.cancelled && !d.hinted)
    else {
        return;
    };
    if !ctx.input(|i| i.pointer.primary_down()) || !crate::os_drag::outside(ctx) {
        return;
    }
    d.hinted = true;
    let (path, name) = (d.path.clone(), d.name.clone());
    match crate::os_drag::drag_out(&path) {
        Some(r) => {
            d.cancelled = true;
            ctx.stop_dragging();
            if let Err(e) = r {
                state.status.error(fill(
                    tr("Could not drag {name} out: {error}"),
                    &[("name", &name), ("error", &e)],
                ));
            }
        }
        None => state.status.info(tr(
            "Dragging out of the window is not supported here: use Copy as file in the item's menu and paste in the file manager",
        )),
    }
}

fn row_after_trash(rows: &[TreeRow], at: usize, gone: &[TreeEntry]) -> Option<PathBuf> {
    let gone: FxHashSet<&Path> = gone.iter().map(|g| g.path.as_path()).collect();
    let stays = |r: &&TreeRow| !r.skeleton && !r.entry.path.ancestors().any(|a| gone.contains(a));
    let (before, after) = rows.split_at(at);
    let next = after.iter().find(stays);
    next.or_else(|| before.iter().rev().find(stays))
        .map(|r| r.entry.path.clone())
}

fn trash_under_way(state: &AppState) -> bool {
    let trashes = |c: &Command| {
        matches!(
            c,
            Command::Trash { .. }
                | Command::TrashMany(_)
                | Command::TrashConfirmed(_)
                | Command::TrashUnsaved(_)
        )
    };
    state.dialogs.current.is_some()
        || state.has_pending_trash()
        || state.tree.has_pending_loads()
        || state.commands.iter().chain(&state.after_saves).any(trashes)
}

fn focus_after_trash(ctx: &egui::Context, state: &mut AppState) {
    let Some(t) = state.ui.files.trashing.take() else {
        return;
    };
    let clicked_away = state.dialogs.current.is_none() && ctx.input(|i| i.pointer.any_pressed());
    if clicked_away {
        return;
    }
    if trash_under_way(state) {
        state.ui.files.trashing = Some(t);
        return;
    }
    let rows = state.tree.rows();
    if rows.iter().any(|r| r.entry.path == t.path) {
        return;
    }
    let shown = |r: &&TreeRow| Some(&r.entry.path) == t.next.as_ref();
    let next = (rows.iter().find(shown)).or_else(|| rows.iter().find(|r| !r.skeleton));
    let next = next.map(|r| r.entry.path.clone());
    if ctx.memory(egui::Memory::focused).is_none_or(|f| f == t.row) {
        state.ui.files.pending_focus = next.clone().map(|p| (p, 4));
        state.reveal_request = next;
    }
}

fn focus_target(state: &mut AppState, active: Option<&PathBuf>) -> Option<PathBuf> {
    let rows = state.tree.rows();
    let has_row = |p: &PathBuf| rows.iter().any(|r| !r.skeleton && r.entry.path == *p);
    active
        .filter(|a| has_row(a))
        .cloned()
        .or_else(|| {
            state
                .ui
                .files
                .clicked_dir
                .as_ref()
                .filter(|d| has_row(d))
                .cloned()
        })
        .or_else(|| {
            rows.iter()
                .find(|r| !r.skeleton)
                .map(|r| r.entry.path.clone())
        })
}

fn place_anim(
    state: &mut AppState,
    ctx: &egui::Context,
    now: f64,
    dur: f64,
) -> (Option<Block>, Option<(PathBuf, f32)>) {
    let Some(a) = &state.ui.files.anim else {
        return (None, None);
    };
    let p = crate::anim::ease_out(((now - a.t0) / dur) as f32);
    let open = if a.opening { p } else { 1.0 - p };
    match block_of(state.tree.rows(), &a.path) {
        Some((_, 0)) if a.opening => {
            state.ui.files.anim = None;
            (None, None)
        }
        Some((i, k)) => {
            ctx.request_repaint();
            (
                Some(Block {
                    s: i + 1,
                    k,
                    shown: open * k as f32,
                    hidden: (1.0 - open) * k as f32,
                }),
                Some((a.path.clone(), open)),
            )
        }
        None => {
            finish_close(state);
            (None, None)
        }
    }
}

fn root_labels(state: &mut AppState, roots: &[PathBuf]) -> Vec<(String, String)> {
    let key = &state.ui.files.root_labels_key;
    if key.0 != roots || key.1 != state.workspace.labels {
        state.ui.files.root_labels_key = (roots.to_vec(), state.workspace.labels.clone());
        state.ui.files.root_labels = (0..roots.len())
            .map(|i| {
                let normal = state.workspace.root_label(i);
                let upper = normal.to_uppercase();
                (normal, upper)
            })
            .collect();
    }
    state.ui.files.root_labels.clone()
}

fn viewport_ui(
    ui: &mut egui::Ui,
    viewport: egui::Rect,
    state: &mut AppState,
    f: &TreeFrame,
    o: &mut TreeOut,
) -> std::ops::Range<usize> {
    let bg = ui.interact(
        f.tree_rect,
        salted(Id::NULL.with("tree_empty"), state.ui.files.salt),
        Sense::CLICK,
    );
    let (n, block) = (f.n, f.block.as_ref());
    let pitch = f.row_h + ui.spacing().item_spacing.y;
    let hidden = block.map_or(0.0, |b| b.hidden);
    ui.set_height(((n as f32 - hidden + FREE_ROWS) * pitch - ui.spacing().item_spacing.y).max(0.0));
    let row_at = |y: f32| {
        let r = y / pitch;
        if block.is_some_and(|b| r >= b.s as f32 + b.shown) {
            r + hidden
        } else {
            r
        }
    };
    let first = (row_at(viewport.min.y).floor().max(0.0) as usize).min(n);
    let range = first..((row_at(viewport.max.y).ceil().max(0.0) as usize + 1).min(n)).max(first);
    let drag = state.ui.files.drag.as_ref().zip(f.drag_ptr);
    let ptr = drag
        .map(|(_, p)| p)
        .or(f.os_ptr)
        .filter(|p| f.tree_rect.contains(*p) || (drag.is_none() && !f.os_drop.is_empty()));
    if let Some(p) = ptr {
        let rows = state.tree.rows();
        let under = row_at(p.y - ui.max_rect().top()).floor().max(0.0) as usize;
        let row = rows.get(under);
        let empty_os = row.is_none() && drag.is_none();
        let dir = match row {
            Some(r) if r.skeleton => None,
            Some(r) if r.entry.is_dir => Some(r.entry.path.clone()),
            Some(r) => r.entry.path.parent().map(PathBuf::from),
            None => None,
        }
        .or_else(|| f.new_dir.clone().filter(|_| empty_os && !f.os_dirs_only));
        let dir = dir.filter(|dir| drag.is_none_or(|(d, _)| d.can_drop(dir)));
        let mut paths = f.os_drop.clone();
        if empty_os && !paths.is_empty() {
            let (dirs, files) = paths.into_iter().partition(|p: &PathBuf| p.is_dir());
            o.out.push(Command::DropFolders(dirs));
            paths = files;
        }
        if let Some(dir) = dir {
            if drag.is_none() && !paths.is_empty() {
                o.out.push(Command::CopyInto {
                    dir: dir.clone(),
                    paths,
                    how: CopyHow::Drop,
                });
            }
            let block = block_of(rows, &dir).map_or(0..0, |(i, k)| i..i + k + 1);
            o.drop_target = Some((dir, block));
        }
    }
    let (left, top, width) = (
        ui.max_rect().left(),
        ui.max_rect().top(),
        ui.available_width(),
    );
    let base_clip = ui.clip_rect();
    let rows_gen = Some(state.tree.rows_gen());
    let mut seen = std::mem::take(&mut state.ui.files.twins);
    let all_rows = state.tree.rows();
    if seen.0 != rows_gen || seen.1 != f.hide_exts {
        seen = (rows_gen, f.hide_exts.clone(), twins(all_rows, &f.hide_exts));
    }
    let twins = &seen.2;
    let mut skel_fill: Option<egui::Color32> = None;
    let mut shown_root = all_rows[..range.end.min(range.start + 1)]
        .iter()
        .rev()
        .find(|r| r.depth == 0)
        .map(|r| r.entry.path.as_path());
    for (local, row) in all_rows[range.clone()].iter().enumerate() {
        let i = range.start + local;
        if row.depth == 0 {
            shown_root = Some(&row.entry.path);
        }
        let in_block = block.filter(|b| i >= b.s && i < b.s + b.k);
        if in_block.is_some_and(|b| (i - b.s) as f32 >= b.shown) {
            continue;
        }
        let y = (i as f32 - block.filter(|b| i >= b.s + b.k).map_or(0.0, |b| b.hidden)) * pitch;
        let rect = egui::Rect::from_min_size(pos2(left, top + y), vec2(width, f.row_h));
        ui.set_clip_rect(in_block.map_or(base_clip, |b| {
            base_clip.intersect(egui::Rect::everything_above(
                top + (b.s as f32 + b.shown) * pitch - ui.spacing().item_spacing.y,
            ))
        }));
        if let Some(note) = &row.note {
            note_row(ui, rect, (row.depth, f.indent), note);
        } else if row.skeleton {
            let fill = *skel_fill.get_or_insert_with(|| skeleton_fill(ui, f));
            skeleton_row(ui, rect, all_rows, i, (f.row_h, f.indent), fill);
        } else {
            item_row(
                ui,
                f,
                o,
                &mut state.ui.files,
                &mut state.docs,
                (row, shown_root, twins.contains(&i)),
                i,
                rect,
            );
        }
    }
    state.ui.files.twins = seen;
    match o.tip_dir.take() {
        Some(dir)
            if state
                .ui
                .files
                .folder_tip
                .as_ref()
                .is_none_or(|t| t.0 != dir) =>
        {
            let names = state.tree.notes_in(&dir).unwrap_or_default();
            state.ui.files.folder_tip = Some((dir, names));
            ui.ctx().request_repaint();
        }
        Some(_) => {}
        None => state.ui.files.folder_tip = None,
    }
    if let Some((_, b)) = o.drop_target.as_ref().filter(|(_, b)| !b.is_empty()) {
        ui.set_clip_rect(base_clip);
        let top_y = |i: usize| {
            top + (i as f32 - block.filter(|a| i >= a.s + a.k).map_or(0.0, |a| a.hidden)) * pitch
        };
        let last = match block {
            Some(a) if (a.s + a.shown.ceil() as usize..a.s + a.k).contains(&(b.end - 1)) => {
                (a.s + a.shown.ceil() as usize).max(b.start + 1) - 1
            }
            _ => b.end - 1,
        };
        let r = egui::Rect::from_min_max(
            pos2(left, top_y(b.start)),
            pos2(left + width, top_y(last) + f.row_h),
        );
        ui.painter().rect_stroke(
            r,
            2.0,
            egui::Stroke::new(2.0, ui.visuals().selection.stroke.color),
            egui::StrokeKind::Inside,
        );
    }
    if let Some(p) = f.drag_ptr.filter(|p| f.tree_rect.x_range().contains(p.x)) {
        if p.y > f.tree_rect.bottom() - 28.0 {
            ui.scroll_with_delta(vec2(0.0, -12.0));
        } else if p.y < f.tree_rect.top() + 28.0 {
            ui.scroll_with_delta(vec2(0.0, 12.0));
        }
    }
    if let (Some(from), Some(p)) = (
        state
            .ui
            .files
            .root_drag
            .as_ref()
            .and_then(|d| f.roots.iter().position(|r| *r == d.0)),
        ui.ctx().pointer_latest_pos(),
    ) && f.tree_rect.contains(p)
    {
        let y_of = |i: usize| {
            top + (i as f32 - block.filter(|a| i >= a.s + a.k).map_or(0.0, |a| a.hidden)) * pitch
        };
        let all_rows = state.tree.rows();
        let under = row_at(p.y - top).floor().max(0.0) as usize;
        let slot = all_rows
            .get(under)
            .and_then(|r| f.roots.iter().position(|x| *x == r.entry.path))
            .map(|j| j + usize::from(p.y >= y_of(under) + f.row_h / 2.0))
            .filter(|s| *s != from && *s != from + 1);
        if let Some(slot) = slot {
            o.root_slot = Some(slot);
            let y = match f.roots.get(slot) {
                Some(r) => all_rows
                    .iter()
                    .position(|x| x.entry.path == *r)
                    .map_or(top, y_of),
                None => y_of(n),
            } - ui.spacing().item_spacing.y / 2.0;
            let y = y.max(top + 1.0);
            ui.set_clip_rect(base_clip);
            ui.painter().hline(
                left..=left + width,
                y,
                egui::Stroke::new(2.0, ui.visuals().selection.stroke.color),
            );
        }
    }
    if bg.clicked() {
        o.clear_marks = true;
    }
    bg_menu(&bg, state, f, o);
    range
}

fn root_focus_id() -> Id {
    Id::NULL.with("iron_sheets_tree_root_focus")
}

pub fn focused_row(ctx: &egui::Context) -> Option<PathBuf> {
    let (id, path) = ctx.data(|d| d.get_temp::<(Id, PathBuf)>(root_focus_id()))?;
    (ctx.memory(egui::Memory::focused) == Some(id)).then_some(path)
}

fn salted(id: Id, salt: u64) -> Id {
    if salt == 0 { id } else { id.with(salt) }
}

fn guides(ui: &egui::Ui, rect: egui::Rect, depth: u16, indent: f32) {
    let guide = ui.visuals().widgets.noninteractive.bg_stroke;
    let gap_y = ui.spacing().item_spacing.y / 2.0;
    for level in 0..depth {
        let gx = rect.left() + PAD + f32::from(level) * indent + PAD;
        ui.painter().line_segment(
            [
                pos2(gx, rect.top() - gap_y),
                pos2(gx, rect.bottom() + gap_y),
            ],
            guide,
        );
    }
}

fn note_row(
    ui: &egui::Ui,
    rect: egui::Rect,
    (depth, indent): (u16, f32),
    note: &iron_sheets_core::tree::RowNote,
) {
    guides(ui, rect, depth, indent);
    let text = match note {
        iron_sheets_core::tree::RowNote::Empty => tr("(empty)").to_string(),
        iron_sheets_core::tree::RowNote::Unreadable(e) => fill(
            tr("Can't read folder: {error}"),
            &[("error", &iron_sheets_app_core::command::error_text(e))],
        ),
    };
    let font = egui::TextStyle::Body.resolve(ui.style());
    ui.painter().text(
        pos2(
            rect.left() + PAD + f32::from(depth) * indent + CHEVRON_W,
            rect.center().y,
        ),
        egui::Align2::LEFT_CENTER,
        text,
        font,
        ui.visuals().weak_text_color(),
    );
}

fn skeleton_fill(ui: &egui::Ui, f: &TreeFrame) -> egui::Color32 {
    let base = ui.visuals().widgets.inactive.weak_bg_fill;
    let tint = ui.visuals().weak_text_color();
    let blend = if f.dur > 0.0 {
        0.14 + 0.24 * (0.5 + 0.5 * (f.now * std::f64::consts::TAU / 1.2).sin() as f32)
    } else {
        0.24
    };
    base.lerp_to_gamma(tint, blend)
}

fn skeleton_row(
    ui: &egui::Ui,
    rect: egui::Rect,
    all_rows: &[TreeRow],
    i: usize,
    (row_h, indent): (f32, f32),
    fill: egui::Color32,
) {
    const SKEL_WIDTHS: [f32; 3] = [0.58, 0.74, 0.46];
    let depth = all_rows[i].depth;
    guides(ui, rect, depth, indent);
    let skel_slot = all_rows[..i]
        .iter()
        .rev()
        .take_while(|r| r.skeleton && r.depth == depth)
        .count()
        % SKEL_WIDTHS.len();
    let bar_left = rect.left() + PAD + f32::from(depth) * indent + CHEVRON_W;
    let bar_right_limit = (rect.right() - 8.0).max(bar_left + 16.0);
    let avail_w = (bar_right_limit - bar_left).max(16.0);
    let bar_w = (avail_w * SKEL_WIDTHS[skel_slot]).max(16.0).min(avail_w);
    let bar_h = 10.5_f32.min((row_h - 4.0).max(6.0));
    let bar_rect = egui::Rect::from_center_size(
        pos2(bar_left + bar_w * 0.5, rect.center().y),
        vec2(bar_w, bar_h),
    );
    ui.painter().rect_filled(bar_rect, 3.0, fill);
}

const TIP_NOTES: usize = 20;

fn folder_tip(ui: &mut egui::Ui, names: &[String]) {
    ui.separator();
    if names.is_empty() {
        ui.weak(tr("No notes directly in this folder"));
        return;
    }
    for n in names.iter().take(TIP_NOTES) {
        ui.label(n);
    }
    if names.len() > TIP_NOTES {
        ui.weak(fill(
            tr("and {n} more"),
            &[("n", &(names.len() - TIP_NOTES).to_string())],
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn item_row(
    ui: &mut egui::Ui,
    f: &TreeFrame,
    o: &mut TreeOut,
    files: &mut FilesPanel,
    docs: &mut DocStore,
    (row, shown_root, twin): (&TreeRow, Option<&Path>, bool),
    i: usize,
    rect: egui::Rect,
) {
    let e = &row.entry;
    let id = salted(Id::NULL.with(("tree_row", &e.path, shown_root)), files.salt);
    if files.ahead.live(f.now) && ui.memory(|m| m.has_focus(id)) {
        ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space));
    }
    let resp = ui.interact(rect, id, Sense::click_and_drag());
    if o.pending.as_ref().is_some_and(|(p, _)| *p == e.path) {
        resp.request_focus();
        o.pending = None;
    }
    let root_idx = f
        .roots
        .iter()
        .position(|r| *r == e.path)
        .filter(|_| row.is_root);
    let name: &str = match root_idx {
        Some(i) => &f.root_labels[i].0,
        None => &e.name,
    };
    match root_idx {
        None => start_drag(ui.ctx(), files, &resp, rect, e, &f.roots),
        Some(_) if files.root_drag.is_none() && drag_moved(ui.ctx(), &resp, rect) => {
            files.root_drag = Some((e.path.clone(), ui.ctx().cumulative_frame_nr()));
        }
        Some(_) => {}
    }
    let selected = f.active.as_ref() == Some(&e.path)
        || (row.folder_note.is_some() && row.folder_note == f.active)
        || files.marked.has(&e.path);
    let is_active_dir = e.is_dir && f.active_dir.as_ref() == Some(&e.path);
    let (git_badge, git_dot, git_desc, is_ignored) = f.git_mark(ui, &e.path, e.is_dir);
    resp.widget_info(|| {
        WidgetInfo::selected(egui::Role::TreeItem, true, selected || is_active_dir, name)
    });
    #[cfg(feature = "collab")]
    let shared = f.collab.source(&e.path);
    #[cfg(not(feature = "collab"))]
    let shared: Option<&str> = None;
    if e.is_dir || git_desc.is_some() || shared.is_some() {
        ui.ctx().accesskit_node_builder(resp.id, |b| {
            if e.is_dir {
                b.set_expanded(row.expanded);
            }
            let desc = [
                (e.is_dir && row.folder_note.is_some()).then_some("folder note"),
                row.empty.then_some("empty folder"),
                git_desc,
                shared,
            ];
            let desc: Vec<&str> = desc.into_iter().flatten().collect();
            if !desc.is_empty() {
                b.set_description(desc.join(", "));
            }
        });
    }
    if selected {
        ui.painter()
            .rect_filled(rect, 2.0, selected_bg(ui.visuals()));
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, 2.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    if o.drop_target.as_ref().is_some_and(|(_, b)| b.contains(&i)) {
        ui.painter()
            .rect_filled(rect, 2.0, selected_bg(ui.visuals()));
    }
    if f.link_row.as_ref() == Some(&e.path) {
        ui.painter().rect_stroke(
            rect.shrink(1.0),
            2.0,
            egui::Stroke::new(1.0, ui.visuals().hyperlink_color),
            egui::StrokeKind::Inside,
        );
    }
    guides(ui, rect, row.depth, f.indent);
    focus_ring(ui, rect, &resp);
    if resp.has_focus() {
        ui.ctx()
            .data_mut(|d| d.insert_temp(root_focus_id(), (resp.id, e.path.clone())));
    }
    if resp.has_focus() {
        o.keyboard = true;
        let (key, extend) = row_keys(
            ui,
            resp.id,
            f.has_focus_dir,
            !files.marked.list().is_empty(),
            o,
        );
        let (del, copy, paste) = ui.input_mut(|i| {
            let copy = i.events.iter().any(|e| matches!(e, egui::Event::Copy));
            let paste = i
                .events
                .iter()
                .any(|e| matches!(e, egui::Event::Paste(_) | egui::Event::PasteImage(_)));
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::Delete),
                copy || i.consume_key(egui::Modifiers::COMMAND, egui::Key::C),
                paste || i.consume_key(egui::Modifiers::COMMAND, egui::Key::V),
            )
        });
        o.typed = ui.input(|i| {
            i.events
                .iter()
                .filter_map(crate::command::typed_text)
                .collect()
        });
        if del {
            o.trash = Some((i, (**e).clone(), resp.id));
        }
        if copy {
            o.copy = Some(files.marked.picked(e).into_iter().map(|e| e.path).collect());
        }
        if paste {
            o.paste = Some(dir_of(e));
        }
        o.focused = Some((
            i,
            e.path.clone(),
            row.depth,
            e.is_dir,
            row.expanded,
            key,
            extend,
        ));
    }
    if resp.hovered() {
        if e.is_dir && f.folder_tips {
            o.tip_dir = Some(e.path.clone());
        }
        resp.clone().on_hover_ui(|ui| {
            crate::theme::tip_label(ui, e.path.display().to_string());
            if let Some(d) = files
                .dates
                .hover(ui.ctx(), &e.path)
                .filter(|d| !d.is_empty())
            {
                ui.label(d);
            }
            if let Some((_, names)) = files
                .folder_tip
                .as_ref()
                .filter(|t| e.is_dir && f.folder_tips && t.0 == e.path)
            {
                folder_tip(ui, names);
            }
        });
        if !e.is_dir {
            hover_prefetch(ui.ctx(), &mut files.hover, docs, &e.path);
        }
    }
    let x = rect.left() + PAD + f32::from(row.depth) * f.indent;
    let kind = if selected || is_active_dir {
        RowKind::Active
    } else if is_ignored {
        RowKind::Dim
    } else if e.is_dir || !matches!(e.kind, FileKind::Other) {
        RowKind::Normal
    } else {
        RowKind::Dim
    };
    let color = row_text_color(ui.visuals(), kind, resp.hovered());
    crate::theme::record_row_with(ui.ctx(), "files", || e.path.display().to_string(), color);
    if e.is_dir {
        let c = pos2(x + 4.0, rect.center().y);
        let anim = f.anim_arrow.as_ref().filter(|(p, _)| *p == e.path);
        let t = anim.map_or(f32::from(u8::from(row.expanded)), |(_, t)| *t);
        let arrow_color = if is_active_dir {
            color
        } else {
            ui.visuals().weak_text_color()
        };
        if row.empty && anim.is_none() {
            ui.painter().add(egui::Shape::closed_line(
                crate::anim::chevron_points(c, crate::anim::ARROW_R, 0.0).to_vec(),
                egui::Stroke::new(1.0, arrow_color),
            ));
        } else {
            crate::anim::arrow(ui.painter(), c, t, arrow_color);
        }
    }
    let label = match root_idx {
        Some(idx) => &f.root_labels[idx].1,
        None if e.is_dir || twin => name,
        None => shown_name(name, &f.hide_exts),
    };
    let link_w = if shared.is_some() { LINK_W } else { 0.0 };
    paint_name(
        ui,
        rect.with_max_x(rect.right() - link_w),
        x,
        (label, f.ellipsis, e.is_dir && row.folder_note.is_some()),
        f.font_gen,
        color,
        (git_badge, git_dot),
    );
    #[cfg(feature = "collab")]
    {
        let dots = f.collab.dots(&e.path);
        if !dots.is_empty() {
            let at = pos2(rect.right() - 20.0 - link_w, rect.center().y);
            crate::collab::paint_dots(&ui.painter().with_clip_rect(rect), at, &dots);
        }
        if let Some(tip) = shared {
            let r = egui::Rect::from_center_size(
                pos2(rect.right() - LINK_W / 2.0 - 2.0, rect.center().y),
                egui::vec2(12.0, 12.0),
            );
            crate::collab::paint_link(ui, r, resp.id.with("shared"), tip);
        }
    }
    row_click(ui, o, files, &resp, row, (rect, f.indent));
    f.row_menu(&resp, e, root_idx, &files.marked, o);
}

fn drag_moved(ctx: &egui::Context, resp: &egui::Response, rect: egui::Rect) -> bool {
    resp.dragged_by(egui::PointerButton::Primary)
        && ctx.input(|i| {
            i.pointer
                .press_origin()
                .zip(i.pointer.latest_pos())
                .is_some_and(|(o, p)| !rect.contains(p) || o.distance(p) >= DRAG_START)
        })
}

fn start_drag(
    ctx: &egui::Context,
    files: &mut FilesPanel,
    resp: &egui::Response,
    rect: egui::Rect,
    e: &TreeEntry,
    roots: &[PathBuf],
) {
    if files.drag.is_none() && drag_moved(ctx, resp, rect) {
        let items = files.marked.picked(e);
        let lead = items
            .iter()
            .find(|m| e.path.starts_with(&m.path) && !roots.contains(&m.path))
            .unwrap_or(e)
            .clone();
        let extra = items
            .into_iter()
            .filter(|m| m.path != lead.path && !roots.contains(&m.path))
            .collect();
        files.drag = Some(Drag {
            path: lead.path,
            name: lead.name,
            extra,
            is_dir: lead.is_dir,
            cancelled: false,
            frame: ctx.cumulative_frame_nr(),
            hinted: false,
        });
    }
}

fn row_keys(
    ui: &egui::Ui,
    id: Id,
    has_focus_dir: bool,
    has_marks: bool,
    o: &mut TreeOut,
) -> (Nav, bool) {
    ui.memory_mut(|m| {
        m.set_focus_lock_filter(
            id,
            egui::EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                escape: true,
                ..Default::default()
            },
        );
    });
    ui.input_mut(|i| {
        if i.consume_key(egui::Modifiers::SHIFT, egui::Key::ArrowDown) {
            return (Nav::Down, true);
        }
        if i.consume_key(egui::Modifiers::SHIFT, egui::Key::ArrowUp) {
            return (Nav::Up, true);
        }
        let mut k = |key| i.consume_key(egui::Modifiers::NONE, key);
        let nav = if k(egui::Key::ArrowDown) {
            Nav::Down
        } else if k(egui::Key::ArrowUp) {
            Nav::Up
        } else if k(egui::Key::ArrowRight) {
            Nav::Right
        } else if k(egui::Key::ArrowLeft) {
            Nav::Left
        } else if k(egui::Key::Home) {
            Nav::Home
        } else if k(egui::Key::End) {
            Nav::End
        } else if k(egui::Key::Escape) {
            if has_marks {
                o.clear_marks = true;
            } else if has_focus_dir {
                o.go = Some(Vec::new());
            } else {
                o.escape_to_editor = true;
            }
            Nav::None
        } else {
            Nav::None
        };
        (nav, false)
    })
}

const DATES_CACHED: usize = 64;

type DatesMsg = (PathBuf, String);

#[derive(Default)]
struct RowDates {
    cache: std::collections::VecDeque<DatesMsg>,
    hovered: Option<(PathBuf, u64)>,
    chan: Option<(
        std::sync::mpsc::Sender<DatesMsg>,
        std::sync::mpsc::Receiver<DatesMsg>,
    )>,
}

impl RowDates {
    fn hover(&mut self, ctx: &egui::Context, path: &Path) -> Option<&str> {
        let (tx, rx) = self.chan.get_or_insert_with(std::sync::mpsc::channel);
        while let Ok((p, text)) = rx.try_recv() {
            self.cache.retain(|(q, _)| *q != p);
            if self.cache.len() >= DATES_CACHED {
                self.cache.pop_front();
            }
            self.cache.push_back((p, text));
        }
        let frame = ctx.cumulative_frame_nr();
        let entered = !self
            .hovered
            .as_ref()
            .is_some_and(|(p, f)| p == path && frame <= f + 1);
        self.hovered = Some((path.to_path_buf(), frame));
        if entered {
            let (tx, p) = (tx.clone(), path.to_path_buf());
            let _ = std::thread::Builder::new()
                .name("iron-sheets-row-dates".into())
                .spawn(move || {
                    let meta = std::fs::metadata(&p).ok();
                    let text = dates_text(
                        meta.as_ref().and_then(|m| m.created().ok()),
                        meta.as_ref().and_then(|m| m.modified().ok()),
                        &chrono::Local,
                    );
                    let _ = tx.send((p, text));
                });
        }
        let found = self.cache.iter().find(|(p, _)| p == path);
        if found.is_none() || entered {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
        found.map(|(_, t)| t.as_str())
    }
}

fn dates_text<Tz: chrono::TimeZone>(
    created: Option<std::time::SystemTime>,
    modified: Option<std::time::SystemTime>,
    tz: &Tz,
) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let stamp = |t: std::time::SystemTime| {
        chrono::DateTime::<chrono::Utc>::from(t)
            .with_timezone(tz)
            .format("%Y-%m-%d %H:%M")
            .to_string()
    };
    [
        (created, tr("Created: {date}")),
        (modified, tr("Modified: {date}")),
    ]
    .into_iter()
    .filter_map(|(t, label)| t.map(|t| fill(label, &[("date", &stamp(t))])))
    .collect::<Vec<_>>()
    .join("\n")
}

fn hover_prefetch(
    ctx: &egui::Context,
    hover: &mut Option<(PathBuf, std::time::Instant)>,
    docs: &mut DocStore,
    path: &Path,
) {
    match hover {
        Some((p, since)) if p.as_path() == path => {
            if since.elapsed() >= HOVER_PREFETCH {
                if docs.get(path).is_none() {
                    docs.prefetch.request(path);
                }
            } else {
                ctx.request_repaint_after(HOVER_PREFETCH.saturating_sub(since.elapsed()));
            }
        }
        _ => {
            *hover = Some((path.to_path_buf(), std::time::Instant::now()));
            ctx.request_repaint_after(HOVER_PREFETCH);
        }
    }
}

pub(crate) fn shown_name<'a>(name: &'a str, hide: &[String]) -> &'a str {
    match name.rsplit_once('.') {
        Some((stem, ext))
            if !stem.is_empty()
                && hide
                    .iter()
                    .any(|h| h.trim().trim_start_matches('.').eq_ignore_ascii_case(ext)) =>
        {
            stem
        }
        _ => name,
    }
}

fn twins(rows: &[TreeRow], hide: &[String]) -> FxHashSet<usize> {
    let mut out = FxHashSet::default();
    if hide.is_empty() {
        return out;
    }
    let mut first: FxHashMap<(usize, &str), usize> = FxHashMap::default();
    first.reserve(rows.len());
    let mut folders: Vec<usize> = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        folders.truncate(usize::from(r.depth));
        if r.entry.is_dir {
            folders.push(i);
            continue;
        }
        let shown = shown_name(&r.entry.name, hide);
        if shown.is_empty() {
            continue;
        }
        let folder = folders.last().copied().unwrap_or_default();
        if let Some(&other) = first.get(&(folder, shown)) {
            out.extend([other, i]);
        } else {
            first.insert((folder, shown), i);
        }
    }
    out
}

fn paint_name(
    ui: &egui::Ui,
    rect: egui::Rect,
    x: f32,
    (name, ellipsis, underline): (&str, f32, bool),
    font_gen: u64,
    color: egui::Color32,
    (git_badge, git_dot): (Option<(&str, egui::Color32)>, Option<egui::Color32>),
) {
    let cy = rect.center().y;
    let font = egui::TextStyle::Body.resolve(ui.style());
    const BADGE_W: f32 = 16.0;
    let has_badge = git_badge.is_some() || git_dot.is_some();
    let max_w =
        (rect.right() - (x + CHEVRON_W) - 4.0 - if has_badge { BADGE_W } else { 0.0 }).max(16.0);
    let measure = |s: &str| {
        ui.painter()
            .layout_no_wrap(s.to_string(), font.clone(), egui::Color32::WHITE)
            .size()
            .x
    };
    let label = crate::elide::elide_cached(name, max_w, ellipsis, font_gen, measure);
    let painter = ui.painter().with_clip_rect(rect);
    let r = painter.text(
        pos2(x + CHEVRON_W, cy),
        egui::Align2::LEFT_CENTER,
        &*label,
        font.clone(),
        color,
    );
    if underline {
        let y = painter.round_to_pixel_center(r.bottom() - 1.0);
        painter.hline(
            r.x_range(),
            y,
            egui::Stroke::new(1.0, color.gamma_multiply(0.7)),
        );
    }
    if let Some((sym, col)) = git_badge {
        painter.text(
            pos2(rect.right() - 6.0, cy),
            egui::Align2::RIGHT_CENTER,
            sym,
            font,
            col,
        );
    } else if let Some(col) = git_dot {
        painter.circle_filled(pos2(rect.right() - 9.0, cy), 3.0, col);
    }
}

fn row_click(
    ui: &egui::Ui,
    o: &mut TreeOut,
    files: &mut FilesPanel,
    resp: &egui::Response,
    row: &TreeRow,
    (rect, indent): (egui::Rect, f32),
) {
    let (e, ctx) = (&row.entry, ui.ctx());
    let x = rect.left() + PAD + f32::from(row.depth) * indent;
    let (cmd, shift) = ui.input(|i| (i.modifiers.command, i.modifiers.shift));
    let released_here = || {
        let (press, p) = (files.press, ctx.input(|i| i.pointer.latest_pos()));
        files.drag.is_none()
            && press
                .zip(p)
                .is_some_and(|(o, p)| rect.contains(p) && o.distance(p) < DRAG_START)
    };
    let clicked =
        resp.clicked() || (resp.drag_stopped_by(egui::PointerButton::Primary) && released_here());
    if clicked {
        resp.request_focus();
        files.ahead.text.clear();
    }
    let enter = clicked && resp.has_focus() && ctx.input(|i| i.key_pressed(egui::Key::Enter));
    let new_tab = (cmd && enter) || resp.middle_clicked();
    if clicked && !enter && (cmd || shift) {
        o.mark = Some(((**e).clone(), shift));
        return;
    }
    if clicked && !enter {
        o.clear_marks = true;
        files.anchor = Some(e.path.clone());
    }
    if enter && files.marked.has(&e.path) && files.marked.list().iter().any(|m| !m.is_dir) {
        o.out.extend(
            files
                .marked
                .list()
                .iter()
                .filter(|m| !m.is_dir)
                .map(|m| Command::OpenPath {
                    path: m.path.clone(),
                    new_tab: true,
                    line: None,
                }),
        );
        return;
    }
    if clicked || resp.middle_clicked() {
        let on_name = resp
            .interact_pointer_pos()
            .is_some_and(|p| p.x >= x + CHEVRON_W);
        if let (Some(note), true) = (&row.folder_note, enter || on_name) {
            o.out.push(Command::OpenPath {
                path: note.clone(),
                new_tab,
                line: None,
            });
        } else if e.is_dir {
            if resp.middle_clicked() {
                o.go = Some(vec![e.path.clone()]);
            } else if clicked {
                o.toggles.push(e.path.clone());
                files.clicked_dir = Some(e.path.clone());
            }
        } else {
            o.out.push(Command::OpenPath {
                path: e.path.clone(),
                new_tab,
                line: None,
            });
        }
    }
}

fn bg_menu(bg: &egui::Response, state: &AppState, f: &TreeFrame, o: &mut TreeOut) {
    crate::anim::context_menu(bg, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
        if ui
            .add(
                egui::Button::new(tr("New note")).shortcut_text(
                    state
                        .keymap
                        .index_of("file.new_note")
                        .map(|i| state.keymap.hint(i))
                        .unwrap_or_default(),
                ),
            )
            .clicked()
        {
            o.out.push(Command::NewNote {
                dir: f.new_dir.clone(),
            });
            ui.close();
        }
        if ui.button(tr("New folder")).clicked() {
            o.out.push(Command::NewFolder {
                parent: f.new_dir.clone(),
            });
            ui.close();
        }
        if let Some(dir) = f.new_dir.clone() {
            if ui.add_enabled(f.has_clip, paste_button(ui)).clicked() {
                o.paste = Some(dir);
                ui.close();
            }
        }
        if ui.button(tr("Add folder to workspace...")).clicked() {
            o.out.push(Command::AddRootDialog);
            ui.close();
        }
        ui.menu_button(tr("Sort"), |ui| sort_items(ui, f.sort, &mut o.out));
        if ui.button(tr("Collapse all")).clicked() {
            o.out.push(Command::CollapseTree);
            ui.close();
        }
        if f.active.is_some() && ui.button(tr("Reveal active note")).clicked() {
            o.reveal_active = true;
            ui.close();
        }
    });
}

fn item(ui: &mut egui::Ui, o: &mut TreeOut, text: &str, c: Command) -> egui::Response {
    let r = ui.button(text);
    if r.clicked() {
        o.out.push(c);
        ui.close();
    }
    r
}

fn paste_button(ui: &egui::Ui) -> egui::Button<'static> {
    egui::Button::new(tr("Paste")).shortcut_text(ui.ctx().format_shortcut(
        &egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::V),
    ))
}

fn drag_end(
    files: &mut FilesPanel,
    ctx: &egui::Context,
    frame: u64,
    drop_target: Option<(PathBuf, std::ops::Range<usize>)>,
    in_text: bool,
    out: &mut Vec<Command>,
    links_ask: bool,
) {
    if files.drag.is_none() {
        return;
    }
    if ctx.input(|i| i.pointer.primary_down()) {
        ctx.request_repaint();
        files.name_tag = !in_text;
        if let Some(d) = files.drag.as_ref().filter(|d| !d.cancelled) {
            let name = match d.extra.len() {
                0 => d.name.clone(),
                n => format!("{} +{n}", d.name),
            };
            drag_ghost(
                ctx,
                (!in_text).then_some(name.as_str()),
                drop_target.is_some() || files.accepted + 1 == frame,
            );
        }
    } else if let Some(d) = files.drag.take() {
        match (d.cancelled, drop_target) {
            (false, Some((dir, _))) => {
                let links = (links_ask && !d.extra.is_empty()).then_some(true);
                let moves = iron_sheets_app_core::sidebar::moves::drop_moves;
                out.extend(moves(d.items(), &dir, links));
            }
            (false, None) if !d.is_dir => {
                files.released = ctx.pointer_latest_pos().map(|p| (d.path, p, frame));
            }
            _ => {}
        }
    }
}

fn key_nav(
    state: &mut AppState,
    (idx, path, depth, is_dir, mut expanded, key, extend): Focused,
    typed: &str,
    now: f64,
    toggles: &mut Vec<PathBuf>,
) {
    let rows = state.tree.rows();
    let closing = state
        .ui
        .files
        .anim
        .as_ref()
        .filter(|a| !a.opening)
        .and_then(|a| block_of(rows, &a.path));
    if closing.is_some_and(|(i, _)| i == idx) {
        expanded = false;
    }
    let skip = |t: usize| match closing {
        Some((i, k)) if t > i && t <= i + k => {
            if t > idx {
                (i + k + 1 < rows.len()).then_some(i + k + 1)
            } else {
                Some(i)
            }
        }
        _ => Some(t),
    };
    let roots = &state.workspace.roots;
    let files = &mut state.ui.files;
    if key != Nav::None {
        files.ahead.text.clear();
    }
    let target = match key {
        Nav::None if typed.is_empty() => None,
        Nav::None => {
            files.ahead.push(typed, now);
            let labels = &files.root_labels;
            files.ahead.find(rows.len(), idx, |k| {
                let r = &rows[k];
                let hidden = closing.is_some_and(|(i, n)| k > i && k <= i + n);
                if r.skeleton || r.note.is_some() || hidden {
                    return None;
                }
                let root = roots.iter().position(|p| r.is_root && *p == r.entry.path);
                Some(match root.and_then(|i| labels.get(i)) {
                    Some(label) => &label.0,
                    None => &r.entry.name,
                })
            })
        }
        Nav::Down => (idx + 1..rows.len()).find(|&k| !rows[k].skeleton),
        Nav::Up => (0..idx).rev().find(|&k| !rows[k].skeleton),
        Nav::Home => (0..rows.len()).find(|&k| !rows[k].skeleton),
        Nav::End => (0..rows.len()).rev().find(|&k| !rows[k].skeleton),
        Nav::Right if is_dir && !expanded => {
            toggles.push(path.clone());
            None
        }
        Nav::Right => (is_dir
            && idx + 1 < rows.len()
            && rows[idx + 1].depth > depth
            && !rows[idx + 1].skeleton)
            .then_some(idx + 1),
        Nav::Left if is_dir && expanded => {
            toggles.push(path.clone());
            None
        }
        Nav::Left => rows[..idx]
            .iter()
            .rposition(|r| !r.skeleton && r.depth < depth),
    };
    if let Some(t) = target
        .and_then(skip)
        .and_then(|t| rows.get(t))
        .map(|r| r.entry.path.clone())
    {
        let files = &mut state.ui.files;
        if extend {
            let a = files.anchor.get_or_insert(path);
            files.marked.set(tree_select::range(rows, a, &t));
        } else {
            files.anchor = Some(t.clone());
            files.marked = Marks::default();
        }
        files.pending_focus = Some((t.clone(), 4));
        state.reveal_request = Some(t);
    }
}

fn drag_ghost(ctx: &egui::Context, name: Option<&str>, can_drop: bool) {
    ctx.set_cursor_icon(if can_drop {
        egui::CursorIcon::Grabbing
    } else {
        egui::CursorIcon::NoDrop
    });
    let (Some(p), Some(name)) = (ctx.pointer_latest_pos(), name) else {
        return;
    };
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        Id::NULL.with("tree_drag_ghost"),
    ));
    let v = ctx.global_style().visuals.clone();
    let galley = painter.layout_no_wrap(
        name.to_string(),
        egui::TextStyle::Body.resolve(&ctx.global_style()),
        v.text_color(),
    );
    let r = egui::Rect::from_min_size(p + vec2(14.0, 10.0), galley.size() + vec2(16.0, 6.0));
    painter.rect_filled(
        r.translate(vec2(1.5, 2.5)),
        4.0,
        egui::Color32::from_black_alpha(60),
    );
    painter.rect_filled(r, 4.0, v.widgets.hovered.weak_bg_fill);
    painter.rect_stroke(
        r,
        4.0,
        egui::Stroke::new(1.0, v.selection.stroke.color),
        egui::StrokeKind::Inside,
    );
    painter.galley(r.min + vec2(8.0, 3.0), galley, v.text_color());
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Nav {
    None,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
}

fn sort_label(s: TreeSort) -> &'static str {
    match (s.key, s.desc) {
        (SortKey::Name, false) => tr("Name, asc."),
        (SortKey::Name, true) => tr("Name, desc."),
        (SortKey::Modified, false) => tr("Modified, asc."),
        (SortKey::Modified, true) => tr("Modified, desc."),
        (SortKey::Created, false) => tr("Created, asc."),
        (SortKey::Created, true) => tr("Created, desc."),
    }
}

fn sort_items(ui: &mut egui::Ui, sort: TreeSort, out: &mut Vec<Command>) {
    ui.weak(tr("Sort by"));
    for (key, label) in [
        (SortKey::Name, tr("Name")),
        (SortKey::Modified, tr("Date modified")),
        (SortKey::Created, tr("Date created")),
    ] {
        if ui.radio(sort.key == key, label).clicked() {
            out.push(Command::SetTreeSort(TreeSort { key, ..sort }));
        }
    }
    ui.separator();
    ui.weak(tr("Order"));
    for (desc, label) in [(false, tr("Ascending")), (true, tr("Descending"))] {
        if ui.radio(sort.desc == desc, label).clicked() {
            out.push(Command::SetTreeSort(TreeSort { desc, ..sort }));
        }
    }
}

fn header(ui: &mut egui::Ui, state: &mut AppState) -> Option<Vec<PathBuf>> {
    let mut go = None;
    let sort = state.workspace.tree_sort;
    ui.horizontal(|ui| {
        crate::anim::icon_menu(
            ui,
            Id::NULL.with("tree_sort_menu"),
            crate::icons::Icon::Sort,
            sort_label(sort),
            egui::PopupCloseBehavior::CloseOnClickOutside,
            |ui| sort_items(ui, sort, &mut state.commands),
        )
        .0
        .on_hover_ui(|ui| {
            ui.label(fill(tr("Sort: {order}"), &[("order", sort_label(sort))]));
        });
        if crate::icons::button(
            ui,
            crate::icons::Icon::Minus,
            tr("Collapse all folders in the file tree"),
        )
        .clicked()
        {
            state.commands.push(Command::CollapseTree);
        }
        let ix = state.indexer.status();
        if ix.scanning {
            ui.weak(trn(
                "Indexing\u{2026} {n} note",
                "Indexing\u{2026} {n} notes",
                ix.notes as usize,
            ));
        }
    });
    let focuses = state.tree.focuses().to_vec();
    for (k, focus) in focuses.iter().enumerate() {
        let Some(root) = state.workspace.root_of(focus) else {
            return Some(Vec::new());
        };
        let swap = |to: Option<PathBuf>| -> Vec<PathBuf> {
            let mut v = focuses.clone();
            v.remove(k);
            if let Some(t) = to {
                v.insert(k, t);
            }
            v
        };
        let base = state.workspace.roots[root].clone();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let tip = if focuses.len() == 1 {
                tr("Show the whole tree (Esc)")
            } else {
                tr("Stop showing this folder")
            };
            if crate::icons::button(ui, crate::icons::Icon::Close, tip).clicked() {
                go = Some(swap(None));
            }
            let mut at = base.clone();
            let rel = focus
                .strip_prefix(&base)
                .unwrap_or(focus)
                .components()
                .count();
            for i in 0..=rel {
                if i > 0 {
                    ui.weak(">");
                    if let Some(c) = focus
                        .strip_prefix(&base)
                        .ok()
                        .and_then(|r| r.components().nth(i - 1))
                    {
                        at.push(c);
                    }
                }
                let name = if i == 0 {
                    state.workspace.root_label(root)
                } else {
                    at.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                };
                if i == rel {
                    ui.strong(name);
                } else if ui.link(name).clicked() {
                    go = Some(if i == 0 && focuses.len() == 1 {
                        Vec::new()
                    } else {
                        swap(Some(at.clone()))
                    });
                }
            }
        });
    }
    ui.separator();
    go
}

type GitMark = (
    Option<(&'static str, egui::Color32)>,
    Option<egui::Color32>,
    Option<&'static str>,
    bool,
);

impl TreeFrame {
    fn row_menu(
        &self,
        resp: &egui::Response,
        e: &TreeEntry,
        root_idx: Option<usize>,
        marked: &Marks,
        o: &mut TreeOut,
    ) {
        let dir_for_new = dir_of(e);
        crate::anim::context_menu(resp, egui::PopupCloseBehavior::CloseOnClick, |ui| {
            let items = marked.picked(e);
            let mut extra: Vec<Command> = Vec::new();
            let open_external = |ui: &mut egui::Ui, o: &mut TreeOut| {
                if ui.button(tr("Open in default app")).clicked() {
                    o.out.push(Command::OpenExternal(e.path.clone()));
                    ui.close();
                }
            };
            if !e.is_dir {
                item(
                    ui,
                    o,
                    tr("Open in new tab"),
                    Command::OpenPath {
                        path: e.path.clone(),
                        new_tab: true,
                        line: None,
                    },
                );
                if ui.button(tr("Open to the right")).clicked() {
                    o.out.push(Command::OpenPath {
                        path: e.path.clone(),
                        new_tab: true,
                        line: None,
                    });
                    o.beside = Some(e.path.clone());
                    ui.close();
                }
                open_external(ui, o);
                ui.separator();
            }
            let new_items = |ui: &mut egui::Ui, o: &mut TreeOut| {
                for (label, c) in [
                    (
                        tr("New note here..."),
                        Command::NewNote {
                            dir: Some(dir_for_new.clone()),
                        },
                    ),
                    (
                        tr("New folder here..."),
                        Command::NewFolder {
                            parent: Some(dir_for_new.clone()),
                        },
                    ),
                ] {
                    if ui.button(label).clicked() {
                        o.out.push(c);
                        ui.close();
                    }
                }
            };
            if e.is_dir {
                new_items(ui, o);
                ui.separator();
            }
            let rename = egui::Button::new(tr("Rename...")).shortcut_text(self.rename_key.as_str());
            let r = ui.add(rename);
            if r.clicked() {
                o.out.push(match root_idx {
                    None => Command::Rename {
                        path: e.path.clone(),
                    },
                    Some(i) => Command::RenameRoot(i),
                });
                ui.close();
            }
            if root_idx.is_some() {
                r.on_hover_text(tr("Renames it in the workspace only, not on disk"));
            }
            if let Some(c) = move_cmd(&items, &self.roots) {
                item(ui, o, tr("Move to folder..."), c);
            }
            let copy = egui::Button::new(match items.len() {
                1 => tr("Copy").to_string(),
                n => trn("Copy {n} item", "Copy {n} items", n),
            })
            .shortcut_text(ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                egui::Key::C,
            )));
            if ui.add(copy).clicked() {
                o.copy = Some(items.iter().map(|m| m.path.clone()).collect());
                ui.close();
            }
            if ui.add_enabled(self.has_clip, paste_button(ui)).clicked() {
                o.paste = Some(dir_for_new.clone());
                ui.close();
            }
            if !e.is_dir && items.len() == 1 {
                item(ui, o, tr("Duplicate"), Command::Duplicate(e.path.clone()));
            }
            ui.menu_button(tr("Copy as"), |ui| {
                item(ui, o, tr("Path"), Command::CopyPath(e.path.clone()));
                if !e.is_dir {
                    item(
                        ui,
                        o,
                        tr("iron-sheets link"),
                        Command::CopyAppLink {
                            path: e.path.clone(),
                            at_caret: false,
                        },
                    );
                }
                item(
                    ui,
                    o,
                    tr("File (for other apps)"),
                    Command::CopyAsFile(e.path.clone()),
                );
            });
            ui.separator();
            if !e.is_dir {
                new_items(ui, o);
                ui.separator();
            }
            if e.is_dir {
                if ui.button(tr("Show only this folder")).clicked() {
                    o.go = Some(vec![e.path.clone()]);
                    ui.close();
                }
                let dirs: Vec<PathBuf> = items
                    .iter()
                    .filter(|m| m.is_dir)
                    .map(|m| m.path.clone())
                    .collect();
                if dirs.len() > 1
                    && ui
                        .button(fill(
                            tr("Show only these {n} folders"),
                            &[("n", &dirs.len().to_string())],
                        ))
                        .on_hover_text(tr("Ctrl+click folders to pick them"))
                        .clicked()
                {
                    o.go = Some(dirs);
                    ui.close();
                }
                if root_idx.is_none() {
                    ui.menu_button(tr("In this workspace"), |ui| {
                        if ui
                            .button(tr("Hide from tree (still indexed)"))
                            .on_hover_text(tr("Hide from tree and quick open; links still work"))
                            .clicked()
                        {
                            o.out.push(Command::HideFolder(e.path.clone()));
                            ui.close();
                        }
                        if ui
                            .button(tr("Exclude (not indexed or searched)"))
                            .on_hover_text(tr("Left out of the tree, the index, links and search"))
                            .clicked()
                        {
                            o.out.push(Command::ExcludeFolder(e.path.clone()));
                            ui.close();
                        }
                        if !self.roots.contains(&e.path)
                            && ui
                                .button(tr("Make it a workspace folder"))
                                .on_hover_text(tr(
                                    "Adds this folder to the workspace as its own root",
                                ))
                                .clicked()
                        {
                            o.out.push(Command::AddRoot(e.path.clone()));
                            ui.close();
                        }
                    });
                }
                if !self.trust.0 && !by_others(&self.shared, &e.path) {
                    self.trust_item(ui, &e.path, o);
                }
                if let Some(i) = root_idx.filter(|i| *i > 0) {
                    if ui.button(tr("Move up")).clicked() {
                        o.out.push(Command::MoveRoot { from: i, to: i - 1 });
                        ui.close();
                    }
                }
                if let Some(i) = root_idx.filter(|i| i + 1 < self.roots.len()) {
                    if ui.button(tr("Move down")).clicked() {
                        o.out.push(Command::MoveRoot { from: i, to: i + 1 });
                        ui.close();
                    }
                }
                ui.separator();
            }
            if ui.button(tr("Reveal in file manager")).clicked() {
                o.out.push(Command::RevealInFileManager(e.path.clone()));
                ui.close();
            }
            if e.is_dir {
                open_external(ui, o);
            }
            #[cfg(feature = "git")]
            if !e.is_dir
                && self
                    .git_snap
                    .as_ref()
                    .is_some_and(|g| g.repo_for_path(&e.path).is_some())
                && ui.button(tr("Git: file history")).clicked()
            {
                o.out.push(Command::Module {
                    id: "git.history",
                    path: e.path.clone(),
                    arg: String::new(),
                });
                ui.close();
            }
            #[cfg(feature = "collab")]
            crate::collab::share_items(
                ui,
                &self.collab,
                (&e.path, e.is_dir),
                tr("Share..."),
                &mut extra,
            );
            if let Some(c) = trash_cmd(items, &self.roots) {
                let text = match &c {
                    Command::TrashMany(p) => {
                        trn("Move {n} item to trash", "Move {n} items to trash", p.len())
                    }
                    _ => tr("Move to trash").to_string(),
                };
                ui.separator();
                let b = egui::Button::new(text).shortcut_text(ui.ctx().format_shortcut(
                    &egui::KeyboardShortcut::new(egui::Modifiers::NONE, egui::Key::Delete),
                ));
                if ui.add(b).clicked() {
                    o.out.push(c);
                    ui.close();
                }
            }
            if root_idx.is_some() {
                ui.separator();
                if ui
                    .button(tr("Remove from workspace (files stay on disk)"))
                    .clicked()
                {
                    o.out.push(Command::RemoveRoot(e.path.clone()));
                    ui.close();
                }
            }
            o.out.append(&mut extra);
        });
    }

    fn trust_item(&self, ui: &mut egui::Ui, path: &Path, o: &mut TreeOut) {
        match iron_sheets_core::config::trusted_by(&self.trust.1, path) {
            Some(f)
                if iron_sheets_core::config::trusted_folder_matches(
                    &path.to_string_lossy(),
                    f,
                    cfg!(windows),
                ) =>
            {
                item(
                    ui,
                    o,
                    tr("Stop trusting remote content"),
                    Command::TrustRemote {
                        dir: path.to_path_buf(),
                        on: false,
                    },
                );
            }
            Some(f) => {
                let parent = Path::new(f.trim())
                    .file_name()
                    .map_or_else(|| f.to_string(), |n| n.to_string_lossy().into_owned());
                ui.add_enabled(
                    false,
                    egui::Button::new(fill(tr("Trusted through {folder}"), &[("folder", &parent)])),
                )
                .on_disabled_hover_text(f);
            }
            None => {
                item(
                    ui,
                    o,
                    tr("Trust remote content in this folder"),
                    Command::TrustRemote {
                        dir: path.to_path_buf(),
                        on: true,
                    },
                )
                .on_hover_text(tr("Open embedded pages here without asking"));
            }
        }
    }

    #[cfg(feature = "git")]
    fn git_mark(&self, ui: &egui::Ui, path: &Path, is_dir: bool) -> GitMark {
        use iron_sheets_app_core::git::GitFileStatus as S;
        let git_green = crate::theme::git_green(ui.visuals());
        let status = self.git_snap.as_ref().and_then(|s| s.status_of(path));
        let (badge, dot, desc) = match (is_dir, status) {
            (false, Some(S::Modified)) => (
                Some(("M", ui.visuals().warn_fg_color)),
                None,
                Some("modified"),
            ),
            (false, Some(S::Added)) => (Some(("A", git_green)), None, Some("added")),
            (false, Some(S::Untracked)) => (Some(("?", git_green)), None, Some("untracked")),
            (false, Some(S::Deleted)) => (
                Some(("D", ui.visuals().error_fg_color)),
                None,
                Some("deleted"),
            ),
            (false, Some(S::Conflict)) => (
                Some(("U", ui.visuals().error_fg_color)),
                None,
                Some("conflict"),
            ),
            (true, Some(S::Conflict)) => (
                Some(("U", ui.visuals().error_fg_color)),
                None,
                Some("conflict"),
            ),
            (true, Some(S::Modified | S::Added | S::Deleted | S::Untracked)) => {
                (None, Some(ui.visuals().warn_fg_color), Some("dirty"))
            }
            (_, Some(S::Ignored)) => (None, None, Some("ignored")),
            _ => (None, None, None),
        };
        (badge, dot, desc, status == Some(S::Ignored))
    }

    #[cfg(not(feature = "git"))]
    fn git_mark(&self, _: &egui::Ui, _: &Path, _: bool) -> GitMark {
        (None, None, None, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(path: &str, depth: u16, is_dir: bool, skeleton: bool) -> TreeRow {
        TreeRow {
            depth,
            entry: TreeEntry {
                name: path.rsplit('/').next().unwrap_or_default().to_string(),
                path: PathBuf::from(path),
                is_dir,
                kind: FileKind::from_path(Path::new(path)),
            }
            .into(),
            expanded: false,
            is_root: depth == 0,
            skeleton,
            note: None,
            folder_note: None,
            empty: false,
        }
    }

    #[test]
    fn row_dates_are_read_off_the_ui_thread_and_cached_per_path() {
        let a = std::env::current_exe().unwrap();
        let ctx = egui::Context::default();
        let mut d = RowDates::default();
        let wait = |d: &mut RowDates, done: &dyn Fn(&RowDates) -> bool| {
            let t0 = std::time::Instant::now();
            while !done(d) {
                assert!(t0.elapsed().as_secs() < 30);
                std::thread::sleep(std::time::Duration::from_millis(2));
                let _ = d.hover(&ctx, &a);
            }
        };
        assert_eq!(
            d.hover(&ctx, &a),
            None,
            "the path alone until the dates arrive"
        );
        wait(&mut d, &|d| !d.cache.is_empty());
        assert!(d.hover(&ctx, &a).is_some_and(|t| t.contains("Modified: ")));
        for i in 0..DATES_CACHED + 5 {
            let _ = d.hover(&ctx, &a.with_file_name(format!("missing-{i}")));
        }
        wait(&mut d, &|d| d.cache.len() == DATES_CACHED);
        std::thread::sleep(std::time::Duration::from_millis(100));
        let _ = d.hover(&ctx, &a);
        assert_eq!(d.cache.len(), DATES_CACHED, "bounded");
    }

    #[test]
    fn dates_show_created_and_modified_or_only_what_exists() {
        let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        let later = t + std::time::Duration::from_secs(3600);
        assert_eq!(
            dates_text(Some(t), Some(later), &chrono::Utc),
            "Created: 2023-11-14 22:13\nModified: 2023-11-14 23:13"
        );
        assert_eq!(
            dates_text(None, Some(later), &chrono::Utc),
            "Modified: 2023-11-14 23:13"
        );
        assert_eq!(dates_text(None, None, &chrono::Utc), "");
    }

    #[test]
    fn shown_name_drops_listed_extensions_only() {
        let hide = ["md".to_string(), " .TYP ".to_string()];
        assert_eq!(shown_name("note.md", &hide), "note");
        assert_eq!(shown_name("a.b.typ", &hide), "a.b");
        assert_eq!(shown_name("pic.png", &hide), "pic.png");
        assert_eq!(shown_name(".md", &hide), ".md");
        assert_eq!(shown_name("README", &hide), "README");
        assert_eq!(shown_name("note.md", &[]), "note.md");
    }

    #[test]
    fn rows_that_would_read_the_same_keep_their_extension() {
        let rows = [
            row("/r", 0, true, false),
            row("/r/paper", 1, true, false),
            row("/r/paper.md", 1, false, false),
            row("/r/paper.pdf", 1, false, false),
            row("/r/paper.typ", 1, false, false),
            row("/r/plan.md", 1, false, false),
        ];
        let hide = ["md".to_string(), "typ".to_string()];
        let twins = |rows: &[TreeRow]| {
            let mut v: Vec<usize> = twins(rows, &hide).into_iter().collect();
            v.sort_unstable();
            v
        };
        assert_eq!(twins(&rows), [2, 4]);
        let by_date = [
            row("/r", 0, true, false),
            row("/r/paper.md", 1, false, false),
            row("/r/sub", 1, true, false),
            row("/r/sub/paper.md", 2, false, false),
            row("/r/README", 1, false, false),
            row("/r/plan.md", 1, false, false),
            row("/r/paper.typ", 1, false, false),
            row("/r/README.md", 1, false, false),
        ];
        assert_eq!(twins(&by_date), [1, 4, 6, 7]);
        assert!(super::twins(&by_date, &[]).is_empty());
    }

    #[test]
    fn link_row_is_the_target_or_its_nearest_shown_folder() {
        let rows = [
            row("/r", 0, true, false),
            row("/r/a", 1, true, false),
            row("/r/a/x.md", 2, false, false),
            row("/r/a/b", 2, true, false),
            row("/r/a/b/c", 3, true, true),
            row("/r/ab.md", 1, false, false),
        ];
        let at = |t: &str| link_row(&rows, Path::new(t));
        assert_eq!(at("/r/a/x.md"), Some(PathBuf::from("/r/a/x.md")));
        assert_eq!(at("/r/a/b/c/deep.md"), Some(PathBuf::from("/r/a/b")));
        assert_eq!(at("/r/ab.md"), Some(PathBuf::from("/r/ab.md")));
        assert_eq!(at("/r/abc.md"), Some(PathBuf::from("/r")));
        assert_eq!(at("/elsewhere/n.md"), None);
    }
}
