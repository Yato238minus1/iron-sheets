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
    sim_time: f32,
    was_active: bool,
    was_modal: bool,
    last_tab: Option<u64>,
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
    time: f32,
    dark: f32,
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
            gl.blend_func_separate(glow::ONE, glow::ONE_MINUS_SRC_ALPHA, glow::ZERO, glow::ONE);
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
            if let Some(loc) = gl.get_uniform_location(self.prog, "u_time") {
                gl.uniform_1_f32(Some(&loc), p.time);
            }
            if let Some(loc) = gl.get_uniform_location(self.prog, "u_dark") {
                gl.uniform_1_f32(Some(&loc), p.dark);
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

pub fn background_fill(visuals: &egui::Visuals) -> Color32 {
    let bg = visuals.panel_fill;
    if visuals.dark_mode {
        Color32::from_rgb(bg.r().min(5), bg.g().min(5), bg.b().min(8))
    } else {
        bg
    }
}

pub fn show(ui: &mut egui::Ui, state: &mut AppState) {
    let t0 = Instant::now();
    let rect = ui.available_rect_before_wrap();
    let now_s = ui.ctx().input(|i| i.time);
    let anim_on = state.config.animations;

    let just_entered = !state.ui.typewriter.was_active;
    if just_entered {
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

    let bg = background_fill(ui.visuals());
    let dark = ui.visuals().dark_mode;
    let active_tab_id = active_tab.map(|i| state.tabs.tabs[i].id);
    let tab_id_for_find = active_tab_id.unwrap_or(0);
    let modal_open = state.settings.open
        || state.palette.open
        || state.dialogs.current.is_some()
        || state.ui.regex_help
        || (tab_id_for_find != 0 && state.ui.editor_features.find_shown(tab_id_for_find));
    let tab_changed = active_tab_id != state.ui.typewriter.last_tab;
    let no_focus = ui.memory(|m| m.focused().is_none());

    if let Some(tab_idx) = active_tab {
        if !modal_open
            && (just_entered || state.ui.typewriter.was_modal || tab_changed || no_focus)
        {
            state.focus_editor = true;
        }
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            crate::editor::show(ui, state, tab_idx);
        });
    } else {
        empty_note_state(ui, state);
    }
    state.ui.typewriter.was_modal = modal_open;
    state.ui.typewriter.last_tab = active_tab_id;

    let default_y = rect.top() + rect.height() * 0.58;
    let target_anchor = if active_tab.is_some() {
        state
            .ui
            .editor
            .last_caret_pos
            .unwrap_or_else(|| pos2(rect.center().x, default_y))
    } else {
        pos2(rect.center().x, default_y)
    };

    let dt = match state.ui.typewriter.last_time {
        Some(prev) => ((now_s - prev) as f32).clamp(0.0, 0.05),
        None => 0.0,
    };
    state.ui.typewriter.last_time = Some(now_s);
    if anim_on && dark {
        state.ui.typewriter.sim_time = (state.ui.typewriter.sim_time + dt) % 10_000.0;
        ui.ctx().request_repaint_after(Duration::from_millis(33));
    }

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

    let sim_time = state.ui.typewriter.sim_time;
    if use_gl {
        let params = TwDrawParams {
            size: [rect.width().max(1.0), rect.height().max(1.0)],
            anchor: [anchor.x - rect.left(), anchor.y - rect.top()],
            col_cx: rect.center().x - rect.left(),
            col_w,
            bg: bg_f,
            beam: beam_f,
            time: sim_time,
            dark: if dark { 1.0 } else { 0.0 },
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
            sim_time,
            dark,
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

    if !modal_open && ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
        state.commands.push(Command::ToggleLarpTypewriter);
    }

    state.perf.record("typewriter_frame", t0.elapsed());
}

pub fn reset_inactive(state: &mut AppState) {
    state.ui.typewriter.was_active = false;
    state.ui.typewriter.was_modal = false;
    state.ui.typewriter.last_tab = None;
    state.ui.typewriter.smooth_y = None;
    state.ui.typewriter.last_time = None;
    state.ui.typewriter.sim_time = 0.0;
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
                state.focus_editor = true;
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

fn spotlight_eval(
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
        smoothstep(215.0, 14.0, dy_up).powf(1.35)
    } else {
        0.0
    };
    let line_light = smoothstep(26.0, 6.0, dy_up.abs());
    let below_light = if dy_up < 0.0 {
        smoothstep(42.0, 4.0, -dy_up) * 0.28
    } else {
        0.0
    };
    let light = (line_light.max(above_light.max(below_light)) * horiz).clamp(0.0, 1.0);
    let darkness = 1.0 - light;

    let bh = 1.0 - smoothstep(0.0, 1.28, x_norm);
    let beam_horiz = bh * bh;
    let beam_up = smoothstep(-22.0, 16.0, dy_up)
        * smoothstep(215.0, 12.0, dy_up)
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
            let tw = 0.30 + 0.70 * (0.5 + 0.5 * (time * (0.65 + seed * 0.85) + phase).sin()).powf(2.2);
            let alpha = ((22.0 + 48.0 * jx) * zone * tw).round().clamp(0.0, 255.0) as u8;
            if alpha >= 4 {
                let rad = 1.6 + 1.1 * jy;
                add_sparkle_dot(&mut mesh, pos2(sx, sy), rad, cool.gamma_multiply(alpha as f32 / 255.0));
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
            let tw = 0.24 + 0.76 * (0.5 + 0.5 * (time * (0.50 + seed * 0.70) + phase).sin()).powf(2.6);
            let alpha = ((26.0 + 66.0 * jy) * zone * tw).round().clamp(0.0, 255.0) as u8;
            if alpha >= 4 {
                let rad = 4.6 + 2.8 * jx;
                add_sparkle_star4(&mut mesh, pos2(sx, sy), rad, warm.gamma_multiply(alpha as f32 / 255.0));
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
    dark: bool,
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
    if dark {
        paint_dark_sparkles(painter, rect, anchor, col_cx, col_w, beam_col, time);
    }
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
uniform float u_time;
uniform float u_dark;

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
    float tw = 0.30 + 0.70 * pow(0.5 + 0.5 * sin(u_time * (0.65 + seed * 0.85) + seed * 43.98), 2.2);
    return active * exp(-d2 * 140.0) * smoothstep(0.025, 0.002, d2) * tw;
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
    float mask = smoothstep(0.14, 0.02, dist);
    float tw = 0.24 + 0.76 * pow(0.5 + 0.5 * sin(u_time * (0.50 + seed * 0.70) + seed * 56.55), 2.6);
    return active * (core + (sx + sy) * 0.65) * mask * tw;
}

void main() {
    float dy_up = u_anchor.y - v_local_px.y;
    float half_w = mix(u_col_w * 0.64, u_col_w * 0.80, clamp(dy_up / 210.0, 0.0, 1.0));
    float x_norm = abs(v_local_px.x - u_col_cx) / max(half_w, 40.0);
    float horiz = 1.0 - smoothstep(0.84, 1.38, x_norm);

    float above_light = step(0.0, dy_up) * pow(smoothstep(215.0, 14.0, dy_up), 1.35);
    float line_light = smoothstep(26.0, 6.0, abs(dy_up));
    float below_light = step(0.0, -dy_up) * smoothstep(42.0, 4.0, -dy_up) * 0.28;
    float light = clamp(max(line_light, max(above_light, below_light)) * horiz, 0.0, 1.0);
    float darkness = 1.0 - light;

    float bh = 1.0 - smoothstep(0.0, 1.28, x_norm);
    float beam_horiz = bh * bh;
    float beam_up = smoothstep(-22.0, 16.0, dy_up) * smoothstep(215.0, 12.0, dy_up) * exp(-max(dy_up, 0.0) * 0.0065);
    float cdx = (v_local_px.x - u_anchor.x) / 180.0;
    float cdy = dy_up / 38.0;
    float r2 = cdx * cdx + cdy * cdy;
    float cg = 1.0 - smoothstep(0.0, 1.6, r2);
    float caret_glow = cg * cg;
    float beam = (beam_up * beam_horiz * 0.22 + caret_glow * 0.12) * (1.0 - darkness * darkness);

    float dark_zone = smoothstep(0.62, 0.96, darkness) * u_dark;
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
        let col_w = TYPEWRITER_COL_W;
        let anchor = pos2(col_cx - col_w * 0.45, 420.0);

        let (d_left, _) = spotlight_eval(col_cx - col_w * 0.50, anchor.y, anchor, col_cx, col_w);
        let (d_mid, _) = spotlight_eval(col_cx, anchor.y, anchor, col_cx, col_w);
        let (d_right, _) = spotlight_eval(col_cx + col_w * 0.50, anchor.y, anchor, col_cx, col_w);
        assert!(d_left < 0.01, "left edge darkness {d_left}");
        assert!(d_mid < 0.01, "center darkness {d_mid}");
        assert!(d_right < 0.01, "right edge darkness {d_right}");

        let (d_above, _) = spotlight_eval(col_cx, anchor.y - 240.0, anchor, col_cx, col_w);
        let (d_below, _) = spotlight_eval(col_cx, anchor.y + 60.0, anchor, col_cx, col_w);
        assert!(d_above >= 0.999, "high above darkness {d_above}");
        assert!(d_below >= 0.999, "far below darkness {d_below}");
    }
}
