use super::galaxy_gl::{
    compile_program, create_fullscreen_tri_vao, set_uniform_f32, set_uniform_vec2, set_uniform_vec3,
    shader_header,
};
use crate::command::Command;
use eframe::egui_glow::{self, ShaderVersion};
use eframe::glow::{self, HasContext};
use egui::{Color32, Pos2, Rect, Stroke, UiBuilder, pos2};
use iron_sheets_app_core::i18n::tr;
use iron_sheets_app_core::plugins::ResolvedSpotlight;
use parking_lot::Mutex;
use std::sync::Arc;
use std::time::Duration;

#[derive(Default)]
pub enum SpotlightSlot {
    #[default]
    Uninit,
    Ready(SpotlightGl),
    Failed(String),
}

#[derive(Default)]
pub struct SpotlightState {
    slot: Arc<Mutex<SpotlightSlot>>,
    smooth_y: Option<f32>,
    last_time: Option<f64>,
    sim_time: f32,
    was_active: bool,
    intro_until: Option<f64>,
    last_frame: u64,
    pane_rect: Option<Rect>,
    caret_pos: Option<Pos2>,
    col_w: f32,
}

impl SpotlightState {
    pub fn destroy(&self, gl: &glow::Context) {
        let mut guard = self.slot.lock();
        if let SpotlightSlot::Ready(r) = std::mem::take(&mut *guard) {
            r.destroy(gl);
        }
    }

    pub fn note_editor_frame(
        &mut self,
        frame: u64,
        pane_rect: Rect,
        caret_pos: Option<Pos2>,
        col_w: f32,
    ) {
        self.last_frame = frame;
        self.pane_rect = Some(pane_rect);
        if let Some(p) = caret_pos {
            self.caret_pos = Some(p);
        }
        self.col_w = col_w.max(64.0);
    }

    pub fn reset_inactive(&mut self) {
        self.was_active = false;
        self.smooth_y = None;
        self.last_time = None;
        self.sim_time = 0.0;
        self.intro_until = None;
    }

    pub fn gl_error(&self) -> Option<String> {
        match &*self.slot.lock() {
            SpotlightSlot::Failed(e) => Some(e.clone()),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
struct DrawParams {
    size: [f32; 2],
    anchor: [f32; 2],
    col_cx: f32,
    col_w: f32,
    bg: [f32; 3],
    beam: [f32; 3],
    time: f32,
    dark: f32,
    sparkles: f32,
}

pub struct SpotlightGl {
    prog: glow::Program,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
}

impl SpotlightGl {
    fn new(gl: &glow::Context) -> Result<Self, String> {
        let header = shader_header(gl);
        let prog = compile_program(gl, header, TW_VERT, TW_FRAG)?;
        let (vao, vbo) = match create_fullscreen_tri_vao(gl) {
            Ok(v) => v,
            Err(e) => {
                // SAFETY: prog was created above and is deleted on cleanup.
                unsafe { gl.delete_program(prog) };
                return Err(e);
            }
        };
        Ok(Self { prog, vao, vbo })
    }

    fn paint(&self, gl: &glow::Context, p: &DrawParams) {
        let embedded = ShaderVersion::get(gl).is_embedded();
        // SAFETY: gl context is current; prog and vao are valid handles owned by self.
        unsafe {
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);
            if !embedded {
                gl.disable(glow::FRAMEBUFFER_SRGB);
            }
            gl.enable(glow::BLEND);
            gl.blend_equation(glow::FUNC_ADD);
            gl.blend_func_separate(glow::ONE, glow::ONE_MINUS_SRC_ALPHA, glow::ZERO, glow::ONE);
            gl.use_program(Some(self.prog));
            set_uniform_vec2(gl, self.prog, "u_size", p.size);
            set_uniform_vec2(gl, self.prog, "u_anchor", p.anchor);
            set_uniform_f32(gl, self.prog, "u_col_cx", p.col_cx);
            set_uniform_f32(gl, self.prog, "u_col_w", p.col_w);
            set_uniform_vec3(gl, self.prog, "u_bg", p.bg);
            set_uniform_vec3(gl, self.prog, "u_beam", p.beam);
            set_uniform_f32(gl, self.prog, "u_time", p.time);
            set_uniform_f32(gl, self.prog, "u_dark", p.dark);
            set_uniform_f32(gl, self.prog, "u_sparkles", p.sparkles);
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
            gl.use_program(None);
        }
    }

    fn destroy(self, gl: &glow::Context) {
        // SAFETY: gl context is active during teardown and handles belong to self.
        unsafe {
            gl.delete_program(self.prog);
            gl.delete_vertex_array(self.vao);
            gl.delete_buffer(self.vbo);
        }
    }
}

pub fn background_fill(visuals: &egui::Visuals) -> Color32 {
    let bg = visuals.panel_fill;
    if visuals.dark_mode {
        Color32::from_rgb(bg.r().min(5), bg.g().min(5), bg.b().min(8))
    } else {
        bg
    }
}

#[allow(clippy::too_many_arguments)]
pub fn show_overlay(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    spec: &ResolvedSpotlight,
    state: &mut SpotlightState,
    has_gl: bool,
    animations: bool,
    glow_color: Option<Color32>,
    modal_open: bool,
    current_frame: u64,
    commands: &mut Vec<Command>,
) {
    if !spec.enabled || state.last_frame != current_frame {
        if !spec.enabled {
            state.reset_inactive();
        }
        return;
    }
    let Some(rect) = state.pane_rect else {
        return;
    };
    if rect.width() < 16.0 || rect.height() < 16.0 {
        return;
    }

    let now_s = ctx.input(|i| i.time);
    let just_entered = !state.was_active;
    if just_entered {
        state.was_active = true;
        state.smooth_y = None;
        state.intro_until = animations.then_some(now_s + 2.2);
    }

    let dark = ui.visuals().dark_mode;
    let bg = background_fill(ui.visuals());
    let default_y = rect.top() + rect.height() * spec.center_height;
    let target_anchor = state
        .caret_pos
        .filter(|p| p.x.is_finite() && p.y.is_finite())
        .unwrap_or_else(|| pos2(rect.center().x, default_y));

    let dt = match state.last_time {
        Some(prev) => ((now_s - prev) as f32).clamp(0.0, 0.05),
        None => 0.0,
    };
    state.last_time = Some(now_s);
    if animations && dark && spec.sparkles {
        state.sim_time = (state.sim_time + dt) % 10_000.0;
        ctx.request_repaint_after(Duration::from_millis(33));
    }

    let y = match state.smooth_y {
        Some(prev) if animations => {
            let alpha = 1.0 - (-dt * 16.0).exp();
            let next = prev + (target_anchor.y - prev) * alpha;
            if (target_anchor.y - next).abs() > 0.5 {
                ctx.request_repaint();
                next
            } else {
                target_anchor.y
            }
        }
        _ => target_anchor.y,
    };
    state.smooth_y = Some(y);
    let anchor = pos2(target_anchor.x, y);

    let bg_f = [
        f32::from(bg.r()) / 255.0,
        f32::from(bg.g()) / 255.0,
        f32::from(bg.b()) / 255.0,
    ];
    let beam_f = if let Some([r, g, b]) = spec.tint {
        [
            f32::from(r) / 255.0,
            f32::from(g) / 255.0,
            f32::from(b) / 255.0,
        ]
    } else if let Some(gc) = glow_color {
        [
            (f32::from(gc.r()) / 255.0) * 0.45 + 0.55,
            (f32::from(gc.g()) / 255.0) * 0.35 + 0.45,
            (f32::from(gc.b()) / 255.0) * 0.45 + 0.50,
        ]
    } else if dark {
        [1.0, 0.89, 0.70]
    } else {
        [1.0, 0.96, 0.86]
    };

    let col_w = state.col_w.min(rect.width().max(64.0));
    let use_gl = has_gl && !matches!(&*state.slot.lock(), SpotlightSlot::Failed(_));
    let sim_time = state.sim_time;

    if use_gl {
        let params = DrawParams {
            size: [rect.width().max(1.0), rect.height().max(1.0)],
            anchor: [anchor.x - rect.left(), anchor.y - rect.top()],
            col_cx: rect.center().x - rect.left(),
            col_w,
            bg: bg_f,
            beam: beam_f,
            time: sim_time,
            dark: if dark { 1.0 } else { 0.0 },
            sparkles: if spec.sparkles && dark { 1.0 } else { 0.0 },
        };
        let slot = state.slot.clone();
        ui.painter_at(rect).add(egui::Shape::Callback(egui::PaintCallback {
            rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |_info, painter| {
                let gl = painter.gl();
                let mut guard = slot.lock();
                if matches!(&*guard, SpotlightSlot::Uninit) {
                    *guard = match SpotlightGl::new(gl) {
                        Ok(r) => SpotlightSlot::Ready(r),
                        Err(e) => SpotlightSlot::Failed(e),
                    };
                }
                if let SpotlightSlot::Ready(r) = &*guard {
                    r.paint(gl, &params);
                }
            })),
        }));
    } else {
        paint_cpu_fallback(
            &ui.painter_at(rect),
            rect,
            anchor,
            rect.center().x,
            col_w,
            bg,
            beam_f,
            sim_time,
            dark && spec.sparkles,
        );
    }

    if let Some(exit_cmd) = spec.exit_cmd.as_deref() {
        let pointer = ctx.input(|i| i.pointer.latest_pos());
        let near_top = pointer.is_some_and(|p| rect.contains(p) && p.y <= rect.top() + 56.0);
        let intro_left = state
            .intro_until
            .map_or(0.0, |until| (until - now_s).max(0.0));
        if intro_left > 0.0 {
            ctx.request_repaint_after(Duration::from_millis(
                (intro_left * 1000.0).ceil().min(400.0) as u64,
            ));
        } else {
            state.intro_until = None;
        }
        if near_top || intro_left > 0.0 {
            draw_exit_pill(ui, rect, exit_cmd, commands);
        }
        if !modal_open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            commands.push(Command::Plugin {
                id: exit_cmd.into(),
                arg: String::new(),
            });
        }
    }
}

fn draw_exit_pill(ui: &mut egui::Ui, rect: Rect, exit_cmd: &str, commands: &mut Vec<Command>) {
    let pill = Rect::from_min_max(
        pos2((rect.right() - 280.0).max(rect.left() + 12.0), rect.top() + 12.0),
        pos2((rect.right() - 12.0).max(rect.left() + 12.0), rect.top() + 44.0),
    );
    ui.scope_builder(UiBuilder::new().max_rect(pill), |ui| {
        egui::Frame::NONE
            .fill(Color32::from_rgba_unmultiplied(18, 20, 28, 205))
            .stroke(Stroke::new(
                1.0,
                Color32::from_rgba_unmultiplied(175, 165, 145, 70),
            ))
            .corner_radius(16.0)
            .inner_margin(egui::Margin::symmetric(12, 5))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.weak(tr("Typewriter spotlight · Esc to exit"));
                    if ui.small_button(tr("Exit")).clicked() {
                        commands.push(Command::Plugin {
                            id: exit_cmd.into(),
                            arg: String::new(),
                        });
                    }
                });
            });
    });
}

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn spotlight_eval(
    px: f32,
    py: f32,
    anchor: Pos2,
    col_cx: f32,
    col_w: f32,
) -> (f32, f32) {
    let dy_up = anchor.y - py;
    let t_w = (dy_up / 210.0).clamp(0.0, 1.0);
    let half_w = col_w * (0.64 + 0.16 * t_w);
    let x_norm = (px - col_cx).abs() / half_w.max(40.0);
    let horiz = 1.0 - smoothstep(0.84, 1.38, x_norm);

    let above_light = if dy_up >= 0.0 {
        (1.0 - smoothstep(14.0, 215.0, dy_up)).max(0.0).powf(1.35)
    } else {
        0.0
    };
    let line_light = 1.0 - smoothstep(6.0, 26.0, dy_up.abs());
    let below_light = if dy_up < 0.0 {
        (1.0 - smoothstep(4.0, 42.0, -dy_up)) * 0.28
    } else {
        0.0
    };
    let light = (line_light.max(above_light.max(below_light)) * horiz).clamp(0.0, 1.0);
    let darkness = 1.0 - light;

    let bh = 1.0 - smoothstep(0.0, 1.28, x_norm);
    let beam_horiz = bh * bh;
    let beam_up = smoothstep(-22.0, 16.0, dy_up)
        * (1.0 - smoothstep(12.0, 215.0, dy_up))
        * (-dy_up.max(0.0) * 0.0065).exp();
    let cdx = (px - anchor.x) / 180.0;
    let cdy = dy_up / 38.0;
    let r2 = cdx * cdx + cdy * cdy;
    let cg = 1.0 - smoothstep(0.0, 1.6, r2);
    let caret_glow = cg * cg;
    let beam = (beam_up * beam_horiz * 0.22 + caret_glow * 0.12) * (1.0 - darkness * darkness);
    (darkness, beam)
}

#[inline]
fn hash21(x: f32, y: f32) -> f32 {
    let mut p3x = (x * 0.1031).fract();
    let mut p3y = (y * 0.1031).fract();
    let mut p3z = (x * 0.1031).fract();
    let dot = p3x * (p3y + 33.33) + p3y * (p3z + 33.33) + p3z * (p3x + 33.33);
    p3x += dot;
    p3y += dot;
    p3z += dot;
    ((p3x + p3y) * p3z).fract().abs()
}

fn add_sparkle_dot(mesh: &mut egui::Mesh, center: Pos2, rad: f32, col: Color32) {
    let c_idx = mesh.vertices.len() as u32;
    mesh.colored_vertex(center, col);
    let rim = Color32::TRANSPARENT;
    let r0 = mesh.vertices.len() as u32;
    for (dx, dy) in [(0.0, -rad), (rad, 0.0), (0.0, rad), (-rad, 0.0)] {
        mesh.colored_vertex(center + egui::vec2(dx, dy), rim);
    }
    for i in 0..4u32 {
        mesh.add_triangle(c_idx, r0 + i, r0 + (i + 1) % 4);
    }
}

fn add_sparkle_star4(mesh: &mut egui::Mesh, center: Pos2, rad: f32, col: Color32) {
    let c_idx = mesh.vertices.len() as u32;
    mesh.colored_vertex(center, col);
    let inner_col = col.gamma_multiply(0.45);
    let in_r = rad * 0.22;
    let rim = Color32::TRANSPARENT;
    let r0 = mesh.vertices.len() as u32;
    for i in 0..8 {
        let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
        let (r, c) = if i % 2 == 0 {
            (rad, rim)
        } else {
            (in_r, inner_col)
        };
        mesh.colored_vertex(center + egui::vec2(ang.cos(), ang.sin()) * r, c);
    }
    for i in 0..8u32 {
        mesh.add_triangle(c_idx, r0 + i, r0 + (i + 1) % 8);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_dark_sparkles(
    painter: &egui::Painter,
    rect: Rect,
    anchor: Pos2,
    col_cx: f32,
    col_w: f32,
    beam_col: [f32; 3],
    time: f32,
) {
    let br = (beam_col[0] * 255.0).round().clamp(0.0, 255.0) as u8;
    let bg_c = (beam_col[1] * 255.0).round().clamp(0.0, 255.0) as u8;
    let bb = (beam_col[2] * 255.0).round().clamp(0.0, 255.0) as u8;
    let cool = Color32::from_rgb(
        ((beam_col[0] * 0.40 + 0.60 * 0.78) * 255.0).round() as u8,
        ((beam_col[1] * 0.40 + 0.60 * 0.85) * 255.0).round() as u8,
        ((beam_col[2] * 0.40 + 0.60 * 1.00) * 255.0).round() as u8,
    );
    let warm = Color32::from_rgb(br, bg_c, bb);

    let mut mesh = egui::Mesh::default();

    let cell1 = 58.0f32;
    let drift1 = time * 3.2;
    let c0 = (rect.left() / cell1).floor() as i32;
    let c1 = (rect.right() / cell1).ceil() as i32;
    let r0 = ((rect.top() + drift1) / cell1).floor() as i32;
    let r1 = ((rect.bottom() + drift1) / cell1).ceil() as i32;
    for ry in r0..=r1 {
        for rx in c0..=c1 {
            let fx = rx as f32;
            let fy = ry as f32;
            let seed = hash21(fx * 1.37 + 11.3, fy * 2.19 + 5.7);
            if seed <= 0.78 {
                continue;
            }
            let jx = hash21(fx + 31.1, fy + 17.9);
            let jy = hash21(fx + 7.3, fy + 53.7);
            let sx = (fx + 0.18 + 0.64 * jx) * cell1;
            let sy = (fy + 0.18 + 0.64 * jy) * cell1 - drift1;
            if !rect.contains(pos2(sx, sy)) {
                continue;
            }
            let (darkness, _) = spotlight_eval(sx, sy, anchor, col_cx, col_w);
            let zone = smoothstep(0.66, 0.96, darkness);
            if zone <= 0.01 {
                continue;
            }
            let phase = seed * std::f32::consts::TAU * 7.0;
            let tw = 0.30
                + 0.70 * (0.5 + 0.5 * (time * (0.65 + seed * 0.85) + phase).sin()).powf(2.2);
            let alpha = ((22.0 + 48.0 * jx) * zone * tw).round().clamp(0.0, 255.0) as u8;
            if alpha >= 4 {
                let rad = 1.6 + 1.1 * jy;
                add_sparkle_dot(
                    &mut mesh,
                    pos2(sx, sy),
                    rad,
                    cool.gamma_multiply(f32::from(alpha) / 255.0),
                );
            }
        }
    }

    let cell2 = 136.0f32;
    let drift2 = time * 1.8;
    let c2_0 = (rect.left() / cell2).floor() as i32;
    let c2_1 = (rect.right() / cell2).ceil() as i32;
    let r2_0 = ((rect.top() + drift2) / cell2).floor() as i32;
    let r2_1 = ((rect.bottom() + drift2) / cell2).ceil() as i32;
    for ry in r2_0..=r2_1 {
        for rx in c2_0..=c2_1 {
            let fx = rx as f32 + 19.0;
            let fy = ry as f32 + 41.0;
            let seed = hash21(fx * 2.13, fy * 1.71);
            if seed <= 0.82 {
                continue;
            }
            let jx = hash21(fx + 43.1, fy + 13.7);
            let jy = hash21(fx + 29.3, fy + 61.9);
            let sx = (rx as f32 + 0.22 + 0.56 * jx) * cell2;
            let sy = (ry as f32 + 0.22 + 0.56 * jy) * cell2 - drift2;
            if !rect.contains(pos2(sx, sy)) {
                continue;
            }
            let (darkness, _) = spotlight_eval(sx, sy, anchor, col_cx, col_w);
            let zone = smoothstep(0.70, 0.98, darkness);
            if zone <= 0.01 {
                continue;
            }
            let phase = seed * std::f32::consts::TAU * 9.0;
            let tw = 0.24
                + 0.76 * (0.5 + 0.5 * (time * (0.50 + seed * 0.70) + phase).sin()).powf(2.6);
            let alpha = ((26.0 + 66.0 * jy) * zone * tw).round().clamp(0.0, 255.0) as u8;
            if alpha >= 4 {
                let rad = 4.6 + 2.8 * jx;
                add_sparkle_star4(
                    &mut mesh,
                    pos2(sx, sy),
                    rad,
                    warm.gamma_multiply(f32::from(alpha) / 255.0),
                );
            }
        }
    }

    if !mesh.indices.is_empty() {
        painter.add(egui::Shape::mesh(mesh));
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_cpu_fallback(
    painter: &egui::Painter,
    rect: Rect,
    anchor: Pos2,
    col_cx: f32,
    col_w: f32,
    bg: Color32,
    beam_col: [f32; 3],
    time: f32,
    sparkles: bool,
) {
    let hw_edge = (col_w * 0.50).min(rect.width() * 0.46);
    let hw_soft = (col_w * 0.68).min(rect.width() * 0.48);
    let hw_out = (col_w * 0.96).min(rect.width() * 0.5);
    let xs_raw = [
        rect.left(),
        (col_cx - hw_out).max(rect.left()),
        (col_cx - hw_soft).max(rect.left()),
        (col_cx - hw_edge).max(rect.left()),
        col_cx - hw_edge * 0.5,
        col_cx,
        col_cx + hw_edge * 0.5,
        (col_cx + hw_edge).min(rect.right()),
        (col_cx + hw_soft).min(rect.right()),
        (col_cx + hw_out).min(rect.right()),
        rect.right(),
    ];
    let mut xs = Vec::with_capacity(xs_raw.len());
    for x in xs_raw {
        let cx = x.clamp(rect.left(), rect.right());
        if xs.last().is_none_or(|&prev: &f32| (cx - prev).abs() > 0.5) {
            xs.push(cx);
        }
    }
    let ys_raw = [
        rect.top(),
        anchor.y - 260.0,
        anchor.y - 220.0,
        anchor.y - 185.0,
        anchor.y - 150.0,
        anchor.y - 115.0,
        anchor.y - 80.0,
        anchor.y - 48.0,
        anchor.y - 22.0,
        anchor.y - 6.0,
        anchor.y,
        anchor.y + 12.0,
        anchor.y + 28.0,
        anchor.y + 48.0,
        anchor.y + 80.0,
        rect.bottom(),
    ];
    let mut ys = Vec::with_capacity(ys_raw.len());
    for y in ys_raw {
        let cy = y.clamp(rect.top(), rect.bottom());
        if ys.last().is_none_or(|&prev: &f32| (cy - prev).abs() > 0.5) {
            ys.push(cy);
        }
    }
    if xs.len() < 2 || ys.len() < 2 {
        return;
    }

    let cols = xs.len();
    let rows = ys.len();
    let mut mask_mesh = egui::Mesh::default();
    let mut beam_mesh = egui::Mesh::default();
    mask_mesh.vertices.reserve(cols * rows);
    beam_mesh.vertices.reserve(cols * rows);
    let br = (beam_col[0] * 255.0).round().clamp(0.0, 255.0) as u8;
    let bg_c = (beam_col[1] * 255.0).round().clamp(0.0, 255.0) as u8;
    let bb = (beam_col[2] * 255.0).round().clamp(0.0, 255.0) as u8;

    for &py in &ys {
        for &px in &xs {
            let (darkness, beam) = spotlight_eval(px, py, anchor, col_cx, col_w);
            let da = (darkness * 255.0).round().clamp(0.0, 255.0) as u8;
            let ba = (beam * 255.0).round().clamp(0.0, 255.0) as u8;
            mask_mesh.colored_vertex(
                pos2(px, py),
                Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), da),
            );
            beam_mesh.colored_vertex(
                pos2(px, py),
                Color32::from_rgba_unmultiplied(br, bg_c, bb, ba),
            );
        }
    }
    for r in 0..(rows - 1) {
        for c in 0..(cols - 1) {
            let i00 = (r * cols + c) as u32;
            let i10 = i00 + 1;
            let i01 = ((r + 1) * cols + c) as u32;
            let i11 = i01 + 1;
            mask_mesh.add_triangle(i00, i10, i11);
            mask_mesh.add_triangle(i00, i11, i01);
            beam_mesh.add_triangle(i00, i10, i11);
            beam_mesh.add_triangle(i00, i11, i01);
        }
    }
    painter.add(egui::Shape::mesh(mask_mesh));
    painter.add(egui::Shape::mesh(beam_mesh));
    if sparkles {
        paint_dark_sparkles(painter, rect, anchor, col_cx, col_w, beam_col, time);
    }
}

const TW_VERT: &str = r#"
layout(location = 0) in vec2 a_pos;
uniform vec2 u_size;
out vec2 v_local_px;
void main() {
    v_local_px = vec2((a_pos.x * 0.5 + 0.5) * u_size.x, (0.5 - a_pos.y * 0.5) * u_size.y);
    gl_Position = vec4(a_pos, 0.0, 1.0);
}
"#;

const TW_FRAG: &str = r#"
in vec2 v_local_px;
out vec4 frag_color;

uniform vec2 u_anchor;
uniform float u_col_cx;
uniform float u_col_w;
uniform vec3 u_bg;
uniform vec3 u_beam;
uniform float u_time;
uniform float u_dark;
uniform float u_sparkles;

float hash12(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

vec2 hash22(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * vec3(0.1031, 0.1030, 0.0973));
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.xx + p3.yz) * p3.zy);
}

float pinpoints_layer(vec2 px, float cell, float density, float drift) {
    vec2 g = (px + vec2(0.0, drift)) / cell;
    vec2 id = floor(g);
    vec2 f = fract(g);
    float seed = hash12(id * vec2(1.37, 2.19) + vec2(11.3, 5.7));
    float active = step(density, seed);
    vec2 rnd = hash22(id + vec2(31.1, 17.9));
    vec2 c = 0.18 + 0.64 * rnd;
    vec2 d = f - c;
    float d2 = dot(d, d);
    float tw = 0.30 + 0.70 * pow(max(0.5 + 0.5 * sin(u_time * (0.65 + seed * 0.85) + seed * 43.98), 0.0), 2.2);
    return active * exp(-d2 * 140.0) * (1.0 - smoothstep(0.002, 0.025, d2)) * tw;
}

float glint_layer(vec2 px, float cell, float density, float drift) {
    vec2 g = (px + vec2(0.0, drift)) / cell;
    vec2 id = floor(g);
    vec2 f = fract(g);
    float seed = hash12(id * vec2(2.13, 1.71) + vec2(19.0, 41.0));
    float active = step(density, seed);
    vec2 rnd = hash22(id + vec2(43.1, 13.7));
    vec2 c = 0.22 + 0.56 * rnd;
    vec2 uv = f - c;
    float dist = length(uv);
    float core = exp(-dist * 26.0);
    float sx = exp(-abs(uv.y) * 95.0) * exp(-abs(uv.x) * 16.0);
    float sy = exp(-abs(uv.x) * 95.0) * exp(-abs(uv.y) * 16.0);
    float mask = 1.0 - smoothstep(0.02, 0.14, dist);
    float tw = 0.24 + 0.76 * pow(max(0.5 + 0.5 * sin(u_time * (0.50 + seed * 0.70) + seed * 56.55), 0.0), 2.6);
    return active * (core + (sx + sy) * 0.65) * mask * tw;
}

void main() {
    float dy_up = u_anchor.y - v_local_px.y;
    float half_w = mix(u_col_w * 0.64, u_col_w * 0.80, clamp(dy_up / 210.0, 0.0, 1.0));
    float x_norm = abs(v_local_px.x - u_col_cx) / max(half_w, 40.0);
    float horiz = 1.0 - smoothstep(0.84, 1.38, x_norm);

    float above_light = step(0.0, dy_up) * pow(max(1.0 - smoothstep(14.0, 215.0, dy_up), 0.0), 1.35);
    float line_light = 1.0 - smoothstep(6.0, 26.0, abs(dy_up));
    float below_light = step(0.0, -dy_up) * (1.0 - smoothstep(4.0, 42.0, -dy_up)) * 0.28;
    float light = clamp(max(line_light, max(above_light, below_light)) * horiz, 0.0, 1.0);
    float darkness = 1.0 - light;

    float bh = 1.0 - smoothstep(0.0, 1.28, x_norm);
    float beam_horiz = bh * bh;
    float beam_up = smoothstep(-22.0, 16.0, dy_up) * (1.0 - smoothstep(12.0, 215.0, dy_up)) * exp(-max(dy_up, 0.0) * 0.0065);
    float cdx = (v_local_px.x - u_anchor.x) / 180.0;
    float cdy = dy_up / 38.0;
    float r2 = cdx * cdx + cdy * cdy;
    float cg = 1.0 - smoothstep(0.0, 1.6, r2);
    float caret_glow = cg * cg;
    float beam = (beam_up * beam_horiz * 0.22 + caret_glow * 0.12) * (1.0 - darkness * darkness);

    float dark_zone = smoothstep(0.62, 0.96, darkness) * u_dark * u_sparkles;
    float mist = 0.012 * (0.5 + 0.5 * sin(v_local_px.x * 0.0042 + v_local_px.y * 0.0031 + u_time * 0.18));
    float pins = pinpoints_layer(v_local_px, 58.0, 0.78, u_time * 3.2) * 0.24;
    float glints = glint_layer(v_local_px, 136.0, 0.82, u_time * 1.8) * 0.34;
    vec3 cool_tint = mix(vec3(0.76, 0.84, 1.0), u_beam, 0.35);
    vec3 glint_tint = mix(vec3(0.88, 0.92, 1.0), u_beam, 0.72);
    vec3 sparkle_col = dark_zone * (u_beam * mist + cool_tint * (pins + mist * 0.35) + glint_tint * glints);

    frag_color = vec4(u_bg * darkness + u_beam * beam + sparkle_col, darkness);
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spotlight_reaches_both_column_edges_and_hides_distant_lines() {
        let col_cx = 640.0;
        let col_w = 680.0;
        let anchor = pos2(col_cx - col_w * 0.45, 420.0);

        let (d_left, _) = spotlight_eval(col_cx - col_w * 0.50, anchor.y, anchor, col_cx, col_w);
        let (d_mid, _) = spotlight_eval(col_cx, anchor.y, anchor, col_cx, col_w);
        let (d_right, _) = spotlight_eval(col_cx + col_w * 0.50, anchor.y, anchor, col_cx, col_w);
        assert!(d_left < 0.01, "left edge darkness {d_left}");
        assert!(d_mid < 0.01, "center darkness {d_mid}");
        assert!(d_right < 0.01, "right edge darkness {d_right}");

        let (d_far_top, _) = spotlight_eval(col_cx, 40.0, anchor, col_cx, col_w);
        let (d_far_bot, _) = spotlight_eval(col_cx, 620.0, anchor, col_cx, col_w);
        let (d_far_side, _) = spotlight_eval(40.0, anchor.y, anchor, col_cx, col_w);
        assert!(d_far_top > 0.95, "far above darkness {d_far_top}");
        assert!(d_far_bot > 0.95, "far below darkness {d_far_bot}");
        assert!(d_far_side > 0.95, "far side darkness {d_far_side}");
    }
}
