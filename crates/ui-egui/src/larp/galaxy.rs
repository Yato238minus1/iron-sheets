use super::gl_renderer::{DrawParams, GlState, GpuUploadData, build_gpu_upload};
use crate::command::Command;
use crate::state::AppState;
use egui::{Color32, FontId, Id, Pos2, Rect, Sense, Stroke, UiBuilder, pos2, vec2};
use iron_sheets_app_core::i18n::{fill, tr};
use iron_sheets_app_core::larp::galaxy::{
    BLACK_HOLE_RADIUS, BodyKind, Camera3D, GalaxyBuilder, GalaxyGraph,
};
use std::sync::Arc;
use std::time::Instant;

pub struct GalaxyPanel {
    pub builder: GalaxyBuilder,
    pub camera: Camera3D,
    pub gl: GlState,
    pub sim_time: f32,
    pub paused: bool,
    pub show_labels: bool,
    pub glow_strength: f32,
    pub solar_mix: f32,
    pub filter: String,
    pub hovered: Option<usize>,
    pub selected: Option<usize>,
    last_time: Option<f64>,
    upload_rev: u64,
    last_upload_key: Option<(u64, Option<usize>, Option<usize>, String)>,
    cached_upload: Option<Arc<GpuUploadData>>,
}

impl Default for GalaxyPanel {
    fn default() -> Self {
        Self {
            builder: GalaxyBuilder::default(),
            camera: Camera3D::default(),
            gl: GlState::default(),
            sim_time: 0.0,
            paused: false,
            show_labels: true,
            glow_strength: 1.0,
            solar_mix: 0.0,
            filter: String::new(),
            hovered: None,
            selected: None,
            last_time: None,
            upload_rev: 0,
            last_upload_key: None,
            cached_upload: None,
        }
    }
}

impl GalaxyPanel {
    pub fn destroy(&self, gl: &eframe::glow::Context) {
        self.gl.destroy(gl);
    }

    fn upload_for(
        &mut self,
        graph: Option<&GalaxyGraph>,
        filter_lc: &str,
    ) -> ((u64, u64), Option<Arc<GpuUploadData>>) {
        let g_gen = graph.map_or(0, |g| g.generation);
        let key = (g_gen, self.hovered, self.selected, filter_lc.to_owned());
        if self.last_upload_key.as_ref() != Some(&key) {
            self.upload_rev = self.upload_rev.wrapping_add(1).max(1);
            self.cached_upload = Some(match graph {
                Some(g) => build_gpu_upload(g, self.hovered, self.selected, filter_lc),
                None => Arc::new(GpuUploadData {
                    star_count: 0,
                    edge_vertex_count: 0,
                    orbit_vertex_count: 0,
                    star_floats: Vec::new(),
                    edge_floats: Vec::new(),
                    orbit_floats: Vec::new(),
                }),
            });
            self.last_upload_key = Some(key);
        }
        let sig = (g_gen, self.upload_rev);
        let payload = if self.gl.needs_upload(sig) {
            self.gl.mark_uploaded(sig);
            self.cached_upload.clone()
        } else {
            None
        };
        (sig, payload)
    }
}

pub fn show(ui: &mut egui::Ui, state: &mut AppState, _tab_idx: usize) {
    let t0 = Instant::now();
    if !state.config.galaxy_active() {
        disabled_state(ui, state);
        return;
    }

    let ix_arc = state.indexer.index();
    let ix_gen = ix_arc.try_read().map(|ix| ix.generation());
    if let Some(g) = ix_gen {
        if state.ui.galaxy.builder.requested_gen != Some(g) {
            state
                .ui
                .galaxy
                .builder
                .request(ix_arc, g, state.waker.clone());
        }
    }
    state.ui.galaxy.builder.poll();

    let rect = ui.available_rect_before_wrap();
    let mut panel = std::mem::take(&mut state.ui.galaxy);
    let graph = panel.builder.latest.clone();
    let anim_on = state.config.animations;
    let now_s = ui.ctx().input(|i| i.time);
    let dt = match panel.last_time {
        Some(prev) => ((now_s - prev) as f32).clamp(0.0, 0.05),
        None => 0.0,
    };
    panel.last_time = Some(now_s);
    if !panel.paused && anim_on {
        panel.sim_time = (panel.sim_time + dt) % 10_000.0;
    }
    let target_mix = if state.config.larp_galaxy_solar_systems {
        1.0
    } else {
        0.0
    };
    if anim_on {
        let step = (dt * 3.5).clamp(0.0, 1.0);
        if (target_mix - panel.solar_mix).abs() <= step {
            panel.solar_mix = target_mix;
        } else if target_mix > panel.solar_mix {
            panel.solar_mix += step;
        } else {
            panel.solar_mix -= step;
        }
    } else {
        panel.solar_mix = target_mix;
    }

    let frame = egui::Frame::NONE.fill(Color32::from_rgb(5, 7, 15));
    frame.show(ui, |ui| {
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        let pointer = ui.ctx().input(|i| i.pointer.latest_pos());
        if pointer.is_some_and(|p| rect.contains(p)) {
            let frame_nr = ui.ctx().cumulative_frame_nr();
            ui.ctx().data_mut(|d| {
                d.insert_temp(crate::app::wheel_owner_id(), (rect, frame_nr));
            });
        }

        let hud_area = Rect::from_min_size(
            rect.left_top() + vec2(12.0, 12.0),
            vec2((rect.width() - 24.0).max(0.0), 36.0),
        );
        let card_area = Rect::from_min_size(
            pos2(rect.left() + 12.0, (rect.bottom() - 104.0).max(rect.top() + 56.0)),
            vec2(290.0f32.min((rect.width() - 24.0).max(0.0)), 92.0),
        );
        let over_hud = pointer.is_some_and(|p| {
            hud_area.contains(p) || (panel.selected.is_some() && card_area.contains(p))
        });

        let shift = ui.ctx().input(|i| i.modifiers.shift);
        if resp.dragged_by(egui::PointerButton::Primary) && !shift {
            let d = resp.drag_delta();
            panel.camera.orbit(d.x, d.y);
        } else if resp.dragged_by(egui::PointerButton::Middle)
            || resp.dragged_by(egui::PointerButton::Secondary)
            || (resp.dragged_by(egui::PointerButton::Primary) && shift)
        {
            let d = resp.drag_delta();
            panel.camera.pan(d.x, d.y);
        }

        if resp.hovered() {
            let (scroll_y, zoom_d) = ui
                .ctx()
                .input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            if scroll_y.abs() > 0.01 {
                panel.camera.zoom((-scroll_y * 0.0022).exp());
            } else if (zoom_d - 1.0).abs() > 1e-4 {
                panel.camera.zoom(1.0 / zoom_d);
            }
        }

        let aspect = (rect.width() / rect.height().max(1.0)).max(0.01);
        let filter_lc = panel.filter.trim().to_lowercase();

        if let Some(g) = &graph {
            if panel.selected.is_some_and(|i| i >= g.nodes.len()) {
                panel.selected = None;
            }
            if !over_hud && resp.hovered() {
                if let Some(p) = pointer {
                    panel.hovered = panel.camera.pick_star(
                        g,
                        panel.sim_time,
                        panel.solar_mix,
                        aspect,
                        [rect.width(), rect.height()],
                        [p.x - rect.left(), p.y - rect.top()],
                        14.0,
                    );
                }
            } else if !resp.hovered() {
                panel.hovered = None;
            }
            if !over_hud && resp.clicked() {
                panel.selected = panel.hovered;
            }
            if !over_hud && resp.double_clicked() {
                if let Some(idx) = panel.hovered.or(panel.selected) {
                    if let Some(node) = g.nodes.get(idx) {
                        state.commands.push(Command::OpenPath {
                            path: node.path.clone(),
                            new_tab: true,
                            line: None,
                        });
                    }
                }
            }
        } else {
            panel.hovered = None;
            panel.selected = None;
        }

        if let Some(idx) = panel.selected {
            if !ui.ctx().egui_wants_keyboard_input()
                && ui.ctx().input(|i| i.key_pressed(egui::Key::Enter))
            {
                if let Some(node) = graph.as_ref().and_then(|g| g.nodes.get(idx)) {
                    state.commands.push(Command::OpenPath {
                        path: node.path.clone(),
                        new_tab: true,
                        line: None,
                    });
                }
            }
        }

        let painter = ui.painter_at(rect);
        let use_gl = state.ui.has_gl && panel.gl.failed().is_none();
        if use_gl {
            let (cam_right, cam_up) = panel.camera.right_up_vectors();
            let (upload_sig, upload) = panel.upload_for(graph.as_deref(), &filter_lc);
            let params = DrawParams {
                view_proj: panel.camera.view_proj(aspect),
                inv_view_proj: panel.camera.inv_view_proj(aspect),
                cam_pos: panel.camera.eye_pos(),
                cam_right,
                cam_up,
                time: panel.sim_time,
                glow_strength: panel.glow_strength,
                solar_mix: panel.solar_mix,
                classic_style: state.config.larp_galaxy_classic,
                aspect,
                upload_sig,
                upload,
            };
            painter.add(egui::Shape::Callback(panel.gl.paint_callback(rect, params)));
        } else {
            paint_cpu_fallback(
                &painter,
                rect,
                &panel.camera,
                aspect,
                graph.as_deref(),
                panel.sim_time,
                panel.solar_mix,
                state.config.larp_galaxy_classic,
                panel.hovered,
                panel.selected,
                &filter_lc,
                panel.glow_strength,
            );
        }

        if let Some(g) = &graph {
            paint_labels(
                &painter,
                rect,
                &panel.camera,
                aspect,
                g,
                panel.sim_time,
                panel.solar_mix,
                panel.hovered,
                panel.selected,
                panel.show_labels,
                &filter_lc,
            );
        }

        let mut toggles = (
            state.config.larp_galaxy_solar_systems,
            state.config.larp_galaxy_classic,
        );
        let (solar_toggled, classic_toggled) = draw_hud(
            ui,
            rect,
            &mut panel,
            graph.as_deref(),
            use_gl,
            &mut toggles,
            &mut state.commands,
        );
        if solar_toggled || classic_toggled {
            let (solar_on, _) = toggles;
            state.config.larp_galaxy_solar_systems = toggles.0;
            state.config.larp_galaxy_classic = toggles.1;
            state.touch_config();
            if solar_toggled && !anim_on {
                panel.solar_mix = if solar_on { 1.0 } else { 0.0 };
            }
        }
    });

    let target_mix = if state.config.larp_galaxy_solar_systems {
        1.0
    } else {
        0.0
    };
    if panel.builder.in_flight
        || (!panel.paused && anim_on)
        || (panel.solar_mix - target_mix).abs() > 0.002
    {
        ui.ctx().request_repaint();
    }
    state.ui.galaxy = panel;
    state.perf.record("galaxy_frame", t0.elapsed());
}

fn disabled_state(ui: &mut egui::Ui, state: &mut AppState) {
    let pro_off = state.config.module_larp && state.config.professional && state.config.pro_larp;
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.24).clamp(24.0, 140.0));
        if pro_off {
            ui.label(
                egui::RichText::new(tr("Larp mode is off while professional mode is on")).heading(),
            );
            ui.add_space(6.0);
            ui.weak(tr(
                "Professional mode keeps visual extras off until you turn it off or allow larp mode.",
            ));
            ui.add_space(12.0);
            if ui.button(tr("Turn off professional mode")).clicked() {
                state.commands.push(Command::ToggleProfessional);
            }
        } else {
            ui.label(egui::RichText::new(tr("Galaxy graph is turned off")).heading());
            ui.add_space(6.0);
            ui.weak(tr(
                "Turn on Larp mode and Galaxy graph in Settings > Extensions.",
            ));
            ui.add_space(12.0);
            if ui.button(tr("Open Settings")).clicked() {
                state.commands.push(Command::OpenSettings);
            }
        }
    });
}

fn draw_hud(
    ui: &mut egui::Ui,
    rect: Rect,
    panel: &mut GalaxyPanel,
    graph: Option<&GalaxyGraph>,
    use_gl: bool,
    toggles: &mut (bool, bool),
    commands: &mut Vec<Command>,
) -> (bool, bool) {
    let (solar_on, classic_on) = toggles;
    let mut solar_toggled = false;
    let mut classic_toggled = false;
    let pill_bg = Color32::from_rgba_unmultiplied(12, 16, 30, 215);
    let pill_stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(105, 130, 195, 95));

    let hud_rect = Rect::from_min_max(
        rect.left_top() + vec2(12.0, 12.0),
        pos2((rect.right() - 12.0).max(rect.left() + 12.0), rect.top() + 52.0),
    );
    ui.scope_builder(UiBuilder::new().max_rect(hud_area_fit(hud_rect)), |ui| {
        egui::Frame::NONE
            .fill(pill_bg)
            .stroke(pill_stroke)
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut panel.filter)
                            .id(Id::NULL.with("galaxy_filter"))
                            .hint_text(tr("Filter notes..."))
                            .desired_width(150.0),
                    );
                    let pause_label = if panel.paused {
                        tr("Play")
                    } else {
                        tr("Pause")
                    };
                    if ui.button(pause_label).clicked() {
                        panel.paused = !panel.paused;
                    }
                    if ui
                        .selectable_label(panel.show_labels, tr("Labels"))
                        .clicked()
                    {
                        panel.show_labels = !panel.show_labels;
                    }
                    let glow_on = panel.glow_strength > 0.4;
                    if ui.selectable_label(glow_on, tr("Glow")).clicked() {
                        panel.glow_strength = if glow_on { 0.25 } else { 1.0 };
                    }
                    if ui
                        .selectable_label(*solar_on, tr("Solar systems"))
                        .clicked()
                    {
                        *solar_on = !*solar_on;
                        solar_toggled = true;
                    }
                    if ui.selectable_label(*classic_on, tr("Classic")).clicked() {
                        *classic_on = !*classic_on;
                        classic_toggled = true;
                    }
                    if ui.button(tr("Reset view")).clicked() {
                        panel.camera.reset();
                    }
                    let stats_text = match graph {
                        Some(g) if *solar_on => fill(
                            tr("{notes} notes · {systems} systems · {links} links"),
                            &[
                                ("notes", &g.nodes.len().to_string()),
                                ("systems", &g.solar_systems.len().to_string()),
                                ("links", &g.edges.len().to_string()),
                            ],
                        ),
                        Some(g) => fill(
                            tr("{notes} notes · {links} links"),
                            &[
                                ("notes", &g.nodes.len().to_string()),
                                ("links", &g.edges.len().to_string()),
                            ],
                        ),
                        None if panel.builder.in_flight => tr("Building galaxy...").to_string(),
                        None => tr("Preparing galaxy...").to_string(),
                    };
                    ui.label(
                        egui::RichText::new(stats_text)
                            .small()
                            .color(Color32::from_rgb(195, 210, 240)),
                    );
                    if use_gl {
                        ui.label(
                            egui::RichText::new("GPU")
                                .small()
                                .strong()
                                .color(Color32::from_rgb(120, 225, 255)),
                        );
                    }
                });
            });
    });

    if let Some(g) = graph {
        if g.nodes.is_empty() {
            let msg_rect = Rect::from_center_size(
                pos2(rect.center().x, rect.bottom() - 42.0),
                vec2(260.0f32.min(rect.width() - 24.0), 32.0),
            );
            ui.scope_builder(UiBuilder::new().max_rect(msg_rect), |ui| {
                egui::Frame::NONE
                    .fill(pill_bg)
                    .stroke(pill_stroke)
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.centered_and_justified(|ui| {
                            ui.label(
                                egui::RichText::new(tr("Add notes to populate the galaxy"))
                                    .color(Color32::from_rgb(200, 215, 245)),
                            );
                        });
                    });
            });
        }
        if let Some(idx) = panel.selected
            && let Some(node) = g.nodes.get(idx)
        {
            let card_rect = Rect::from_min_size(
                pos2(rect.left() + 12.0, (rect.bottom() - 104.0).max(rect.top() + 56.0)),
                vec2(305.0f32.min((rect.width() - 24.0).max(0.0)), 92.0),
            );
            ui.scope_builder(UiBuilder::new().max_rect(card_rect), |ui| {
                egui::Frame::NONE
                    .fill(pill_bg)
                    .stroke(pill_stroke)
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(&node.label)
                                    .strong()
                                    .color(Color32::from_rgb(245, 248, 255)),
                            );
                            if *solar_on {
                                let role = match node.body_kind {
                                    BodyKind::Sun => tr("Sun"),
                                    BodyKind::Planet => tr("Planet"),
                                    BodyKind::Moon => tr("Moon"),
                                    BodyKind::RogueStar => tr("Rogue star"),
                                };
                                ui.label(
                                    egui::RichText::new(role)
                                        .small()
                                        .color(Color32::from_rgb(255, 218, 130)),
                                );
                            }
                        });
                        ui.label(
                            egui::RichText::new(&node.rel)
                                .small()
                                .color(Color32::from_rgb(165, 180, 215)),
                        );
                        ui.horizontal(|ui| {
                            let counts = fill(
                                tr("{in_n} in · {out_n} out"),
                                &[
                                    ("in_n", &node.in_links.to_string()),
                                    ("out_n", &node.out_links.to_string()),
                                ],
                            );
                            ui.label(
                                egui::RichText::new(counts)
                                    .small()
                                    .color(Color32::from_rgb(185, 200, 235)),
                            );
                            if ui.button(tr("Open note")).clicked() {
                                commands.push(Command::OpenPath {
                                    path: node.path.clone(),
                                    new_tab: true,
                                    line: None,
                                });
                            }
                        });
                    });
            });
        }
    }
    (solar_toggled, classic_toggled)
}

fn hud_area_fit(r: Rect) -> Rect {
    Rect::from_min_max(r.min, pos2(r.max.x.max(r.min.x + 1.0), r.max.y.max(r.min.y + 1.0)))
}

#[allow(clippy::too_many_arguments)]
fn paint_labels(
    painter: &egui::Painter,
    rect: Rect,
    camera: &Camera3D,
    aspect: f32,
    graph: &GalaxyGraph,
    time: f32,
    solar_mix: f32,
    hovered: Option<usize>,
    selected: Option<usize>,
    show_labels: bool,
    filter_lc: &str,
) {
    let mut picked: Vec<usize> = Vec::with_capacity(24);
    if let Some(s) = selected {
        picked.push(s);
    }
    if let Some(h) = hovered
        && !picked.contains(&h)
    {
        picked.push(h);
    }
    if !filter_lc.is_empty() {
        for &idx in &graph.hub_order {
            if picked.len() >= 24 {
                break;
            }
            let n = &graph.nodes[idx];
            if !picked.contains(&idx)
                && (n.label.to_lowercase().contains(filter_lc)
                    || n.rel.to_lowercase().contains(filter_lc))
            {
                picked.push(idx);
            }
        }
    } else if show_labels {
        for &idx in &graph.hub_order {
            if picked.len() >= 20 {
                break;
            }
            if !picked.contains(&idx) {
                picked.push(idx);
            }
        }
    }
    if picked.is_empty() {
        return;
    }

    let eye = camera.eye_pos();
    let bounds = rect.shrink(14.0);
    let font = FontId::proportional(11.5);
    let mut placed: Vec<Rect> = Vec::with_capacity(picked.len());
    for idx in picked {
        let Some(node) = graph.nodes.get(idx) else {
            continue;
        };
        let world = node.position_blended(time, solar_mix);
        if Camera3D::occluded_by_black_hole(eye, world) {
            continue;
        }
        let Some(([sx, sy], _)) = camera.project(world, aspect, rect.width(), rect.height()) else {
            continue;
        };
        let pos = pos2(rect.left() + sx, rect.top() + sy - 12.0);
        if !bounds.contains(pos) {
            continue;
        }
        let hi = selected == Some(idx) || hovered == Some(idx);
        let text_col = if hi {
            Color32::from_rgb(255, 245, 210)
        } else {
            Color32::from_rgb(215, 225, 245)
        };
        let galley = painter.layout_no_wrap(node.label.clone(), font.clone(), text_col);
        let pill = Rect::from_center_size(pos, galley.size() + vec2(10.0, 4.0));
        if !hi && placed.iter().any(|r| r.expand(3.0).intersects(pill)) {
            continue;
        }
        placed.push(pill);
        painter.rect_filled(
            pill,
            4.0,
            Color32::from_rgba_unmultiplied(8, 12, 24, if hi { 225 } else { 170 }),
        );
        if hi {
            painter.rect_stroke(
                pill,
                4.0,
                Stroke::new(1.0, Color32::from_rgb(255, 210, 120)),
                egui::StrokeKind::Inside,
            );
        }
        painter.galley(pill.min + vec2(5.0, 2.0), galley, text_col);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_cpu_fallback(
    painter: &egui::Painter,
    rect: Rect,
    camera: &Camera3D,
    aspect: f32,
    graph: Option<&GalaxyGraph>,
    time: f32,
    solar_mix: f32,
    classic_style: bool,
    hovered: Option<usize>,
    selected: Option<usize>,
    filter_lc: &str,
    glow: f32,
) {
    painter.rect_filled(rect, 0.0, Color32::from_rgb(5, 7, 15));

    if let Some(([cx, cy], center_depth)) =
        camera.project([0.0, 0.0, 0.0], aspect, rect.width(), rect.height())
    {
        let center = pos2(rect.left() + cx, rect.top() + cy);
        let edge_pt = camera.project(
            [BLACK_HOLE_RADIUS, 0.0, 0.0],
            aspect,
            rect.width(),
            rect.height(),
        );
        let bh_px = edge_pt
            .map_or(28.0, |([ex, ey], _)| ((ex - cx).hypot(ey - cy)).max(4.0))
            .min(rect.height() * 0.45);
        let scale_w = (bh_px / 28.0).clamp(0.18, 3.8);

        let g_mul = 0.55 + 0.55 * glow;
        let radial_mesh = |mesh: &mut egui::Mesh| {
            const SEGS: usize = 56;
            const ANALYTIC_RINGS: [(f32, [f32; 3], f32); 6] = [
                (0.95, [255.0, 232.0, 175.0], 210.0),
                (1.12, [255.0, 210.0, 130.0], 175.0),
                (1.42, [255.0, 140.0, 58.0], 115.0),
                (1.95, [215.0, 82.0, 96.0], 56.0),
                (2.85, [118.0, 46.0, 138.0], 20.0),
                (4.10, [40.0, 22.0, 72.0], 0.0),
            ];
            const CLASSIC_RINGS: [(f32, [f32; 3], f32); 6] = [
                (0.96, [255.0, 240.0, 195.0], 225.0),
                (1.16, [255.0, 195.0, 108.0], 185.0),
                (1.56, [245.0, 128.0, 62.0], 125.0),
                (2.25, [210.0, 78.0, 94.0], 68.0),
                (3.30, [116.0, 44.0, 142.0], 26.0),
                (4.60, [40.0, 22.0, 72.0], 0.0),
            ];
            let rings = if classic_style {
                CLASSIC_RINGS
            } else {
                ANALYTIC_RINGS
            };
            let base_idx = mesh.vertices.len() as u32;
            for (r_mul, rgb, alpha) in rings {
                let rad = bh_px * r_mul;
                let c = Color32::from_rgba_unmultiplied(
                    rgb[0] as u8,
                    rgb[1] as u8,
                    rgb[2] as u8,
                    (alpha * g_mul).clamp(0.0, 255.0) as u8,
                );
                for s in 0..SEGS {
                    let a = (s as f32 / SEGS as f32) * std::f32::consts::TAU;
                    mesh.colored_vertex(center + vec2(a.cos() * rad, a.sin() * rad), c);
                }
            }
            for ring in 0..(rings.len() - 1) {
                let r0 = base_idx + (ring * SEGS) as u32;
                let r1 = r0 + SEGS as u32;
                for s in 0..SEGS {
                    let s0 = s as u32;
                    let s1 = ((s + 1) % SEGS) as u32;
                    mesh.add_triangle(r0 + s0, r1 + s0, r1 + s1);
                    mesh.add_triangle(r0 + s0, r1 + s1, r0 + s1);
                }
            }
        };
        let mut glow_mesh = egui::Mesh::default();
        radial_mesh(&mut glow_mesh);
        if classic_style {
            const ARCH_STEPS: usize = 36;
            const ARCH_RADS: [(f32, [f32; 3], f32); 4] = [
                (1.03, [255.0, 240.0, 198.0], 210.0),
                (1.18, [255.0, 194.0, 108.0], 175.0),
                (1.38, [238.0, 118.0, 58.0], 95.0),
                (1.64, [156.0, 58.0, 112.0], 0.0),
            ];
            for y_sign in [-1.0f32, 1.0f32] {
                let arch_scale = if y_sign < 0.0 { 1.0 } else { 0.84 };
                let base_idx = glow_mesh.vertices.len() as u32;
                for (r_mul, rgb, alpha) in ARCH_RADS {
                    for s in 0..=ARCH_STEPS {
                        let t = s as f32 / ARCH_STEPS as f32;
                        let ang = std::f32::consts::PI * t;
                        let end_fade = (t * std::f32::consts::PI).sin().powf(0.45);
                        let rx = bh_px * (r_mul * 1.12) * ang.cos();
                        let ry = y_sign * bh_px * r_mul * ang.sin();
                        let a = (alpha * arch_scale * end_fade * g_mul).clamp(0.0, 255.0) as u8;
                        glow_mesh.colored_vertex(
                            center + vec2(-rx, ry),
                            Color32::from_rgba_unmultiplied(rgb[0] as u8, rgb[1] as u8, rgb[2] as u8, a),
                        );
                    }
                }
                let row_len = (ARCH_STEPS + 1) as u32;
                for ring in 0..(ARCH_RADS.len() - 1) {
                    let r0 = base_idx + (ring as u32) * row_len;
                    let r1 = r0 + row_len;
                    for s in 0..ARCH_STEPS {
                        let s0 = s as u32;
                        let s1 = s0 + 1;
                        glow_mesh.add_triangle(r0 + s0, r1 + s0, r1 + s1);
                        glow_mesh.add_triangle(r0 + s0, r1 + s1, r0 + s1);
                    }
                }
            }
        }
        painter.add(egui::Shape::mesh(glow_mesh));

        let draw_disk_arc = |front: bool| {
            let segs = 72usize;
            if classic_style {
                const BANDS: usize = 8;
                let cols = segs + 1;
                let mut grid: Vec<Option<(Pos2, f32, Color32)>> =
                    Vec::with_capacity(BANDS * cols);
                let mut disk_mesh = egui::Mesh::default();
                let mut vtx_idx: Vec<Option<u32>> = vec![None; BANDS * cols];

                for b in 0..BANDS {
                    let u = b as f32 / (BANDS - 1) as f32;
                    let r_world = BLACK_HOLE_RADIUS * (1.24 + u * (4.35 - 1.24));
                    let rgb = if u < 0.24 {
                        let t = u / 0.24;
                        (255.0, 240.0 + (182.0 - 240.0) * t, 192.0 + (98.0 - 192.0) * t)
                    } else if u < 0.58 {
                        let t = (u - 0.24) / 0.34;
                        (
                            255.0 + (232.0 - 255.0) * t,
                            182.0 + (100.0 - 182.0) * t,
                            98.0 + (68.0 - 98.0) * t,
                        )
                    } else {
                        let t = (u - 0.58) / 0.42;
                        (
                            232.0 + (128.0 - 232.0) * t,
                            100.0 + (50.0 - 100.0) * t,
                            68.0 + (140.0 - 68.0) * t,
                        )
                    };
                    let inner_t = (u / 0.14).clamp(0.0, 1.0);
                    let outer_t = (1.0 - ((u - 0.12) / 0.88).clamp(0.0, 1.0)).powf(1.45);
                    let envelope = inner_t * outer_t;

                    for s in 0..=segs {
                        let ang = time * 0.35 + (s as f32 / segs as f32) * std::f32::consts::TAU;
                        let wp = [r_world * ang.cos(), 0.0, r_world * ang.sin()];
                        let sample = camera
                            .project(wp, aspect, rect.width(), rect.height())
                            .map(|([sx, sy], depth)| {
                                let pt = pos2(rect.left() + sx, rect.top() + sy);
                                let spiral =
                                    0.82 + 0.18 * (ang * 2.0 + u * 7.5 - time * 1.1).sin();
                                let doppler = (1.0
                                    - ((pt.x - center.x) / (bh_px * 3.4).max(16.0)) * 0.36)
                                    .clamp(0.55, 1.42);
                                let alpha =
                                    (218.0 * envelope * spiral * doppler * g_mul).clamp(0.0, 255.0)
                                        as u8;
                                (
                                    pt,
                                    depth,
                                    Color32::from_rgba_unmultiplied(
                                        rgb.0 as u8,
                                        rgb.1 as u8,
                                        rgb.2 as u8,
                                        alpha,
                                    ),
                                )
                            });
                        grid.push(sample);
                    }
                }

                fn push_grid_vtx(
                    mesh: &mut egui::Mesh,
                    vtx_idx: &mut [Option<u32>],
                    grid: &[Option<(Pos2, f32, Color32)>],
                    idx: usize,
                ) -> Option<u32> {
                    if let Some(vi) = vtx_idx[idx] {
                        return Some(vi);
                    }
                    let (pt, _, col) = grid[idx]?;
                    let vi = mesh.vertices.len() as u32;
                    mesh.colored_vertex(pt, col);
                    vtx_idx[idx] = Some(vi);
                    Some(vi)
                }

                for b in 0..(BANDS - 1) {
                    for s in 0..segs {
                        let i00 = b * cols + s;
                        let i10 = (b + 1) * cols + s;
                        let i01 = b * cols + (s + 1);
                        let i11 = (b + 1) * cols + (s + 1);
                        let (Some((_, d00, _)), Some((_, d10, _)), Some((_, d01, _)), Some((_, d11, _))) =
                            (grid[i00], grid[i10], grid[i01], grid[i11])
                        else {
                            continue;
                        };
                        let avg_depth = (d00 + d10 + d01 + d11) * 0.25;
                        if (avg_depth <= center_depth) != front {
                            continue;
                        }
                        let v00 = push_grid_vtx(&mut disk_mesh, &mut vtx_idx, &grid, i00);
                        let v10 = push_grid_vtx(&mut disk_mesh, &mut vtx_idx, &grid, i10);
                        let v01 = push_grid_vtx(&mut disk_mesh, &mut vtx_idx, &grid, i01);
                        let v11 = push_grid_vtx(&mut disk_mesh, &mut vtx_idx, &grid, i11);
                        if let (Some(v00), Some(v10), Some(v01), Some(v11)) = (v00, v10, v01, v11)
                        {
                            disk_mesh.add_triangle(v00, v10, v11);
                            disk_mesh.add_triangle(v00, v11, v01);
                        }
                    }
                }
                if !disk_mesh.indices.is_empty() {
                    painter.add(egui::Shape::mesh(disk_mesh));
                }
                return;
            }
            for ring_band in 0..5 {
                let r_world = BLACK_HOLE_RADIUS * (1.34 + ring_band as f32 * 0.56);
                let (rgb, base_a, width) = match ring_band {
                    0 => ((255, 232, 168), 195.0, 3.8 * scale_w),
                    1 => ((255, 178, 86), 150.0, 4.4 * scale_w),
                    2 => ((240, 120, 62), 102.0, 4.8 * scale_w),
                    3 => ((188, 76, 108), 58.0, 4.8 * scale_w),
                    _ => ((125, 52, 136), 30.0, 4.2 * scale_w),
                };
                let stroke = Stroke::new(
                    width,
                    Color32::from_rgba_unmultiplied(
                        rgb.0,
                        rgb.1,
                        rgb.2,
                        (base_a * g_mul).clamp(0.0, 255.0) as u8,
                    ),
                );
                let mut prev: Option<(Pos2, f32)> = None;
                let mut pts = Vec::new();
                for s in 0..=segs {
                    let ang = time * 0.35 + (s as f32 / segs as f32) * std::f32::consts::TAU;
                    let wp = [r_world * ang.cos(), 0.0, r_world * ang.sin()];
                    let cur = camera
                        .project(wp, aspect, rect.width(), rect.height())
                        .map(|([sx, sy], d)| (pos2(rect.left() + sx, rect.top() + sy), d));
                    match (prev, cur) {
                        (Some((pp, pd)), Some((cp, cd))) => {
                            let p_front = pd <= center_depth;
                            let c_front = cd <= center_depth;
                            if p_front != c_front && (cd - pd).abs() > 1e-6 {
                                let t = ((center_depth - pd) / (cd - pd)).clamp(0.0, 1.0);
                                let mid = pp.lerp(cp, t);
                                if p_front == front {
                                    pts.push(mid);
                                    if pts.len() >= 2 {
                                        painter.add(egui::Shape::line(
                                            std::mem::take(&mut pts),
                                            stroke,
                                        ));
                                    } else {
                                        pts.clear();
                                    }
                                } else {
                                    pts.clear();
                                    pts.push(mid);
                                    pts.push(cp);
                                }
                            } else if c_front == front {
                                if pts.is_empty() && p_front == front {
                                    pts.push(pp);
                                }
                                pts.push(cp);
                            } else if pts.len() >= 2 {
                                painter.add(egui::Shape::line(std::mem::take(&mut pts), stroke));
                            } else {
                                pts.clear();
                            }
                        }
                        (None, Some((cp, cd))) if (cd <= center_depth) == front => {
                            pts.push(cp);
                        }
                        _ => {}
                    }
                    prev = cur;
                }
                if pts.len() >= 2 {
                    painter.add(egui::Shape::line(std::mem::take(&mut pts), stroke));
                }
            }
        };

        draw_disk_arc(false);
        painter.circle_filled(center, bh_px, Color32::BLACK);
        if !classic_style {
            painter.circle_stroke(
                center,
                bh_px * 1.18,
                Stroke::new(
                    (2.2 * scale_w).max(0.8),
                    Color32::from_rgba_unmultiplied(
                        245,
                        168,
                        92,
                        (88.0 * g_mul).clamp(0.0, 255.0) as u8,
                    ),
                ),
            );
        }
        painter.circle_stroke(
            center,
            bh_px * if classic_style { 1.03 } else { 1.05 },
            Stroke::new(
                (if classic_style { 2.4 } else { 1.8 } * scale_w).max(0.8),
                Color32::from_rgba_unmultiplied(
                    255,
                    236,
                    178,
                    (215.0 * g_mul).clamp(0.0, 255.0) as u8,
                ),
            ),
        );
        draw_disk_arc(true);
    }

    let Some(g) = graph else {
        return;
    };
    let eye = camera.eye_pos();
    if solar_mix > 0.02 && !g.solar_systems.is_empty() {
        let mut orbit_shapes = Vec::new();
        let segs = 36usize;
        let oa = ((70.0 * solar_mix * (0.55 + 0.45 * glow)).clamp(0.0, 140.0)) as u8;
        for sys in &g.solar_systems {
            let a_sys = sys.sys_angle + sys.sys_speed * time;
            let sun_y = sys.sys_height + 0.015 * (time * 0.55 + sys.sys_phase).sin();
            let sun_c = [
                sys.sys_radius * a_sys.cos(),
                sun_y,
                sys.sys_radius * a_sys.sin(),
            ];
            let s_sin = sys.tilt.sin();
            let s_cos = sys.tilt.cos();
            let col = Color32::from_rgba_unmultiplied(
                ((0.45 + 0.50 * sys.color[0]) * 255.0) as u8,
                ((0.60 + 0.35 * sys.color[1]) * 255.0) as u8,
                ((0.80 + 0.20 * sys.color[2]) * 255.0) as u8,
                oa,
            );
            for &r_orb in &sys.orbit_radii {
                let mut ring_pts = Vec::with_capacity(segs + 1);
                for s in 0..=segs {
                    let th = (s as f32 / segs as f32) * std::f32::consts::TAU;
                    let lx = r_orb * th.cos();
                    let pz = r_orb * th.sin();
                    let wp = [sun_c[0] + lx, sun_c[1] - pz * s_sin, sun_c[2] + pz * s_cos];
                    if Camera3D::occluded_by_black_hole(eye, wp) {
                        if ring_pts.len() >= 2 {
                            orbit_shapes.push(egui::Shape::line(
                                std::mem::take(&mut ring_pts),
                                Stroke::new(1.0, col),
                            ));
                        } else {
                            ring_pts.clear();
                        }
                        continue;
                    }
                    if let Some(([sx, sy], _)) =
                        camera.project(wp, aspect, rect.width(), rect.height())
                    {
                        ring_pts.push(pos2(rect.left() + sx, rect.top() + sy));
                    }
                }
                if ring_pts.len() >= 2 {
                    orbit_shapes.push(egui::Shape::line(ring_pts, Stroke::new(1.0, col)));
                }
            }
        }
        painter.extend(orbit_shapes);
    }

    let has_filter = !filter_lc.is_empty();
    let mut screen_pos: Vec<Option<Pos2>> = Vec::with_capacity(g.nodes.len());
    let mut occluded: Vec<bool> = Vec::with_capacity(g.nodes.len());
    let mut matches: Vec<bool> = Vec::with_capacity(g.nodes.len());
    for node in &g.nodes {
        let world = node.position_blended(time, solar_mix);
        occluded.push(Camera3D::occluded_by_black_hole(eye, world));
        screen_pos.push(
            camera
                .project(world, aspect, rect.width(), rect.height())
                .map(|([sx, sy], _)| pos2(rect.left() + sx, rect.top() + sy)),
        );
        matches.push(
            !has_filter
                || node.label.to_lowercase().contains(filter_lc)
                || node.rel.to_lowercase().contains(filter_lc),
        );
    }

    let focus = hovered.or(selected);
    let mut shapes = Vec::with_capacity(g.edges.len() + g.nodes.len() * 2 + 1);
    for e in &g.edges {
        let a = e.from as usize;
        let b = e.to as usize;
        if occluded[a] || occluded[b] {
            continue;
        }
        let (Some(pa), Some(pb)) = (screen_pos[a], screen_pos[b]) else {
            continue;
        };
        let hi = focus == Some(a) || focus == Some(b);
        let alpha = if hi {
            200
        } else if has_filter && (!matches[a] || !matches[b]) {
            16
        } else {
            64
        };
        let col = if hi {
            Color32::from_rgba_unmultiplied(255, 224, 145, alpha)
        } else {
            Color32::from_rgba_unmultiplied(110, 165, 255, alpha)
        };
        shapes.push(egui::Shape::line_segment(
            [pa, pb],
            Stroke::new(if hi { 1.6 } else { 1.0 }, col),
        ));
    }

    for (i, node) in g.nodes.iter().enumerate() {
        if occluded[i] {
            continue;
        }
        let Some(p) = screen_pos[i] else {
            continue;
        };
        let sz = node.size + (node.solar_size - node.size) * solar_mix;
        let r = (sz * 80.0).clamp(2.5, 11.5);
        let c = [
            ((node.color[0] + (node.solar_color[0] - node.color[0]) * solar_mix) * 255.0) as u8,
            ((node.color[1] + (node.solar_color[1] - node.color[1]) * solar_mix) * 255.0) as u8,
            ((node.color[2] + (node.solar_color[2] - node.color[2]) * solar_mix) * 255.0) as u8,
        ];
        let a = if has_filter && !matches[i] { 50 } else { 235 };
        shapes.push(egui::Shape::circle_filled(
            p,
            r * (1.8 + 0.6 * glow),
            Color32::from_rgba_unmultiplied(c[0], c[1], c[2], (a / 4).max(12)),
        ));
        shapes.push(egui::Shape::circle_filled(
            p,
            r,
            Color32::from_rgba_unmultiplied(c[0], c[1], c[2], a),
        ));
        if solar_mix > 0.25 && node.has_ring {
            let mut ring_pts = Vec::with_capacity(25);
            let rx = r * 2.05;
            let ry = r * 0.68;
            let tilt = -0.36f32;
            let (st, ct) = (tilt.sin(), tilt.cos());
            for k in 0..=24 {
                let th = (k as f32 / 24.0) * std::f32::consts::TAU;
                let ex = rx * th.cos();
                let ey = ry * th.sin();
                ring_pts.push(pos2(p.x + ex * ct - ey * st, p.y + ex * st + ey * ct));
            }
            shapes.push(egui::Shape::line(
                ring_pts,
                Stroke::new(
                    1.4,
                    Color32::from_rgba_unmultiplied(
                        ((c[0] as u16 + 255) / 2) as u8,
                        ((c[1] as u16 + 240) / 2) as u8,
                        ((c[2] as u16 + 210) / 2) as u8,
                        ((195.0 * solar_mix).clamp(0.0, 255.0)) as u8,
                    ),
                ),
            ));
        }
        if selected == Some(i) || hovered == Some(i) {
            shapes.push(egui::Shape::circle_stroke(
                p,
                r + 4.0,
                Stroke::new(1.5, Color32::from_rgb(255, 235, 175)),
            ));
        }
    }
    painter.extend(shapes);
}
