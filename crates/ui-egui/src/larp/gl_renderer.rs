use eframe::egui_glow::{self, ShaderVersion};
use eframe::glow::{self, HasContext};
use iron_sheets_app_core::larp::galaxy::{
    BLACK_HOLE_RADIUS, GalaxyGraph, INNER_ORBIT_RADIUS, OUTER_ORBIT_RADIUS,
};
use parking_lot::Mutex;
use std::f32::consts::TAU;
use std::sync::Arc;

#[derive(Clone)]
pub struct GpuUploadData {
    pub star_count: i32,
    pub edge_vertex_count: i32,
    pub orbit_vertex_count: i32,
    pub star_floats: Vec<f32>,
    pub edge_floats: Vec<f32>,
    pub orbit_floats: Vec<f32>,
}

#[derive(Clone)]
pub struct DrawParams {
    pub view_proj: [f32; 16],
    pub inv_view_proj: [f32; 16],
    pub cam_pos: [f32; 3],
    pub cam_right: [f32; 3],
    pub cam_up: [f32; 3],
    pub time: f32,
    pub glow_strength: f32,
    pub solar_mix: f32,
    pub classic_style: bool,
    pub aspect: f32,
    pub upload_sig: (u64, u64),
    pub upload: Option<Arc<GpuUploadData>>,
}

#[derive(Default)]
pub enum GlSlot {
    #[default]
    Uninit,
    Ready(GalaxyGl),
    Failed(String),
}

pub struct GlState {
    pub slot: Arc<Mutex<GlSlot>>,
    uploaded_sig: Option<(u64, u64)>,
}

impl Default for GlState {
    fn default() -> Self {
        Self {
            slot: Arc::new(Mutex::new(GlSlot::Uninit)),
            uploaded_sig: None,
        }
    }
}

impl GlState {
    pub fn failed(&self) -> Option<String> {
        match &*self.slot.lock() {
            GlSlot::Failed(e) => Some(e.clone()),
            _ => None,
        }
    }

    pub fn needs_upload(&self, sig: (u64, u64)) -> bool {
        self.uploaded_sig != Some(sig)
    }

    pub fn mark_uploaded(&mut self, sig: (u64, u64)) {
        self.uploaded_sig = Some(sig);
    }

    pub fn paint_callback(&self, rect: egui::Rect, params: DrawParams) -> egui::PaintCallback {
        let slot = self.slot.clone();
        egui::PaintCallback {
            rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |_info, painter| {
                let gl = painter.gl();
                let mut guard = slot.lock();
                if matches!(&*guard, GlSlot::Uninit) {
                    *guard = match GalaxyGl::new(gl) {
                        Ok(renderer) => GlSlot::Ready(renderer),
                        Err(e) => GlSlot::Failed(e),
                    };
                }
                if let GlSlot::Ready(renderer) = &mut *guard {
                    renderer.paint(gl, &params);
                }
            })),
        }
    }

    pub fn destroy(&self, gl: &glow::Context) {
        let mut guard = self.slot.lock();
        if let GlSlot::Ready(renderer) = std::mem::take(&mut *guard) {
            renderer.destroy(gl);
        }
    }
}

pub struct GalaxyGl {
    bh_prog: glow::Program,
    bh_vao: glow::VertexArray,
    dust_prog: glow::Program,
    dust_vao: glow::VertexArray,
    dust_vbo: glow::Buffer,
    dust_count: i32,
    orbit_prog: glow::Program,
    orbit_vao: glow::VertexArray,
    orbit_vbo: glow::Buffer,
    orbit_vertex_count: i32,
    edge_prog: glow::Program,
    edge_vao: glow::VertexArray,
    edge_vbo: glow::Buffer,
    edge_vertex_count: i32,
    star_prog: glow::Program,
    star_vao: glow::VertexArray,
    star_vbo: glow::Buffer,
    star_count: i32,
    uploaded_sig: Option<(u64, u64)>,
}

fn f32_bytes(data: &[f32]) -> &[u8] {
    let ptr = data.as_ptr().cast::<u8>();
    let len = std::mem::size_of_val(data);
    // SAFETY: f32 is plain old data with no padding or uninitialized bytes, and ptr is valid for len bytes.
    unsafe { std::slice::from_raw_parts(ptr, len) }
}

fn shader_header(gl: &glow::Context) -> &'static str {
    if ShaderVersion::get(gl).is_embedded() {
        "#version 300 es\nprecision highp float;\n"
    } else {
        "#version 330 core\n"
    }
}

fn compile_program(
    gl: &glow::Context,
    header: &str,
    vert_src: &str,
    frag_src: &str,
) -> Result<glow::Program, String> {
    let vert_full = format!("{header}{vert_src}");
    let frag_full = format!("{header}{frag_src}");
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
            return Err(format!("vertex shader error: {log}"));
        }
        let fs = gl.create_shader(glow::FRAGMENT_SHADER)?;
        gl.shader_source(fs, &frag_full);
        gl.compile_shader(fs);
        if !gl.get_shader_compile_status(fs) {
            let log = gl.get_shader_info_log(fs);
            gl.delete_shader(vs);
            gl.delete_shader(fs);
            gl.delete_program(prog);
            return Err(format!("fragment shader error: {log}"));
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
            return Err(format!("program link error: {log}"));
        }
        Ok(prog)
    }
}

fn mix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

fn unit_f32(h: u64) -> f32 {
    ((h >> 40) as f32) / ((1u64 << 24) as f32)
}

fn build_ambient_dust() -> (Vec<f32>, i32) {
    const DUST_COUNT: usize = 2000;
    const ARMS: usize = 4;
    let mut out = Vec::with_capacity(DUST_COUNT * 10);
    for i in 0..DUST_COUNT {
        let h1 = mix64((i as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x1234_5678);
        let h2 = mix64(h1);
        let h3 = mix64(h2);
        let h4 = mix64(h3);
        let arm = i % ARMS;
        let u = unit_f32(h1);
        let r = INNER_ORBIT_RADIUS * 0.72 + u.powf(0.85) * (OUTER_ORBIT_RADIUS - 0.45);
        let arm_base = (arm as f32) * (TAU / ARMS as f32);
        let spread = (unit_f32(h2) * 2.0 - 1.0) * (0.26 + r * 0.14);
        let angle = arm_base + r * 1.45 + spread;
        let sigma_y = 0.05 + 0.22 * (-r * 0.75).exp();
        let height = (unit_f32(h3) * 2.0 - 1.0) * sigma_y;
        let speed = 0.24 / (r.powf(0.85) + 0.30);
        let phase = unit_f32(h4) * TAU;
        let size = 0.06 + unit_f32(h3 ^ h4) * 0.16;
        let core_mix = (1.0 - (r / OUTER_ORBIT_RADIUS)).clamp(0.0, 1.0);
        let color = match arm {
            0 => [0.35 + 0.55 * core_mix, 0.62 + 0.25 * core_mix, 1.0],
            1 => [0.65 + 0.30 * core_mix, 0.45 + 0.35 * core_mix, 0.98],
            2 => [0.95, 0.62 + 0.28 * core_mix, 0.38 + 0.40 * core_mix],
            _ => [0.32 + 0.52 * core_mix, 0.85, 0.92],
        };
        let alpha = (0.045 + 0.08 * core_mix) * (0.7 + 0.6 * unit_f32(h2 ^ h3));
        out.extend_from_slice(&[
            r, angle, height, speed, phase, size, color[0], color[1], color[2], alpha,
        ]);
    }
    (out, DUST_COUNT as i32)
}

pub fn build_gpu_upload(
    graph: &GalaxyGraph,
    hovered: Option<usize>,
    selected: Option<usize>,
    filter_lc: &str,
) -> Arc<GpuUploadData> {
    let n = graph.nodes.len();
    let has_filter = !filter_lc.is_empty();
    let mut matches = vec![false; n];
    if has_filter {
        for (i, node) in graph.nodes.iter().enumerate() {
            matches[i] = node.label.to_lowercase().contains(filter_lc)
                || node.rel.to_lowercase().contains(filter_lc);
        }
    }

    let focus = hovered.or(selected);
    let mut neighbor_mask = vec![false; n];
    if let Some(f) = focus {
        if let Some(adj) = graph.neighbors.get(f) {
            for &nb in adj {
                if let Some(slot) = neighbor_mask.get_mut(nb as usize) {
                    *slot = true;
                }
            }
        }
    }

    let mut star_floats = Vec::with_capacity(n * 28);
    for (i, node) in graph.nodes.iter().enumerate() {
        let state = if selected == Some(i) {
            3.0
        } else if hovered == Some(i) {
            2.0
        } else if neighbor_mask[i] {
            1.0
        } else if has_filter {
            if matches[i] { 1.5 } else { -1.0 }
        } else {
            0.0
        };
        let (pr, pa, ps, mr, ma, ms) = node.solar_orbit_tuple();
        star_floats.extend_from_slice(&[
            node.radius,
            node.base_angle,
            node.height,
            node.angular_speed,
            node.phase,
            node.size,
            node.solar_size,
            node.body_kind.as_f32(),
            node.color[0],
            node.color[1],
            node.color[2],
            state,
            node.sys_radius,
            node.sys_angle,
            node.sys_height,
            node.sys_speed,
            pr,
            pa,
            ps,
            node.local_tilt,
            mr,
            ma,
            ms,
            if node.has_ring { 1.0 } else { 0.0 },
            node.solar_color[0],
            node.solar_color[1],
            node.solar_color[2],
            0.0,
        ]);
    }

    let mut edge_floats = Vec::with_capacity(graph.edges.len() * 40);
    for e in &graph.edges {
        let a = e.from as usize;
        let b = e.to as usize;
        let (Some(na), Some(nb)) = (graph.nodes.get(a), graph.nodes.get(b)) else {
            continue;
        };
        let highlight = if focus == Some(a) || focus == Some(b) {
            1.0
        } else if has_filter {
            if matches[a] && matches[b] {
                0.7
            } else if matches[a] || matches[b] {
                0.15
            } else {
                -1.0
            }
        } else {
            0.0
        };
        let (apr, apa, aps, amr, ama, ams) = na.solar_orbit_tuple();
        let (bpr, bpa, bps, bmr, bma, bms) = nb.solar_orbit_tuple();
        edge_floats.extend_from_slice(&[
            na.radius,
            na.base_angle,
            na.height,
            na.angular_speed,
            na.phase,
            0.0,
            highlight,
            na.local_tilt,
            na.sys_radius,
            na.sys_angle,
            na.sys_height,
            na.sys_speed,
            apr,
            apa,
            aps,
            0.0,
            amr,
            ama,
            ams,
            0.0,
            nb.radius,
            nb.base_angle,
            nb.height,
            nb.angular_speed,
            nb.phase,
            1.0,
            highlight,
            nb.local_tilt,
            nb.sys_radius,
            nb.sys_angle,
            nb.sys_height,
            nb.sys_speed,
            bpr,
            bpa,
            bps,
            0.0,
            bmr,
            bma,
            bms,
            0.0,
        ]);
    }

    const ORBIT_SEGS: usize = 48;
    let total_orbits: usize = graph.solar_systems.iter().map(|s| s.orbit_radii.len()).sum();
    let mut orbit_floats = Vec::with_capacity(total_orbits * ORBIT_SEGS * 2 * 12);
    for sys in &graph.solar_systems {
        let s_sin = sys.tilt.sin();
        let s_cos = sys.tilt.cos();
        let col = [
            0.42 + 0.48 * sys.color[0],
            0.55 + 0.35 * sys.color[1],
            0.78 + 0.22 * sys.color[2],
        ];
        for (slot, &r_orb) in sys.orbit_radii.iter().enumerate() {
            let a = (0.34 - (slot as f32) * 0.018).clamp(0.14, 0.34);
            for seg in 0..ORBIT_SEGS {
                for end in 0..2 {
                    let th = ((seg + end) as f32 / ORBIT_SEGS as f32) * TAU;
                    let lx = r_orb * th.cos();
                    let pz = r_orb * th.sin();
                    let ly = -pz * s_sin;
                    let lz = pz * s_cos;
                    orbit_floats.extend_from_slice(&[
                        sys.sys_radius,
                        sys.sys_angle,
                        sys.sys_height,
                        sys.sys_speed,
                        lx,
                        ly,
                        lz,
                        sys.sys_phase,
                        col[0],
                        col[1],
                        col[2],
                        a,
                    ]);
                }
            }
        }
    }

    Arc::new(GpuUploadData {
        star_count: n as i32,
        edge_vertex_count: (edge_floats.len() / 20) as i32,
        orbit_vertex_count: (orbit_floats.len() / 12) as i32,
        star_floats,
        edge_floats,
        orbit_floats,
    })
}

impl GalaxyGl {
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        let header = shader_header(gl);
        let bh_prog = compile_program(gl, header, BH_VERT, BH_FRAG)?;
        let dust_prog = match compile_program(gl, header, DUST_VERT, DUST_FRAG) {
            Ok(p) => p,
            Err(e) => {
                // SAFETY: bh_prog was created above and is deleted on error cleanup.
                unsafe { gl.delete_program(bh_prog) };
                return Err(e);
            }
        };
        let orbit_prog = match compile_program(gl, header, ORBIT_VERT, ORBIT_FRAG) {
            Ok(p) => p,
            Err(e) => {
                // SAFETY: programs were created above and are deleted on error cleanup.
                unsafe {
                    gl.delete_program(bh_prog);
                    gl.delete_program(dust_prog);
                }
                return Err(e);
            }
        };
        let edge_prog = match compile_program(gl, header, EDGE_VERT, EDGE_FRAG) {
            Ok(p) => p,
            Err(e) => {
                // SAFETY: programs were created above and are deleted on error cleanup.
                unsafe {
                    gl.delete_program(bh_prog);
                    gl.delete_program(dust_prog);
                    gl.delete_program(orbit_prog);
                }
                return Err(e);
            }
        };
        let star_prog = match compile_program(gl, header, STAR_VERT, STAR_FRAG) {
            Ok(p) => p,
            Err(e) => {
                // SAFETY: programs were created above and are deleted on error cleanup.
                unsafe {
                    gl.delete_program(bh_prog);
                    gl.delete_program(dust_prog);
                    gl.delete_program(orbit_prog);
                    gl.delete_program(edge_prog);
                }
                return Err(e);
            }
        };

        let (dust_data, dust_count) = build_ambient_dust();

        // SAFETY: gl context is active on this thread; VAOs and VBOs are valid GL objects.
        unsafe {
            let bh_vao = gl.create_vertex_array()?;

            let dust_vao = gl.create_vertex_array()?;
            let dust_vbo = gl.create_buffer()?;
            gl.bind_vertex_array(Some(dust_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(dust_vbo));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, f32_bytes(&dust_data), glow::STATIC_DRAW);
            setup_instanced_10f_attrs(gl);

            let orbit_vao = gl.create_vertex_array()?;
            let orbit_vbo = gl.create_buffer()?;
            gl.bind_vertex_array(Some(orbit_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(orbit_vbo));
            setup_vec4_attrs(gl, 3);

            let edge_vao = gl.create_vertex_array()?;
            let edge_vbo = gl.create_buffer()?;
            gl.bind_vertex_array(Some(edge_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(edge_vbo));
            setup_vec4_attrs(gl, 5);

            let star_vao = gl.create_vertex_array()?;
            let star_vbo = gl.create_buffer()?;
            gl.bind_vertex_array(Some(star_vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(star_vbo));
            setup_instanced_vec4_attrs(gl, 7);

            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            gl.bind_vertex_array(None);

            Ok(Self {
                bh_prog,
                bh_vao,
                dust_prog,
                dust_vao,
                dust_vbo,
                dust_count,
                orbit_prog,
                orbit_vao,
                orbit_vbo,
                orbit_vertex_count: 0,
                edge_prog,
                edge_vao,
                edge_vbo,
                edge_vertex_count: 0,
                star_prog,
                star_vao,
                star_vbo,
                star_count: 0,
                uploaded_sig: None,
            })
        }
    }

    pub fn paint(&mut self, gl: &glow::Context, params: &DrawParams) {
        if self.uploaded_sig != Some(params.upload_sig) {
            if let Some(up) = &params.upload {
                // SAFETY: gl context is active; VBOs belong to this renderer.
                unsafe {
                    gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.star_vbo));
                    gl.buffer_data_u8_slice(
                        glow::ARRAY_BUFFER,
                        f32_bytes(&up.star_floats),
                        glow::DYNAMIC_DRAW,
                    );
                    gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.edge_vbo));
                    gl.buffer_data_u8_slice(
                        glow::ARRAY_BUFFER,
                        f32_bytes(&up.edge_floats),
                        glow::DYNAMIC_DRAW,
                    );
                    gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.orbit_vbo));
                    gl.buffer_data_u8_slice(
                        glow::ARRAY_BUFFER,
                        f32_bytes(&up.orbit_floats),
                        glow::STATIC_DRAW,
                    );
                    gl.bind_buffer(glow::ARRAY_BUFFER, None);
                }
                self.star_count = up.star_count;
                self.edge_vertex_count = up.edge_vertex_count;
                self.orbit_vertex_count = up.orbit_vertex_count;
                self.uploaded_sig = Some(params.upload_sig);
            }
        }

        // SAFETY: gl context is active; all VAOs, programs, and buffers are valid and owned by self.
        unsafe {
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);

            gl.disable(glow::BLEND);
            gl.use_program(Some(self.bh_prog));
            set_uniform_mat4(gl, self.bh_prog, "u_inv_view_proj", &params.inv_view_proj);
            set_uniform_vec3(gl, self.bh_prog, "u_cam_pos", params.cam_pos);
            set_uniform_f32(gl, self.bh_prog, "u_time", params.time);
            set_uniform_f32(gl, self.bh_prog, "u_glow", params.glow_strength);
            set_uniform_f32(gl, self.bh_prog, "u_bh_radius", BLACK_HOLE_RADIUS);
            set_uniform_f32(
                gl,
                self.bh_prog,
                "u_classic",
                if params.classic_style { 1.0 } else { 0.0 },
            );
            gl.bind_vertex_array(Some(self.bh_vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);

            gl.enable(glow::BLEND);
            gl.blend_equation(glow::FUNC_ADD);
            gl.blend_func_separate(glow::SRC_ALPHA, glow::ONE, glow::ZERO, glow::ONE);

            gl.use_program(Some(self.dust_prog));
            set_uniform_mat4(gl, self.dust_prog, "u_view_proj", &params.view_proj);
            set_uniform_vec3(gl, self.dust_prog, "u_cam_pos", params.cam_pos);
            set_uniform_vec3(gl, self.dust_prog, "u_cam_right", params.cam_right);
            set_uniform_vec3(gl, self.dust_prog, "u_cam_up", params.cam_up);
            set_uniform_f32(gl, self.dust_prog, "u_time", params.time);
            set_uniform_f32(
                gl,
                self.dust_prog,
                "u_glow",
                params.glow_strength * (1.0 - 0.55 * params.solar_mix),
            );
            set_uniform_f32(gl, self.dust_prog, "u_bh_radius", BLACK_HOLE_RADIUS);
            gl.bind_vertex_array(Some(self.dust_vao));
            gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, self.dust_count);

            if self.orbit_vertex_count > 0 && params.solar_mix > 0.005 {
                gl.use_program(Some(self.orbit_prog));
                set_uniform_mat4(gl, self.orbit_prog, "u_view_proj", &params.view_proj);
                set_uniform_vec3(gl, self.orbit_prog, "u_cam_pos", params.cam_pos);
                set_uniform_f32(gl, self.orbit_prog, "u_time", params.time);
                set_uniform_f32(gl, self.orbit_prog, "u_solar_mix", params.solar_mix);
                set_uniform_f32(gl, self.orbit_prog, "u_glow", params.glow_strength);
                set_uniform_f32(gl, self.orbit_prog, "u_bh_radius", BLACK_HOLE_RADIUS);
                gl.bind_vertex_array(Some(self.orbit_vao));
                gl.draw_arrays(glow::LINES, 0, self.orbit_vertex_count);
            }

            if self.edge_vertex_count > 0 {
                gl.use_program(Some(self.edge_prog));
                set_uniform_mat4(gl, self.edge_prog, "u_view_proj", &params.view_proj);
                set_uniform_vec3(gl, self.edge_prog, "u_cam_pos", params.cam_pos);
                set_uniform_f32(gl, self.edge_prog, "u_time", params.time);
                set_uniform_f32(gl, self.edge_prog, "u_glow", params.glow_strength);
                set_uniform_f32(gl, self.edge_prog, "u_solar_mix", params.solar_mix);
                set_uniform_f32(gl, self.edge_prog, "u_bh_radius", BLACK_HOLE_RADIUS);
                gl.bind_vertex_array(Some(self.edge_vao));
                gl.draw_arrays(glow::LINES, 0, self.edge_vertex_count);
            }

            if self.star_count > 0 {
                gl.use_program(Some(self.star_prog));
                set_uniform_mat4(gl, self.star_prog, "u_view_proj", &params.view_proj);
                set_uniform_vec3(gl, self.star_prog, "u_cam_pos", params.cam_pos);
                set_uniform_vec3(gl, self.star_prog, "u_cam_right", params.cam_right);
                set_uniform_vec3(gl, self.star_prog, "u_cam_up", params.cam_up);
                set_uniform_f32(gl, self.star_prog, "u_time", params.time);
                set_uniform_f32(gl, self.star_prog, "u_glow", params.glow_strength);
                set_uniform_f32(gl, self.star_prog, "u_solar_mix", params.solar_mix);
                set_uniform_f32(gl, self.star_prog, "u_bh_radius", BLACK_HOLE_RADIUS);
                gl.bind_vertex_array(Some(self.star_vao));
                gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, self.star_count);
            }

            gl.bind_vertex_array(None);
            gl.use_program(None);
        }
    }

    pub fn destroy(self, gl: &glow::Context) {
        // SAFETY: gl context is active during teardown and all handles belong to self.
        unsafe {
            gl.delete_program(self.bh_prog);
            gl.delete_vertex_array(self.bh_vao);
            gl.delete_program(self.dust_prog);
            gl.delete_vertex_array(self.dust_vao);
            gl.delete_buffer(self.dust_vbo);
            gl.delete_program(self.orbit_prog);
            gl.delete_vertex_array(self.orbit_vao);
            gl.delete_buffer(self.orbit_vbo);
            gl.delete_program(self.edge_prog);
            gl.delete_vertex_array(self.edge_vao);
            gl.delete_buffer(self.edge_vbo);
            gl.delete_program(self.star_prog);
            gl.delete_vertex_array(self.star_vao);
            gl.delete_buffer(self.star_vbo);
        }
    }
}

unsafe fn setup_vec4_attrs(gl: &glow::Context, count: u32) {
    let stride = (count as i32) * 4 * std::mem::size_of::<f32>() as i32;
    // SAFETY: caller ensures VAO and VBO are bound and stride matches count vec4 attributes.
    unsafe {
        for loc in 0..count {
            gl.enable_vertex_attrib_array(loc);
            gl.vertex_attrib_pointer_f32(loc, 4, glow::FLOAT, false, stride, (loc as i32) * 16);
        }
    }
}

unsafe fn setup_instanced_vec4_attrs(gl: &glow::Context, count: u32) {
    let stride = (count as i32) * 4 * std::mem::size_of::<f32>() as i32;
    // SAFETY: caller ensures VAO and VBO are bound and stride matches count vec4 attributes.
    unsafe {
        for loc in 0..count {
            gl.enable_vertex_attrib_array(loc);
            gl.vertex_attrib_pointer_f32(loc, 4, glow::FLOAT, false, stride, (loc as i32) * 16);
            gl.vertex_attrib_divisor(loc, 1);
        }
    }
}

unsafe fn setup_instanced_10f_attrs(gl: &glow::Context) {
    let stride = 10 * std::mem::size_of::<f32>() as i32;
    // SAFETY: caller ensures VAO and VBO are bound and stride matches the 10-float vertex layout.
    unsafe {
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer_f32(0, 4, glow::FLOAT, false, stride, 0);
        gl.vertex_attrib_divisor(0, 1);

        gl.enable_vertex_attrib_array(1);
        gl.vertex_attrib_pointer_f32(1, 2, glow::FLOAT, false, stride, 16);
        gl.vertex_attrib_divisor(1, 1);

        gl.enable_vertex_attrib_array(2);
        gl.vertex_attrib_pointer_f32(2, 4, glow::FLOAT, false, stride, 24);
        gl.vertex_attrib_divisor(2, 1);
    }
}

unsafe fn set_uniform_mat4(gl: &glow::Context, prog: glow::Program, name: &str, m: &[f32; 16]) {
    // SAFETY: caller ensures prog is valid and currently bound.
    unsafe {
        if let Some(loc) = gl.get_uniform_location(prog, name) {
            gl.uniform_matrix_4_f32_slice(Some(&loc), false, m);
        }
    }
}

unsafe fn set_uniform_vec3(gl: &glow::Context, prog: glow::Program, name: &str, v: [f32; 3]) {
    // SAFETY: caller ensures prog is valid and currently bound.
    unsafe {
        if let Some(loc) = gl.get_uniform_location(prog, name) {
            gl.uniform_3_f32(Some(&loc), v[0], v[1], v[2]);
        }
    }
}

unsafe fn set_uniform_f32(gl: &glow::Context, prog: glow::Program, name: &str, v: f32) {
    // SAFETY: caller ensures prog is valid and currently bound.
    unsafe {
        if let Some(loc) = gl.get_uniform_location(prog, name) {
            gl.uniform_1_f32(Some(&loc), v);
        }
    }
}

const BH_VERT: &str = r#"
out vec2 v_ndc;
void main() {
    vec2 pos = vec2((gl_VertexID == 1) ? 3.0 : -1.0, (gl_VertexID == 2) ? 3.0 : -1.0);
    v_ndc = pos;
    gl_Position = vec4(pos, 0.0, 1.0);
}
"#;

const BH_FRAG: &str = r#"
in vec2 v_ndc;
out vec4 frag_color;

uniform mat4 u_inv_view_proj;
uniform vec3 u_cam_pos;
uniform float u_time;
uniform float u_glow;
uniform float u_bh_radius;
uniform float u_classic;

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

float hash13(vec3 p) {
    p = fract(p * 0.1031);
    p += dot(p, p.zyx + 31.32);
    return fract((p.x + p.y) * p.z);
}

float noise3(vec3 x) {
    vec3 i = floor(x);
    vec3 f = fract(x);
    f = f * f * (3.0 - 2.0 * f);
    float n000 = hash13(i);
    float n100 = hash13(i + vec3(1.0, 0.0, 0.0));
    float n010 = hash13(i + vec3(0.0, 1.0, 0.0));
    float n110 = hash13(i + vec3(1.0, 1.0, 0.0));
    float n001 = hash13(i + vec3(0.0, 0.0, 1.0));
    float n101 = hash13(i + vec3(1.0, 0.0, 1.0));
    float n011 = hash13(i + vec3(0.0, 1.0, 1.0));
    float n111 = hash13(i + vec3(1.0, 1.0, 1.0));
    float nx00 = mix(n000, n100, f.x);
    float nx10 = mix(n010, n110, f.x);
    float nx01 = mix(n001, n101, f.x);
    float nx11 = mix(n011, n111, f.x);
    return mix(mix(nx00, nx10, f.y), mix(nx01, nx11, f.y), f.z);
}

float fbm3(vec3 p) {
    float v = 0.0;
    float a = 0.5;
    for (int i = 0; i < 4; i++) {
        v += a * noise3(p);
        p = p * 2.05 + vec3(7.1, 13.7, 19.3);
        a *= 0.5;
    }
    return v;
}

float noise2(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    float a = hash12(i);
    float b = hash12(i + vec2(1.0, 0.0));
    float c = hash12(i + vec2(0.0, 1.0));
    float d = hash12(i + vec2(1.0, 1.0));
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}

float fbm2(vec2 p) {
    float v = 0.0;
    float a = 0.5;
    mat2 m = mat2(0.8, 0.6, -0.6, 0.8);
    for (int i = 0; i < 4; i++) {
        v += a * noise2(p);
        p = m * p * 2.06 + vec2(17.3, 9.2);
        a *= 0.5;
    }
    return v;
}

vec2 cube_face_uv(vec3 d, out float face_id) {
    vec3 ad = abs(d);
    if (ad.x >= ad.y && ad.x >= ad.z) {
        face_id = (d.x > 0.0) ? 1.0 : 2.0;
        return d.yz / ad.x;
    } else if (ad.y >= ad.z) {
        face_id = (d.y > 0.0) ? 3.0 : 4.0;
        return d.xz / ad.y;
    } else {
        face_id = (d.z > 0.0) ? 5.0 : 6.0;
        return d.xy / ad.z;
    }
}

float star_layer(vec2 uv, float face_id, float scale, float density, float px_size) {
    vec2 g = uv * scale;
    vec2 id = floor(g);
    vec2 f = fract(g);
    vec2 rnd = hash22(id + face_id * 37.0);
    float seed = hash12(id + face_id * 91.0);
    float active = smoothstep(density, min(0.9999, density + 0.03), seed);
    vec2 center = 0.2 + 0.6 * rnd;
    float dist = length(f - center);
    float r = mix(0.04, 0.11, fract(seed * 41.7));
    float aa = max(px_size * scale, 0.055);
    float core = exp(-dist * dist / max(r * r * 0.45, aa * aa * 0.6));
    float tw = 0.78 + 0.22 * sin(u_time * 1.9 + seed * 95.0);
    return active * core * tw;
}

vec3 eval_sky(vec3 rd) {
    vec3 col = mix(
        vec3(0.009, 0.012, 0.029),
        vec3(0.022, 0.017, 0.052),
        clamp(rd.y * 0.5 + 0.5, 0.0, 1.0)
    );
    float band = exp(-abs(rd.y) * 5.5);
    float band_noise = fbm3(vec3(rd.x * 3.5, rd.y * 7.5, rd.z * 3.5) + vec3(1.2, 0.0, 3.4));
    col += vec3(0.058, 0.078, 0.168) * band * (0.48 + 0.78 * band_noise);

    float face_id;
    vec2 cuv = cube_face_uv(rd, face_id);
    float px = clamp(max(length(fwidth(cuv)), 0.0012), 0.0012, 0.02);
    float s1 = star_layer(cuv, face_id, 28.0, 0.90, px);
    float s2 = star_layer(cuv + vec2(3.7, 9.1), face_id + 12.0, 58.0, 0.92, px);
    col += vec3(0.76, 0.86, 1.0) * s1 * 0.76;
    col += vec3(1.0, 0.89, 0.74) * s2 * 0.50;
    return col;
}

float classic_noise2(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    float a = fract(sin(dot(i, vec2(127.1, 311.7))) * 43758.5453);
    float b = fract(sin(dot(i + vec2(1.0, 0.0), vec2(127.1, 311.7))) * 43758.5453);
    float c = fract(sin(dot(i + vec2(0.0, 1.0), vec2(127.1, 311.7))) * 43758.5453);
    float d = fract(sin(dot(i + vec2(1.0, 1.0), vec2(127.1, 311.7))) * 43758.5453);
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}

float classic_fbm(vec2 p) {
    float v = 0.0;
    float a = 0.5;
    for (int i = 0; i < 4; i++) {
        v += a * classic_noise2(p);
        p *= 2.07;
        a *= 0.5;
    }
    return v;
}

vec3 eval_classic_disk(vec3 hit, vec3 cam_pos, float r_in, float r_out) {
    float r = length(hit.xz);
    if (r < r_in || r > r_out) {
        return vec3(0.0);
    }
    float u = (r - r_in) / (r_out - r_in);
    float envelope = smoothstep(0.0, 0.12, u) * pow(1.0 - smoothstep(0.18, 1.0, u), 1.6);
    float ang = atan(hit.z, hit.x);
    float spin = ang + 5.8 * log(max(r, 0.08)) - u_time * (1.75 / (r + 0.24));
    float streaks = classic_fbm(vec2(r * 14.0, spin * 2.2));
    float rings = 0.55 + 0.45 * sin(r * 42.0 - u_time * 3.0 + streaks * 4.0);
    float density = envelope * (0.45 + 0.85 * streaks) * rings;

    vec3 tangent = normalize(vec3(-hit.z, 0.0, hit.x));
    vec3 to_cam = normalize(cam_pos - hit);
    float doppler = clamp(1.0 + 0.46 * dot(tangent, to_cam), 0.45, 1.55);

    vec3 hot = vec3(1.0, 0.94, 0.78);
    vec3 mid = vec3(1.0, 0.56, 0.18);
    vec3 outer = vec3(0.58, 0.18, 0.42);
    vec3 col = mix(hot, mid, smoothstep(0.0, 0.48, u));
    col = mix(col, outer, smoothstep(0.45, 1.0, u));
    return col * density * doppler * (1.25 + 0.65 * u_glow);
}

vec3 eval_classic_bh(vec3 ro, vec3 rd, float r_bh) {
    vec3 col = mix(vec3(0.010, 0.013, 0.032), vec3(0.024, 0.018, 0.056), clamp(rd.y * 0.5 + 0.5, 0.0, 1.0));
    float band = exp(-abs(rd.y) * 5.8);
    float band_noise = classic_fbm(vec2(atan(rd.z, rd.x) * 3.0, rd.y * 8.0));
    col += vec3(0.06, 0.08, 0.17) * band * (0.55 + 0.75 * band_noise);

    vec3 cell1 = floor(rd * 170.0);
    float h1 = hash13(cell1);
    if (h1 > 0.992) {
        float tw = 0.65 + 0.35 * sin(u_time * 2.4 + h1 * 120.0);
        col += vec3(0.75, 0.85, 1.0) * smoothstep(0.992, 1.0, h1) * tw * 1.4;
    }
    vec3 cell2 = floor(rd * 310.0);
    float h2 = hash13(cell2 + 19.0);
    if (h2 > 0.994) {
        col += vec3(1.0, 0.88, 0.72) * smoothstep(0.994, 1.0, h2) * 0.85;
    }

    float t_closest = max(dot(-ro, rd), 0.0);
    vec3 closest_p = ro + rd * t_closest;
    float b = length(closest_p);
    float r_in = r_bh * 1.24;
    float r_out = r_bh * 3.85;

    bool hit_horizon = (t_closest > 0.0 && b < r_bh);
    float t_sphere = hit_horizon ? (t_closest - sqrt(max(r_bh * r_bh - b * b, 0.0))) : 1e9;

    vec3 disk_front = vec3(0.0);
    vec3 disk_back = vec3(0.0);
    if (abs(rd.y) > 1e-4) {
        float t_plane = -ro.y / rd.y;
        if (t_plane > 0.0) {
            vec3 hit = ro + rd * t_plane;
            vec3 dcol = eval_classic_disk(hit, ro, r_in, r_out);
            if (!hit_horizon || t_plane < t_sphere) {
                disk_front = dcol;
            } else {
                disk_back = dcol;
            }
        }
    }

    float lensed_halo = 0.0;
    vec3 lensed_col = vec3(0.0);
    if (!hit_horizon && b < r_out * 1.15) {
        float near_edge = clamp((b - r_bh) / (r_bh * 1.85), 0.0, 1.0);
        float arc = exp(-near_edge * 2.8) * smoothstep(0.0, 0.14, (b - r_bh) / r_bh);
        float lens_r = mix(r_in * 1.05, r_out * 0.88, near_edge);
        float phi = atan(closest_p.z, closest_p.x) + sign(closest_p.y + 1e-4) * 0.8;
        vec3 fake_hit = vec3(lens_r * cos(phi), 0.0, lens_r * sin(phi));
        lensed_col = eval_classic_disk(fake_hit, ro, r_in, r_out) * (0.48 + 0.55 * arc);
        lensed_halo = arc;
    }

    float photon_ring = exp(-abs(b / r_bh - 1.045) * 6.8) * (1.25 + 0.85 * u_glow);
    vec3 ring_col = vec3(1.0, 0.86, 0.58) * photon_ring;

    if (hit_horizon) {
        col = disk_front + ring_col * 0.55;
    } else {
        col += disk_front + disk_back + lensed_col * (0.55 + 0.45 * lensed_halo) + ring_col;
    }

    return col / (vec3(1.0) + col * 0.42);
}

vec4 eval_realistic_disk(vec3 hit_n, vec3 cam_n, float slope_y) {
    float r = length(hit_n.xz);
    float r_in = 1.28;
    float r_out = 5.15;
    if (r < r_in * 0.94 || r > r_out) {
        return vec4(0.0);
    }
    float u = clamp((r - r_in) / (r_out - r_in), 0.0, 1.0);
    float envelope = smoothstep(0.0, 0.09, u) * pow(1.0 - smoothstep(0.14, 1.0, u), 1.75);

    float spin = 4.6 * log(max(r, 0.12)) - u_time * (1.55 / (r + 0.45));
    float cs = cos(spin);
    float sn = sin(spin);
    vec2 sp = mat2(cs, -sn, sn, cs) * hit_n.xz;

    float streaks = fbm2(sp * 1.35);
    float fine = fbm2(sp * 2.75 + vec2(4.2, -3.1));
    float angle_smooth = smoothstep(0.03, 0.26, abs(slope_y));
    float detail = mix(0.55, 0.42 + 0.58 * fine, angle_smooth);
    float ring_wave = 0.74 + 0.26 * sin(r * 4.2 - u_time * 1.9 + streaks * 2.8) * angle_smooth;
    float density = envelope * (0.48 + 0.82 * streaks) * detail * ring_wave;

    vec3 tangent = normalize(vec3(-hit_n.z, 0.0, hit_n.x));
    vec3 to_cam = normalize(cam_n - hit_n);
    float doppler = clamp(1.0 + 0.44 * dot(tangent, to_cam), 0.48, 1.58);

    vec3 isco_hot = vec3(1.0, 0.96, 0.84);
    vec3 inner = vec3(1.0, 0.62, 0.22);
    vec3 mid = vec3(0.92, 0.36, 0.26);
    vec3 outer = vec3(0.48, 0.20, 0.58);
    vec3 col = mix(isco_hot, inner, smoothstep(0.0, 0.22, u));
    col = mix(col, mid, smoothstep(0.18, 0.62, u));
    col = mix(col, outer, smoothstep(0.58, 1.0, u));

    float opacity = clamp(density * 1.18, 0.0, 0.94);
    vec3 lum = col * density * doppler * (1.22 + 0.68 * u_glow);
    return vec4(lum, opacity);
}

vec3 eval_realistic_bh(vec3 ro, vec3 rd, vec3 sky, float r_bh) {
    vec3 ro_n = ro / r_bh;
    float r_max = 8.2;
    float t_closest_n = max(dot(-ro_n, rd), 0.0);
    float b_n = length(ro_n + rd * t_closest_n);

    vec3 disk_accum = vec3(0.0);
    float trans = 1.0;
    float min_u = b_n;

    if (b_n < r_max) {
        float t_enter = max(0.0, t_closest_n - sqrt(max(r_max * r_max - b_n * b_n, 0.0)));
        vec3 p = ro_n + rd * t_enter;
        vec3 d = rd;
        min_u = min(min_u, length(p));
        float prev_r = length(p);

        for (int i = 0; i < 48; i++) {
            float r = length(p);
            if (r < 0.92 || (i > 4 && r > prev_r && r > r_max && dot(p, d) > 0.0)) {
                break;
            }
            prev_r = r;
            float step_len = clamp((r - 0.88) * 0.17, 0.035, 0.55);
            vec3 prev_p = p;
            vec3 accel = -p * (1.42 / max(r * r * r, 0.004));
            d = normalize(d + accel * step_len);
            p += d * step_len;

            vec3 seg = p - prev_p;
            float seg_len2 = max(dot(seg, seg), 1e-6);
            float seg_t = clamp(-dot(prev_p, seg) / seg_len2, 0.0, 1.0);
            min_u = min(min_u, length(prev_p + seg * seg_t));

            if (prev_p.y * p.y <= 0.0 && (abs(prev_p.y) + abs(p.y)) > 1e-6) {
                float cross_t = abs(prev_p.y) / (abs(prev_p.y) + abs(p.y));
                vec3 hit_n = mix(prev_p, p, cross_t);
                vec4 dsample = eval_realistic_disk(hit_n, ro_n, d.y);
                disk_accum += trans * dsample.rgb;
                trans *= (1.0 - dsample.a * 0.76);
            }
        }
    }

    float fw = clamp(fwidth(min_u), 0.002, 0.24);
    float shadow = (t_closest_n > 0.0)
        ? smoothstep(1.02 - fw * 1.5, 1.02 + fw * 1.5, min_u)
        : 1.0;

    float p_w = max(0.055, fw * 1.7);
    float photon_ring = exp(-pow((min_u - 1.065) / p_w, 2.0)) * smoothstep(0.88, 1.01, min_u);

    float s_w = max(0.13, fw * 2.5);
    float sec_ring = exp(-pow((min_u - 1.25) / s_w, 2.0)) * 0.44 * smoothstep(0.94, 1.08, min_u);

    float corona_d = max(min_u - 0.98, 0.0);
    float corona_outer = exp(-corona_d * 0.68) * smoothstep(8.0, 3.6, min_u);
    float corona_inner = exp(-corona_d * 1.85);
    float halo_mod = 0.84 + 0.16 * fbm3(normalize(ro_n + rd * max(t_closest_n, 0.1)) * 2.8 + vec3(0.0, u_time * 0.12, 0.0));

    float g = 0.55 + 0.78 * u_glow;
    vec3 halo_col = vec3(1.0, 0.90, 0.64) * photon_ring * 1.15 * g
        + vec3(0.95, 0.64, 0.42) * sec_ring * g
        + mix(vec3(0.32, 0.18, 0.56), vec3(0.92, 0.46, 0.24), corona_inner) * corona_outer * 0.42 * halo_mod * g;

    vec3 col = sky * shadow * trans + disk_accum + halo_col * (0.28 + 0.72 * trans);
    return col / (col + vec3(0.85));
}

void main() {
    vec4 far_w = u_inv_view_proj * vec4(v_ndc, 1.0, 1.0);
    vec3 far_p = far_w.xyz / far_w.w;
    vec3 ro = u_cam_pos;
    vec3 rd = normalize(far_p - ro);

    float r_bh = max(u_bh_radius, 0.01);
    vec3 col = (u_classic > 0.5)
        ? eval_classic_bh(ro, rd, r_bh)
        : eval_realistic_bh(ro, rd, eval_sky(rd), r_bh);
    frag_color = vec4(col, 1.0);
}
"#;

const DUST_VERT: &str = r#"
layout(location = 0) in vec4 a_orb;
layout(location = 1) in vec2 a_ps;
layout(location = 2) in vec4 a_rgba;

uniform mat4 u_view_proj;
uniform vec3 u_cam_pos;
uniform vec3 u_cam_right;
uniform vec3 u_cam_up;
uniform float u_time;
uniform float u_bh_radius;

out vec2 v_uv;
out vec4 v_rgba;
out float v_occ;

float bh_occluded(vec3 eye, vec3 p, float r_bh) {
    vec3 d = p - eye;
    float len_sq = dot(d, d);
    if (len_sq < 1e-6) return 1.0;
    float t = clamp(-dot(eye, d) / len_sq, 0.0, 1.0);
    if (t <= 0.0 || t >= 1.0) return 1.0;
    vec3 closest = eye + d * t;
    float dist = length(closest);
    return smoothstep(r_bh * 0.96, r_bh * 1.10, dist);
}

void main() {
    float a = a_orb.y + a_orb.w * u_time;
    float y = a_orb.z + 0.018 * sin(u_time * 0.65 + a_ps.x);
    vec3 center = vec3(a_orb.x * cos(a), y, a_orb.x * sin(a));

    vec2 corner = vec2((gl_VertexID & 1) == 0 ? -1.0 : 1.0, (gl_VertexID & 2) == 0 ? -1.0 : 1.0);
    vec3 world = center + (u_cam_right * corner.x + u_cam_up * corner.y) * a_ps.y;

    v_uv = corner;
    v_rgba = a_rgba;
    v_occ = bh_occluded(u_cam_pos, center, u_bh_radius);
    gl_Position = u_view_proj * vec4(world, 1.0);
}
"#;

const DUST_FRAG: &str = r#"
in vec2 v_uv;
in vec4 v_rgba;
in float v_occ;

out vec4 frag_color;

uniform float u_glow;

void main() {
    float d2 = dot(v_uv, v_uv);
    if (d2 > 1.0) discard;
    float falloff = exp(-d2 * 3.6) * (1.0 - d2);
    float a = v_rgba.a * falloff * (0.45 + 0.85 * u_glow) * v_occ;
    frag_color = vec4(v_rgba.rgb, a);
}
"#;

const ORBIT_VERT: &str = r#"
layout(location = 0) in vec4 a_sys;
layout(location = 1) in vec4 a_local;
layout(location = 2) in vec4 a_col;

uniform mat4 u_view_proj;
uniform vec3 u_cam_pos;
uniform float u_time;
uniform float u_bh_radius;

out vec4 v_col;
out float v_occ;

float bh_occluded(vec3 eye, vec3 p, float r_bh) {
    vec3 d = p - eye;
    float len_sq = dot(d, d);
    if (len_sq < 1e-6) return 1.0;
    float t = clamp(-dot(eye, d) / len_sq, 0.0, 1.0);
    if (t <= 0.0 || t >= 1.0) return 1.0;
    vec3 closest = eye + d * t;
    return smoothstep(r_bh * 0.96, r_bh * 1.12, length(closest));
}

void main() {
    float a_s = a_sys.y + a_sys.w * u_time;
    vec3 sun_pos = vec3(
        a_sys.x * cos(a_s),
        a_sys.z + 0.015 * sin(u_time * 0.55 + a_local.w),
        a_sys.x * sin(a_s)
    );
    vec3 world = sun_pos + a_local.xyz;
    v_col = a_col;
    v_occ = bh_occluded(u_cam_pos, world, u_bh_radius);
    gl_Position = u_view_proj * vec4(world, 1.0);
}
"#;

const ORBIT_FRAG: &str = r#"
in vec4 v_col;
in float v_occ;

out vec4 frag_color;

uniform float u_solar_mix;
uniform float u_glow;

void main() {
    float a = v_col.a * u_solar_mix * (0.65 + 0.55 * u_glow) * v_occ;
    frag_color = vec4(v_col.rgb, a);
}
"#;

const EDGE_VERT: &str = r#"
layout(location = 0) in vec4 a_orb;
layout(location = 1) in vec4 a_meta;
layout(location = 2) in vec4 a_sys;
layout(location = 3) in vec4 a_orb_p;
layout(location = 4) in vec4 a_orb_m;

uniform mat4 u_view_proj;
uniform vec3 u_cam_pos;
uniform float u_time;
uniform float u_solar_mix;
uniform float u_bh_radius;

out float v_t;
out float v_highlight;
out float v_occ;

float bh_occluded(vec3 eye, vec3 p, float r_bh) {
    vec3 d = p - eye;
    float len_sq = dot(d, d);
    if (len_sq < 1e-6) return 1.0;
    float t = clamp(-dot(eye, d) / len_sq, 0.0, 1.0);
    if (t <= 0.0 || t >= 1.0) return 1.0;
    vec3 closest = eye + d * t;
    return smoothstep(r_bh * 0.96, r_bh * 1.12, length(closest));
}

void main() {
    float a = a_orb.y + a_orb.w * u_time;
    float y = a_orb.z + 0.018 * sin(u_time * 0.65 + a_meta.x);
    vec3 galaxy_pos = vec3(a_orb.x * cos(a), y, a_orb.x * sin(a));

    float a_s = a_sys.y + a_sys.w * u_time;
    float p_ang = a_orb_p.y + a_orb_p.z * u_time;
    float px = a_orb_p.x * cos(p_ang);
    float pz = a_orb_p.x * sin(p_ang);
    float tilt = a_meta.w;
    float m_ang = a_orb_m.y + a_orb_m.z * u_time;
    vec3 solar_pos = vec3(
        a_sys.x * cos(a_s) + px + a_orb_m.x * cos(m_ang),
        a_sys.z + 0.015 * sin(u_time * 0.55 + a_meta.x) - pz * sin(tilt) + a_orb_m.x * 0.24 * sin(m_ang * 1.3),
        a_sys.x * sin(a_s) + pz * cos(tilt) + a_orb_m.x * sin(m_ang)
    );
    vec3 world = mix(galaxy_pos, solar_pos, u_solar_mix);

    v_t = a_meta.y;
    v_highlight = a_meta.z;
    v_occ = bh_occluded(u_cam_pos, world, u_bh_radius);
    gl_Position = u_view_proj * vec4(world, 1.0);
}
"#;

const EDGE_FRAG: &str = r#"
in float v_t;
in float v_highlight;
in float v_occ;

out vec4 frag_color;

uniform float u_time;
uniform float u_glow;

void main() {
    float pulse = 0.68 + 0.32 * sin(v_t * 6.283185 - u_time * 2.4);
    vec3 base_col = mix(vec3(0.28, 0.58, 1.0), vec3(0.72, 0.44, 1.0), v_t);
    vec3 hi_col = vec3(1.0, 0.88, 0.56);
    float hi = clamp(v_highlight, 0.0, 1.0);
    vec3 col = mix(base_col, hi_col, hi);
    float alpha = (0.14 + 0.56 * hi) * pulse * (0.60 + 0.45 * u_glow) * v_occ;
    if (v_highlight < -0.5) {
        alpha *= 0.16;
    }
    frag_color = vec4(col, alpha);
}
"#;

const STAR_VERT: &str = r#"
layout(location = 0) in vec4 a_orb;
layout(location = 1) in vec4 a_ps;
layout(location = 2) in vec4 a_cs;
layout(location = 3) in vec4 a_sys;
layout(location = 4) in vec4 a_orb_p;
layout(location = 5) in vec4 a_orb_m;
layout(location = 6) in vec4 a_scol;

uniform mat4 u_view_proj;
uniform vec3 u_cam_pos;
uniform vec3 u_cam_right;
uniform vec3 u_cam_up;
uniform float u_time;
uniform float u_solar_mix;
uniform float u_bh_radius;

out vec2 v_uv;
out vec3 v_color;
out vec3 v_solar_col;
out float v_state;
out float v_occ;
out float v_body;
out float v_ring;
out vec2 v_light_dir;

float bh_occluded(vec3 eye, vec3 p, float r_bh) {
    vec3 d = p - eye;
    float len_sq = dot(d, d);
    if (len_sq < 1e-6) return 1.0;
    float t = clamp(-dot(eye, d) / len_sq, 0.0, 1.0);
    if (t <= 0.0 || t >= 1.0) return 1.0;
    vec3 closest = eye + d * t;
    return smoothstep(r_bh * 0.96, r_bh * 1.08, length(closest));
}

void main() {
    float a = a_orb.y + a_orb.w * u_time;
    float y = a_orb.z + 0.018 * sin(u_time * 0.65 + a_ps.x);
    vec3 galaxy_pos = vec3(a_orb.x * cos(a), y, a_orb.x * sin(a));

    float a_s = a_sys.y + a_sys.w * u_time;
    vec3 sun_pos = vec3(
        a_sys.x * cos(a_s),
        a_sys.z + 0.015 * sin(u_time * 0.55 + a_ps.x),
        a_sys.x * sin(a_s)
    );
    float p_ang = a_orb_p.y + a_orb_p.z * u_time;
    float px = a_orb_p.x * cos(p_ang);
    float pz = a_orb_p.x * sin(p_ang);
    float tilt = a_orb_p.w;
    float m_ang = a_orb_m.y + a_orb_m.z * u_time;
    vec3 solar_pos = sun_pos + vec3(
        px + a_orb_m.x * cos(m_ang),
        -pz * sin(tilt) + a_orb_m.x * 0.24 * sin(m_ang * 1.3),
        pz * cos(tilt) + a_orb_m.x * sin(m_ang)
    );

    vec3 center = mix(galaxy_pos, solar_pos, u_solar_mix);

    float state = a_cs.w;
    float scale = 1.0;
    if (state > 2.5) {
        scale = 1.85;
    } else if (state > 1.5) {
        scale = 1.55;
    } else if (state > 0.5) {
        scale = 1.25;
    } else if (state < -0.5) {
        scale = 0.65;
    }

    float base_size = mix(a_ps.y, a_ps.z * (a_orb_m.w > 0.5 ? 1.55 : 1.0), u_solar_mix);
    vec2 corner = vec2((gl_VertexID & 1) == 0 ? -1.0 : 1.0, (gl_VertexID & 2) == 0 ? -1.0 : 1.0);
    vec3 world = center + (u_cam_right * corner.x + u_cam_up * corner.y) * (base_size * scale * 2.1);

    vec3 to_sun = sun_pos - solar_pos;
    vec2 ld = vec2(dot(to_sun, u_cam_right), dot(to_sun, u_cam_up));
    float ld_len = length(ld);
    v_light_dir = (ld_len > 1e-4) ? (ld / ld_len) : vec2(-0.6, 0.8);

    v_uv = corner;
    v_color = a_cs.rgb;
    v_solar_col = a_scol.rgb;
    v_state = state;
    v_occ = bh_occluded(u_cam_pos, center, u_bh_radius);
    v_body = a_ps.w;
    v_ring = a_orb_m.w;
    gl_Position = u_view_proj * vec4(world, 1.0);
}
"#;

const STAR_FRAG: &str = r#"
in vec2 v_uv;
in vec3 v_color;
in vec3 v_solar_col;
in float v_state;
in float v_occ;
in float v_body;
in float v_ring;
in vec2 v_light_dir;

out vec4 frag_color;

uniform float u_time;
uniform float u_glow;
uniform float u_solar_mix;

void main() {
    float d = length(v_uv);
    if (d > 1.0) discard;

    float core = exp(-d * d * 24.0);
    float halo = exp(-d * 3.6) * (1.0 - d) * (0.45 + 0.95 * u_glow);
    float spike_x = exp(-abs(v_uv.y) * 24.0) * exp(-abs(v_uv.x) * 3.4);
    float spike_y = exp(-abs(v_uv.x) * 24.0) * exp(-abs(v_uv.y) * 3.4);
    float spikes = (spike_x + spike_y) * (0.35 + 0.55 * u_glow);

    float ring = 0.0;
    if (v_state > 1.5) {
        float pulse_r = 0.72 + 0.04 * sin(u_time * 4.5);
        ring = exp(-abs(d - pulse_r) * 24.0) * 1.15;
    }

    vec3 gal_col = v_color * (halo + spikes) + vec3(1.0, 0.98, 0.94) * (core * 1.35 + ring);
    float gal_a = clamp(core + halo + spikes * 0.5 + ring, 0.0, 1.0);

    vec3 solar_col = gal_col;
    float solar_a = gal_a;
    if (u_solar_mix > 0.005) {
        if (v_body < 0.5) {
            float sun_core = smoothstep(0.46, 0.24, d);
            float sun_corona = exp(-d * 2.9) * (1.0 - d) * (0.75 + 0.95 * u_glow);
            float sun_sp = spikes * 1.15;
            solar_col = v_solar_col * (sun_corona + sun_sp)
                + mix(v_solar_col, vec3(1.0, 0.99, 0.94), 0.7) * (sun_core * 1.35 + ring);
            solar_a = clamp(sun_core + sun_corona + sun_sp * 0.6 + ring, 0.0, 1.0);
        } else if (v_body < 1.5) {
            float pr = (v_ring > 0.5) ? 0.34 : 0.48;
            float disk = smoothstep(pr + 0.05, pr - 0.04, d);
            vec2 p2 = v_uv / pr;
            float z2 = sqrt(max(0.0, 1.0 - dot(p2, p2)));
            vec3 nrm = vec3(p2, z2);
            float lit = 0.28 + 0.85 * max(0.0, dot(nrm, normalize(vec3(v_light_dir, 0.55))));
            float rim = pow(1.0 - z2, 2.2) * 0.45 * (0.5 + 0.5 * u_glow);
            float orb_halo = exp(-d * 3.8) * (1.0 - d) * 0.42 * (0.4 + 0.7 * u_glow);

            float ring_band = 0.0;
            if (v_ring > 0.5) {
                vec2 ruv = mat2(0.92, -0.39, 0.39, 0.92) * v_uv;
                ruv.y *= 2.85;
                float rd = length(ruv);
                float in_front = step(0.0, ruv.y);
                float hide_behind = mix(1.0 - disk * 0.92, 1.0, in_front);
                ring_band = smoothstep(0.48, 0.58, rd) * smoothstep(0.95, 0.76, rd) * hide_behind * 0.82;
            }
            vec3 body_col = v_solar_col * (disk * lit + orb_halo)
                + mix(v_solar_col, vec3(1.0, 0.95, 0.86), 0.55) * (ring_band + rim * disk)
                + vec3(1.0, 0.98, 0.94) * ring;
            solar_col = body_col;
            solar_a = clamp(disk + orb_halo + ring_band + ring, 0.0, 1.0);
        } else if (v_body < 2.5) {
            float mr = 0.38;
            float m_disk = smoothstep(mr + 0.06, mr - 0.04, d);
            float m_halo = exp(-d * 4.5) * (1.0 - d) * 0.48;
            solar_col = v_solar_col * (m_disk * 1.1 + m_halo) + vec3(1.0, 0.98, 0.94) * ring;
            solar_a = clamp(m_disk + m_halo + ring, 0.0, 1.0);
        } else {
            solar_col = v_solar_col * (halo * 0.85) + vec3(0.92, 0.96, 1.0) * (core * 1.1 + ring);
            solar_a = clamp(core + halo * 0.65 + ring, 0.0, 1.0);
        }
    }

    vec3 col = mix(gal_col, solar_col, u_solar_mix);
    float alpha = mix(gal_a, solar_a, u_solar_mix) * v_occ;
    if (v_state < -0.5) {
        alpha *= 0.22;
    } else if (v_state > 0.5) {
        alpha = min(1.0, alpha * 1.35);
    }
    frag_color = vec4(col, alpha);
}
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use iron_sheets_app_core::larp::galaxy::build_galaxy;
    use iron_sheets_core::index::Index;

    #[test]
    fn ambient_dust_and_upload_packing_match_vertex_layouts() {
        let (dust, count) = build_ambient_dust();
        assert_eq!(count, 2000);
        assert_eq!(dust.len(), 2000 * 10);
        assert!(dust.iter().all(|v| v.is_finite()));

        let ix = Index::new();
        let g = build_galaxy(&ix);
        let up = build_gpu_upload(&g, None, None, "");
        assert_eq!((up.star_count, up.edge_vertex_count, up.orbit_vertex_count), (0, 0, 0));
    }
}
