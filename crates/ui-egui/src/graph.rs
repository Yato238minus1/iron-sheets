use crate::command::Command;
use crate::state::AppState;
use egui::{Color32, Pos2, Rect, Sense, Vec2, WidgetInfo, pos2, vec2};
use iron_sheets_app_core::graph::{Graph, Msg, NodeKind, Opts, Worker};
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_core::index::Index;
use parking_lot::RwLock;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const DEBOUNCE: Duration = Duration::from_millis(300);
const TYPING: Duration = Duration::from_millis(150);
const LABEL_ZOOM: f32 = 1.4;
const MAX_LABELS: usize = 300;
const FEW: usize = 40;
const DISC: usize = 8;

#[derive(Default)]
pub struct GraphUi {
    worker: Option<Worker>,
    index: Option<Arc<RwLock<Index>>>,
    sent: Option<(Opts, u64)>,
    seen: Option<(u64, Instant)>,
    filter: String,
    applied: String,
    filter_at: Option<Instant>,
    pan: Vec2,
    zoom: f32,
    auto_fit: bool,
    fit_key: Option<(bool, Option<PathBuf>)>,
    hover: Option<u32>,
    drag: Option<(PathBuf, Pos2)>,
    press: Option<PathBuf>,
    panning: bool,
    adj: Option<(Arc<Graph>, Vec<Vec<u32>>)>,
    rect: Option<Rect>,
    failed: bool,
    mesh: Option<MeshCache>,
    eased: Vec<[f32; 2]>,
    eased_at: Option<f64>,
}

type MeshKey = (
    Vec2,
    f32,
    Option<u32>,
    Option<(u32, Pos2)>,
    Rect,
    [Color32; 4],
);
type MeshCache = (Arc<[[f32; 2]]>, MeshKey, Arc<egui::Mesh>);

impl GraphUi {
    fn rect(&self) -> Rect {
        self.rect.unwrap_or(Rect::ZERO)
    }

    pub fn busy(&mut self) -> bool {
        self.worker.as_mut().is_some_and(|w| {
            w.poll();
            w.busy()
        })
    }

    pub fn graph(&self) -> Option<&Graph> {
        self.worker.as_ref()?.latest.as_ref().map(|s| &*s.graph)
    }

    pub fn is_pinned(&self, path: &Path) -> bool {
        self.worker
            .as_ref()
            .and_then(|w| w.latest.as_ref())
            .and_then(|s| {
                let i = s.graph.nodes.iter().position(|n| n.path == path)?;
                s.pinned.get(i).copied()
            })
            .unwrap_or(false)
    }

    pub fn hovered(&self) -> Option<&Path> {
        Some(&self.graph()?.nodes.get(self.hover? as usize)?.path)
    }

    pub fn screen_of(&self, path: &Path) -> Option<Pos2> {
        let s = self.worker.as_ref()?.latest.as_ref()?;
        let i = s.graph.nodes.iter().position(|n| n.path == path)?;
        Some(self.to_screen(*s.pos.get(i)?))
    }

    fn reset(&mut self) {
        (self.worker, self.sent, self.seen, self.hover, self.drag) = (None, None, None, None, None);
        (self.adj, self.mesh, self.fit_key, self.auto_fit) = (None, None, None, true);
        self.eased.clear();
    }

    fn to_screen(&self, p: [f32; 2]) -> Pos2 {
        self.rect().center() + self.pan + vec2(p[0], p[1]) * self.zoom
    }

    fn to_world(&self, s: Pos2) -> [f32; 2] {
        let w = (s - self.rect().center() - self.pan) / self.zoom;
        [w.x, w.y]
    }

    fn keep_view(&mut self, rect: Rect) {
        let Some(old) = self.rect.filter(|o| o.size() != rect.size()) else {
            return;
        };
        if old.width().min(old.height()) < 40.0 || rect.width().min(rect.height()) < 40.0 {
            return;
        }
        let k = (rect.area() / old.area()).sqrt();
        self.zoom = (self.zoom * k).clamp(0.02, 8.0);
        self.pan *= k;
    }

    fn fit(&mut self, pos: &[[f32; 2]]) {
        let mut b = Rect::NOTHING;
        for p in pos {
            b.extend_with(pos2(p[0], p[1]));
        }
        if !b.is_positive() && pos.len() > 1 {
            return;
        }
        let size = b.size().max(vec2(80.0, 80.0));
        let avail = self.rect().shrink(24.0).size().max(vec2(40.0, 40.0));
        self.zoom = (avail.x / size.x).min(avail.y / size.y).clamp(0.02, 4.0);
        self.pan = -b.center().to_vec2() * self.zoom;
    }
}

fn opts(state: &AppState, filter: &str) -> Opts {
    let c = &state.config;
    let local = c.graph_local.then(|| {
        let p = state
            .tabs
            .active_tab()
            .map(|t| t.path.clone())
            .unwrap_or_default();
        (p, c.graph_depth.clamp(1, 3) as u8)
    });
    Opts {
        local,
        filter: filter.to_string(),
        orphans: c.graph_orphans,
        attachments: c.graph_attachments,
        tag_colors: c.graph_tag_colors,
        tag_gravity: c.graph_tag_gravity,
        groups: c.graph_groups.clone(),
        animate: c.graph_animate,
    }
}

fn toolbar(ui: &mut egui::Ui, state: &mut AppState, g: &mut GraphUi) {
    let mut changed = false;
    let take_focus = std::mem::take(&mut state.focus_sidebar);
    ui.horizontal_wrapped(|ui| {
        let c = &mut state.config;
        for (local, label) in [(false, tr("Global")), (true, tr("Local"))] {
            if ui.selectable_label(c.graph_local == local, label).clicked()
                && c.graph_local != local
            {
                c.graph_local = local;
                changed = true;
            }
        }
        if c.graph_local {
            let name = ui.label(tr("Depth"));
            changed |= ui
                .add(egui::DragValue::new(&mut c.graph_depth).range(1..=3))
                .labelled_by(name.id)
                .changed();
        }
        let filter = ui.add(
            egui::TextEdit::singleline(&mut g.filter)
                .hint_text(tr("Filter: name, tag:x, path:x"))
                .desired_width(160.0),
        );
        if take_focus {
            filter.request_focus();
        }
        if filter.changed() {
            g.filter_at = Some(Instant::now());
        }
        for (v, label) in [
            (&mut c.graph_orphans, tr("Orphans")),
            (
                &mut c.graph_attachments,
                tr("Attachments and missing notes"),
            ),
            (&mut c.graph_tag_colors, tr("Tag colours")),
            (&mut c.graph_tag_gravity, tr("Tag gravity")),
        ] {
            changed |= ui.checkbox(v, label).changed();
        }
    });
    if changed {
        state.touch_config();
    }
}

fn request(ui: &egui::Ui, state: &mut AppState, g: &mut GraphUi, want: &Opts) {
    let index = state.indexer.index();
    if g.index.as_ref().is_some_and(|a| !Arc::ptr_eq(a, &index)) {
        g.reset();
    }
    g.index = Some(index);
    let Some(generation) = state.indexer.index().try_read().map(|ix| ix.generation()) else {
        ui.ctx().request_repaint_after(DEBOUNCE);
        return;
    };
    if g.worker.is_none() && !g.failed {
        match Worker::spawn(state.indexer.index(), state.waker.clone()) {
            Ok(w) => g.worker = Some(w),
            Err(e) => {
                g.failed = true;
                state.status.error(fill(
                    tr("The graph view could not start its worker: {error}"),
                    &[("error", &e.to_string())],
                ));
            }
        }
    }
    let Some(w) = g.worker.as_mut() else { return };
    let send = match &g.sent {
        None => true,
        Some((o, _)) if o != want => true,
        Some((_, s)) if *s == generation => false,
        Some(_) => match g.seen {
            Some((sg, at)) if sg == generation => {
                let ready = at.elapsed() >= DEBOUNCE;
                if !ready {
                    ui.ctx()
                        .request_repaint_after(DEBOUNCE.saturating_sub(at.elapsed()));
                }
                ready
            }
            _ => {
                g.seen = Some((generation, Instant::now()));
                ui.ctx().request_repaint_after(DEBOUNCE);
                false
            }
        },
    };
    if send {
        w.send(Msg::Build(want.clone()));
        g.sent = Some((want.clone(), generation));
    }
}

pub fn show(ui: &mut egui::Ui, state: &mut AppState) {
    let mut g = std::mem::take(&mut state.ui.graph);
    if g.zoom == 0.0 {
        (g.zoom, g.auto_fit) = (1.0, true);
    }
    toolbar(ui, state, &mut g);
    ui.separator();
    if let Some(t) = g.filter_at {
        if t.elapsed() >= TYPING {
            (g.applied, g.filter_at) = (g.filter.clone(), None);
        } else {
            ui.ctx()
                .request_repaint_after(TYPING.saturating_sub(t.elapsed()));
        }
    }
    let want = opts(state, &g.applied);
    request(ui, state, &mut g, &want);
    let focused = ui.input(|i| i.focused);
    let animate = state.config.graph_animate && focused;
    if let Some(w) = g.worker.as_mut() {
        if focused || w.busy() {
            w.shown();
        }
        w.poll();
    }
    let rect = ui.available_rect_before_wrap();
    g.keep_view(rect);
    g.rect = Some(rect);
    let resp = ui.allocate_rect(rect, Sense::click_and_drag());
    let key = (state.config.graph_local, want.local.map(|l| l.0));
    if g.fit_key.as_ref() != Some(&key) {
        (g.fit_key, g.auto_fit) = (Some(key), true);
    }
    let snap = g
        .worker
        .as_ref()
        .and_then(|w| w.latest.as_ref())
        .map(|s| (s.graph.clone(), s.pos.clone(), s.pinned.clone()))
        .filter(|s| s.1.len() == s.0.nodes.len() && s.2.len() == s.0.nodes.len());
    let empty = match &snap {
        None if g.failed => Some(tr("The graph view could not start")),
        None => Some(if state.indexer.status().scanning {
            tr("Indexing notes…")
        } else {
            tr("Laying out the graph…")
        }),
        Some((gr, _, _)) if gr.nodes.is_empty() => Some(empty_text(state, &g, gr)),
        _ => None,
    };
    if let Some(text) = empty {
        resp.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, text));
        ui.painter_at(rect).text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            text,
            egui::TextStyle::Body.resolve(ui.style()),
            ui.visuals().weak_text_color(),
        );
        state.ui.graph = g;
        return;
    }
    let Some((graph, pos, pinned)) = snap else {
        state.ui.graph = g;
        return;
    };
    if g.adj.as_ref().is_none_or(|a| !Arc::ptr_eq(&a.0, &graph)) {
        g.adj = Some((graph.clone(), graph.neighbors()));
        g.hover = None;
    }
    let adj = g.adj.take().map(|a| a.1).unwrap_or_default();
    let snap_pos = pos.clone();
    let mut pos = pos.to_vec();
    if animate {
        ease(ui, &mut g, &mut pos);
    }
    let drag = drag_index(&g, &graph);
    if let Some((i, at)) = drag {
        if let Some(p) = pos.get_mut(i as usize) {
            *p = g.to_world(at);
        }
    }
    if g.auto_fit {
        g.fit(&pos);
    }
    interact(ui, state, &mut g, &resp, &graph, &adj, &pos);
    let v = ui.visuals();
    let colors = [
        v.text_color(),
        v.weak_text_color(),
        v.selection.stroke.color,
        v.warn_fg_color,
    ];
    let key: MeshKey = (
        g.pan,
        g.zoom,
        g.hover,
        drag_index(&g, &graph),
        g.rect(),
        colors,
    );
    let mesh = match &g.mesh {
        Some((p, k, m)) if !animate && Arc::ptr_eq(p, &snap_pos) && *k == key => m.clone(),
        _ => Arc::new(mesh(ui, &g, &graph, &adj, &pos, &pinned)),
    };
    g.mesh = Some((snap_pos, key, mesh.clone()));
    ui.painter_at(rect).add(egui::Shape::mesh(mesh));
    labels(ui, &g, &graph, &adj, &pos);
    let text = fill(
        tr("Graph: {notes} nodes, {links} links"),
        &[
            ("notes", &graph.nodes.len().to_string()),
            ("links", &graph.edges.len().to_string()),
        ],
    );
    resp.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, &text));
    if graph.edges.is_empty() {
        ui.painter_at(rect).text(
            rect.center_top() + vec2(0.0, 8.0),
            egui::Align2::CENTER_TOP,
            tr("No links between these notes yet"),
            egui::TextStyle::Small.resolve(ui.style()),
            ui.visuals().weak_text_color(),
        );
    }
    g.adj = Some((graph.clone(), adj));
    state.ui.graph = g;
}

fn ease(ui: &egui::Ui, g: &mut GraphUi, pos: &mut [[f32; 2]]) {
    let now = ui.input(|i| i.time);
    let dt = g.eased_at.map_or(1.0, |t| (now - t) as f32);
    g.eased_at = Some(now);
    if g.eased.len() == pos.len() {
        let k = 1.0 - (-dt * 20.0).exp();
        for (e, p) in g.eased.iter_mut().zip(pos.iter_mut()) {
            e[0] += (p[0] - e[0]) * k;
            e[1] += (p[1] - e[1]) * k;
            *p = *e;
        }
    } else {
        g.eased = pos.to_vec();
    }
    ui.ctx().request_repaint();
}

fn empty_text(state: &AppState, g: &GraphUi, gr: &Graph) -> &'static str {
    let c = &state.config;
    if gr.total_notes == 0 {
        if state.indexer.status().scanning {
            tr("Indexing notes…")
        } else if state.workspace.roots.is_empty() {
            tr("No folders in this workspace: add one to see its notes")
        } else {
            tr("No notes in this workspace")
        }
    } else if !g.applied.trim().is_empty() {
        tr("No notes match the filter")
    } else if c.graph_local && gr.center.is_none() {
        tr("Open a note to see its local graph")
    } else {
        tr("No links between notes yet: turn on Orphans to see every note")
    }
}

fn drag_index(g: &GraphUi, graph: &Graph) -> Option<(u32, Pos2)> {
    let (path, at) = g.drag.as_ref()?;
    let i = graph.nodes.iter().position(|n| &n.path == path)?;
    Some((i as u32, *at))
}

fn radius(deg: usize, zoom: f32) -> f32 {
    ((4.0 + 1.5 * (deg as f32).sqrt()) * zoom).clamp(1.5, 40.0)
}

fn interact(
    ui: &egui::Ui,
    state: &mut AppState,
    g: &mut GraphUi,
    resp: &egui::Response,
    graph: &Graph,
    adj: &[Vec<u32>],
    pos: &[[f32; 2]],
) {
    let ptr = resp.hover_pos();
    if g.drag.is_none() && !g.panning {
        g.hover = ptr.and_then(|p| {
            let mut best: Option<(u32, f32)> = None;
            for (i, (w, a)) in pos.iter().zip(adj).enumerate() {
                let d = g.to_screen(*w).distance(p);
                let r = radius(a.len(), g.zoom).max(5.0);
                if d <= r && best.is_none_or(|b| d < b.1) {
                    best = Some((i as u32, d));
                }
            }
            best.map(|b| b.0)
        });
    }
    if let Some(p) = ptr {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            ui.ctx().input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
            let w = g.to_world(p);
            g.zoom = (g.zoom * (scroll * 0.003).exp()).clamp(0.02, 8.0);
            g.pan = p - g.rect().center() - vec2(w[0], w[1]) * g.zoom;
            g.auto_fit = false;
        }
    }
    if ptr.is_some() && ui.input(|i| i.pointer.primary_pressed()) {
        g.press = g
            .hover
            .and_then(|i| graph.nodes.get(i as usize))
            .map(|n| n.path.clone());
    }
    if resp.drag_started() {
        match g.press.take() {
            Some(path) => g.drag = ptr.map(|p| (path, p)),
            None => g.panning = true,
        }
    }
    if resp.dragged() {
        if let (Some(path), Some(p)) = (
            g.drag.as_ref().map(|d| d.0.clone()),
            resp.interact_pointer_pos(),
        ) {
            let world = g.to_world(p);
            if let Some(w) = g.worker.as_mut() {
                w.send(Msg::Pin(path.clone(), world));
            }
            g.drag = Some((path, p));
        } else if g.panning {
            g.pan += resp.drag_delta();
            g.auto_fit = false;
        }
    }
    if resp.drag_stopped() {
        g.drag = None;
        g.panning = false;
    }
    if let Some(n) = g.hover.and_then(|i| graph.nodes.get(i as usize)) {
        if resp.clicked() {
            let new_tab = ui.input(|i| i.modifiers.command);
            state.commands.push(match n.kind {
                NodeKind::Unresolved => Command::OpenLink {
                    note: n.label.clone(),
                    heading: None,
                    from: None,
                    new_tab,
                },
                _ => Command::OpenPath {
                    path: n.path.clone(),
                    new_tab,
                    line: None,
                },
            });
        }
        if resp.secondary_clicked() {
            if let Some(w) = g.worker.as_mut() {
                w.send(Msg::Unpin(n.path.clone()));
            }
        }
        resp.clone().on_hover_ui_at_pointer(|ui| {
            crate::theme::tip_label(ui, egui::RichText::new(&n.label).strong());
            if !n.tags.is_empty() {
                ui.label(
                    n.tags
                        .iter()
                        .map(|t| format!("#{t}"))
                        .collect::<Vec<_>>()
                        .join(" "),
                );
            }
            ui.weak(match n.kind {
                NodeKind::Unresolved => tr("Missing note: click to create it"),
                _ => tr(
                    "Click to open, Ctrl+click in a new tab; drag to pin, right-click to release",
                ),
            });
        });
    }
}

fn node_color(v: &egui::Visuals, graph: &Graph, i: usize) -> Color32 {
    let Some(n) = graph.nodes.get(i) else {
        return v.weak_text_color();
    };
    if graph.center == Some(i as u32) {
        return v.selection.stroke.color;
    }
    match (n.color, n.kind) {
        (Some([r, g, b]), _) => Color32::from_rgb(r, g, b),
        (None, NodeKind::Note) => v.text_color().gamma_multiply(0.7),
        (None, NodeKind::Attachment) => v.warn_fg_color.gamma_multiply(0.8),
        (None, NodeKind::Unresolved) => v.weak_text_color().gamma_multiply(0.5),
    }
}

fn mesh(
    ui: &egui::Ui,
    g: &GraphUi,
    graph: &Graph,
    adj: &[Vec<u32>],
    pos: &[[f32; 2]],
    pinned: &[bool],
) -> egui::Mesh {
    let v = ui.visuals();
    let clip = g.rect().expand(40.0);
    let scr: Vec<Pos2> = pos.iter().map(|p| g.to_screen(*p)).collect();
    let mut near = vec![g.hover.is_none(); adj.len()];
    for &i in g.hover.iter().chain(
        g.hover
            .and_then(|h| adj.get(h as usize))
            .into_iter()
            .flatten(),
    ) {
        if let Some(n) = near.get_mut(i as usize) {
            *n = true;
        }
    }
    let lit = |i: u32| near[i as usize];
    let mut mesh = egui::Mesh::default();
    let edge = v.weak_text_color().gamma_multiply(0.35);
    let dim = |c: Color32, on: bool| if on { c } else { c.gamma_multiply(0.2) };
    let width = (0.6 * g.zoom.sqrt()).clamp(0.5, 1.5);
    for &(a, b) in &graph.edges {
        let (Some(&p), Some(&q)) = (scr.get(a as usize), scr.get(b as usize)) else {
            continue;
        };
        if !clip.intersects(Rect::from_two_pos(p, q)) {
            continue;
        }
        let hot = g.hover.is_some_and(|h| h == a || h == b);
        let (c, w) = if hot {
            (v.selection.stroke.color, width * 2.0)
        } else {
            (dim(edge, g.hover.is_none()), width)
        };
        quad(&mut mesh, p, q, w, c);
    }
    for (i, (&p, a)) in scr.iter().zip(adj).enumerate() {
        let r = radius(a.len(), g.zoom);
        if !clip.contains(p) {
            continue;
        }
        if pinned.get(i).copied().unwrap_or(false) {
            disc(
                &mut mesh,
                p,
                r + 2.5,
                dim(v.selection.stroke.color, lit(i as u32)),
            );
            disc(
                &mut mesh,
                p,
                r + 1.0,
                dim(v.extreme_bg_color, lit(i as u32)),
            );
        }
        disc(&mut mesh, p, r, dim(node_color(v, graph, i), lit(i as u32)));
    }
    mesh
}

fn labels(ui: &egui::Ui, g: &GraphUi, graph: &Graph, adj: &[Vec<u32>], pos: &[[f32; 2]]) {
    let v = ui.visuals();
    let scr: Vec<Pos2> = pos.iter().map(|p| g.to_screen(*p)).collect();
    let painter = ui.painter_at(g.rect());
    let font = egui::TextStyle::Small.resolve(ui.style());
    let mut labels: Vec<usize> = Vec::new();
    if let Some(h) = g.hover.filter(|&h| (h as usize) < scr.len()) {
        labels.push(h as usize);
        labels.extend(
            adj.get(h as usize)
                .into_iter()
                .flatten()
                .map(|&j| j as usize)
                .filter(|&j| scr.get(j).is_some_and(|p| g.rect().contains(*p)))
                .take(MAX_LABELS),
        );
    } else {
        let seen: Vec<usize> = (0..scr.len())
            .filter(|&i| g.rect().contains(scr[i]))
            .collect();
        if g.zoom >= LABEL_ZOOM || seen.len() <= FEW {
            labels.extend(seen.into_iter().take(MAX_LABELS));
        }
    }
    for i in labels {
        let (Some(p), Some(a), Some(n)) = (scr.get(i), adj.get(i), graph.nodes.get(i)) else {
            continue;
        };
        let at = *p + vec2(0.0, radius(a.len(), g.zoom) + 2.0);
        painter.text(
            at,
            egui::Align2::CENTER_TOP,
            &n.label,
            font.clone(),
            v.text_color(),
        );
    }
}

fn quad(mesh: &mut egui::Mesh, p: Pos2, q: Pos2, w: f32, c: Color32) {
    let d = q - p;
    let len = d.length();
    if len < 0.5 {
        return;
    }
    let n = vec2(-d.y, d.x) / len * (w / 2.0);
    let i = mesh.vertices.len() as u32;
    for at in [p + n, p - n, q - n, q + n] {
        mesh.colored_vertex(at, c);
    }
    mesh.add_triangle(i, i + 1, i + 2);
    mesh.add_triangle(i, i + 2, i + 3);
}

fn disc(mesh: &mut egui::Mesh, c: Pos2, r: f32, col: Color32) {
    let i = mesh.vertices.len() as u32;
    mesh.colored_vertex(c, col);
    for k in 0..DISC {
        let a = k as f32 / DISC as f32 * std::f32::consts::TAU;
        mesh.colored_vertex(c + vec2(a.cos(), a.sin()) * r, col);
    }
    for k in 0..DISC as u32 {
        mesh.add_triangle(i, i + 1 + k, i + 1 + (k + 1) % DISC as u32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resizing_the_canvas_down_and_back_keeps_the_zoom() {
        let big = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        let mut g = GraphUi {
            zoom: 1.5,
            pan: vec2(30.0, -12.0),
            rect: Some(big),
            ..Default::default()
        };
        for r in [Rect::from_min_size(Pos2::ZERO, vec2(400.0, 600.0)), big] {
            g.keep_view(r);
            g.rect = Some(r);
        }
        assert!((g.zoom - 1.5).abs() < 1e-4, "zoom {}", g.zoom);
        assert!(
            (g.pan - vec2(30.0, -12.0)).length() < 1e-3,
            "pan {:?}",
            g.pan
        );
    }
}
