use super::galaxy_gl::{
    compile_program, create_fullscreen_tri_vao, set_uniform_f32, set_uniform_vec2, set_uniform_vec3,
    shader_header,
};
use eframe::egui_glow::{self, ShaderVersion};
use eframe::glow::{self, HasContext};
use egui::{Color32, Id, LayerId, Order, Rect, pos2};
use iron_sheets_app_core::plugins::{ResolvedCrtBoot, ResolvedCrtScreen};
use parking_lot::Mutex;
use std::sync::Arc;
use std::time::Duration;

#[derive(Default)]
pub enum CrtGlSlot {
    #[default]
    Uninit,
    Ready(CrtGl),
    Failed(String),
}

#[derive(Default)]
pub struct CrtState {
    slot: Arc<Mutex<CrtGlSlot>>,
    last_trigger_seq: u64,
    boot_start: Option<f64>,
    boot_duration_s: f32,
    boot_tint: [f32; 3],
    pub forced_boot_t: Option<f32>,
    screen_last_time: Option<f64>,
    screen_sim_time: f32,
}

impl CrtState {
    pub fn destroy(&self, gl: &glow::Context) {
        let mut guard = self.slot.lock();
        if let CrtGlSlot::Ready(r) = std::mem::take(&mut *guard) {
            r.destroy(gl);
        }
    }

    pub fn is_boot_active(&self) -> bool {
        self.boot_start.is_some() || self.forced_boot_t.is_some()
    }

    pub fn last_trigger_seq(&self) -> u64 {
        self.last_trigger_seq
    }

    pub fn gl_error(&self) -> Option<String> {
        match &*self.slot.lock() {
            CrtGlSlot::Failed(e) => Some(e.clone()),
            _ => None,
        }
    }

    pub fn step_boot(&mut self, spec: Option<&ResolvedCrtBoot>, now_s: f64, skip: bool) -> Option<f32> {
        if let Some(t) = self.forced_boot_t {
            return Some(t.clamp(0.0, 1.0));
        }
        if let Some(b) = spec {
            if b.trigger_seq != 0 && b.trigger_seq != self.last_trigger_seq {
                self.last_trigger_seq = b.trigger_seq;
                self.boot_start = Some(now_s);
                self.boot_duration_s = (b.duration_ms as f32 / 1000.0).clamp(0.2, 10.0);
                self.boot_tint = tint_f32(b.tint, [0.48, 0.94, 0.78]);
            }
        }
        if skip {
            self.boot_start = None;
            return None;
        }
        let start = self.boot_start?;
        let dur = self.boot_duration_s.max(0.2);
        let t = ((now_s - start) as f32) / dur;
        if t >= 1.0 {
            self.boot_start = None;
            None
        } else {
            Some(t.clamp(0.0, 1.0))
        }
    }
}

pub struct CrtGl {
    boot_prog: glow::Program,
    screen_prog: glow::Program,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
}

impl CrtGl {
    fn new(gl: &glow::Context) -> Result<Self, String> {
        let header = shader_header(gl);
        let boot_prog = compile_program(gl, header, CRT_VERT, CRT_BOOT_FRAG)?;
        let screen_prog = match compile_program(gl, header, CRT_VERT, CRT_SCREEN_FRAG) {
            Ok(p) => p,
            Err(e) => {
                // SAFETY: boot_prog was created above and is deleted on failure.
                unsafe { gl.delete_program(boot_prog) };
                return Err(e);
            }
        };
        let (vao, vbo) = match create_fullscreen_tri_vao(gl) {
            Ok(v) => v,
            Err(e) => {
                // SAFETY: programs were created above and are deleted on failure.
                unsafe {
                    gl.delete_program(boot_prog);
                    gl.delete_program(screen_prog);
                }
                return Err(e);
            }
        };
        Ok(Self {
            boot_prog,
            screen_prog,
            vao,
            vbo,
        })
    }

    fn paint_boot(&self, gl: &glow::Context, size: [f32; 2], progress: f32, tint: [f32; 3]) {
        let embedded = ShaderVersion::get(gl).is_embedded();
        // SAFETY: gl context is active; boot_prog and vao belong to self.
        unsafe {
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);
            if !embedded {
                gl.disable(glow::FRAMEBUFFER_SRGB);
            }
            gl.enable(glow::BLEND);
            gl.blend_equation(glow::FUNC_ADD);
            gl.blend_func_separate(
                glow::SRC_ALPHA,
                glow::ONE_MINUS_SRC_ALPHA,
                glow::ZERO,
                glow::ONE,
            );
            gl.use_program(Some(self.boot_prog));
            set_uniform_vec2(gl, self.boot_prog, "u_size", size);
            set_uniform_f32(gl, self.boot_prog, "u_progress", progress);
            set_uniform_vec3(gl, self.boot_prog, "u_tint", tint);
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
            gl.use_program(None);
        }
    }

    fn paint_screen(
        &self,
        gl: &glow::Context,
        size: [f32; 2],
        spec: &ResolvedCrtScreen,
        tint: [f32; 3],
        time: f32,
        flicker: f32,
    ) {
        let embedded = ShaderVersion::get(gl).is_embedded();
        // SAFETY: gl context is active; screen_prog and vao belong to self.
        unsafe {
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);
            if !embedded {
                gl.disable(glow::FRAMEBUFFER_SRGB);
            }
            gl.enable(glow::BLEND);
            gl.blend_equation(glow::FUNC_ADD);
            gl.blend_func_separate(glow::ONE, glow::ONE_MINUS_SRC_ALPHA, glow::ZERO, glow::ONE);
            gl.use_program(Some(self.screen_prog));
            set_uniform_vec2(gl, self.screen_prog, "u_size", size);
            set_uniform_f32(gl, self.screen_prog, "u_scanlines", spec.scanlines);
            set_uniform_f32(gl, self.screen_prog, "u_vignette", spec.vignette);
            set_uniform_f32(gl, self.screen_prog, "u_curvature", spec.curvature);
            set_uniform_f32(gl, self.screen_prog, "u_chromatic", spec.chromatic);
            set_uniform_f32(gl, self.screen_prog, "u_flicker", flicker);
            set_uniform_f32(gl, self.screen_prog, "u_time", time);
            set_uniform_vec3(gl, self.screen_prog, "u_tint", tint);
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
            gl.use_program(None);
        }
    }

    fn destroy(self, gl: &glow::Context) {
        // SAFETY: gl context is active during teardown and handles belong to self.
        unsafe {
            gl.delete_program(self.boot_prog);
            gl.delete_program(self.screen_prog);
            gl.delete_vertex_array(self.vao);
            gl.delete_buffer(self.vbo);
        }
    }
}

fn tint_f32(opt: Option<[u8; 3]>, fallback: [f32; 3]) -> [f32; 3] {
    match opt {
        Some([r, g, b]) => [
            f32::from(r) / 255.0,
            f32::from(g) / 255.0,
            f32::from(b) / 255.0,
        ],
        None => fallback,
    }
}

fn f32_to_color(rgb: [f32; 3], a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8,
        (a.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn boot_phase_metrics(t: f32) -> (f32, f32, f32, f32) {
    let t = t.clamp(0.0, 1.0);
    let blackout = if t < 0.45 {
        1.0
    } else if t < 0.80 {
        1.0 - smoothstep(0.45, 0.78, t) * 0.92
    } else {
        (1.0 - smoothstep(0.80, 1.0, t)) * 0.08
    };
    let half_w = if t < 0.15 {
        0.02 + 0.12 * smoothstep(0.0, 0.15, t)
    } else {
        0.14 + 0.88 * smoothstep(0.15, 0.42, t)
    };
    let half_h = if t < 0.45 {
        0.004 + 0.012 * smoothstep(0.15, 0.45, t)
    } else {
        0.016 + smoothstep(0.45, 0.82, t)
    };
    let bloom = if t < 0.15 {
        smoothstep(0.0, 0.12, t)
    } else if t < 0.80 {
        1.0
    } else {
        1.0 - smoothstep(0.80, 1.0, t)
    };
    (blackout, half_w, half_h, bloom)
}

pub fn show(
    ctx: &egui::Context,
    rect: Rect,
    boot_spec: Option<&ResolvedCrtBoot>,
    screen_spec: &ResolvedCrtScreen,
    state: &mut CrtState,
    has_gl: bool,
    animations: bool,
) {
    let rect = rect.intersect(ctx.content_rect());
    if rect.width() < 8.0 || rect.height() < 8.0 {
        return;
    }

    let now_s = ctx.input(|i| i.time);
    let skip = ctx.input(|i| i.key_pressed(egui::Key::Escape) || i.pointer.any_pressed());

    let boot_t = state.step_boot(boot_spec, now_s, skip && state.boot_start.is_some());

    if screen_spec.enabled {
        let dt = match state.screen_last_time {
            Some(prev) => ((now_s - prev) as f32).clamp(0.0, 0.05),
            None => 0.0,
        };
        state.screen_last_time = Some(now_s);
        let eff_flicker = if animations {
            screen_spec.flicker
        } else {
            0.0
        };
        if eff_flicker > 0.0 {
            state.screen_sim_time = (state.screen_sim_time + dt) % 10_000.0;
            ctx.request_repaint_after(Duration::from_millis(33));
        }

        let painter = ctx.layer_painter(LayerId::new(
            Order::Foreground,
            Id::NULL.with("plugin_crt_screen"),
        ));
        let use_gl = has_gl && !matches!(&*state.slot.lock(), CrtGlSlot::Failed(_));
        let tint = tint_f32(screen_spec.tint, [0.55, 0.92, 0.85]);

        if use_gl {
            let slot = state.slot.clone();
            let spec_copy = *screen_spec;
            let time = state.screen_sim_time;
            let size = [rect.width().max(1.0), rect.height().max(1.0)];
            painter.add(egui::Shape::Callback(egui::PaintCallback {
                rect,
                callback: Arc::new(egui_glow::CallbackFn::new(move |_info, cb_painter| {
                    let gl = cb_painter.gl();
                    let mut guard = slot.lock();
                    if matches!(&*guard, CrtGlSlot::Uninit) {
                        *guard = match CrtGl::new(gl) {
                            Ok(r) => CrtGlSlot::Ready(r),
                            Err(e) => CrtGlSlot::Failed(e),
                        };
                    }
                    if let CrtGlSlot::Ready(r) = &*guard {
                        r.paint_screen(gl, size, &spec_copy, tint, time, eff_flicker);
                    }
                })),
            }));
        } else {
            paint_screen_cpu(&painter, rect, screen_spec, tint, state.screen_sim_time, eff_flicker);
        }
    } else {
        state.screen_last_time = None;
    }

    if let Some(t) = boot_t {
        if state.boot_start.is_some() && animations {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        let painter = ctx.layer_painter(LayerId::new(
            Order::Foreground,
            Id::NULL.with("plugin_crt_boot"),
        ));
        let use_gl = has_gl && !matches!(&*state.slot.lock(), CrtGlSlot::Failed(_));
        let tint = if state.forced_boot_t.is_some() {
            tint_f32(boot_spec.and_then(|b| b.tint), [0.48, 0.94, 0.78])
        } else {
            state.boot_tint
        };

        if use_gl {
            let slot = state.slot.clone();
            let size = [rect.width().max(1.0), rect.height().max(1.0)];
            painter.add(egui::Shape::Callback(egui::PaintCallback {
                rect,
                callback: Arc::new(egui_glow::CallbackFn::new(move |_info, cb_painter| {
                    let gl = cb_painter.gl();
                    let mut guard = slot.lock();
                    if matches!(&*guard, CrtGlSlot::Uninit) {
                        *guard = match CrtGl::new(gl) {
                            Ok(r) => CrtGlSlot::Ready(r),
                            Err(e) => CrtGlSlot::Failed(e),
                        };
                    }
                    if let CrtGlSlot::Ready(r) = &*guard {
                        r.paint_boot(gl, size, t, tint);
                    }
                })),
            }));
        } else {
            paint_boot_cpu(&painter, rect, t, tint);
        }
    }
}

fn paint_boot_cpu(painter: &egui::Painter, rect: Rect, t: f32, tint: [f32; 3]) {
    let (blackout, half_w_frac, half_h_frac, bloom) = boot_phase_metrics(t);
    let cy = rect.center().y;
    let cx = rect.center().x;
    let hw = (rect.width() * 0.5) * half_w_frac;
    let hh = (rect.height() * 0.5) * half_h_frac;

    let reveal_hole = t >= 0.45;
    if reveal_hole {
        let win = Rect::from_min_max(
            pos2((cx - hw).max(rect.left()), (cy - hh).max(rect.top())),
            pos2((cx + hw).min(rect.right()), (cy + hh).min(rect.bottom())),
        );
        let dark_bar = Color32::from_black_alpha((blackout.clamp(0.0, 1.0) * 245.0) as u8);
        if win.top() > rect.top() {
            painter.rect_filled(
                Rect::from_min_max(rect.min, pos2(rect.right(), win.top())),
                0.0,
                dark_bar,
            );
        }
        if win.bottom() < rect.bottom() {
            painter.rect_filled(
                Rect::from_min_max(pos2(rect.left(), win.bottom()), rect.max),
                0.0,
                dark_bar,
            );
        }
        if t < 0.80 {
            let haze_a = (1.0 - smoothstep(0.45, 0.80, t)) * 0.28 * bloom;
            painter.rect_filled(win, 0.0, f32_to_color(tint, haze_a));
            let rim_col = f32_to_color(tint, 0.55 * bloom);
            painter.hline(win.x_range(), win.top(), (2.0, rim_col));
            painter.hline(win.x_range(), win.bottom(), (2.0, rim_col));
            let mut scan_y = win.top() + 2.0;
            let scan_col = Color32::from_black_alpha((65.0 * (1.0 - smoothstep(0.45, 0.85, t))) as u8);
            while scan_y < win.bottom() {
                painter.hline(win.x_range(), scan_y, (1.0, scan_col));
                scan_y += 4.0;
            }
        } else {
            let settle_a = (1.0 - smoothstep(0.80, 1.0, t)) * 0.16;
            painter.rect_filled(rect, 0.0, f32_to_color(tint, settle_a));
        }
    } else {
        painter.rect_filled(
            rect,
            0.0,
            Color32::from_black_alpha((blackout * 255.0).round() as u8),
        );
        let jitter = if (0.15..0.45).contains(&t) {
            ((t * 190.0).sin() * 1.5).round()
        } else {
            0.0
        };
        let y_mid = cy + jitter;
        let halo_h = (hh * 3.8).max(14.0);
        let halo = Rect::from_center_size(pos2(cx, y_mid), egui::vec2(hw * 2.05, halo_h));
        painter.rect_filled(halo, halo_h * 0.5, f32_to_color(tint, 0.34 * bloom));
        let core_h = (hh * 1.1).max(3.0);
        let core = Rect::from_center_size(pos2(cx, y_mid), egui::vec2(hw * 2.0, core_h));
        painter.rect_filled(
            core,
            core_h * 0.5,
            Color32::from_rgba_unmultiplied(245, 255, 250, (240.0 * bloom) as u8),
        );
        let dot_r = if t < 0.15 { 8.0 + 18.0 * (t / 0.15) } else { 12.0 };
        painter.circle_filled(pos2(cx, y_mid), dot_r, f32_to_color(tint, 0.55 * bloom));
        painter.circle_filled(
            pos2(cx, y_mid),
            dot_r * 0.45,
            Color32::from_rgba_unmultiplied(255, 255, 255, (230.0 * bloom) as u8),
        );
    }
}

fn paint_screen_cpu(
    painter: &egui::Painter,
    rect: Rect,
    spec: &ResolvedCrtScreen,
    tint: [f32; 3],
    time: f32,
    flicker: f32,
) {
    let flick_wave = if flicker > 0.0 {
        let hum = 0.5 + 0.5 * (time * 47.0 + (time * 13.0).sin()).sin();
        let flutter = (time * 3.1).sin().powi(6).max(0.0);
        (1.0 - flicker * (0.11 * hum + 0.06 * flutter)).clamp(0.75, 1.0)
    } else {
        1.0
    };

    if spec.scanlines > 0.0 {
        let a = (spec.scanlines * 0.34 / flick_wave).clamp(0.0, 0.55);
        let col = Color32::from_black_alpha((a * 255.0).round() as u8);
        let mut y = rect.top();
        while y < rect.bottom() {
            painter.hline(rect.x_range(), y, (1.0, col));
            y += 3.0;
        }
    }

    if flicker > 0.0 {
        let bar_y = rect.top() + ((time * 0.22).rem_euclid(1.0)) * rect.height();
        let band_h = (rect.height() * 0.08).clamp(24.0, 64.0);
        let bar_rect = Rect::from_center_size(
            pos2(rect.center().x, bar_y),
            egui::vec2(rect.width(), band_h),
        )
        .intersect(rect);
        painter.rect_filled(bar_rect, 0.0, f32_to_color(tint, flicker * 0.09));
        painter.hline(rect.x_range(), bar_y, (1.5, f32_to_color(tint, flicker * 0.20)));
    }

    if spec.chromatic > 0.0 {
        let a = (spec.chromatic * 0.14).clamp(0.0, 0.32);
        let c0 = Color32::from_rgba_unmultiplied(255, 65, 95, (a * 255.0).round() as u8);
        let c1 = Color32::from_rgba_unmultiplied(70, 225, 255, (a * 255.0).round() as u8);
        painter.vline(rect.left() + 1.5, rect.y_range(), (2.0, c0));
        painter.vline(rect.right() - 1.5, rect.y_range(), (2.0, c1));
        painter.hline(rect.x_range(), rect.top() + 1.5, (1.5, c0.gamma_multiply(0.5)));
        painter.hline(rect.x_range(), rect.bottom() - 1.5, (1.5, c1.gamma_multiply(0.5)));
    }

    painter.rect_filled(rect, 0.0, f32_to_color(tint, 0.06 * flick_wave));

    let edge_strength = (spec.vignette * 0.78 + spec.curvature * 0.65).clamp(0.0, 1.0);
    if edge_strength > 0.01 {
        let mut mesh = egui::Mesh::default();
        let grid_x = 12usize;
        let grid_y = 9usize;
        for gy in 0..=grid_y {
            let v = gy as f32 / grid_y as f32;
            let py = egui::lerp(rect.top()..=rect.bottom(), v);
            let ny = v * 2.0 - 1.0;
            for gx in 0..=grid_x {
                let u = gx as f32 / grid_x as f32;
                let px = egui::lerp(rect.left()..=rect.right(), u);
                let nx = u * 2.0 - 1.0;
                let r2 = (nx * nx * 0.88 + ny * ny).min(2.0);
                let vig = smoothstep(0.45, 1.65, r2) * edge_strength * 0.72;
                mesh.colored_vertex(
                    pos2(px, py),
                    Color32::from_black_alpha((vig * 255.0).round() as u8),
                );
            }
        }
        let cols = grid_x + 1;
        for gy in 0..grid_y {
            for gx in 0..grid_x {
                let i00 = (gy * cols + gx) as u32;
                let i10 = i00 + 1;
                let i01 = ((gy + 1) * cols + gx) as u32;
                let i11 = i01 + 1;
                mesh.add_triangle(i00, i10, i11);
                mesh.add_triangle(i00, i11, i01);
            }
        }
        painter.add(egui::Shape::mesh(mesh));
    }

    if spec.curvature > 0.05 {
        let rounding = (spec.curvature * 28.0).clamp(6.0, 26.0);
        painter.rect_stroke(
            rect.shrink(2.0),
            rounding,
            egui::Stroke::new(4.0, Color32::from_black_alpha((spec.curvature * 190.0) as u8)),
            egui::StrokeKind::Inside,
        );
        painter.rect_stroke(
            rect.shrink(4.0),
            rounding,
            egui::Stroke::new(1.2, f32_to_color(tint, 0.28)),
            egui::StrokeKind::Inside,
        );
    }
}

const CRT_VERT: &str = r#"
layout(location = 0) in vec2 a_pos;
uniform vec2 u_size;
out vec2 v_uv;
out vec2 v_px;
void main() {
    v_uv = vec2(a_pos.x * 0.5 + 0.5, 0.5 - a_pos.y * 0.5);
    v_px = v_uv * u_size;
    gl_Position = vec4(a_pos, 0.0, 1.0);
}
"#;

const CRT_BOOT_FRAG: &str = r#"
in vec2 v_uv;
in vec2 v_px;
out vec4 frag_color;

uniform vec2 u_size;
uniform float u_progress;
uniform vec3 u_tint;

float hash12(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

void main() {
    float t = clamp(u_progress, 0.0, 1.0);
    vec2 p = v_uv * 2.0 - 1.0;

    float half_w = (t < 0.15)
        ? (0.02 + 0.12 * smoothstep(0.0, 0.15, t))
        : (0.14 + 0.90 * smoothstep(0.15, 0.42, t));
    float half_h = (t < 0.45)
        ? (0.004 + 0.012 * smoothstep(0.15, 0.45, t))
        : (0.016 + 1.02 * smoothstep(0.45, 0.82, t));

    float jitter = (t > 0.15 && t < 0.45) ? sin(t * 210.0) * 0.004 : 0.0;
    vec2 dp = abs(p - vec2(0.0, jitter));

    float inside_x = 1.0 - smoothstep(half_w * 0.85, half_w * 1.05, dp.x);
    float inside_y = 1.0 - smoothstep(half_h * 0.82, half_h * 1.08, dp.y);

    if (t < 0.45) {
        float beam = inside_x * exp(-dp.y * (180.0 - 110.0 * smoothstep(0.0, 0.45, t)));
        float core = inside_x * exp(-dp.y * 520.0);
        float spark = exp(-length(p) * mix(22.0, 6.0, smoothstep(0.0, 0.18, t)));
        vec3 col = u_tint * (beam * 0.85 + spark * 0.65) + vec3(core * 1.1 + spark * 0.7);
        frag_color = vec4(clamp(col, 0.0, 1.0), 1.0);
        return;
    }

    float open_mask = inside_x * inside_y;
    float edge_band = exp(-abs(dp.y - half_h) * 70.0) * inside_x;
    float roll = 0.5 + 0.5 * sin(v_px.y * 1.8 - t * 28.0);
    float grain = (hash12(floor(v_px * 0.5) + vec2(t * 60.0)) - 0.5) * 0.06;

    if (t < 0.80) {
        float k = 1.0 - smoothstep(0.45, 0.80, t);
        float black_alpha = clamp((1.0 - open_mask) * 0.96 + (0.18 + 0.14 * roll) * k, 0.0, 1.0);
        vec3 col = u_tint * (edge_band * 0.9 + k * 0.25) + vec3(grain * open_mask);
        frag_color = vec4(max(col, 0.0), black_alpha);
    } else {
        float fade = 1.0 - smoothstep(0.80, 1.0, t);
        vec3 col = u_tint * (0.18 * fade + edge_band * 0.35 * fade);
        frag_color = vec4(max(col, 0.0), fade * 0.28);
    }
}
"#;

const CRT_SCREEN_FRAG: &str = r#"
in vec2 v_uv;
in vec2 v_px;
out vec4 frag_color;

uniform vec2 u_size;
uniform float u_scanlines;
uniform float u_vignette;
uniform float u_curvature;
uniform float u_chromatic;
uniform float u_flicker;
uniform float u_time;
uniform vec3 u_tint;

float hash12(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

void main() {
    vec2 centered = v_uv * 2.0 - 1.0;
    vec2 curved = centered * (1.0 + u_curvature * 0.18 * dot(centered, centered));

    float flick_wave = 0.0;
    float hum_bar = 0.0;
    float flutter = 0.0;
    if (u_flicker > 0.001) {
        flick_wave = 0.5 + 0.5 * sin(u_time * 47.0 + sin(u_time * 19.3) * 1.4);
        float bar_dist = min(abs(fract(v_uv.y - u_time * 0.22) - 0.5), 0.5);
        hum_bar = exp(-bar_dist * 26.0) * u_flicker;
        float pulse = max(sin(u_time * 1.8), 0.0);
        flutter = pow(pulse, 14.0) * u_flicker * 0.16;
    }

    float flick_dim = clamp(u_flicker * 0.12 * flick_wave + flutter, 0.0, 0.28);

    float scan_phase = 0.5 - 0.5 * cos(v_px.y * 2.0943951);
    float scan_dark = u_scanlines * 0.36 * scan_phase;

    vec2 box_p = abs(curved);
    vec2 corner_d = max(box_p - vec2(0.86), vec2(0.0));
    float tube_dist = length(corner_d) + max(max(box_p.x, box_p.y) - 0.86, 0.0) * 0.35;
    float bezel = smoothstep(0.06, 0.22, tube_dist) * clamp(u_curvature * 1.25, 0.0, 1.0);
    float rim_glow = exp(-abs(tube_dist - 0.055) * 48.0) * u_curvature * 0.32;

    float r2 = dot(curved * vec2(0.90, 1.0), curved * vec2(0.90, 1.0));
    float vig = smoothstep(0.45, 1.55, r2) * u_vignette * 0.72;

    float edge_factor = smoothstep(0.25, 1.05, r2);
    float grille = mod(floor(v_px.x), 3.0);
    vec3 triad = vec3(
        grille < 0.5 ? 1.0 : 0.12,
        (grille >= 0.5 && grille < 1.5) ? 1.0 : 0.12,
        grille >= 1.5 ? 1.0 : 0.12
    );
    vec3 edge_fringe = vec3(
        smoothstep(0.45, 1.15, curved.x + 0.35 * r2),
        0.15,
        smoothstep(0.45, 1.15, -curved.x + 0.35 * r2)
    );
    vec3 chroma = (triad * (0.055 + 0.055 * edge_factor) + edge_fringe * 0.14) * u_chromatic;

    vec2 sheen_uv = v_uv - vec2(0.18, 0.14);
    float glass_sheen = exp(-dot(sheen_uv * vec2(1.0, 2.2), sheen_uv * vec2(1.0, 2.2)) * 5.5) * 0.06;
    float static_grain = (hash12(floor(v_px * 0.5) + vec2(floor(u_time * 30.0))) - 0.5)
        * (0.03 * step(0.001, u_flicker));

    float dark_alpha = clamp(scan_dark + vig + bezel * 0.88 + flick_dim - hum_bar * 0.12, 0.0, 0.90);
    vec3 phosphor_rgb = u_tint * (0.045 + rim_glow + hum_bar * 0.24 + glass_sheen)
        + chroma
        + vec3(static_grain + glass_sheen * 0.4);

    float total_alpha = clamp(dark_alpha + rim_glow * 0.55 + hum_bar * 0.18 + u_chromatic * 0.05, 0.0, 0.92);
    frag_color = vec4(max(phosphor_rgb, vec3(0.0)), total_alpha);
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boot_timeline_phases_and_skip_stop_cleanly() {
        let mut st = CrtState::default();
        let spec = ResolvedCrtBoot {
            trigger_seq: 1,
            duration_ms: 1000,
            tint: None,
        };
        assert_eq!(st.step_boot(Some(&spec), 10.0, false), Some(0.0));
        assert!(st.is_boot_active());
        let mid = st.step_boot(Some(&spec), 10.30, false).expect("mid beam");
        assert!((mid - 0.30).abs() < 1e-4);
        let (_, w_early, h_early, _) = boot_phase_metrics(0.10);
        let (_, w_beam, h_beam, _) = boot_phase_metrics(0.30);
        let (black_bloom, _, h_bloom, _) = boot_phase_metrics(0.65);
        assert!(w_beam > w_early);
        assert!(h_bloom > h_beam && h_beam >= h_early);
        assert!(black_bloom < 0.9);
        assert_eq!(st.step_boot(Some(&spec), 11.05, false), None);
        assert!(!st.is_boot_active());

        let spec2 = ResolvedCrtBoot {
            trigger_seq: 2,
            duration_ms: 1000,
            tint: None,
        };
        assert!(st.step_boot(Some(&spec2), 20.0, false).is_some());
        assert_eq!(st.step_boot(Some(&spec2), 20.1, true), None);
        assert!(!st.is_boot_active());
    }

    #[test]
    fn crt_overlay_stops_repaints_when_idle_and_flicker_off() {
        let ctx = egui::Context::default();
        let mut st = CrtState::default();
        let screen = ResolvedCrtScreen {
            enabled: true,
            scanlines: 0.4,
            vignette: 0.4,
            curvature: 0.2,
            flicker: 0.0,
            chromatic: 0.25,
            tint: None,
        };
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            ..Default::default()
        };
        let mut out = egui::FullOutput::default();
        for _ in 0..3 {
            out = ctx.run_ui(input.clone(), |ui| {
                show(
                    ui.ctx(),
                    ui.ctx().content_rect(),
                    None,
                    &screen,
                    &mut st,
                    false,
                    true,
                );
            });
            out.textures_delta.clear();
        }
        assert_eq!(
            out.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
            Duration::MAX
        );
    }
}
