use crate::command::Command;
use crate::state::AppState;
use crate::theme::{RowKind, row_text_color, tokens};
use egui::{Rect, Sense, WidgetInfo};
use egui_dock::tab_viewer::OnCloseResponse;
use egui_dock::{
    DockArea, DockState, LeafNode, Node, NodeIndex, NodePath, Split, Surface, SurfaceIndex,
    TabIndex, TabPath, TabViewer, Tree,
};
use iron_sheets_app_core::i18n::{fill, tr, trn};
use iron_sheets_app_core::tabs::Tabs;
use iron_sheets_core::config::AuxWindowGeom;
use iron_sheets_core::workspace::{DockLayout, DockNode};

pub struct Dock {
    pub state: DockState<u64>,
    bar: Bar,
    drop: Option<(std::path::PathBuf, u64, bool)>,
    shown: Option<u64>,
    scroll: Option<(u64, f32)>,
    reveal_tries: u8,
    dragging: Option<(u64, TabPath)>,
    natives: Vec<Native>,
    next_vid: u64,
    zones: Vec<Rect>,
    exported: u64,
}

impl Default for Dock {
    fn default() -> Self {
        Dock {
            state: DockState::new(Vec::new()),
            bar: Bar::default(),
            drop: None,
            shown: None,
            scroll: None,
            reveal_tries: 0,
            dragging: None,
            natives: Vec::new(),
            next_vid: 0,
            zones: Vec::new(),
            exported: 0,
        }
    }
}

struct Native {
    surface: SurfaceIndex,
    vid: egui::ViewportId,
    size: egui::Vec2,
    pos: Option<egui::Pos2>,
    geom: AuxWindowGeom,
    failed_at: Option<f64>,
    created: bool,
    raise: bool,
    focused: bool,
    dragging: Option<(u64, TabPath)>,
}

const WINDOW_SIZE: egui::Vec2 = egui::vec2(720.0, 520.0);
const WINDOW_MIN: egui::Vec2 = egui::vec2(320.0, 200.0);
const WINDOW_GIVE_UP: f64 = 2.0;
const DOCK_SLACK: f32 = 32.0;
const BAR_INSET: f32 = 4.0;

fn geom_of(size: egui::Vec2) -> AuxWindowGeom {
    AuxWindowGeom {
        width: size.x,
        height: size.y,
        ..AuxWindowGeom::default()
    }
}

impl Dock {
    pub fn place(&mut self, id: u64, anchor: u64, after: bool) {
        if id == anchor {
            return;
        }
        if let Some(p) = self.state.find_tab(&id) {
            self.state.remove_tab(p);
        }
        let Some(p) = self.state.find_tab(&anchor) else {
            return;
        };
        if let Ok(leaf) = self.state.leaf_mut(p.node_path()) {
            let at = p.tab.0 + usize::from(after);
            leaf.insert_tab(at, id);
            leaf.active.0 = at;
        }
    }

    pub fn focused(&mut self) -> Option<u64> {
        self.state.find_active_focused().map(|(_, id)| *id)
    }

    pub fn order(&self) -> Vec<u64> {
        self.state.iter_all_tabs().map(|(_, id)| *id).collect()
    }

    pub fn leaves(&self) -> usize {
        self.state
            .iter_leaves()
            .filter(|(_, l)| !l.tabs.is_empty())
            .count()
    }

    pub fn sync_to(&mut self, tabs: &mut Tabs) {
        let order = self.order();
        if order.len() == tabs.tabs.len()
            && order.iter().zip(&tabs.tabs).any(|(a, t)| *a != t.id)
            && order.iter().all(|id| tabs.tabs.iter().any(|t| t.id == *id))
        {
            for (to, id) in order.iter().enumerate() {
                if let Some(from) = tabs.tabs.iter().position(|t| t.id == *id) {
                    tabs.move_tab(from, to);
                }
            }
        }
        let ids: Vec<u64> = tabs.tabs.iter().map(|t| t.id).collect();
        if self.state.iter_all_tabs().any(|(_, id)| !ids.contains(id)) {
            let shown: Vec<u64> = self
                .state
                .iter_leaves()
                .filter_map(|(_, l)| l.tabs.get(l.active.0).copied())
                .collect();
            let gone: Vec<u64> = self
                .state
                .iter_all_tabs()
                .map(|(_, id)| *id)
                .filter(|id| !ids.contains(id))
                .collect();
            for id in gone {
                if let Some(p) = self.state.find_tab(&id) {
                    self.state.remove_tab(p);
                }
            }
            for (_, l) in self.state.iter_leaves_mut() {
                let last = l.tabs.len().saturating_sub(1);
                l.active.0 = l
                    .tabs
                    .iter()
                    .position(|id| shown.contains(id))
                    .unwrap_or(l.active.0.min(last));
            }
        }
        for (k, id) in ids.iter().enumerate() {
            if self.state.find_tab(id).is_some() {
                continue;
            }
            let at = k
                .checked_sub(1)
                .and_then(|p| self.state.find_tab(&ids[p]))
                .map(|p| (p, 1))
                .or_else(|| {
                    ids.get(k + 1)
                        .and_then(|n| self.state.find_tab(n))
                        .map(|p| (p, 0))
                });
            match at.and_then(|(p, d)| {
                self.state
                    .leaf_mut(p.node_path())
                    .ok()
                    .map(|l| (l, p.tab.0 + d))
            }) {
                Some((leaf, i)) => {
                    let shown = leaf.active.0;
                    leaf.insert_tab(i, *id);
                    leaf.active.0 = if shown >= i { shown + 1 } else { shown };
                }
                None => self.state.push_to_focused_leaf(*id),
            }
        }
        self.refill_main(tabs);
        let active = tabs.active_tab().map(|t| t.id);
        if self.focused() != active {
            if let Some(p) = active.and_then(|id| self.state.find_tab(&id)) {
                let _ = self.state.set_active_tab(p);
                self.state.set_focused_node_and_surface(p.node_path());
            }
        }
    }

    pub fn sync_from(
        &mut self,
        tabs: &Tabs,
        closing: &[u64],
        dirty: impl Fn(u64) -> bool,
        out: &mut Vec<Command>,
    ) -> usize {
        let focused = self
            .focused()
            .filter(|id| !closing.contains(id) && Some(*id) != tabs.active_tab().map(|t| t.id));
        if let Some(i) = focused.and_then(|id| tabs.tabs.iter().position(|t| t.id == id)) {
            out.push(Command::ActivateTab(i));
        }
        let mut idx: Vec<usize> = closing
            .iter()
            .filter_map(|id| tabs.tabs.iter().position(|t| t.id == *id))
            .collect();
        idx.sort_unstable_by(|a, b| b.cmp(a));
        idx.dedup();
        let (mut asked, mut kept) = (false, 0);
        for i in idx {
            if dirty(tabs.tabs[i].id) {
                if asked {
                    kept += 1;
                    continue;
                }
                asked = true;
            }
            out.push(Command::CloseTab(i));
        }
        kept
    }

    pub fn layout_sig(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = rustc_hash::FxHasher::default();
        for (i, s) in self.state.iter_surfaces_indexed() {
            i.0.hash(&mut h);
            for n in s.node_tree().into_iter().flat_map(|t| t.iter()) {
                match n {
                    Node::Empty => 0u8.hash(&mut h),
                    Node::Leaf(l) => {
                        l.tabs.hash(&mut h);
                        l.active.0.hash(&mut h);
                    }
                    Node::Horizontal(s) => (1u8, s.fraction.to_bits()).hash(&mut h),
                    Node::Vertical(s) => (2u8, s.fraction.to_bits()).hash(&mut h),
                }
            }
        }
        for n in &self.natives {
            let g = n.geom;
            (n.surface.0, g.width.to_bits(), g.height.to_bits(), g.open).hash(&mut h);
            (g.x.map(f32::to_bits), g.y.map(f32::to_bits)).hash(&mut h);
        }
        h.finish()
    }

    pub fn export(&self) -> DockLayout {
        let (mut main, mut windows, mut geoms) = (None, Vec::new(), Vec::new());
        for (i, s) in self.state.iter_surfaces_indexed() {
            match s {
                Surface::Main(t) => main = export_node(t, NodeIndex::root()),
                Surface::Window(t, _) => {
                    if let Some(w) = export_node(t, NodeIndex::root()) {
                        windows.push(w);
                        geoms.push(
                            self.natives
                                .iter()
                                .find(|n| n.surface == i)
                                .map_or_else(|| geom_of(WINDOW_SIZE), |n| n.geom),
                        );
                    }
                }
                Surface::Empty => {}
            }
        }
        DockLayout {
            main: main.unwrap_or(DockNode::Leaf {
                tabs: Vec::new(),
                active: 0,
            }),
            windows,
            geoms,
        }
    }

    pub fn import(l: &DockLayout) -> DockState<u64> {
        let mut s = DockState::new(Vec::new());
        import_node(s.main_surface_mut(), NodeIndex::root(), &l.main);
        for w in &l.windows {
            let i = s.add_window(vec![u64::MAX]);
            import_node(&mut s[i], NodeIndex::root(), w);
        }
        s
    }

    pub fn restore(&mut self, l: &DockLayout) {
        self.state = Dock::import(l);
        self.natives.clear();
        self.exported = 0;
        let wins: Vec<SurfaceIndex> = self
            .state
            .iter_surfaces_indexed()
            .filter(|(_, s)| matches!(s, Surface::Window(..)))
            .map(|(i, _)| i)
            .collect();
        for (k, s) in wins.into_iter().enumerate() {
            self.add_native(
                s,
                l.geoms
                    .get(k)
                    .copied()
                    .unwrap_or_else(|| geom_of(WINDOW_SIZE)),
                false,
            );
        }
    }

    pub fn window_zones(&self) -> &[Rect] {
        &self.zones
    }

    pub fn split_off(&mut self, id: u64) {
        if let Some(p) = self.state.find_tab(&id) {
            if self.state.remove_tab(p).is_some() {
                self.state
                    .main_surface_mut()
                    .split_right(NodeIndex::root(), 0.5, vec![id]);
            }
        }
    }

    pub fn eject(&mut self, id: u64) -> Result<(), &'static str> {
        let Some(p) = self.state.find_tab(&id) else {
            return Ok(());
        };
        let Ok(leaf) = self.state.leaf(p.node_path()) else {
            return Ok(());
        };
        if !p.surface.is_main() && self.state[p.surface].num_tabs() == 1 {
            return Err(tr("The tab is already alone in its window"));
        }
        let size = (leaf.rect.size() * 0.75).max(egui::vec2(560.0, 320.0));
        let s = self
            .state
            .detach_tab(p, Rect::from_min_size(egui::Pos2::ZERO, size));
        self.natives.retain(|n| n.surface != s);
        self.add_native(s, geom_of(size), true);
        Ok(())
    }

    fn refill_main(&mut self, tabs: &mut Tabs) -> bool {
        if self.state.main_surface().num_tabs() > 0 || tabs.tabs.is_empty() {
            return false;
        }
        let i = tabs.push_tab(
            std::path::PathBuf::new(),
            iron_sheets_core::config::ViewMode::Split,
            true,
        );
        *self.state.main_surface_mut() = Tree::new(vec![tabs.tabs[i].id]);
        true
    }

    pub fn to_main(&mut self, id: u64) {
        let Some(p) = self.state.find_tab(&id).filter(|p| !p.surface.is_main()) else {
            return;
        };
        if self.state.remove_tab(p).is_some() {
            self.state.main_surface_mut().push_to_focused_leaf(id);
            if let Some(p) = self.state.find_tab(&id) {
                let _ = self.state.set_active_tab(p);
                self.state.set_focused_node_and_surface(p.node_path());
            }
        }
    }

    pub fn any_window_focused(&self) -> bool {
        self.natives.iter().any(|n| n.focused)
    }

    pub fn windows(&self) -> usize {
        self.state
            .iter_surfaces()
            .filter(|s| matches!(s, Surface::Window(..)))
            .count()
    }

    fn add_native(&mut self, surface: SurfaceIndex, geom: AuxWindowGeom, raise: bool) {
        let vid = egui::ViewportId::from_hash_of(("dock_window", self.next_vid));
        self.next_vid += 1;
        let size = egui::vec2(geom.width, geom.height).max(WINDOW_MIN);
        let pos = geom
            .x
            .zip(geom.y)
            .filter(|&(x, y)| crate::aux_window::sane_pos(x, y))
            .map(|(x, y)| egui::pos2(x, y));
        let geom = AuxWindowGeom {
            x: pos.map(|p| p.x),
            y: pos.map(|p| p.y),
            ..geom
        };
        self.natives.push(Native {
            surface,
            vid,
            size,
            pos,
            geom,
            failed_at: None,
            created: false,
            raise,
            focused: false,
            dragging: None,
        });
    }

    fn reconcile(&mut self) {
        let wins: Vec<SurfaceIndex> = self
            .state
            .iter_surfaces_indexed()
            .filter(|(_, s)| matches!(s, Surface::Window(..)))
            .map(|(i, _)| i)
            .collect();
        self.natives.retain(|n| wins.contains(&n.surface));
        for s in wins {
            if !self.natives.iter().any(|n| n.surface == s) {
                self.add_native(s, geom_of(WINDOW_SIZE), false);
            }
        }
    }
}

fn drag_out(
    ui: &egui::Ui,
    drag: &mut Option<(u64, TabPath)>,
    now: Option<u64>,
    state: &DockState<u64>,
    area: Rect,
    zones: &[Rect],
) -> Option<u64> {
    if drag.is_none() {
        *drag = now.and_then(|id| state.find_tab(&id).map(|p| (id, p)));
    }
    if !ui.input(|i| i.pointer.primary_released()) {
        if now.is_none() {
            *drag = None;
        }
        return None;
    }
    let (id, from) = drag.take()?;
    let p = ui.ctx().pointer_latest_pos();
    let on_target = p.is_some_and(|p| zones.iter().any(|z| z.contains(p)));
    (on_target || off(p, area, &[]) && state.find_tab(&id) == Some(from)).then_some(id)
}

fn off(p: Option<egui::Pos2>, area: Rect, zones: &[Rect]) -> bool {
    p.is_none_or(|p| !area.contains(p) || zones.iter().any(|z| z.contains(p)))
}

fn drag_hint(ctx: &egui::Context, at: egui::Pos2) {
    egui::Area::new(egui::Id::unique("dock_drag_hint"))
        .order(egui::Order::Tooltip)
        .fixed_pos(at + egui::vec2(16.0, 18.0))
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .show(ui, |ui| ui.label(tr("Release to open in a new window")));
        });
}

fn asks(st: &AppState, id: u64) -> bool {
    st.tabs.tabs.iter().find(|t| t.id == id).is_some_and(|t| {
        st.docs
            .get(&t.path)
            .is_some_and(|d| d.is_dirty() || (st.tabs.is_untitled(&t.path) && !d.text.is_empty()))
    })
}

fn cancel_on_escape(ui: &egui::Ui, drag: &mut Option<(u64, TabPath)>) {
    if drag.is_some() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        ui.ctx().stop_dragging();
        *drag = None;
    }
}

fn export_node(t: &Tree<u64>, i: NodeIndex) -> Option<DockNode> {
    if i.0 >= t.len() {
        return None;
    }
    let (vertical, s) = match &t[i] {
        Node::Empty => return None,
        Node::Leaf(l) => {
            return (!l.tabs.is_empty()).then(|| DockNode::Leaf {
                tabs: l.tabs.clone(),
                active: l.active.0,
            });
        }
        Node::Horizontal(s) => (false, s),
        Node::Vertical(s) => (true, s),
    };
    match (export_node(t, i.left()), export_node(t, i.right())) {
        (Some(a), Some(b)) => Some(DockNode::Split {
            vertical,
            fraction: s.fraction,
            a: Box::new(a),
            b: Box::new(b),
        }),
        (one, None) | (None, one) => one,
    }
}

fn import_node(t: &mut Tree<u64>, at: NodeIndex, n: &DockNode) {
    match n {
        DockNode::Leaf { tabs, active } => {
            let mut l = LeafNode::new(tabs.clone());
            l.active = TabIndex(*active);
            t[at] = Node::Leaf(l);
        }
        DockNode::Split {
            vertical,
            fraction,
            a,
            b,
        } => {
            let dir = if *vertical {
                Split::Below
            } else {
                Split::Right
            };
            let [ia, ib] = t.split(at, dir, *fraction, Node::leaf(u64::MAX));
            import_node(t, ia, a);
            import_node(t, ib, b);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Bar {
    left: f32,
    right: f32,
}

impl Default for Bar {
    fn default() -> Self {
        Bar {
            left: 48.0,
            right: 120.0,
        }
    }
}

const MARGIN_MAX: f32 = 127.0;
const DROP_APPEND: f32 = 0.7;
const CLUSTER_GAP: f32 = 2.0;

fn full_cluster_w(ui: &egui::Ui) -> f32 {
    5.0 * crate::icons::tab_width(ui) + CLUSTER_GAP + crate::tab_ui::SYNC_GAP + 2.0
}

fn bar_painter(ui: &egui::Ui, bar: Rect) -> egui::Painter {
    let mut p = ui.painter().clone();
    p.set_clip_rect(bar);
    p
}

fn drop_anchor(leaf: &[u64], slot: usize) -> Option<(u64, bool)> {
    leaf.get(slot)
        .map(|id| (*id, false))
        .or_else(|| leaf.last().map(|id| (*id, true)))
}

fn style(ui: &egui::Ui, bar: Bar, high_contrast: bool) -> egui_dock::Style {
    let mut s = egui_dock::Style::from_egui(ui.style());
    let m = |w: f32| w.ceil().clamp(0.0, MARGIN_MAX) as i8;
    s.tab_bar.inner_margin = egui::Margin {
        left: m(bar.left),
        right: m(bar.right),
        top: 0,
        bottom: 0,
    };
    s.tab_bar.show_scroll_bar_on_overflow = false;
    let r = crate::theme::tokens::RADIUS as u8;
    s.main_surface_border_stroke = egui::Stroke::NONE;
    s.main_surface_border_rounding = egui::CornerRadius::ZERO;
    s.tab_bar.corner_radius = egui::CornerRadius {
        nw: r,
        ne: r,
        sw: 0,
        se: 0,
    };
    s.tab.tab_body.stroke = egui::Stroke::NONE;
    s.tab_bar.hline_color = egui::Color32::TRANSPARENT;
    s.tab.tab_body.corner_radius = egui::CornerRadius {
        nw: 0,
        ne: 0,
        sw: r,
        se: r,
    };
    let tab_rounding = egui::CornerRadius::same(r);
    for tab in [
        &mut s.tab.active,
        &mut s.tab.inactive,
        &mut s.tab.focused,
        &mut s.tab.hovered,
        &mut s.tab.active_with_kb_focus,
        &mut s.tab.inactive_with_kb_focus,
        &mut s.tab.focused_with_kb_focus,
    ] {
        tab.corner_radius = tab_rounding;
    }
    let v = ui.visuals();
    if !v.dark_mode {
        let bar_bg = crate::theme::tab_bar_fill(v, high_contrast);
        s.tab_bar.bg_fill = bar_bg;
        s.tab.inactive.bg_fill = bar_bg;
        s.tab.inactive.outline_color = egui::Color32::TRANSPARENT;
        s.tab.hovered.bg_fill = v.widgets.hovered.weak_bg_fill;
        s.tab.hovered.outline_color = v.widgets.noninteractive.bg_stroke.color;
    }
    s.overlay.overlay_type = egui_dock::OverlayType::HighlightedAreas;
    s.overlay.feel.center_drop_coverage = DROP_APPEND;
    s.overlay.feel.window_drop_coverage = DROP_APPEND;
    s
}

pub fn show(ui: &mut egui::Ui, state: &mut AppState) {
    crate::theme::clear_rows(ui.ctx(), "tabs");
    let mut dock = std::mem::take(&mut state.ui.dock);
    dock.begin(state);
    let active = state.tabs.active_tab().map(|t| t.id);
    let reveal = active.filter(|_| active != dock.shown);
    let style = style(ui, dock.bar, state.ui.theme.high_contrast);
    let last_leaf: Vec<u64> = dock
        .order()
        .last()
        .and_then(|id| dock.state.find_tab(id))
        .and_then(|p| dock.state.leaf(p.node_path()).ok())
        .map_or_else(Vec::new, |l| l.tabs.clone());
    let ctx = ui.ctx().clone();
    let focus0 = dock.state.focused_leaf();
    let win_focus0 = focus0.filter(|p| !p.surface.is_main());
    if win_focus0.is_some() {
        dock.state.set_focused_node_and_surface(NodePath {
            surface: SurfaceIndex::main(),
            node: NodeIndex(usize::MAX),
        });
    }
    let mut lent = dock.lend_windows();
    cancel_on_escape(ui, &mut dock.dragging);
    let area = ui
        .max_rect()
        .expand(DOCK_SLACK)
        .intersect(ctx.content_rect());
    let last_zones = std::mem::take(&mut dock.zones);
    let shown0: Vec<u64> = dock
        .state
        .iter_leaves()
        .filter_map(|(_, l)| l.tabs.get(l.active.0).copied())
        .collect();
    let mut viewer = Viewer::new(
        ui,
        state,
        &style,
        dock.bar,
        last_leaf.clone(),
        reveal,
        None,
        false,
    );
    viewer.drag_targets = dock.dragging.is_some();
    DockArea::new(&mut dock.state)
        .id(egui::Id::NULL.with("central_dock"))
        .style(style.clone())
        .show_add_buttons(false)
        .show_leaf_close_all_buttons(false)
        .show_leaf_collapse_buttons(false)
        .tab_context_menus(false)
        .show_inside(ui, &mut viewer);
    let mut acc = viewer.done();
    let main_focus = dock.state.focused_leaf();
    let zones: Vec<Rect> = last_zones
        .iter()
        .flat_map(|a| acc.zones.iter().map(|b| a.intersect(*b)))
        .filter(|r| r.is_positive())
        .collect();
    let eject = drag_out(
        ui,
        &mut dock.dragging,
        acc.dragging,
        &dock.state,
        area,
        &zones,
    );
    if let Some(p) = ctx
        .pointer_latest_pos()
        .filter(|p| dock.dragging.is_some() && off(Some(*p), area, &zones))
    {
        drag_hint(&ctx, p);
    }
    dock.zones = std::mem::take(&mut acc.zones);
    let pass = Pass {
        style: &style,
        last_leaf: &last_leaf,
        reveal,
        active,
        win_focus0,
    };
    let mut wins = Windows {
        focus: main_focus.or(win_focus0),
        ..Windows::default()
    };
    dock.show_windows(&ctx, state, &pass, &mut lent, &mut acc, &mut wins);
    for (s, tree, w) in lent {
        if let Some(slot) = dock.state.get_surface_mut(s) {
            *slot = Surface::Window(tree, w);
        }
    }
    if let Some(f) = wins.focus {
        dock.state.set_focused_node_and_surface(f);
    }
    let moves: Vec<(u64, bool)> = eject
        .map(|id| (id, true))
        .into_iter()
        .chain(wins.to_main.into_iter().map(|id| (id, false)))
        .chain(std::mem::take(&mut acc.moves))
        .collect();
    #[cfg(all(feature = "webview", windows))]
    let moves: Vec<(u64, bool)> = moves
        .into_iter()
        .chain(
            ctx.data_mut(|d| d.remove_temp::<u64>(egui::Id::NULL.with("web_to_main")))
                .map(|id| (id, false)),
        )
        .collect();
    dock.apply_moves(state, &moves, eject, &shown0, wins.gave_up);
    if !moves.is_empty() {
        ctx.request_repaint();
    }
    dock.finish(ui, state, acc, active, wins.ask_in_main);
    let sig = dock.layout_sig();
    if sig != dock.exported || state.dock_layout.is_none() {
        state.dock_layout = Some(dock.export());
        dock.exported = sig;
    }
    state.ui.dock = dock;
}

struct Pass<'a> {
    style: &'a egui_dock::Style,
    last_leaf: &'a [u64],
    reveal: Option<u64>,
    active: Option<u64>,
    win_focus0: Option<NodePath>,
}

#[derive(Default)]
struct Windows {
    ask_in_main: Option<String>,
    to_main: Vec<u64>,
    gave_up: Vec<u64>,
    focus: Option<NodePath>,
}

type Lent = Vec<(SurfaceIndex, Tree<u64>, egui_dock::WindowState)>;

impl Dock {
    fn begin(&mut self, state: &mut AppState) {
        if let Some(l) = state.dock_restore.take() {
            self.restore(&l);
        }
        if let Some((path, anchor, after)) = self.drop.take() {
            if let Some(id) = state
                .tabs
                .tabs
                .iter()
                .find(|t| t.path == path)
                .map(|t| t.id)
            {
                self.place(id, anchor, after);
            }
        }
        self.sync_to(&mut state.tabs);
        if let Some((id, dx)) = self.scroll.take() {
            if let Some(l) = self
                .state
                .find_tab(&id)
                .and_then(|p| self.state.leaf_mut(p.node_path()).ok())
            {
                l.scroll += dx;
            }
        }
        self.reconcile();
    }

    fn lend_windows(&mut self) -> Lent {
        let mut lent = Vec::new();
        for n in &self.natives {
            if let Some(s) = self
                .state
                .get_surface_mut(n.surface)
                .filter(|s| matches!(s, Surface::Window(..)))
            {
                if let Surface::Window(t, w) = std::mem::replace(s, Surface::Empty) {
                    lent.push((n.surface, t, w));
                }
            }
        }
        lent
    }

    fn show_windows(
        &mut self,
        ctx: &egui::Context,
        state: &mut AppState,
        pass: &Pass,
        lent: &mut Lent,
        acc: &mut Out,
        wins: &mut Windows,
    ) {
        let monitor = ctx
            .input(|i| i.viewport().monitor_size)
            .map(|m| m * ctx.zoom_factor());
        let main_up = ctx.embed_viewports()
            || ctx.input(|i| i.viewport().focused == Some(true) || i.time > 1.0);
        let bar = self.bar;
        for (s, tree, _) in lent {
            let Some(n) = self.natives.iter_mut().find(|n| n.surface == *s) else {
                continue;
            };
            if !n.created && !n.raise && !main_up && !tree.tabs().any(|t| Some(*t) == pass.active) {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
                continue;
            }
            let mut tmp = DockState::new(Vec::new());
            *tmp.main_surface_mut() = std::mem::take(tree);
            let before = pass.win_focus0.filter(|p| p.surface == *s).map(|p| p.node);
            if let Some(node) = before {
                tmp.set_focused_node_and_surface(NodePath {
                    surface: SurfaceIndex::main(),
                    node,
                });
            }
            let builder = window_builder(ctx, n, &mut tmp, state, monitor);
            let (vid, created) = (n.vid, n.created);
            let (mut gained, mut ran) = (false, false);
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                ctx.show_viewport_immediate(vid, builder, |ui, class| {
                    ran = true;
                    let ctx = ui.ctx().clone();
                    let native = class == egui::ViewportClass::Immediate;
                    if native && !created && n.raise {
                        ctx.send_viewport_cmd_to(vid, egui::ViewportCommand::Focus);
                    }
                    let (close, focused) = if native {
                        ctx.input(|i| (i.viewport().close_requested(), i.viewport().focused))
                    } else {
                        (false, None)
                    };
                    if let Some(f) = focused {
                        gained = f && !n.focused && created;
                        n.focused = f;
                    }
                    if native {
                        read_window_geom(&ctx, n);
                        crate::command::collect_shortcuts(&ctx, state);
                    }
                    egui::CentralPanel::default().show(ui, |ui| {
                        cancel_on_escape(ui, &mut n.dragging);
                        let mut v = Viewer::new(
                            ui,
                            state,
                            pass.style,
                            bar,
                            pass.last_leaf.to_vec(),
                            pass.reveal,
                            Some(vid),
                            tmp.main_surface().num_tabs() == 1,
                        );
                        DockArea::new(&mut tmp)
                            .id(egui::Id::NULL.with(("dock_window", vid)))
                            .style(pass.style.clone())
                            .show_add_buttons(false)
                            .show_leaf_close_all_buttons(false)
                            .show_leaf_collapse_buttons(false)
                            .tab_context_menus(false)
                            .show_inside(ui, &mut v);
                        let mut out = v.done();
                        if close {
                            out.closing.extend(tmp.iter_all_tabs().map(|(_, id)| *id));
                            let asked = tmp
                                .iter_all_tabs()
                                .map(|(_, id)| *id)
                                .find(|id| asks(state, *id));
                            let title = asked
                                .and_then(|id| state.tabs.tabs.iter().find(|t| t.id == id))
                                .map(|t| crate::tab_ui::tab_title(&state.tabs, t).into_owned());
                            wins.ask_in_main = wins.ask_in_main.take().or(title);
                        }
                        let area = if native {
                            ctx.content_rect()
                        } else {
                            ui.max_rect()
                        };
                        wins.to_main.extend(drag_out(
                            ui,
                            &mut n.dragging,
                            out.dragging,
                            &tmp,
                            area,
                            &[],
                        ));
                        acc.merge(out);
                    });
                })
            }));
            match r {
                Err(e) if ran => std::panic::resume_unwind(e),
                Err(_) => {
                    let now = ctx.input(|i| i.time);
                    if now - *n.failed_at.get_or_insert(now) < WINDOW_GIVE_UP {
                        ctx.request_repaint_after(std::time::Duration::from_millis(100));
                    } else {
                        let n0 = wins.gave_up.len();
                        wins.gave_up.extend(tmp.iter_all_tabs().map(|(_, id)| *id));
                        state.status.error(trn(
                            "Could not open a window; its {n} tab moved to the main window (Move to new window in a tab's menu tries again)",
                            "Could not open a window; its {n} tabs moved to the main window (Move to new window in a tab's menu tries again)",
                            wins.gave_up.len() - n0,
                        ));
                    }
                }
                Ok(()) => (n.created, n.failed_at) = (true, None),
            }
            let after = tmp.focused_leaf().map(|p| p.node);
            if after.is_some() && after != before || gained {
                if let Some(node) = after.or_else(|| tmp.iter_leaves().next().map(|(p, _)| p.node))
                {
                    wins.focus = Some(NodePath { surface: *s, node });
                }
            }
            *tree = std::mem::take(tmp.main_surface_mut());
        }
    }

    fn apply_moves(
        &mut self,
        state: &mut AppState,
        moves: &[(u64, bool)],
        eject: Option<u64>,
        shown0: &[u64],
        gave_up: Vec<u64>,
    ) {
        for &(id, window) in moves {
            let lone_empty = self.state.main_surface().num_tabs() == 1
                && self.state.main_surface().tabs().any(|t| *t == id)
                && state.tabs.tabs.iter().any(|t| t.id == id && t.is_blank());
            if window && lone_empty {
                state
                    .status
                    .info(tr("An empty tab stays in the main window"));
            } else if window {
                if let Err(why) = self.eject(id) {
                    state.status.info(why);
                } else if eject == Some(id) {
                    for (_, l) in self.state.iter_leaves_mut() {
                        if let Some(i) = l.tabs.iter().position(|t| shown0.contains(t)) {
                            l.active.0 = i;
                        }
                    }
                }
            } else {
                self.to_main(id);
            }
        }
        if !gave_up.is_empty() {
            let keep = self.focused();
            for id in gave_up {
                self.to_main(id);
            }
            if let Some(p) = keep.and_then(|id| self.state.find_tab(&id)) {
                let _ = self.state.set_active_tab(p);
                self.state.set_focused_node_and_surface(p.node_path());
            }
        }
    }

    fn finish(
        &mut self,
        ui: &egui::Ui,
        state: &mut AppState,
        acc: Out,
        active: Option<u64>,
        ask_in_main: Option<String>,
    ) {
        let Out {
            closing,
            seen,
            drop,
            scroll,
            ..
        } = acc;
        self.drop = drop.or(self.drop.take());
        if scroll.is_some() && self.reveal_tries < 3 {
            self.scroll = scroll;
            self.reveal_tries += 1;
            ui.ctx().request_repaint();
        } else {
            self.shown = active;
            self.reveal_tries = 0;
        }
        if seen.right > 0.0
            && (seen.left - self.bar.left).abs() + (seen.right - self.bar.right).abs() > 0.5
        {
            self.bar = seen;
            ui.ctx().request_repaint();
        }
        let mut out = Vec::new();
        let kept = self.sync_from(&state.tabs, &closing, |id| asks(state, id), &mut out);
        if kept > 0 {
            state.status.info(format!(
                "{kept} more tab(s) with unsaved changes were kept open"
            ));
        }
        if let Some(name) = ask_in_main {
            ui.ctx()
                .send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
            state.status.info(fill(
                tr("Unsaved changes in {name}: answer in the main window"),
                &[("name", &name)],
            ));
        }
        state.commands.extend(out);
    }
}

fn window_builder(
    ctx: &egui::Context,
    n: &mut Native,
    tmp: &mut DockState<u64>,
    state: &AppState,
    monitor: Option<egui::Vec2>,
) -> egui::ViewportBuilder {
    let shown = tmp
        .find_active_focused()
        .map(|(_, t)| *t)
        .or_else(|| tmp.iter_all_tabs().next().map(|(_, t)| *t));
    let title = shown
        .and_then(|id| state.tabs.tabs.iter().find(|t| t.id == id))
        .map_or_else(
            || "iron sheets".to_string(),
            |t| format!("{} - iron sheets", crate::tab_ui::tab_title(&state.tabs, t)),
        );
    if let Some(m) = monitor.filter(|_| !n.created) {
        n.size = n.size.min(m).max(WINDOW_MIN);
    }
    crate::aux_window::rezoom(
        ctx,
        egui::ViewportBuilder::default()
            .with_title(title)
            .with_app_id(crate::app::APP_ID)
            .with_min_inner_size(WINDOW_MIN),
        n.size,
        n.pos,
    )
}

fn read_window_geom(ctx: &egui::Context, n: &mut Native) {
    let (inner, outer, minimized) = ctx.input(|i| {
        let v = i.viewport();
        (
            v.inner_rect.unwrap_or_else(|| i.viewport_rect()),
            v.outer_rect,
            v.minimized.unwrap_or(false),
        )
    });
    let (inner, outer) = (
        crate::aux_window::unzoom(ctx, inner),
        outer.map(|o| crate::aux_window::unzoom(ctx, o)),
    );
    if !minimized {
        if inner.width() >= 100.0 && inner.height() >= 100.0 {
            (n.geom.width, n.geom.height) = (inner.width(), inner.height());
        }
        if let Some(o) = outer {
            (n.geom.x, n.geom.y) = (Some(o.min.x), Some(o.min.y));
        }
    }
}

struct Viewer<'a> {
    st: &'a mut AppState,
    closing: Vec<u64>,
    leaf_tabs: Vec<(u64, Rect)>,
    last_leaf: Vec<u64>,
    last: Bar,
    seen: Bar,
    full_w: f32,
    drop: Option<(std::path::PathBuf, u64, bool)>,
    painter: egui::Painter,
    font: egui::FontId,
    max_title_w: f32,
    bar_h: f32,
    bar_margin: egui::Margin,
    body_margin: egui::Margin,
    reveal: Option<u64>,
    scroll: Option<(u64, f32)>,
    dragging: Option<u64>,
    window: Option<egui::ViewportId>,
    alone: bool,
    moves: Vec<(u64, bool)>,
    drag_targets: bool,
    zones: Vec<Rect>,
}

struct Out {
    closing: Vec<u64>,
    seen: Bar,
    drop: Option<(std::path::PathBuf, u64, bool)>,
    scroll: Option<(u64, f32)>,
    dragging: Option<u64>,
    moves: Vec<(u64, bool)>,
    zones: Vec<Rect>,
}

impl Out {
    fn merge(&mut self, o: Out) {
        self.closing.extend(o.closing);
        self.seen = Bar {
            left: self.seen.left.max(o.seen.left),
            right: self.seen.right.max(o.seen.right),
        };
        self.drop = self.drop.take().or(o.drop);
        self.scroll = self.scroll.or(o.scroll);
        self.moves.extend(o.moves);
    }
}

impl<'a> Viewer<'a> {
    #[allow(clippy::too_many_arguments)]
    fn new(
        ui: &egui::Ui,
        st: &'a mut AppState,
        style: &egui_dock::Style,
        last: Bar,
        last_leaf: Vec<u64>,
        reveal: Option<u64>,
        window: Option<egui::ViewportId>,
        alone: bool,
    ) -> Self {
        let font = egui::TextStyle::Button.resolve(ui.style());
        Viewer {
            painter: ui.painter().clone(),
            max_title_w: (font.size * tokens::TAB_TITLE_EM).round(),
            font,
            st,
            closing: Vec::new(),
            leaf_tabs: Vec::new(),
            last_leaf,
            last,
            seen: Bar {
                left: 0.0,
                right: 0.0,
            },
            full_w: full_cluster_w(ui),
            drop: None,
            bar_h: style.tab_bar.height,
            bar_margin: style.tab_bar.inner_margin,
            body_margin: style.tab.tab_body.inner_margin,
            reveal,
            scroll: None,
            dragging: None,
            window,
            alone,
            moves: Vec::new(),
            drag_targets: false,
            zones: Vec::new(),
        }
    }

    fn done(self) -> Out {
        Out {
            closing: self.closing,
            seen: self.seen,
            drop: self.drop,
            scroll: self.scroll,
            dragging: self.dragging,
            moves: self.moves,
            zones: self.zones,
        }
    }
}

impl Viewer<'_> {
    fn bar_controls(&mut self, ui: &mut egui::Ui, i: usize, body: Rect, leaf: &[(u64, Rect)]) {
        use egui::{Align, Layout, UiBuilder, pos2};
        let st = &mut *self.st;
        let m = self.body_margin;
        let top = body.top() - f32::from(m.top);
        let bar = Rect::from_min_max(
            pos2(body.left() - f32::from(m.left), top - self.bar_h),
            pos2(body.right() + f32::from(m.right), top),
        );
        let (tabs_l, tabs_r) = (
            bar.left() + f32::from(self.bar_margin.left),
            bar.right() - f32::from(self.bar_margin.right),
        );
        let side = (self.bar_h - 4.0).min(ui.spacing().interact_size.y);
        let child = |ui: &mut egui::Ui, r: Rect| {
            let mut c = ui.new_child(
                UiBuilder::new()
                    .max_rect(r)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            c.set_clip_rect(r.intersect(bar));
            c.spacing_mut().interact_size.y = side;
            c
        };
        let mut out = Vec::new();
        let mut left = child(
            ui,
            bar.with_max_x(bar.left() + self.last.left)
                .with_min_x(bar.left() + BAR_INSET),
        );
        crate::tab_ui::nav_arrows(&mut left, st, i, &mut out);
        crate::tab_ui::new_tab_button(&mut left, st, &mut out);
        if let (Some(first), Some(last)) = (leaf.first(), leaf.last()) {
            if last.1.right() - first.1.left() > tabs_r - tabs_l + 1.0 {
                let idx = leaf
                    .iter()
                    .filter_map(|(id, _)| st.tabs.tabs.iter().position(|t| t.id == *id));
                crate::tab_ui::open_tabs_menu(&mut left, st, idx, &mut out);
            }
        }
        if let Some((id, r)) = self
            .reveal
            .and_then(|id| leaf.iter().find(|(t, _)| *t == id))
        {
            let dx = if r.left() < tabs_l || r.width() > tabs_r - tabs_l {
                tabs_l - r.left()
            } else {
                (tabs_r - r.right()).min(0.0)
            };
            if dx.abs() > 0.5 {
                self.scroll = Some((*id, dx));
            }
        }
        self.seen.left = self
            .seen
            .left
            .max(BAR_INSET + left.min_rect().width() + 4.0);
        let key = ui.scope_id().with("dock_cluster_w");
        let own: f32 = ui.data(|d| d.get_temp(key)).unwrap_or(self.last.right);
        let compact =
            self.full_w > MARGIN_MAX || bar.width() < self.last.left + self.full_w + 200.0;
        let x0 = bar.right() - BAR_INSET - own;
        let mut right = child(ui, Rect::from_min_max(pos2(x0, bar.top()), bar.max));
        right.spacing_mut().item_spacing.x = CLUSTER_GAP;
        crate::tab_ui::view_controls(&mut right, st, i, compact, &mut out);
        let w = right.min_rect().width() + 2.0;
        if (w - own).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(key, w));
            ui.ctx().request_repaint();
        }
        self.seen.right = self.seen.right.max(w + BAR_INSET);
        if self.drag_targets && self.window.is_none() {
            let zone = Rect::from_min_max(pos2(x0, bar.top()), bar.max).shrink(2.0);
            let v = ui.visuals();
            let hot = ui
                .ctx()
                .pointer_latest_pos()
                .is_some_and(|p| zone.contains(p));
            let (fill, text) = if hot {
                (v.selection.bg_fill, v.selection.stroke.color)
            } else {
                (v.extreme_bg_color, v.strong_text_color())
            };
            let p = bar_painter(ui, bar);
            p.rect_filled(zone, 4.0, fill);
            p.rect_stroke(zone, 4.0, v.selection.stroke, egui::StrokeKind::Inside);
            p.text(
                zone.center(),
                egui::Align2::CENTER_CENTER,
                tr("New window"),
                self.font.clone(),
                text,
            );
            self.zones.push(zone);
        }
        let tabs_end = leaf.iter().map(|(_, r)| r.right()).fold(tabs_l, f32::max);
        if tabs_end < x0 {
            let free = Rect::from_min_max(pos2(tabs_end, bar.top()), pos2(x0, bar.bottom()));
            let id = ui.scope_id().with("dock_free");
            if child(ui, free)
                .interact(free, id, Sense::click())
                .double_clicked()
            {
                out.push(Command::NewTab);
            }
        }
        let band = Rect::from_min_max(pos2(tabs_l, bar.top()), pos2(x0, bar.bottom()));
        let ctx = ui.ctx().clone();
        let rects: Vec<Rect> = leaf.iter().map(|(_, r)| *r).collect();
        if let Some(p) = ctx
            .pointer_latest_pos()
            .filter(|p| band.contains(*p) && st.ui.files.dragged_file(&ctx))
        {
            st.ui.files.accept_drop(&ctx);
            if let Some(last) = rects.last() {
                let slot = crate::tab_ui::insert_slot(&rects, p.x);
                let (r, x) = rects
                    .get(slot)
                    .map_or((last, last.right() + 1.0), |r| (r, r.left() - 1.0));
                let stroke = egui::Stroke::new(2.5, ui.visuals().selection.stroke.color);
                bar_painter(ui, bar)
                    .line_segment([pos2(x, r.top() + 1.0), pos2(x, r.bottom() - 1.0)], stroke);
            }
        }
        if let Some(path) = st.ui.files.take_drop(&ctx, band) {
            let slot = ctx
                .pointer_latest_pos()
                .map_or(rects.len(), |p| crate::tab_ui::insert_slot(&rects, p.x));
            let ids: Vec<u64> = leaf.iter().map(|(id, _)| *id).collect();
            out.push(Command::OpenPath {
                path: path.clone(),
                new_tab: true,
                line: None,
            });
            self.drop = drop_anchor(&ids, slot).map(|(anchor, after)| (path, anchor, after));
        }
        if !out.is_empty() && st.tabs.active != Some(i) {
            out.insert(0, Command::ActivateTab(i));
        }
        st.commands.extend(out);
    }
}

impl TabViewer for Viewer<'_> {
    type Tab = u64;

    fn id(&mut self, tab: &mut u64) -> egui::Id {
        egui::Id::NULL.with(("dock_tab", *tab))
    }

    fn title(&mut self, tab: &mut u64) -> egui::WidgetText {
        let st = &*self.st;
        let Some(t) = st.tabs.tabs.iter().find(|t| t.id == *tab) else {
            return "?".into();
        };
        let name = crate::tab_ui::tab_title(&st.tabs, t);
        let shown = if !t.is_empty() && st.docs.get(&t.path).is_some_and(|d| d.is_dirty()) {
            format!("{name} *").into()
        } else {
            name
        };
        crate::elide::title_galley(
            &self.painter,
            &shown,
            self.max_title_w,
            st.ui.theme.generation,
            &self.font,
        )
        .into()
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut u64) {
        let leaf = std::mem::take(&mut self.leaf_tabs);
        let Some(i) = self.st.tabs.tabs.iter().position(|t| t.id == *tab) else {
            return;
        };
        let body = ui.max_rect();
        if self.st.tabs.active == Some(i) {
            crate::tab_ui::show_content(ui, self.st);
        } else {
            crate::tab_ui::show_passive(ui, self.st, i);
        }
        self.bar_controls(ui, i, body, &leaf);
    }

    fn on_tab_button(&mut self, tab: &mut u64, resp: &egui::Response) {
        if resp
            .ctx
            .dragged_id()
            .is_some_and(|d| d.with("dragged") == resp.id)
        {
            self.dragging = Some(*tab);
        } else {
            self.leaf_tabs.push((*tab, resp.rect));
        }
        let st = &*self.st;
        let Some(i) = st.tabs.tabs.iter().position(|t| t.id == *tab) else {
            return;
        };
        let t = &st.tabs.tabs[i];
        let (empty, untitled) = (t.is_empty(), st.tabs.is_untitled(&t.path));
        let title = crate::tab_ui::tab_title(&st.tabs, t);
        let dirty = !empty && st.docs.get(&t.path).is_some_and(|d| d.is_dirty());
        let selected = st.tabs.active == Some(i);
        resp.widget_info(|| {
            WidgetInfo::selected(
                egui::Role::Tab,
                true,
                selected,
                if dirty {
                    format!("{title} (unsaved)")
                } else {
                    title.to_string()
                },
            )
        });
        resp.ctx
            .accesskit_node_builder(resp.id.with("close-button"), |n| {
                n.set_label(fill(tr("Close {title}"), &[("title", title.as_ref())]))
            });
        let visuals = &resp.ctx.global_style().visuals;
        let color = row_text_color(
            visuals,
            if selected {
                RowKind::Active
            } else {
                RowKind::Normal
            },
            resp.hovered() && !selected,
        );
        crate::theme::record_row_with(&resp.ctx, "tabs", || title.to_string(), color);
        if untitled {
            resp.clone()
                .on_hover_text(tr("Not saved to a folder yet (Ctrl+S)"));
        } else if !empty {
            resp.clone().on_hover_ui(|ui| {
                ui.label(t.path.display().to_string());
            });
        }
        let mut out = Vec::new();
        let right = i + 1 < st.tabs.tabs.len() && self.last_leaf.contains(tab);
        let (id, in_window, alone, moves) =
            (*tab, self.window.is_some(), self.alone, &mut self.moves);
        crate::anim::context_menu(resp, egui::PopupCloseBehavior::CloseOnClick, |ui| {
            crate::tab_ui::tab_menu(ui, st, i, right, &mut out);
            ui.separator();
            if ui
                .add_enabled(!alone, egui::Button::new(tr("Move to new window")))
                .clicked()
            {
                moves.push((id, true));
                ui.close();
            }
            if in_window && ui.button(tr("Move to main window")).clicked() {
                moves.push((id, false));
                ui.close();
            }
        });
        let prefetch = resp.hovered() && !empty && st.docs.get(&t.path).is_none();
        let path = prefetch.then(|| t.path.clone());
        let st = &mut *self.st;
        if let Some(path) = path {
            let last = egui::Id::NULL.with("tab_hover_prefetch");
            if resp
                .ctx
                .data(|d| d.get_temp::<std::path::PathBuf>(last))
                .as_deref()
                != Some(path.as_path())
            {
                st.docs.prefetch.request(&path);
                resp.ctx.data_mut(|d| d.insert_temp(last, path));
            }
        }
        st.commands.extend(out);
    }

    fn on_close(&mut self, tab: &mut u64) -> OnCloseResponse {
        self.closing.push(*tab);
        OnCloseResponse::Ignore
    }

    fn allowed_in_windows(&self, _: &mut u64) -> bool {
        false
    }

    fn scroll_bars(&self, _: &u64) -> [bool; 2] {
        [false, false]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iron_sheets_app_core::tabs::Tab;
    use iron_sheets_core::config::ViewMode;
    use std::path::PathBuf;

    fn tabs(names: &[&str]) -> Tabs {
        let mut t = Tabs::default();
        for n in names {
            t.open(&PathBuf::from(n), true, false, ViewMode::Source);
        }
        t
    }

    fn ids(t: &Tabs) -> Vec<u64> {
        t.tabs.iter().map(|t| t.id).collect()
    }

    fn shown_in_leaf_of(d: &Dock, id: u64) -> Option<u64> {
        let p = d.state.find_tab(&id)?;
        let l = d.state.leaf(p.node_path()).ok()?;
        l.tabs.get(l.active.0).copied()
    }

    #[test]
    fn new_tab_lands_next_to_its_neighbour_and_the_active_one_is_focused() {
        let mut t = tabs(&["a", "b", "c"]);
        let mut d = Dock::default();
        d.sync_to(&mut t);
        assert_eq!(d.order(), ids(&t));
        t.active = Some(0);
        d.sync_to(&mut t);
        assert_eq!(d.focused(), Some(t.tabs[0].id));
        let o = t.open(&PathBuf::from("n"), true, false, ViewMode::Source);
        assert_eq!(o.index, 1);
        d.sync_to(&mut t);
        assert_eq!(d.order(), ids(&t), "no drift");
        assert_eq!(d.focused(), Some(t.tabs[1].id));
        let mut out = Vec::new();
        assert_eq!(d.sync_from(&t, &[], |_| false, &mut out), 0);
        assert!(out.is_empty(), "nothing to do: {out:?}");
    }

    #[test]
    fn leaves_keep_showing_their_tab_when_tabs_come_and_go_elsewhere() {
        let mut t = tabs(&["x", "y", "z", "r"]);
        let mut d = Dock::default();
        d.sync_to(&mut t);
        let (x, y, z, r) = (t.tabs[0].id, t.tabs[1].id, t.tabs[2].id, t.tabs[3].id);
        d.split_off(r);
        let pz = d.state.find_tab(&z).expect("z");
        let _ = d.state.set_active_tab(pz);
        d.sync_to(&mut t);
        assert_eq!(shown_in_leaf_of(&d, z), Some(z));
        t.tabs.push(Tab::new(99, PathBuf::from("n")));
        t.tabs.retain(|tab| tab.id != x);
        t.active = t.tabs.iter().position(|tab| tab.id == r);
        d.sync_to(&mut t);
        assert_eq!(d.order(), vec![y, z, r, 99]);
        assert_eq!(shown_in_leaf_of(&d, z), Some(z));
        assert_eq!(shown_in_leaf_of(&d, 99), Some(r));
        assert_eq!(d.focused(), Some(r));
    }

    #[test]
    fn dock_closes_go_through_the_core_highest_index_first_one_dirty_at_a_time() {
        let mut t = tabs(&["a", "b", "c"]);
        let mut d = Dock::default();
        d.sync_to(&mut t);
        let (a, b, c) = (t.tabs[0].id, t.tabs[1].id, t.tabs[2].id);
        let mut out = Vec::new();
        assert_eq!(d.sync_from(&t, &[a, c, a], |_| false, &mut out), 0);
        assert!(
            matches!(out[..], [Command::CloseTab(2), Command::CloseTab(0)]),
            "{out:?}"
        );
        out.clear();
        assert_eq!(d.sync_from(&t, &[a, b, c], |id| id != b, &mut out), 1);
        assert!(
            matches!(out[..], [Command::CloseTab(2), Command::CloseTab(1)]),
            "{out:?}"
        );
        t.tabs.retain(|x| x.id != a);
        t.active = Some(0);
        d.sync_to(&mut t);
        assert_eq!(d.order(), ids(&t));
    }

    #[test]
    fn focus_and_reorder_in_the_dock_reach_the_core() {
        let mut t = tabs(&["a", "b", "c"]);
        let mut d = Dock::default();
        d.sync_to(&mut t);
        let (a, b, c) = (t.tabs[0].id, t.tabs[1].id, t.tabs[2].id);
        d.split_off(a);
        assert_eq!(d.leaves(), 2);
        assert_eq!(d.order(), vec![b, c, a]);
        let left = d.state.find_tab(&b).expect("b");
        let _ = d.state.set_active_tab(left);
        d.state.set_focused_node_and_surface(left.node_path());
        let mut out = Vec::new();
        d.sync_from(&t, &[], |_| false, &mut out);
        assert!(
            matches!(out[..], [Command::ActivateTab(1)]),
            "index in the core's order of this frame: {out:?}"
        );
        t.active = Some(1);
        d.sync_to(&mut t);
        assert_eq!(ids(&t), vec![b, c, a]);
        assert_eq!(t.active_tab().map(|x| x.id), Some(b));
        assert_eq!(d.focused(), Some(b));
    }

    #[test]
    fn layout_export_import_round_trip_and_unmentioned_tabs_join() {
        let mut t = tabs(&["a", "b", "c", "d", "e"]);
        let mut d = Dock::default();
        d.sync_to(&mut t);
        let (a, b, c, dd, e) = (
            t.tabs[0].id,
            t.tabs[1].id,
            t.tabs[2].id,
            t.tabs[3].id,
            t.tabs[4].id,
        );
        d.split_off(c);
        let pc = d.state.find_tab(&c).expect("c");
        d.state.remove_tab(d.state.find_tab(&dd).expect("d"));
        d.state
            .split(pc.node_path(), Split::Below, 0.3, Node::leaf(dd));
        d.state.remove_tab(d.state.find_tab(&e).expect("e"));
        d.state.add_window(vec![e]);
        let l = d.export();
        let leaf = |tabs: Vec<u64>| DockNode::Leaf { tabs, active: 0 };
        let want_main = DockNode::Split {
            vertical: false,
            fraction: 0.5,
            a: Box::new(DockNode::Leaf {
                tabs: vec![a, b],
                active: 1,
            }),
            b: Box::new(DockNode::Split {
                vertical: true,
                fraction: 0.3,
                a: Box::new(leaf(vec![c])),
                b: Box::new(leaf(vec![dd])),
            }),
        };
        assert_eq!(l.main, want_main);
        assert_eq!(l.windows, vec![leaf(vec![e])]);
        let mut back = Dock {
            state: Dock::import(&l),
            ..Dock::default()
        };
        assert_eq!(back.export(), l);
        let n = t
            .open(&PathBuf::from("n"), true, false, ViewMode::Source)
            .index;
        let n = t.tabs[n].id;
        back.sync_to(&mut t);
        assert!(back.order().contains(&n));
        assert_eq!(back.leaves(), 4);
    }

    #[test]
    fn layout_sig_moves_with_every_exported_change() {
        let mut t = tabs(&["a", "b", "c"]);
        let mut d = Dock::default();
        d.sync_to(&mut t);
        let (a, c) = (t.tabs[0].id, t.tabs[2].id);
        let mut seen = vec![d.layout_sig()];
        assert_eq!(d.layout_sig(), seen[0], "stable while nothing changes");
        d.split_off(c);
        seen.push(d.layout_sig());
        let p = d.state.find_tab(&a).expect("a");
        let _ = d.state.set_active_tab(p);
        seen.push(d.layout_sig());
        if let Some(Node::Horizontal(s)) = d.state.main_surface_mut().iter_mut().next() {
            s.fraction = 0.3;
        }
        seen.push(d.layout_sig());
        d.state.remove_tab(d.state.find_tab(&c).expect("c"));
        d.state.add_window(vec![c]);
        seen.push(d.layout_sig());
        let mut uniq = seen.clone();
        uniq.sort_unstable();
        uniq.dedup();
        assert_eq!(uniq.len(), seen.len(), "{seen:?}");
        let n = 20_000;
        let t0 = std::time::Instant::now();
        for _ in 0..n {
            std::hint::black_box(d.export());
        }
        let export = t0.elapsed() / n;
        let t0 = std::time::Instant::now();
        for _ in 0..n {
            std::hint::black_box(d.layout_sig());
        }
        let sig = t0.elapsed() / n;
        eprintln!("dock layout: export {export:?}, layout_sig {sig:?}");
    }

    #[test]
    fn a_tab_moves_to_a_window_and_back_and_windows_round_trip() {
        let mut t = tabs(&["a", "b", "c"]);
        let mut d = Dock::default();
        d.sync_to(&mut t);
        let (a, b, c) = (t.tabs[0].id, t.tabs[1].id, t.tabs[2].id);
        assert_eq!(d.eject(b), Ok(()));
        assert_eq!((d.windows(), d.natives.len()), (1, 1));
        assert!(!d.state.find_tab(&b).expect("b").surface.is_main());
        assert_eq!(d.eject(b), Err("The tab is already alone in its window"));
        assert_eq!(d.windows(), 1, "the only tab of a window stays");
        t.active = Some(1);
        d.sync_to(&mut t);
        assert_eq!(d.focused(), Some(b));
        assert_eq!(d.order(), vec![a, c, b]);
        let l = d.export();
        assert_eq!(
            l.windows,
            vec![DockNode::Leaf {
                tabs: vec![b],
                active: 0
            }]
        );
        let mut back = Dock {
            state: Dock::import(&l),
            ..Dock::default()
        };
        back.reconcile();
        assert_eq!((back.windows(), back.natives.len()), (1, 1));
        d.to_main(b);
        d.reconcile();
        assert_eq!((d.windows(), d.natives.len()), (0, 0));
        assert!(d.state.find_tab(&b).expect("b").surface.is_main());
        assert_eq!(d.focused(), Some(b));
        assert_eq!(d.eject(a), Ok(()));
        assert_eq!(d.eject(c), Ok(()));
        t.active = Some(1);
        assert_eq!(d.eject(b), Ok(()));
        assert!(d.refill_main(&mut t), "an empty tab for the main area");
        assert!(!d.refill_main(&mut t), "only once");
        assert_eq!((d.windows(), t.tabs.len(), t.active), (3, 4, Some(1)));
        let e = t.tabs[3].id;
        assert!(t.tabs[3].is_empty() && d.state.find_tab(&e).expect("empty tab").surface.is_main());
        let act = t.tabs[1].id;
        d.sync_to(&mut t);
        assert_eq!(d.focused(), Some(act), "the core's active tab stays shown");
        let i = t.tabs.iter().position(|x| x.id == e).expect("e");
        t.close(i);
        d.sync_to(&mut t);
        let main: Vec<u64> = d.state.main_surface().tabs().copied().collect();
        assert_eq!(main.len(), 1);
        assert!(main[0] != e && t.tabs.iter().any(|x| x.id == main[0] && x.is_empty()));
    }

    #[test]
    fn window_geometry_is_saved_in_window_order_and_restored() {
        let mut t = tabs(&["a", "x", "y"]);
        let mut d = Dock::default();
        d.sync_to(&mut t);
        let (x, y) = (t.tabs[1].id, t.tabs[2].id);
        assert_eq!((d.eject(x), d.eject(y)), (Ok(()), Ok(())));
        let g = |w: f32, x: Option<f32>| AuxWindowGeom {
            width: w,
            height: 400.0,
            x,
            y: x,
            open: false,
        };
        let sy = d.state.find_tab(&y).expect("y").surface;
        for n in &mut d.natives {
            n.geom = if n.surface == sy {
                g(700.0, None)
            } else {
                g(600.0, Some(50.0))
            };
        }
        let l = d.export();
        assert_eq!(
            l.geoms,
            vec![g(600.0, Some(50.0)), g(700.0, None)],
            "aligned with l.windows"
        );
        let mut back = Dock::default();
        back.restore(&l);
        assert_eq!(
            back.natives
                .iter()
                .map(|n| (n.size, n.pos))
                .collect::<Vec<_>>(),
            vec![
                (egui::vec2(600.0, 400.0), Some(egui::pos2(50.0, 50.0))),
                (egui::vec2(700.0, 400.0), None)
            ]
        );
        assert_eq!(back.export(), l);
        let mut old = Dock::default();
        old.restore(&DockLayout {
            geoms: vec![g(10.0, Some(1e9))],
            ..l.clone()
        });
        assert_eq!(
            old.natives
                .iter()
                .map(|n| (n.size, n.pos))
                .collect::<Vec<_>>(),
            vec![
                (WINDOW_MIN.max(egui::vec2(10.0, 400.0)), None),
                (WINDOW_SIZE, None)
            ]
        );
        assert_eq!(
            old.export().geoms[0].x,
            None,
            "a position not used is not saved again"
        );
    }

    #[test]
    fn a_tab_leaves_the_dock_off_its_area_or_on_a_target() {
        let area = Rect::from_min_max(egui::pos2(200.0, 0.0), egui::pos2(800.0, 600.0));
        let zone = Rect::from_min_max(egui::pos2(700.0, 0.0), egui::pos2(800.0, 24.0));
        assert!(off(None, area, &[]), "the pointer left the window");
        assert!(
            off(Some(egui::pos2(100.0, 300.0)), area, &[]),
            "over the sidebar"
        );
        assert!(!off(Some(egui::pos2(400.0, 300.0)), area, &[zone]));
        assert!(
            off(Some(egui::pos2(750.0, 10.0)), area, &[zone]),
            "on a New window target"
        );
    }

    #[test]
    fn closing_a_window_keeps_the_other_windows_in_place() {
        let mut t = tabs(&["a", "x", "y"]);
        let mut d = Dock::default();
        d.sync_to(&mut t);
        let (x, y) = (t.tabs[1].id, t.tabs[2].id);
        assert_eq!(d.eject(x), Ok(()));
        assert_eq!(d.eject(y), Ok(()));
        let sy = d.state.find_tab(&y).expect("y").surface;
        t.active = Some(2);
        d.sync_to(&mut t);
        t.tabs.retain(|tab| tab.id != x);
        t.active = Some(1);
        d.sync_to(&mut t);
        d.reconcile();
        assert_eq!(d.state.find_tab(&y).expect("y").surface, sy);
        assert_eq!(d.focused(), Some(y));
        assert_eq!(
            d.natives.iter().map(|n| n.surface).collect::<Vec<_>>(),
            vec![sy]
        );
    }

    #[test]
    fn a_file_dropped_on_a_leaf_opens_in_that_leaf_at_the_slot() {
        assert_eq!(drop_anchor(&[1, 2], 0), Some((1, false)));
        assert_eq!(
            drop_anchor(&[1, 2], 2),
            Some((2, true)),
            "past the leaf's end: after its last tab"
        );
        assert_eq!(drop_anchor(&[], 0), None);
        let mut t = tabs(&["a", "b", "c", "d"]);
        let mut d = Dock::default();
        d.sync_to(&mut t);
        let (a, b, c, dd) = (t.tabs[0].id, t.tabs[1].id, t.tabs[2].id, t.tabs[3].id);
        d.split_off(c);
        d.place(dd, c, true);
        d.sync_to(&mut t);
        assert_eq!((d.leaves(), d.order()), (2, vec![a, b, c, dd]));
        let n = t
            .open(&PathBuf::from("n"), true, false, ViewMode::Source)
            .index;
        let n = t.tabs[n].id;
        let (anchor, after) = drop_anchor(&[c, dd], 0).expect("anchor");
        d.place(n, anchor, after);
        d.sync_to(&mut t);
        assert_eq!(
            ids(&t),
            vec![a, b, n, c, dd],
            "the core takes the dock's order"
        );
        assert_eq!(shown_in_leaf_of(&d, c), Some(n));
        assert_eq!(d.focused(), Some(n));
        d.place(a, dd, true);
        d.sync_to(&mut t);
        assert_eq!(ids(&t), vec![b, n, c, dd, a]);
        assert_eq!(d.leaves(), 2);
    }

    #[test]
    fn style_rounds_all_four_corners_of_every_tab_state() {
        let ctx = egui::Context::default();
        let mut got = None;
        ctx.run_ui(egui::RawInput::default(), |ui| {
            got = Some(style(
                ui,
                Bar {
                    left: 32.0,
                    right: 64.0,
                },
                false,
            ));
        })
        .textures_delta
        .clear();
        let s = got.expect("dock style");
        let want = egui::CornerRadius::same(crate::theme::tokens::RADIUS as u8);
        for (name, tab) in [
            ("active", &s.tab.active),
            ("inactive", &s.tab.inactive),
            ("focused", &s.tab.focused),
            ("hovered", &s.tab.hovered),
            ("active_with_kb_focus", &s.tab.active_with_kb_focus),
            ("inactive_with_kb_focus", &s.tab.inactive_with_kb_focus),
            ("focused_with_kb_focus", &s.tab.focused_with_kb_focus),
        ] {
            assert_eq!(tab.corner_radius, want, "{name}");
        }
    }

    #[test]
    fn light_dock_tab_bar_sits_behind_active_tab() {
        let ctx = egui::Context::default();
        ctx.set_theme(egui::ThemePreference::Light);
        ctx.all_styles_mut(|st| {
            st.visuals = egui::Visuals::light();
            crate::theme::adjust_visuals(&mut st.visuals, false);
        });
        let mut got = None;
        ctx.run_ui(egui::RawInput::default(), |ui| {
            got = Some(style(ui, Bar::default(), false));
        })
        .textures_delta
        .clear();
        let s = got.expect("dock style");
        assert_ne!(s.tab_bar.bg_fill, s.tab.active.bg_fill);
        assert_eq!(s.tab.inactive.bg_fill, s.tab_bar.bg_fill);
        assert_eq!(s.tab.inactive.outline_color, egui::Color32::TRANSPARENT);
    }
}
