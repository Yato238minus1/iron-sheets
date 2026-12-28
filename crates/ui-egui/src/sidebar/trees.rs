use crate::command::Command;
use crate::sidebar::files::FilesPanel;
use crate::state::{AppState, SidebarView};
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_core::tree::TreeModel;
use iron_sheets_core::workspace::TreeView;
use std::path::PathBuf;
use std::sync::Arc;

struct Tree {
    id: u64,
    model: TreeModel,
    panel: FilesPanel,
    reveal: Option<PathBuf>,
    focus: bool,
}

#[derive(Default)]
pub struct Trees {
    live: Vec<Tree>,
    saved: Vec<TreeView>,
    pub recent: u64,
}

impl Trees {
    pub fn has_pending_loads(&self) -> bool {
        self.live.iter().any(|t| t.model.has_pending_loads())
    }
}

pub fn is_tree(id: u64) -> bool {
    SidebarView::is_tree(id)
}

pub fn title(id: u64) -> String {
    let n = id.saturating_sub(SidebarView::TREE_BASE) + 2;
    fill(tr("File tree {n}"), &[("n", &n.to_string())])
}

pub fn copy_of(state: &mut AppState, id: u64) -> u64 {
    let t = &state.ui.trees;
    let from = if id == SidebarView::Files.tab_id() {
        Some(view_of(id, &state.tree))
    } else if is_tree(id) {
        t.live
            .iter()
            .find(|x| x.id == id)
            .map(|x| view_of(id, &x.model))
            .or_else(|| t.saved.iter().find(|x| x.id == id).cloned())
    } else {
        None
    };
    let taken = |i: u64| t.live.iter().any(|x| x.id == i) || t.saved.iter().any(|x| x.id == i);
    let (Some(from), Some(new)) = (
        from,
        (SidebarView::TREE_BASE..u64::MAX).find(|i| !taken(*i)),
    ) else {
        return id;
    };
    state.ui.trees.saved.push(TreeView { id: new, ..from });
    new
}

fn view_of(id: u64, model: &TreeModel) -> TreeView {
    TreeView {
        id,
        expanded: model.session_expanded(),
        focus: model.focuses().to_vec(),
    }
}

pub fn take_command(state: &mut AppState, cmd: &Command) -> bool {
    let id = state.ui.trees.recent;
    let Some(t) = state.ui.trees.live.iter_mut().find(|x| x.id == id) else {
        return false;
    };
    match cmd {
        Command::RevealInTree(p) => {
            let shown = t.model.focuses();
            if !shown.is_empty() && !shown.iter().any(|f| p.starts_with(f)) {
                t.model.set_focus(None);
            }
            t.model.set_expanded(p, true);
            t.reveal = Some(p.clone());
            t.focus = true;
        }
        Command::ShowOnlyFolder(p) => t.model.set_focus(Some(p.clone())),
        Command::FocusSidebar => t.focus = true,
        _ => return false,
    }
    state.ui.dock.layout.show(id);
    if let Some(area) = state.ui.dock.layout.area_of(id) {
        crate::dock::show_flag(state, area);
    }
    true
}

pub fn restore(state: &mut AppState, views: &[TreeView]) {
    state.ui.trees = Trees {
        saved: views.to_vec(),
        ..Trees::default()
    };
}

pub fn retain(state: &mut AppState, keep: impl Fn(u64) -> bool) {
    let t = &mut state.ui.trees;
    t.live.retain(|x| keep(x.id));
    t.saved.retain(|x| keep(x.id));
    if !t.live.iter().any(|x| x.id == t.recent) {
        t.recent = 0;
    }
}

pub fn export(state: &AppState) -> Vec<TreeView> {
    let t = &state.ui.trees;
    let mut v: Vec<TreeView> = t
        .live
        .iter()
        .map(|x| view_of(x.id, &x.model))
        .chain(t.saved.iter().cloned())
        .collect();
    v.sort_by_key(|x| x.id);
    v
}

pub fn sig(state: &AppState) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = rustc_hash::FxHasher::default();
    for x in &state.ui.trees.live {
        (x.id, x.model.expanded_hash(), x.model.focuses()).hash(&mut h);
    }
    state.ui.trees.saved.hash(&mut h);
    h.finish()
}

pub fn poll(state: &mut AppState) {
    let trees = &mut state.ui.trees;
    state.tree.record_changes(!trees.live.is_empty());
    let changes = state.tree.take_changes();
    for t in &mut trees.live {
        t.model.follow(&state.tree, &changes);
        t.model.poll_loads();
    }
}

fn open(state: &mut AppState, id: u64) -> Tree {
    let t = &mut state.ui.trees;
    let view = t
        .saved
        .iter()
        .position(|x| x.id == id)
        .map(|k| t.saved.remove(k))
        .unwrap_or_default();
    let mut model = TreeModel::new(Vec::new(), false);
    model.follow(&state.tree, &[]);
    let w = state.waker.clone();
    model.enable_async(Arc::new(move || w.wake()));
    model.restore_expanded(&view.expanded);
    for f in view.focus {
        model.add_focus(f);
    }
    let panel = FilesPanel::salted(id);
    Tree {
        id,
        model,
        panel,
        reveal: None,
        focus: false,
    }
}

pub fn show(ui: &mut egui::Ui, state: &mut AppState, id: u64) {
    let mut t = match state.ui.trees.live.iter().position(|x| x.id == id) {
        Some(i) => state.ui.trees.live.swap_remove(i),
        None => open(state, id),
    };
    std::mem::swap(&mut state.tree, &mut t.model);
    std::mem::swap(&mut state.ui.files, &mut t.panel);
    let reveal = std::mem::replace(&mut state.reveal_request, t.reveal.take());
    let focus = std::mem::replace(&mut state.focus_sidebar, std::mem::take(&mut t.focus));
    state.ui.files.last_active = state.active_path();
    let n0 = state.commands.len();
    crate::sidebar::files::show(ui, state);
    let pushed = state.commands.split_off(n0);
    let n = pushed.len();
    let kept = pushed
        .into_iter()
        .filter(|c| !matches!(c, Command::CollapseTree));
    state.commands.extend(kept);
    if state.commands.len() - n0 < n {
        state.tree.collapse_all();
    }
    t.reveal = std::mem::replace(&mut state.reveal_request, reveal);
    state.focus_sidebar = focus;
    std::mem::swap(&mut state.tree, &mut t.model);
    std::mem::swap(&mut state.ui.files, &mut t.panel);
    state.ui.trees.live.push(t);
}
