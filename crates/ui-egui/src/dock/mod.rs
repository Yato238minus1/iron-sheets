mod area;
mod drag;
mod look;
#[cfg(test)]
mod tests;
mod windows;

pub(crate) use area::place_menu;

use crate::command::Command;
use crate::state::{AppState, SidebarView};
pub(crate) use area::tab_button_id;
use drag::{Drag, Frames, Preview, Target, Zone};
use egui::{Context, Id, Pos2, Rect, ViewportId};
use iron_sheets_app_core::i18n::{fill, tr, trn};
use iron_sheets_app_core::layout::{Area, DockOp, GroupId, Layout, Place, Side, TabId, is_view};
use iron_sheets_app_core::tabs::Tabs;
use iron_sheets_core::config::AuxWindowGeom;
use iron_sheets_core::workspace::{DockLayout, DockNode};
use rustc_hash::FxHashMap;
use std::path::PathBuf;
use windows::{Native, WINDOW_SIZE, geom_of};

const PANEL_SIZE: egui::Vec2 = egui::vec2(360.0, 560.0);
const GEOM_HEIGHT_MIN: f32 = 200.0;
const GRAB_OFFSET: egui::Vec2 = egui::vec2(60.0, 12.0);

#[derive(Clone)]
struct Strip {
    scroll: f32,
    left: f32,
    right: f32,
    revealed: Option<TabId>,
    focused: Option<usize>,
}

impl Default for Strip {
    fn default() -> Self {
        Strip {
            scroll: 0.0,
            left: 48.0,
            right: 120.0,
            revealed: None,
            focused: None,
        }
    }
}

#[derive(Default)]
pub struct Dock {
    pub layout: Layout,
    pub reveal: Option<SidebarView>,
    strips: FxHashMap<GroupId, Strip>,
    windows: Vec<Native>,
    stack: Vec<ViewportId>,
    frames: Frames,
    pass: Option<u64>,
    drag: Option<Drag>,
    target: Option<Target>,
    ghost: Option<Ghost>,
    take_focus: Option<TabId>,
    file: Option<(PathBuf, Place)>,
    last_active: Option<(TabId, PathBuf)>,
    side_view: Option<SidebarView>,
    side_ready: bool,
    parked: Vec<(SidebarView, Area)>,
    clicked: Option<TabId>,
    closing: Vec<TabId>,
    asks: Vec<(TabId, DockOp)>,
    ask_in_main: Option<String>,
    pub(crate) keyboard_at: ViewportId,
    asked: egui::ViewportIdMap<(ViewportId, u64, f64)>,
    silent: Option<(ViewportId, u64)>,
    geom_revision: u64,
    exported: Option<(u64, u64, u64)>,
    pub(crate) host: Option<crate::app::Host>,
    pub(crate) commands_ran: bool,
    pub(crate) wakes_polled: u64,
}

fn panel_key(id: TabId) -> String {
    SidebarView::from_tab_id(id).map_or_else(
        || format!("files-{}", id.saturating_sub(SidebarView::TREE_BASE)),
        |v| v.id().to_string(),
    )
}

fn asks(state: &AppState, id: TabId) -> bool {
    state
        .tabs
        .tabs
        .iter()
        .find(|t| t.id == id)
        .is_some_and(|t| {
            state.docs.get(&t.path).is_some_and(|d| {
                d.would_lose_text() || (state.tabs.is_untitled(&t.path) && !d.text.is_empty())
            })
        })
}

pub(crate) fn show_flag(state: &mut AppState, area: Area) {
    let flag = match area {
        Area::Left => &mut state.config.sidebar_visible,
        Area::Right => &mut state.config.right_sidebar_visible,
        _ => return,
    };
    if !std::mem::replace(flag, true) {
        state.touch_config();
    }
}

fn with_dock<R>(state: &mut AppState, f: impl FnOnce(&mut Dock, &mut AppState) -> R) -> R {
    let mut dock = std::mem::take(&mut state.ui.dock);
    let r = f(&mut dock, state);
    state.ui.dock = dock;
    r
}

pub fn show(ui: &mut egui::Ui, state: &mut AppState) {
    with_dock(state, |dock, state| {
        dock.begin(ui.ctx(), state);
        dock.show_area(ui, state, Area::Main);
        dock.show_windows(ui.ctx(), state);
        dock.finish(ui.ctx(), state);
    });
}

pub(crate) fn window_pass(ui: &mut egui::Ui, state: &mut AppState, id: u32) {
    with_dock(state, |dock, state| dock.window_pass(ui, state, id));
}

pub fn show_side(ui: &mut egui::Ui, state: &mut AppState, area: Area) {
    with_dock(state, |dock, state| {
        dock.begin(ui.ctx(), state);
        dock.show_area(ui, state, area);
    });
}

pub fn run(state: &mut AppState, op: DockOp) {
    with_dock(state, |dock, state| match op {
        DockOp::Reset => dock.reset(state),
        DockOp::ToggleRight => dock.toggle_right(state),
        DockOp::AnotherTree => {
            let from = dock.layout.focused_tab();
            dock.another_tree(state, from);
        }
        op => {
            if let Some(tab) = dock.layout.focused_tab() {
                if matches!(op, DockOp::FocusStep { .. }) {
                    dock.ask(tab, op);
                } else {
                    dock.act(state, tab, op);
                }
            }
        }
    });
}

impl Dock {
    pub fn in_main(&self, v: SidebarView) -> bool {
        self.layout
            .area_of(v.tab_id())
            .is_some_and(|a| !a.is_sidebar())
    }

    pub fn leaves(&self) -> usize {
        self.layout
            .groups()
            .iter()
            .filter(|(a, _)| !a.is_sidebar())
            .count()
    }

    pub fn any_window_focused(&self) -> bool {
        self.windows.iter().any(|n| n.focused)
    }

    pub fn window_zones(&self) -> Vec<Rect> {
        self.frames.zones.iter().map(|z| z.rect).collect()
    }

    pub fn group_rect(&self, tab: TabId) -> Option<Rect> {
        let group = self.layout.find(tab)?.1.id;
        let frame = self.frames.groups.iter().find(|g| g.group == group)?;
        Some(frame.rect)
    }

    pub fn drop_marker(&self) -> Option<Pos2> {
        match self.target?.preview {
            Preview::Insert { x, bar } => Some(Pos2::new(x, bar.center().y)),
            Preview::Fill(_) => None,
        }
    }

    pub(crate) fn start_drag(&mut self, ctx: &Context, tabs: Vec<TabId>, title: String) {
        self.drag = Some(Drag {
            tabs,
            title,
            from: ctx.viewport_id(),
            last: None,
        });
    }

    fn outbox(&self) -> bool {
        self.drag.is_some()
            || self.clicked.is_some()
            || self.take_focus.is_some()
            || self.ask_in_main.is_some()
            || !self.closing.is_empty()
            || !self.asks.is_empty()
    }

    pub(crate) fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub(crate) fn ask(&mut self, tab: TabId, op: DockOp) {
        self.asks.push((tab, op));
    }

    pub(crate) fn front_active(&mut self) {
        self.last_active = None;
    }

    fn restore(&mut self, l: &DockLayout) {
        self.layout.clear();
        self.windows.clear();
        self.layout.import(Area::Main, &l.main);
        for (area, node) in [(Area::Left, &l.sidebar), (Area::Right, &l.right)] {
            if let Some(n) = node {
                self.layout.import(area, n);
            }
        }
        for (k, n) in l.windows.iter().enumerate() {
            let id = self.layout.import_window(n);
            let geom = l.geoms.get(k).copied();
            let geom = geom.unwrap_or_else(|| geom_of(WINDOW_SIZE));
            self.windows.push(Native::new(id, geom, false));
        }
        self.side_ready = l.sidebar.is_some();
        self.drag = None;
        (self.exported, self.last_active) = (None, None);
    }

    fn export(&self) -> DockLayout {
        let ids: Vec<u32> = self.layout.windows().collect();
        let geom = |id: &u32| {
            self.windows
                .iter()
                .find(|n| n.id == *id)
                .map_or_else(|| geom_of(WINDOW_SIZE), |n| n.geom)
        };
        DockLayout {
            main: self.layout.export(Area::Main).unwrap_or(DockNode::Leaf {
                tabs: Vec::new(),
                active: 0,
            }),
            windows: ids
                .iter()
                .filter_map(|w| self.layout.export(Area::Window(*w)))
                .collect(),
            geoms: ids.iter().map(geom).collect(),
            sidebar: self.layout.export(Area::Left),
            right: self.layout.export(Area::Right),
            trees: Vec::new(),
        }
    }

    fn begin(&mut self, ctx: &Context, state: &mut AppState) {
        let pass = ctx.cumulative_pass_nr();
        if self.pass.replace(pass) == Some(pass) {
            return;
        }
        crate::theme::clear_rows(ctx, "tabs");
        let windows: Vec<ViewportId> = self.windows.iter().map(|n| n.vid).collect();
        self.frames
            .retain(|v| v != ViewportId::ROOT && windows.contains(&v));
        let restored = state.dock_restore.take();
        if let Some(l) = &restored {
            self.restore(l);
            crate::sidebar::trees::restore(state, &l.trees);
            if let Some(v) = self
                .layout
                .current(Area::Left)
                .and_then(|g| self.layout.group(g)?.1.shown())
                .and_then(SidebarView::from_tab_id)
            {
                state.sidebar_view = v;
            }
            self.side_view = Some(state.sidebar_view);
        }
        self.park_views(state);
        self.follow_view(state.sidebar_view);
        if let Some(p) = state.ui.files.open_right.take() {
            let place = Place::Edge {
                area: Area::Main,
                side: Side::Right,
            };
            self.file = Some((p, place));
        }
        if let Some((path, place)) = self.file.take()
            && let Some(t) = state
                .tabs
                .active_tab()
                .filter(|t| t.path == path)
                .or_else(|| state.tabs.tabs.iter().find(|t| t.path == path))
        {
            self.layout.move_tabs(&[t.id], place, 0.5);
        }
        if self.follow_tabs(&mut state.tabs)
            && restored.is_none()
            && let Some(area) = self.layout.focused().map(|(a, _)| a)
        {
            show_flag(state, area);
        }
        let live: Vec<u32> = self.layout.windows().collect();
        self.windows.retain(|n| live.contains(&n.id));
        self.track_stack(|v| ctx.input_for(v, |i| i.viewport().focused == Some(true)));
        for id in live {
            if !self.windows.iter().any(|n| n.id == id) {
                self.windows
                    .push(Native::new(id, geom_of(WINDOW_SIZE), false));
            }
        }
    }

    fn park_views(&mut self, state: &mut AppState) {
        let off = |v| iron_sheets_app_core::modules::view_off(&state.config, v);
        for &v in SidebarView::ALL {
            if off(v) {
                if let Some(area) = self.layout.area_of(v.tab_id()) {
                    self.parked.push((v, area));
                    self.layout.remove(v.tab_id());
                }
            } else if let Some(i) = self.parked.iter().position(|p| p.0 == v) {
                match self.parked.swap_remove(i).1 {
                    Area::Left => {}
                    Area::Window(_) => self.dock_view(v, Area::Main),
                    area => self.dock_view(v, area),
                }
            }
        }
        self.reveal = self.reveal.take().filter(|v| !off(*v));
        if off(state.sidebar_view) {
            state.sidebar_view = state.first_sidebar_view();
        }
        #[cfg(feature = "graph")]
        if !state.config.module_graph {
            state.ui.graph = Default::default();
        }
    }

    fn follow_view(&mut self, v: SidebarView) {
        if !self.side_ready {
            self.side_ready = true;
            if !self.layout.contains(v.tab_id()) {
                self.layout
                    .move_tabs(&[v.tab_id()], Place::Area(Area::Left), 0.5);
            }
            self.side_view = Some(v);
        }
        let changed = self.side_view.replace(v) != Some(v);
        if let Some(want) = self.reveal.take().or(changed.then_some(v)) {
            self.show_view(want);
        }
    }

    fn follow_tabs(&mut self, tabs: &mut Tabs) -> bool {
        self.layout.adopt_order(tabs);
        self.layout.follow(tabs);
        let active = tabs.active_tab();
        let changed = active.map(|t| (t.id, &t.path))
            != self.last_active.as_ref().map(|(id, path)| (*id, path));
        if changed || self.layout.focused().is_none() {
            if let Some(t) = active {
                self.layout.show(t.id);
            }
            self.last_active = active.map(|t| (t.id, t.path.clone()));
        }
        changed
    }

    pub fn show_view(&mut self, v: SidebarView) {
        let id = v.tab_id();
        if !self.layout.contains(id) {
            let left = self.layout.current(Area::Left);
            match left
                .and_then(|g| self.layout.group(g))
                .map(|(_, g)| g.tabs())
            {
                Some(&[one]) if SidebarView::from_tab_id(one).is_some() => {
                    self.layout.replace(one, id);
                }
                _ => {
                    self.layout.move_tabs(&[id], Place::Area(Area::Left), 0.5);
                }
            }
        }
        self.layout.show(id);
    }

    pub fn dock_view(&mut self, v: SidebarView, area: Area) {
        let id = v.tab_id();
        if self.layout.area_of(id) == Some(area) {
            self.layout.show(id);
            return;
        }
        let place = match area {
            Area::Main => Place::Edge {
                area,
                side: Side::Right,
            },
            area => Place::Area(area),
        };
        self.layout.move_tabs(&[id], place, drag::share(true, area));
    }

    fn reset(&mut self, state: &mut AppState) {
        let notes = self.layout.note_order();
        self.layout.clear();
        self.windows.clear();
        self.layout.move_tabs(&notes, Place::Area(Area::Main), 0.5);
        self.side_ready = false;
        self.last_active = None;
        show_flag(state, Area::Left);
    }

    fn toggle_right(&mut self, state: &mut AppState) {
        if self.layout.root(Area::Right).is_none() {
            state.status.info(tr(
                "The right sidebar is empty; move a tab or a view there first",
            ));
            return;
        }
        state.config.right_sidebar_visible = !state.config.right_sidebar_visible;
        state.touch_config();
    }

    fn act(&mut self, state: &mut AppState, tab: TabId, op: DockOp) {
        let Some((_, group)) = self.layout.find(tab) else {
            if let (DockOp::To(area), Some(v)) = (op, SidebarView::from_tab_id(tab)) {
                self.dock_view(v, area);
                self.arrived(state, &[tab]);
            } else if op == DockOp::NewWindow {
                self.place(state, &[tab], Place::NewWindow, 0.5, None);
            } else if op == DockOp::AnotherTree {
                self.another_tree(state, Some(tab));
            }
            return;
        };
        let from = group.id;
        let at = group.tabs().iter().position(|t| *t == tab).unwrap_or(0);
        let slot = |group, index| Place::Tab { group, index };
        let place = match op {
            DockOp::Split(side) => Some(Place::Split { group: from, side }),
            DockOp::To(Area::Main) if is_view(tab) => Some(Place::Edge {
                area: Area::Main,
                side: Side::Right,
            }),
            DockOp::To(area) => Some(Place::Area(area)),
            DockOp::NewWindow => Some(Place::NewWindow),
            DockOp::MoveStep { forward } => self
                .layout
                .step(from, forward)
                .map(|to| slot(to, usize::MAX)),
            DockOp::Shift { forward: true } => Some(slot(from, at + 2)),
            DockOp::Shift { forward: false } => Some(slot(from, at.saturating_sub(1))),
            DockOp::AnotherTree => {
                self.another_tree(state, Some(tab));
                None
            }
            DockOp::FocusStep { .. } | DockOp::ToggleRight | DockOp::Reset => None,
        };
        if let Some(place) = place {
            let to = match op {
                DockOp::To(area) => area,
                _ => Area::Left,
            };
            let share = drag::share(is_view(tab), to);
            if !self.place(state, &[tab], place, share, None) && place != Place::NewWindow {
                state.status.info(tr(
                    "Nothing to move: the tab is alone in its pane or already there",
                ));
            }
        }
    }

    fn focus_step(&mut self, ctx: &Context, state: &mut AppState, forward: bool) {
        if state.settings.open || state.palette.open || state.dialogs.current.is_some() {
            return;
        }
        let here = ctx.memory(egui::Memory::focused);
        let here = here.and_then(|id| ctx.read_response(id));
        let here = here.and_then(|r| {
            let (at, vid) = (r.rect.center(), ctx.viewport_id());
            let mut groups = self.frames.groups.iter();
            groups.find(|g| g.viewport == vid && g.rect.contains(at))
        });
        let from = here.map(|g| g.group);
        let Some(mut to) = from.or_else(|| self.layout.focused().map(|(_, g)| g.id)) else {
            return;
        };
        for _ in 0..self.layout.groups().len() {
            let Some(next) = self.layout.step(to, forward) else {
                return;
            };
            to = next;
            let visible = match self.layout.group(to).map(|(a, _)| a) {
                Some(Area::Left) => state.config.sidebar_visible,
                Some(Area::Right) => state.config.right_sidebar_visible,
                _ => true,
            };
            if visible {
                break;
            }
        }
        self.layout.focus(to);
        if let Some(t) = self.layout.focused_tab() {
            self.arrived(state, &[t]);
            self.move_focus(ctx, state, t);
        }
    }

    pub(crate) fn find_keyboard(&mut self, ctx: &Context) {
        let old = self.keyboard_at;
        let info = |id, is: fn(&egui::ViewportInfo) -> bool| {
            ctx.input(|i| i.raw.viewports.get(&id).map(is))
        };
        let focused = |id| info(id, |v| v.focused == Some(true));
        let silent = self.silent;
        let hidden = |id| {
            info(id, |v| v.visible() == Some(false)) == Some(true)
                || silent == Some((id, ctx.cumulative_pass_nr_for(id)))
        };
        let mut windows = self.windows.iter().filter(|n| n.created);
        self.keyboard_at = if self.host.is_none()
            || ctx.embed_viewports()
            || focused(ViewportId::ROOT) == Some(true)
            || ctx.input(|i| i.viewport().close_requested())
        {
            ViewportId::ROOT
        } else if let Some(n) = windows
            .clone()
            .find(|n| focused(n.vid).unwrap_or(n.focused) && !hidden(n.vid))
        {
            n.vid
        } else if windows.any(|n| n.vid == old && !hidden(old)) {
            old
        } else {
            ViewportId::ROOT
        };
        if self.keyboard_at != old {
            ctx.request_repaint_of(old);
            ctx.request_repaint();
        }
    }

    pub(crate) fn unanswered(&mut self, ctx: &Context, asks: bool) -> bool {
        let (here, at) = (ctx.viewport_id(), self.keyboard_at);
        if !asks {
            self.asked.remove(&here);
            return false;
        }
        let (pass, now) = (ctx.cumulative_pass_nr_for(at), ctx.input(|i| i.time));
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
        match self.asked.get(&here) {
            Some(&(v, _, t)) if v == at && now - t < 0.45 => return false,
            Some(&(v, p, _)) if v == at && p == pass => {
                self.silent = Some((at, pass));
                return true;
            }
            _ => {}
        }
        self.asked.insert(here, (at, pass, now));
        ctx.request_repaint_of(at);
        false
    }

    pub(crate) fn take_keyboard(&mut self, ctx: &Context, asks: bool) {
        let (here, old) = (ctx.viewport_id(), self.keyboard_at);
        let focused = ctx.input(|i| i.viewport().focused == Some(true));
        if here != old && (focused || self.unanswered(ctx, asks)) {
            self.keyboard_at = here;
            self.asked.remove(&here);
            ctx.request_repaint_of(old);
            ctx.request_repaint();
        }
    }

    pub(crate) fn asks_elsewhere(&self, state: &AppState, here: ViewportId) -> bool {
        self.keyboard_at != here
            && (state.ui.modal_shown || state.palette.open || state.dialogs.current.is_some())
    }

    pub(crate) fn window_of(&self, tab: TabId) -> ViewportId {
        let area = self.layout.area_of(tab);
        let mut windows = self.windows.iter();
        windows
            .find(|n| area == Some(Area::Window(n.id)))
            .map_or(ViewportId::ROOT, |n| n.vid)
    }

    fn move_focus(&mut self, ctx: &Context, state: &mut AppState, tab: TabId) {
        let Some(area) = self.layout.area_of(tab) else {
            return;
        };
        let vid = match area {
            Area::Window(id) => self.windows.iter().find(|n| n.id == id).map(|n| n.vid),
            _ => Some(ViewportId::ROOT),
        };
        if let Some(vid) = vid.filter(|_| !ctx.embed_viewports()) {
            ctx.send_viewport_cmd_to(vid, egui::ViewportCommand::Focus);
        }
        ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
        if let Some(v) = SidebarView::from_tab_id(tab) {
            (state.sidebar_view, self.side_view) = (v, Some(v));
            state.focus_sidebar = true;
        } else if is_view(tab) {
            ctx.memory_mut(|m| m.request_focus(area::tab_button_id(tab)));
        } else {
            state.focus_editor = true;
        }
        ctx.request_repaint();
    }

    fn arrived(&mut self, state: &mut AppState, tabs: &[TabId]) {
        let Some(area) = tabs.first().and_then(|t| self.layout.area_of(*t)) else {
            return;
        };
        show_flag(state, area);
        if area.is_sidebar()
            && let Some(v) = tabs.iter().find_map(|t| SidebarView::from_tab_id(*t))
        {
            (state.sidebar_view, self.side_view) = (v, Some(v));
        }
    }

    fn window_geom(&self, state: &AppState, tabs: &[TabId], at: Option<Pos2>) -> AuxWindowGeom {
        let first = tabs.first().copied().unwrap_or_default();
        let geom = if tabs.iter().all(|t| is_view(*t)) {
            let saved = state.config.panel_windows.get(&panel_key(first));
            saved.copied().unwrap_or_else(|| geom_of(PANEL_SIZE))
        } else {
            let size = self.group_rect(first).map_or(WINDOW_SIZE, |r| r.size());
            geom_of((size * 0.75).max(egui::vec2(560.0, 320.0)))
        };
        match at {
            Some(p) => AuxWindowGeom {
                x: Some(p.x),
                y: Some(p.y),
                ..geom
            },
            None => geom,
        }
    }

    fn place(
        &mut self,
        state: &mut AppState,
        tabs: &[TabId],
        place: Place,
        share: f32,
        at: Option<Pos2>,
    ) -> bool {
        let mut tabs = tabs.to_vec();
        if place == Place::NewWindow {
            let main = self.layout.tabs_in(Area::Main);
            let blank = |id: &TabId| {
                let t = state.tabs.tabs.iter().find(|t| t.id == *id);
                tabs.contains(id) && t.is_some_and(iron_sheets_app_core::tabs::Tab::is_blank)
            };
            if !main.is_empty() && main.iter().all(blank) {
                state
                    .status
                    .info(tr("An empty tab stays in the main window"));
                return false;
            }
            for t in tabs
                .iter_mut()
                .filter(|t| **t == SidebarView::Files.tab_id())
            {
                *t = crate::sidebar::trees::copy_of(state, *t);
            }
        }
        let geom = self.window_geom(state, &tabs, at);
        if !self.layout.move_tabs(&tabs, place, share) {
            if place == Place::NewWindow {
                state
                    .status
                    .info(tr("The tab is already alone in its window"));
            }
            return false;
        }
        if let (Place::NewWindow, Some(Area::Window(id))) =
            (place, tabs.first().and_then(|t| self.layout.area_of(*t)))
        {
            self.windows.push(Native::new(id, geom, true));
        }
        self.arrived(state, &tabs);
        true
    }

    fn area_of_place(&self, place: Place) -> Option<Area> {
        match place {
            Place::Tab { group, .. } | Place::Split { group, .. } => {
                self.layout.group(group).map(|(a, _)| a)
            }
            Place::Edge { area, .. } | Place::Area(area) => Some(area),
            Place::NewWindow => None,
        }
    }

    fn copy_out_of_sidebar(
        &self,
        state: &mut AppState,
        tabs: Vec<TabId>,
        place: Place,
    ) -> Vec<TabId> {
        let files = SidebarView::Files.tab_id();
        let leaves = self.layout.area_of(files).is_some_and(Area::is_sidebar)
            && self.area_of_place(place).is_some_and(|a| !a.is_sidebar());
        match tabs[..] {
            [t] if t == files && leaves => vec![crate::sidebar::trees::copy_of(state, t)],
            _ => tabs,
        }
    }

    fn another_tree(&mut self, state: &mut AppState, from: Option<TabId>) {
        let files = SidebarView::Files.tab_id();
        let from = from
            .filter(|t| *t == files || crate::sidebar::trees::is_tree(*t))
            .unwrap_or(files);
        let new = crate::sidebar::trees::copy_of(state, from);
        if new == from {
            return;
        }
        let place = match self.layout.find(from) {
            Some((_, g)) => Place::Split {
                group: g.id,
                side: Side::Bottom,
            },
            None => Place::Area(Area::Left),
        };
        self.layout.move_tabs(&[new], place, 0.5);
        self.arrived(state, &[new]);
    }

    fn edge_bands(&mut self, ctx: &Context) {
        if self.drag.is_none() {
            return;
        }
        let main = self.frames.areas.iter().find(|a| a.area == Area::Main);
        let y = main.map_or_else(|| ctx.content_rect().y_range(), |a| a.rect.y_range());
        let r = Rect::from_x_y_ranges(ctx.content_rect().x_range(), y);
        for (area, band) in [
            (Area::Left, r.with_max_x(r.left() + drag::SIDE_BAND)),
            (Area::Right, r.with_min_x(r.right() - drag::SIDE_BAND)),
        ] {
            if !self.frames.areas.iter().any(|a| a.area == area) {
                let part = r.width() * 0.2;
                self.frames.zones.push(Zone {
                    viewport: ViewportId::ROOT,
                    rect: band,
                    place: Place::Area(area),
                    preview: if area == Area::Left {
                        r.with_max_x(r.left() + part)
                    } else {
                        r.with_min_x(r.right() - part)
                    },
                });
            }
        }
    }

    fn track_stack(&mut self, focused: impl Fn(ViewportId) -> bool) {
        let open = [ViewportId::ROOT]
            .into_iter()
            .chain(self.windows.iter().map(|n| n.vid));
        if let Some(top) = open.into_iter().find(|v| focused(*v))
            && self.stack.last() != Some(&top)
        {
            self.stack.retain(|v| *v != top);
            self.stack.push(top);
        }
    }

    fn front_to_back(&self) -> Vec<ViewportId> {
        let mut open: Vec<ViewportId> = self.windows.iter().rev().map(|n| n.vid).collect();
        open.push(ViewportId::ROOT);
        open.sort_by_key(|v| std::cmp::Reverse(self.stack.iter().position(|s| s == v)));
        open
    }

    fn in_other_window(&self, ctx: &Context, from: ViewportId, p: Pos2, view: bool) -> Over {
        let rect = |v| {
            ctx.input_for(v, |i| {
                Some((i.viewport().inner_rect?, i.pixels_per_point()))
            })
        };
        let Some(origin) = rect(from) else {
            return if from == ViewportId::ROOT {
                Over::Nothing
            } else {
                Over::Unknown
            };
        };
        self.front_to_back()
            .into_iter()
            .filter(|v| *v != from)
            .find_map(|v| {
                let local = drag::to_local(p, origin, rect(v)?)?;
                Some(Over::Window(self.frames.at(v, local, view)))
            })
            .unwrap_or(Over::Nothing)
    }

    fn track_drag(&mut self, ctx: &Context, state: &mut AppState) {
        (self.target, self.ghost) = (None, None);
        self.edge_bands(ctx);
        let Some(d) = &mut self.drag else {
            return;
        };
        let (pos, content, released, down, escape, inner) = ctx.input_for(d.from, |i| {
            (
                i.pointer.latest_pos(),
                i.content_rect(),
                i.pointer.primary_released(),
                i.pointer.primary_down(),
                i.key_pressed(egui::Key::Escape),
                i.viewport().inner_rect,
            )
        });
        if escape || !(released || down) {
            self.drag = None;
            return;
        }
        d.last = pos.or(d.last);
        let Some(d) = &self.drag else {
            return;
        };
        let pos = d.last;
        let view = d.tabs.iter().all(|t| is_view(*t));
        let over = match pos {
            Some(p) if content.contains(p) => Over::Window(self.frames.at(d.from, p, view)),
            Some(p) => self.in_other_window(ctx, d.from, p, view),
            None => Over::Nothing,
        };
        let (place, share) = match over {
            Over::Window(target) => {
                self.target = target.filter(|t| self.layout.changes(&d.tabs, t.place));
                (target.map(|t| t.place), target.map_or(0.5, |t| t.share))
            }
            Over::Nothing => (Some(Place::NewWindow), 0.5),
            Over::Unknown => (Some(Place::Area(Area::Main)), drag::share(view, Area::Main)),
        };
        if released {
            let tabs = d.tabs.clone();
            let at = pos.zip(inner).map(|(p, r)| {
                let screen = r.min + p.to_vec2() - GRAB_OFFSET;
                crate::aux_window::unzoom(ctx, Rect::from_min_max(screen, screen)).min
            });
            (self.drag, self.target) = (None, None);
            if let Some(place) = place {
                let tabs = self.copy_out_of_sidebar(state, tabs, place);
                self.place(state, &tabs, place, share, at);
            }
        } else if let Some(p) = pos {
            let window =
                place == Some(Place::NewWindow) && self.layout.changes(&d.tabs, Place::NewWindow);
            let hint = window.then(|| tr("Release to open in a new window"));
            self.ghost = Some(Ghost {
                viewport: d.from,
                at: p,
                title: d.title.clone(),
                hint,
            });
        }
        ctx.request_repaint();
    }

    fn paint_ghost(&self, ctx: &Context) {
        let ghost = self.ghost.as_ref();
        if let Some(g) = ghost.filter(|g| g.viewport == ctx.viewport_id()) {
            g.show(ctx);
        }
    }

    fn paint_target(&self, ctx: &Context) {
        let Some(t) = self.target.filter(|t| t.viewport == ctx.viewport_id()) else {
            return;
        };
        let style = ctx.global_style();
        let v = &style.visuals;
        let layer = egui::LayerId::new(egui::Order::Foreground, Id::NULL.with("dock_target"));
        let p = ctx.layer_painter(layer);
        match t.preview {
            Preview::Fill(r) => {
                let fill = v.selection.bg_fill.gamma_multiply(0.4);
                p.rect(r, 4.0, fill, v.selection.stroke, egui::StrokeKind::Inside);
            }
            Preview::Insert { x, bar } => {
                let stroke = egui::Stroke::new(look::ACCENT_W, v.selection.stroke.color);
                p.with_clip_rect(bar)
                    .vline(x, bar.y_range().shrink(3.0), stroke);
            }
        }
    }

    fn close_tabs(&mut self, state: &mut AppState) {
        let mut closing = std::mem::take(&mut self.closing);
        self.layout
            .remove_where(|t| is_view(t) && closing.contains(&t));
        let last_copy = |id: &TabId| {
            let tab = state.tabs.tabs.iter().find(|t| t.id == *id);
            tab.and_then(|t| state.docs.get(&t.path))
                .is_some_and(iron_sheets_app_core::docs::Doc::is_last_copy)
        };
        let gone: Vec<TabId> = closing.iter().copied().filter(last_copy).collect();
        if gone.len() > 1 {
            closing.retain(|id| !gone.contains(id));
        }
        let (out, kept) = close_commands(&state.tabs, &closing, |id| asks(state, id));
        state.commands.extend(out);
        if gone.len() > 1 {
            state.commands.push(Command::CloseTabs(gone));
        }
        if kept > 0 {
            state.status.info(trn(
                "{n} tab with unsaved changes was kept",
                "{n} tabs with unsaved changes were kept",
                kept,
            ));
        }
    }

    fn finish(&mut self, ctx: &Context, state: &mut AppState) {
        self.track_drag(ctx, state);
        self.paint_target(ctx);
        self.paint_ghost(ctx);
        if let Some(tab) = self.take_focus.take() {
            self.move_focus(ctx, state, tab);
        }
        #[cfg(all(feature = "webview", windows))]
        if let Some(tab) = ctx.data_mut(|d| d.remove_temp::<u64>(Id::NULL.with("web_to_main"))) {
            self.asks.push((tab, DockOp::To(Area::Main)));
        }
        let asks = std::mem::take(&mut self.asks);
        let acted = !asks.is_empty() || self.clicked.is_some() || !self.closing.is_empty();
        for (tab, op) in asks {
            match op {
                DockOp::FocusStep { forward } => self.focus_step(ctx, state, forward),
                op => self.act(state, tab, op),
            }
        }
        if let Some(tab) = self.clicked.take() {
            if state.ui.editor.keys_on_tab.take() == Some(tab) {
                state.focus_editor = true;
            }
            self.layout.show(tab);
            self.arrived(state, &[tab]);
        }
        let active = state.tabs.active_tab().map(|t| t.id);
        let focused = self
            .layout
            .focused_tab()
            .filter(|t| Some(*t) != active && !self.closing.contains(t));
        if let Some(i) = focused.and_then(|id| state.tabs.tabs.iter().position(|t| t.id == id)) {
            state.commands.push(Command::ActivateTab(i));
            ctx.request_repaint();
        }
        self.close_tabs(state);
        if acted {
            ctx.request_repaint();
        }
        self.find_keyboard(ctx);
        let ask = self.ask_in_main.take();
        if let Some(name) = ask.filter(|_| self.keyboard_at == ViewportId::ROOT) {
            ctx.send_viewport_cmd_to(ViewportId::ROOT, egui::ViewportCommand::Focus);
            state.status.info(fill(
                tr("Unsaved changes in {name}: answer in the main window"),
                &[("name", &name)],
            ));
        }
        let groups = self.layout.groups();
        self.strips
            .retain(|id, _| groups.iter().any(|(_, g)| g.id == *id));
        let files = SidebarView::Files.tab_id();
        let drawn = self.layout.is_shown(files)
            && self
                .layout
                .area_of(files)
                .is_some_and(|a| self.frames.areas.iter().any(|f| f.area == a));
        if !drawn {
            crate::sidebar::files::finish_close(state);
        }
        crate::sidebar::trees::retain(state, |id| self.layout.contains(id));
        let sig = (
            self.layout.revision(),
            self.geom_revision,
            crate::sidebar::trees::sig(state),
        );
        if self.exported != Some(sig) || state.dock_layout.is_none() {
            state.dock_layout = Some(DockLayout {
                trees: crate::sidebar::trees::export(state),
                ..self.export()
            });
            self.exported = Some(sig);
        }
    }
}

enum Over {
    Window(Option<Target>),
    Nothing,
    Unknown,
}

fn close_commands(
    tabs: &Tabs,
    closing: &[TabId],
    dirty: impl Fn(TabId) -> bool,
) -> (Vec<Command>, usize) {
    let mut at: Vec<usize> = closing
        .iter()
        .filter_map(|id| tabs.tabs.iter().position(|t| t.id == *id))
        .collect();
    at.sort_unstable_by(|a, b| b.cmp(a));
    at.dedup();
    let (mut out, mut asked, mut kept) = (Vec::new(), false, 0);
    for i in at {
        if dirty(tabs.tabs[i].id) {
            if asked {
                kept += 1;
                continue;
            }
            asked = true;
        }
        out.push(Command::CloseTab(i));
    }
    (out, kept)
}

struct Ghost {
    viewport: ViewportId,
    at: Pos2,
    title: String,
    hint: Option<&'static str>,
}

impl Ghost {
    fn show(&self, ctx: &Context) {
        egui::Area::new(Id::unique("dock_drag_hint"))
            .order(egui::Order::Tooltip)
            .fixed_pos(self.at + egui::vec2(16.0, 18.0))
            .interactable(false)
            .show(ctx, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.label(&self.title);
                    if let Some(h) = self.hint {
                        ui.weak(h);
                    }
                });
            });
    }
}
