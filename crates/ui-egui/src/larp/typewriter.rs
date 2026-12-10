use crate::command::Command;
use crate::state::AppState;
use eframe::egui_glow::{self, ShaderVersion};
use eframe::glow::{self, HasContext};
use egui::{Color32, Pos2, Rect, Stroke, UiBuilder, pos2};
use iron_sheets_app_core::i18n::tr;
use parking_lot::Mutex;
use std::sync::Arc;
use std::time::{Duration, Instant};

const TYPEWRITER_COL_W: f32 = 680.0;

#[derive(Default)]
pub enum TwGlSlot {
    #[default]
    Uninit,
    Ready(TypewriterGl),
    Failed,
}

#[derive(Default)]
pub struct TypewriterOverlay {
    slot: Arc<Mutex<TwGlSlot>>,
    smooth_y: Option<f32>,
    last_time: Option<f64>,
    was_active: bool,
    intro_until: Option<f64>,
}

impl TypewriterOverlay {
    pub fn destroy(&self, gl: &glow::Context) {
        let mut guard = self.slot.lock();
        if let TwGlSlot::Ready(r) = std::mem::take(&mut *guard) {
            r.destroy(gl);
        }
    }
}

#[derive(Clone, Copy)]
struct TwDrawParams {
    size: [f32; 2],
    anchor: [f32; 2],
    col_cx: f32,
    col_w: f32,
    bg: [f32; 3],
    beam: [f32; 3],
}

pub struct TypewriterGl {
    prog: glow::Program,
    vao: glow::VertexArray,
}

impl TypewriterGl {
    fn new(gl: &glow::Context) -> Result<Self, String> {
        let header = if ShaderVersion::get(gl).is_embedded() {
            "#version 300 es\nprecision highp float;\n"
        } else {
            "#version 330 core\n"
        };
        let vert_full = format!("{header}{TW_VERT}");
        let frag_full = format!("{header}{TW_FRAG}");
        // SAFETY: gl context is current on the active render thread.
        unsafe {
            let prog = gl.create_program()?;
            let vs = gl.create_shader(glow::VERTEX_SHADER)?;
            gl.shader_source(vs, &vert_full);
            gl.compile_shader(vs);
            if !gl.get_shader_compile_status(vs) {
                let log = gl.get_shader_info_log(vs);
                gl.delete_shader(vs);
                gl.delete_program(prog);
                return Err(log);
            }
            let fs = gl.create_shader(glow::FRAGMENT_SHADER)?;
            gl.shader_source(fs, &frag_full);
            gl.compile_shader(fs);
            if !gl.get_shader_compile_status(fs) {
                let log = gl.get_shader_info_log(fs);
                gl.delete_shader(vs);
                gl.delete_shader(fs);
                gl.delete_program(prog);
                return Err(log);
            }
            gl.attach_shader(prog, vs);
            gl.attach_shader(prog, fs);
            gl.link_program(prog);
            gl.detach_shader(prog, vs);
            gl.detach_shader(prog, fs);
            gl.delete_shader(vs);
            gl.delete_shader(fs);
            if !gl.get_program_link_status(prog) {
                let log = gl.get_program_info_log(prog);
                gl.delete_program(prog);
                return Err(log);
            }
            let vao = gl.create_vertex_array()?;
            Ok(Self { prog, vao })
        }
    }

    fn paint(&self, gl: &glow::Context, p: &TwDrawParams) {
        // SAFETY: gl context is active; prog and vao are owned by self.
        unsafe {
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);
            gl.enable(glow::BLEND);
            gl.blend_equation(glow::FUNC_ADD);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            gl.use_program(Some(self.prog));
            if let Some(loc) = gl.get_uniform_location(self.prog, "u_size") {
                gl.uniform_2_f32(Some(&loc), p.size[0], p.size[1]);
            }
            if let Some(loc) = gl.get_uniform_location(self.prog, "u_anchor") {
                gl.uniform_2_f32(Some(&loc), p.anchor[0], p.anchor[1]);
            }
            if let Some(loc) = gl.get_uniform_location(self.prog, "u_col_cx") {
                gl.uniform_1_f32(Some(&loc), p.col_cx);
            }
            if let Some(loc) = gl.get_uniform_location(self.prog, "u_col_w") {
                gl.uniform_1_f32(Some(&loc), p.col_w);
            }
            if let Some(loc) = gl.get_uniform_location(self.prog, "u_bg") {
                gl.uniform_3_f32(Some(&loc), p.bg[0], p.bg[1], p.bg[2]);
            }
            if let Some(loc) = gl.get_uniform_location(self.prog, "u_beam") {
                gl.uniform_3_f32(Some(&loc), p.beam[0], p.beam[1], p.beam[2]);
            }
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
        }
    }
}

pub fn show(ui: &mut egui::Ui, state: &mut AppState) {
    let t0 = Instant::now();
    let rect = ui.available_rect_before_wrap();
    let now_s = ui.ctx().input(|i| i.time);
    let anim_on = state.config.animations;

    if !state.ui.typewriter.was_active {
        state.ui.typewriter.was_active = true;
        state.ui.typewriter.smooth_y = None;
        state.ui.typewriter.intro_until = anim_on.then_some(now_s + 2.2);
    }

    let mut active_tab = state.tabs.active.filter(|&i| {
        state.tabs.tabs.get(i).is_some_and(|t| {
            !t.is_empty() && !t.galaxy && t.web.is_none() && state.docs.get(&t.path).is_some()
        })
    });
    if active_tab.is_none() {
        active_tab = state.tabs.tabs.iter().position(|t| {
            !t.is_empty() && !t.galaxy && t.web.is_none() && state.docs.get(&t.path).is_some()
        });
    }

    let bg = ui.visuals().panel_fill;
    let dark = ui.visuals().dark_mode;
    let mut tab_id_for_find = 0u64;

    if let Some(tab_idx) = active_tab {
        tab_id_for_find = state.tabs.tabs[tab_idx].id;
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            crate::editor::show(ui, state, tab_idx);
        });
    } else {
        empty_note_state(ui, state);
    }

    let default_y = rect.top() + rect.height() * 0.58;
    let target_anchor = state
        .ui
        .editor
        .last_caret_pos
        .unwrap_or_else(|| pos2(rect.center().x, default_y));

    let dt = match state.ui.typewriter.last_time {
        Some(prev) => ((now_s - prev) as f32).clamp(0.0, 0.05),
        None => 0.0,
    };
    state.ui.typewriter.last_time = Some(now_s);

    let y = match state.ui.typewriter.smooth_y {
        Some(prev) if anim_on => {
            let alpha = 1.0 - (-dt * 16.0).exp();
            let next = prev + (target_anchor.y - prev) * alpha;
            if (target_anchor.y - next).abs() > 0.5 {
                ui.ctx().request_repaint();
                next
            } else {
                target_anchor.y
            }
        }
        _ => target_anchor.y,
    };
    state.ui.typewriter.smooth_y = Some(y);
    let anchor = pos2(target_anchor.x, y);

    let bg_f = [
        bg.r() as f32 / 255.0,
        bg.g() as f32 / 255.0,
        bg.b() as f32 / 255.0,
    ];
    let beam_f = if let Some(gc) = state.ui.theme.editor.glow_color {
        [
            (gc.r() as f32 / 255.0) * 0.45 + 0.55,
            (gc.g() as f32 / 255.0) * 0.35 + 0.45,
            (gc.b() as f32 / 255.0) * 0.45 + 0.50,
        ]
    } else if dark {
        [1.0, 0.89, 0.70]
    } else {
        [1.0, 0.96, 0.86]
    };

    let col_w = TYPEWRITER_COL_W.min(rect.width().max(64.0));
    let use_gl = state.ui.has_gl
        && !matches!(&*state.ui.typewriter.slot.lock(), TwGlSlot::Failed);

    if use_gl {
        let params = TwDrawParams {
            size: [rect.width().max(1.0), rect.height().max(1.0)],
            anchor: [anchor.x - rect.left(), anchor.y - rect.top()],
            col_cx: rect.center().x - rect.left(),
            col_w,
            bg: bg_f,
            beam: beam_f,
        };
        let slot = state.ui.typewriter.slot.clone();
        ui.painter_at(rect).add(egui::Shape::Callback(egui::PaintCallback {
            rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |_info, painter| {
                let gl = painter.gl();
                let mut guard = slot.lock();
                if matches!(&*guard, TwGlSlot::Uninit) {
                    *guard = match TypewriterGl::new(gl) {
                        Ok(r) => TwGlSlot::Ready(r),
                        Err(_) => TwGlSlot::Failed,
                    };
                }
                if let TwGlSlot::Ready(r) = &*guard {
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
        );
    }

    let pointer = ui.ctx().input(|i| i.pointer.latest_pos());
    let near_top = pointer.is_some_and(|p| rect.contains(p) && p.y <= rect.top() + 56.0);
    let intro_left = state
        .ui
        .typewriter
        .intro_until
        .map_or(0.0, |until| (until - now_s).max(0.0));
    if intro_left > 0.0 {
        ui.ctx()
            .request_repaint_after(Duration::from_millis((intro_left * 1000.0).ceil().min(400.0) as u64));
    } else {
        state.ui.typewriter.intro_until = None;
    }

    if near_top || intro_left > 0.0 {
        draw_exit_pill(ui, rect, &mut state.commands);
    }

    let modal_open = state.settings.open
        || state.palette.open
        || state.dialogs.current.is_some()
        || state.ui.regex_help
        || (tab_id_for_find != 0 && state.ui.editor_features.find_shown(tab_id_for_find));
    if !modal_open && ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
        state.commands.push(Command::ToggleLarpTypewriter);
    }

    state.perf.record("typewriter_frame", t0.elapsed());
}

pub fn reset_inactive(state: &mut AppState) {
    state.ui.typewriter.was_active = false;
    state.ui.typewriter.smooth_y = None;
    state.ui.typewriter.intro_until = None;
}

fn empty_note_state(ui: &mut egui::Ui, state: &mut AppState) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.42).max(32.0));
        ui.label(egui::RichText::new(tr("Typewriter mode")).heading());
        ui.add_space(8.0);
        ui.weak(tr("Start writing or exit back to your workspace."));
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.add_space(((ui.available_width() - 220.0) * 0.5).max(0.0));
            if ui.button(tr("New note")).clicked() {
                state.commands.push(Command::NewTab);
                let _ = state.start_untitled("");
            }
            if ui.button(tr("Exit Typewriter mode")).clicked() {
                state.commands.push(Command::ToggleLarpTypewriter);
            }
        });
    });
}

fn draw_exit_pill(ui: &mut egui::Ui, rect: Rect, commands: &mut Vec<Command>) {
    let pill = Rect::from_min_max(
        pos2((rect.right() - 280.0).max(rect.left() + 12.0), rect.top() + 12.0),
        pos2((rect.right() - 12.0).max(rect.left() + 12.0), rect.top() + 44.0),
    );
    ui.scope_builder(UiBuilder::new().max_rect(pill), |ui| {
        egui::Frame::NONE
            .fill(Color32::from_rgba_unmultiplied(18, 20, 28, 205))
            .stroke(Stroke::new(1.0, Color32::from_rgba_unmultiplied(175, 165, 145, 70)))
            .corner_radius(16.0)
            .inner_margin(egui::Margin::symmetric(12, 5))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.weak(tr("Typewriter mode · Esc to exit"));
                    if ui.small_button(tr("Exit")).clicked() {
                        commands.push(Command::ToggleLarpTypewriter);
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

fn spotlight_sample(
    px: f32,
    py: f32,
    anchor: Pos2,
    col_cx: f32,
    col_w: f32,
    bg: [f32; 3],
    beam_col: [f32; 3],
) -> Color32 {
    let dy_up = anchor.y - py;
    let half_w = col_w * (0.54 + 0.18 * (dy_up / 280.0).clamp(0.0, 1.0));
    let x_norm = (px - col_cx).abs() / half_w.max(40.0);
    let horiz = 1.0 - smoothstep(0.68, 1.32, x_norm);

    let above_vis = if dy_up >= 0.0 {
        smoothstep(340.0, 22.0, dy_up) * 0.94
    } else {
        0.0
    };
    let line_vis = (-(dy_up * dy_up) / (26.0 * 26.0)).exp();
    let below_vis = if dy_up < 0.0 {
        smoothstep(54.0, 4.0, -dy_up) * 0.36
    } else {
        0.0
    };
    let cone_vis = (line_vis.max(above_vis.max(below_vis)) * horiz).clamp(0.02, 1.0);
    let darkness = (1.0 - cone_vis) * 0.95;

    let beam_horiz = (-(x_norm * x_norm) * 1.45).exp();
    let beam_up = smoothstep(-22.0, 24.0, dy_up)
        * smoothstep(320.0, 14.0, dy_up)
        * (-(dy_up.max(0.0)) * 0.0040).exp();
    let cdx = (px - anchor.x) / 145.0;
    let cdy = dy_up / 44.0;
    let caret_glow = (-(cdx * cdx + cdy * cdy) * 1.35).exp();
    let beam = beam_up * beam_horiz * 0.21 + caret_glow * 0.14;

    let mix_t = (beam / (darkness + beam).max(1e-4)).clamp(0.0, 1.0);
    let r = bg[0] + (beam_col[0] - bg[0]) * mix_t;
    let g = bg[1] + (beam_col[1] - bg[1]) * mix_t;
    let b = bg[2] + (beam_col[2] - bg[2]) * mix_t;
    let a = (darkness + beam * 0.85).clamp(0.0, 0.97);
    Color32::from_rgba_unmultiplied(
        (r * 255.0) as u8,
        (g * 255.0) as u8,
        (b * 255.0) as u8,
        (a * 255.0) as u8,
    )
}

fn paint_cpu_fallback(
    painter: &egui::Painter,
    rect: Rect,
    anchor: Pos2,
    col_cx: f32,
    col_w: f32,
    bg: Color32,
    beam_col: [f32; 3],
) {
    let bg_f = [
        bg.r() as f32 / 255.0,
        bg.g() as f32 / 255.0,
        bg.b() as f32 / 255.0,
    ];
    let hw_in = (col_w * 0.42).min(rect.width() * 0.45);
    let hw_out = (col_w * 0.72).min(rect.width() * 0.5);
    let xs = [
        rect.left(),
        (col_cx - hw_out).max(rect.left()),
        (col_cx - hw_in).max(rect.left()),
        col_cx - hw_in * 0.45,
        col_cx,
        col_cx + hw_in * 0.45,
        (col_cx + hw_in).min(rect.right()),
        (col_cx + hw_out).min(rect.right()),
        rect.right(),
    ];
    let ys_raw = [
        rect.top(),
        anchor.y - 310.0,
        anchor.y - 210.0,
        anchor.y - 120.0,
        anchor.y - 52.0,
        anchor.y - 16.0,
        anchor.y,
        anchor.y + 18.0,
        anchor.y + 52.0,
        anchor.y + 100.0,
        rect.bottom(),
    ];
    let mut ys = Vec::with_capacity(ys_raw.len());
    for y in ys_raw {
        let cy = y.clamp(rect.top(), rect.bottom());
        if ys.last().is_none_or(|&prev: &f32| (cy - prev).abs() > 0.5) {
            ys.push(cy);
        }
    }
    if ys.len() < 2 {
        return;
    }

    let cols = xs.len();
    let rows = ys.len();
    let mut mesh = egui::Mesh::default();
    mesh.vertices.reserve(cols * rows);
    for &py in &ys {
        for &px in &xs {
            let c = spotlight_sample(px, py, anchor, col_cx, col_w, bg_f, beam_col);
            mesh.colored_vertex(pos2(px, py), c);
        }
    }
    for r in 0..(rows - 1) {
        for c in 0..(cols - 1) {
            let i00 = (r * cols + c) as u32;
            let i10 = i00 + 1;
            let i01 = ((r + 1) * cols + c) as u32;
            let i11 = i01 + 1;
            mesh.add_triangle(i00, i10, i11);
            mesh.add_triangle(i00, i11, i01);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

const TW_VERT: &str = r#"
uniform vec2 u_size;
out vec2 v_local_px;
void main() {
    vec2 pos = vec2((gl_VertexID == 1) ? 3.0 : -1.0, (gl_VertexID == 2) ? 3.0 : -1.0);
    v_local_px = vec2((pos.x * 0.5 + 0.5) * u_size.x, (0.5 - pos.y * 0.5) * u_size.y);
    gl_Position = vec4(pos, 0.0, 1.0);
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

void main() {
    float dy_up = u_anchor.y - v_local_px.y;
    float half_w = mix(u_col_w * 0.54, u_col_w * 0.72, clamp(dy_up / 280.0, 0.0, 1.0));
    float x_norm = abs(v_local_px.x - u_col_cx) / max(half_w, 40.0);
    float horiz = 1.0 - smoothstep(0.68, 1.32, x_norm);

    float above_vis = smoothstep(340.0, 22.0, dy_up) * 0.94;
    float line_vis = exp(-abs(dy_up) * abs(dy_up) / (26.0 * 26.0));
    float below_vis = step(0.0, -dy_up) * smoothstep(54.0, 4.0, -dy_up) * 0.36;
    float cone_vis = clamp(max(line_vis, max(step(0.0, dy_up) * above_vis, below_vis)) * horiz, 0.02, 1.0);
    float darkness = (1.0 - cone_vis) * 0.95;

    float beam_horiz = exp(-x_norm * x_norm * 1.45);
    float beam_up = smoothstep(-22.0, 24.0, dy_up) * smoothstep(320.0, 14.0, dy_up) * exp(-max(dy_up, 0.0) * 0.0040);
    float cdx = (v_local_px.x - u_anchor.x) / 145.0;
    float cdy = dy_up / 44.0;
    float caret_glow = exp(-(cdx * cdx + cdy * cdy) * 1.35);
    float beam = beam_up * beam_horiz * 0.21 + caret_glow * 0.14;

    vec3 col = mix(u_bg, u_beam, clamp(beam / max(darkness + beam, 1e-4), 0.0, 1.0));
    float alpha = clamp(darkness + beam * 0.85, 0.0, 0.97);
    frag_color = vec4(col, alpha);
}
"#;
