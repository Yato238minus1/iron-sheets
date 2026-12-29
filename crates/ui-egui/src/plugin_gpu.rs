use crate::plugin_assets::PluginAssets;
use eframe::egui_glow::{self, glow};
use glow::HasContext;
use iron_sheets_app_core::plugins::abi::color_rgba;
use iron_sheets_app_core::plugins::{
    BlendMode, BufferKind, BufferLayout, DEFAULT_FULLSCREEN_VERT, DrawCall, LayerTarget,
    LoadedPass, PluginHost, PrimitiveMode, UniformVal, prepare_glsl,
};
use parking_lot::Mutex;
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
pub struct GpuCamera3D {
    pub view_proj: [f32; 16],
    pub inv_view_proj: [f32; 16],
    pub cam_pos: [f32; 3],
    pub cam_right: [f32; 3],
    pub cam_up: [f32; 3],
}

#[derive(Clone, Debug, Default)]
pub struct GpuFrameInfo {
    pub time_s: f64,
    pub dt_s: f32,
    pub frame: u64,
    pub pointer: Option<[f32; 2]>,
    pub pointer_down: bool,
    pub scroll: [f32; 2],
    pub idle_s: f32,
    pub dark: bool,
    pub caret_rect: Option<[f32; 4]>,
    pub theme_bg: [f32; 4],
    pub theme_panel: [f32; 4],
    pub theme_text: [f32; 4],
    pub theme_accent: [f32; 4],
    pub theme_heading: [f32; 4],
    pub theme_link: [f32; 4],
    pub theme_focus: [f32; 4],
    pub editor_edit: [f32; 4],
    pub camera_3d: Option<GpuCamera3D>,
}

#[derive(Clone, Copy)]
pub struct PluginRenderCtx<'a> {
    pub host: &'a PluginHost,
    pub assets: &'a PluginAssets,
    pub gpu: &'a Arc<Mutex<PluginGpu>>,
    pub frame: &'a GpuFrameInfo,
}

const COMPOSITE_FRAG: &str = r#"
in vec2 v_uv;
uniform sampler2D u_tex;
out vec4 fragColor;
void main() {
    fragColor = texture(u_tex, v_uv);
}
"#;

struct CompiledShader {
    rev: u64,
    program: Option<glow::Program>,
}

struct GpuBuf {
    rev: u64,
    buf: glow::Buffer,
}

struct CachedVao {
    key: (u64, u64, u64),
    vao: glow::VertexArray,
}

struct PingPong {
    fbos: [glow::Framebuffer; 2],
    texs: [glow::Texture; 2],
    front: usize,
    size: [i32; 2],
}

struct ScreenTex {
    tex: glow::Texture,
    size: [i32; 2],
}

struct OffscreenRt {
    fbo: glow::Framebuffer,
    tex: glow::Texture,
    size: [i32; 2],
}

#[derive(Default)]
pub struct PluginGpu {
    shaders_gen: u64,
    fullscreen_vao: Option<glow::VertexArray>,
    fullscreen_vbo: Option<glow::Buffer>,
    composite_prog: Option<glow::Program>,
    programs: FxHashMap<(String, String), CompiledShader>,
    buffers: FxHashMap<(String, String), GpuBuf>,
    vaos: FxHashMap<(String, String), CachedVao>,
    feedback: FxHashMap<(String, String), PingPong>,
    render_targets: FxHashMap<(String, String), OffscreenRt>,
    screen_tex: Option<ScreenTex>,
    pending_errors: Vec<(String, String, String)>,
}

#[derive(Clone)]
enum TexSource {
    Asset(egui::TextureId),
    RenderTarget(String),
}

struct PassJob {
    plugin: String,
    pass_id: String,
    shader_id: String,
    shader_rev: u64,
    vert_src: String,
    frag_src: String,
    blend: BlendMode,
    depth_test: bool,
    uniforms: BTreeMap<String, UniformVal>,
    tex_bindings: Vec<(u8, TexSource)>,
    draw: PreparedDraw,
    capture_screen: bool,
    feedback: bool,
    output_target: Option<String>,
    resolution_scale: f32,
    rect: egui::Rect,
}

enum PreparedDraw {
    Fullscreen,
    Arrays {
        vbuf: BufUpload,
        ibuf: Option<BufUpload>,
        mode: PrimitiveMode,
        first: u32,
        count: u32,
        instances: u32,
    },
    Elements {
        vbuf: BufUpload,
        ibuf: Option<BufUpload>,
        ebuf: BufUpload,
        mode: PrimitiveMode,
        index_count: u32,
        instances: u32,
    },
}

struct BufUpload {
    id: String,
    rev: u64,
    kind: BufferKind,
    data: Arc<Vec<u8>>,
    layout: Option<BufferLayout>,
}

fn c4(s: &str) -> [f32; 4] {
    color_rgba(s).map_or([1.0, 1.0, 1.0, 1.0], |[r, g, b, a]| {
        [
            f32::from(r) / 255.0,
            f32::from(g) / 255.0,
            f32::from(b) / 255.0,
            f32::from(a) / 255.0,
        ]
    })
}

fn prim_mode(m: PrimitiveMode) -> u32 {
    match m {
        PrimitiveMode::Triangles => glow::TRIANGLES,
        PrimitiveMode::TriangleStrip => glow::TRIANGLE_STRIP,
        PrimitiveMode::Lines => glow::LINES,
        PrimitiveMode::LineStrip => glow::LINE_STRIP,
        PrimitiveMode::Points => glow::POINTS,
    }
}

fn set_blend(gl: &glow::Context, mode: BlendMode) {
    // SAFETY: valid GL context is current inside paint callback.
    unsafe {
        if mode == BlendMode::Replace {
            gl.disable(glow::BLEND);
            return;
        }
        gl.enable(glow::BLEND);
        gl.blend_equation_separate(glow::FUNC_ADD, glow::FUNC_ADD);
        match mode {
            BlendMode::Alpha => {
                gl.blend_func_separate(
                    glow::SRC_ALPHA,
                    glow::ONE_MINUS_SRC_ALPHA,
                    glow::ONE,
                    glow::ONE_MINUS_SRC_ALPHA,
                );
            }
            BlendMode::Premultiplied => {
                gl.blend_func_separate(
                    glow::ONE,
                    glow::ONE_MINUS_SRC_ALPHA,
                    glow::ONE_MINUS_DST_ALPHA,
                    glow::ONE,
                );
            }
            BlendMode::Additive => {
                gl.blend_func_separate(glow::SRC_ALPHA, glow::ONE, glow::ONE, glow::ONE);
            }
            BlendMode::Multiply => {
                gl.blend_func_separate(
                    glow::DST_COLOR,
                    glow::ONE_MINUS_SRC_ALPHA,
                    glow::DST_ALPHA,
                    glow::ONE_MINUS_SRC_ALPHA,
                );
            }
            BlendMode::Screen => {
                gl.blend_func_separate(
                    glow::ONE,
                    glow::ONE_MINUS_SRC_COLOR,
                    glow::ONE,
                    glow::ONE_MINUS_SRC_ALPHA,
                );
            }
            BlendMode::Replace => {}
        }
    }
}

fn compile_shader_stage(gl: &glow::Context, ty: u32, src: &str) -> Result<glow::Shader, String> {
    // SAFETY: valid GL context is current.
    unsafe {
        let sh = gl
            .create_shader(ty)
            .map_err(|e| format!("create_shader: {e}"))?;
        gl.shader_source(sh, src);
        gl.compile_shader(sh);
        if !gl.get_shader_compile_status(sh) {
            let log = gl.get_shader_info_log(sh);
            gl.delete_shader(sh);
            return Err(log);
        }
        Ok(sh)
    }
}

fn link_program(
    gl: &glow::Context,
    vert_src: &str,
    frag_src: &str,
) -> Result<glow::Program, String> {
    let is_es = gl.version().is_embedded;
    let vs_src = prepare_glsl(vert_src, is_es, false);
    let fs_src = prepare_glsl(frag_src, is_es, true);
    let vs = compile_shader_stage(gl, glow::VERTEX_SHADER, &vs_src)?;
    let fs = match compile_shader_stage(gl, glow::FRAGMENT_SHADER, &fs_src) {
        Ok(s) => s,
        Err(e) => {
            // SAFETY: deleting compiled vertex shader on fragment failure.
            unsafe { gl.delete_shader(vs) };
            return Err(e);
        }
    };
    // SAFETY: both shader stages compiled cleanly and gl context is current.
    unsafe {
        let prog = gl
            .create_program()
            .map_err(|e| format!("create_program: {e}"))?;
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
        Ok(prog)
    }
}

fn make_rgba_tex(gl: &glow::Context, w: i32, h: i32) -> Result<glow::Texture, String> {
    // SAFETY: GL context is current and dimensions are positive.
    unsafe {
        let tex = gl
            .create_texture()
            .map_err(|e| format!("create_texture: {e}"))?;
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_MIN_FILTER,
            glow::LINEAR as i32,
        );
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_MAG_FILTER,
            glow::LINEAR as i32,
        );
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_WRAP_S,
            glow::CLAMP_TO_EDGE as i32,
        );
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_WRAP_T,
            glow::CLAMP_TO_EDGE as i32,
        );
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA8 as i32,
            w,
            h,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(None),
        );
        gl.bind_texture(glow::TEXTURE_2D, None);
        Ok(tex)
    }
}

fn make_ping_pong(gl: &glow::Context, w: i32, h: i32) -> Result<PingPong, String> {
    let t0 = make_rgba_tex(gl, w, h)?;
    let t1 = match make_rgba_tex(gl, w, h) {
        Ok(t) => t,
        Err(e) => {
            // SAFETY: cleanup on partial allocation failure.
            unsafe { gl.delete_texture(t0) };
            return Err(e);
        }
    };
    // SAFETY: creating framebuffers attached to valid 2D textures.
    unsafe {
        let f0 = gl.create_framebuffer().map_err(|e| {
            gl.delete_texture(t0);
            gl.delete_texture(t1);
            format!("create_framebuffer: {e}")
        })?;
        let f1 = match gl.create_framebuffer() {
            Ok(f) => f,
            Err(e) => {
                gl.delete_framebuffer(f0);
                gl.delete_texture(t0);
                gl.delete_texture(t1);
                return Err(format!("create_framebuffer: {e}"));
            }
        };
        for (f, t) in [(f0, t0), (f1, t1)] {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(f));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(t),
                0,
            );
            gl.clear_color(0.0, 0.0, 0.0, 0.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }
        gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        Ok(PingPong {
            fbos: [f0, f1],
            texs: [t0, t1],
            front: 0,
            size: [w, h],
        })
    }
}

fn delete_ping_pong(gl: &glow::Context, p: PingPong) {
    // SAFETY: destroying GL objects owned by PluginGpu.
    unsafe {
        for f in p.fbos {
            gl.delete_framebuffer(f);
        }
        for t in p.texs {
            gl.delete_texture(t);
        }
    }
}

fn make_offscreen_rt(gl: &glow::Context, w: i32, h: i32) -> Result<OffscreenRt, String> {
    let tex = make_rgba_tex(gl, w, h)?;
    // SAFETY: creating offscreen FBO backed by RGBA8 texture.
    unsafe {
        let fbo = gl.create_framebuffer().map_err(|e| {
            gl.delete_texture(tex);
            format!("create_framebuffer: {e}")
        })?;
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
        gl.framebuffer_texture_2d(
            glow::FRAMEBUFFER,
            glow::COLOR_ATTACHMENT0,
            glow::TEXTURE_2D,
            Some(tex),
            0,
        );
        gl.clear_color(0.0, 0.0, 0.0, 0.0);
        gl.clear(glow::COLOR_BUFFER_BIT);
        gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        Ok(OffscreenRt {
            fbo,
            tex,
            size: [w, h],
        })
    }
}

fn delete_offscreen_rt(gl: &glow::Context, rt: OffscreenRt) {
    // SAFETY: destroying GL FBO and texture owned by PluginGpu.
    unsafe {
        gl.delete_framebuffer(rt.fbo);
        gl.delete_texture(rt.tex);
    }
}

impl PluginGpu {
    pub fn take_errors(&mut self) -> Vec<(String, String, String)> {
        std::mem::take(&mut self.pending_errors)
    }

    pub fn needs_prune(&self, gen_id: u64) -> bool {
        self.shaders_gen != gen_id
    }

    pub fn prune_live_keys(
        &mut self,
        gen_id: u64,
        live_shaders: &[(String, String)],
        live_buffers: &[(String, String)],
        live_rts: &[(String, String)],
        live_feedback: &[(String, String)],
        gl: &glow::Context,
    ) {
        if self.shaders_gen == gen_id {
            return;
        }
        self.shaders_gen = gen_id;
        let dead_progs: Vec<(String, String)> = self
            .programs
            .keys()
            .filter(|k| !live_shaders.contains(k))
            .cloned()
            .collect();
        for k in dead_progs {
            if let Some(cs) = self.programs.remove(&k)
                && let Some(prog) = cs.program
            {
                // SAFETY: GL context is current and program is removed from cache.
                unsafe { gl.delete_program(prog) };
            }
        }
        let dead_bufs: Vec<(String, String)> = self
            .buffers
            .keys()
            .filter(|k| !live_buffers.contains(k))
            .cloned()
            .collect();
        for k in dead_bufs {
            if let Some(gb) = self.buffers.remove(&k) {
                // SAFETY: GL context is current and buffer is removed from cache.
                unsafe { gl.delete_buffer(gb.buf) };
            }
        }
        let dead_rts: Vec<(String, String)> = self
            .render_targets
            .keys()
            .filter(|k| !live_rts.contains(k))
            .cloned()
            .collect();
        for k in dead_rts {
            if let Some(rt) = self.render_targets.remove(&k) {
                delete_offscreen_rt(gl, rt);
            }
        }
        let dead_feedback: Vec<(String, String)> = self
            .feedback
            .keys()
            .filter(|k| !live_feedback.contains(k))
            .cloned()
            .collect();
        for k in dead_feedback {
            if let Some(pp) = self.feedback.remove(&k) {
                delete_ping_pong(gl, pp);
            }
        }
    }

    fn ensure_fullscreen_vao(&mut self, gl: &glow::Context) -> Result<glow::VertexArray, String> {
        if let Some(vao) = self.fullscreen_vao {
            return Ok(vao);
        }
        const VERTS: [f32; 6] = [-1.0, -1.0, 3.0, -1.0, -1.0, 3.0];
        let mut bytes = [0u8; 24];
        for (i, f) in VERTS.iter().enumerate() {
            bytes[i * 4..(i + 1) * 4].copy_from_slice(&f.to_ne_bytes());
        }
        // SAFETY: creating static fullscreen triangle VBO and VAO at location 0.
        unsafe {
            let vbo = gl
                .create_buffer()
                .map_err(|e| format!("create_buffer: {e}"))?;
            let vao = gl.create_vertex_array().map_err(|e| {
                gl.delete_buffer(vbo);
                format!("create_vertex_array: {e}")
            })?;
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &bytes, glow::STATIC_DRAW);
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 8, 0);
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            self.fullscreen_vbo = Some(vbo);
            self.fullscreen_vao = Some(vao);
            Ok(vao)
        }
    }

    fn ensure_composite(&mut self, gl: &glow::Context) -> Result<glow::Program, String> {
        if let Some(p) = self.composite_prog {
            return Ok(p);
        }
        let p = link_program(gl, DEFAULT_FULLSCREEN_VERT, COMPOSITE_FRAG)?;
        self.composite_prog = Some(p);
        Ok(p)
    }

    fn ensure_program(
        &mut self,
        gl: &glow::Context,
        plugin: &str,
        shader_id: &str,
        rev: u64,
        vert_src: &str,
        frag_src: &str,
    ) -> Option<glow::Program> {
        let key = (plugin.to_string(), shader_id.to_string());
        if let Some(cur) = self.programs.get(&key)
            && cur.rev == rev
        {
            return cur.program;
        }
        if let Some(old) = self.programs.remove(&key)
            && let Some(p) = old.program
        {
            // SAFETY: deleting replaced shader program with current GL context.
            unsafe { gl.delete_program(p) };
        }
        match link_program(gl, vert_src, frag_src) {
            Ok(prog) => {
                self.programs.insert(
                    key,
                    CompiledShader {
                        rev,
                        program: Some(prog),
                    },
                );
                Some(prog)
            }
            Err(err) => {
                self.pending_errors
                    .push((plugin.to_string(), shader_id.to_string(), err));
                self.programs
                    .insert(key, CompiledShader { rev, program: None });
                None
            }
        }
    }

    fn ensure_buffer(
        &mut self,
        gl: &glow::Context,
        plugin: &str,
        up: &BufUpload,
    ) -> Option<glow::Buffer> {
        let key = (plugin.to_string(), up.id.clone());
        if let Some(cur) = self.buffers.get(&key)
            && cur.rev == up.rev
        {
            return Some(cur.buf);
        }
        let target = match up.kind {
            BufferKind::Index => glow::ELEMENT_ARRAY_BUFFER,
            BufferKind::Vertex | BufferKind::Instance => glow::ARRAY_BUFFER,
        };
        let buf = if let Some(cur) = self.buffers.get(&key) {
            cur.buf
        } else {
            // SAFETY: creating buffer handle on current GL context.
            match unsafe { gl.create_buffer() } {
                Ok(b) => b,
                Err(_) => return None,
            }
        };
        // SAFETY: binding valid GL buffer and uploading validated slice.
        unsafe {
            gl.bind_buffer(target, Some(buf));
            gl.buffer_data_u8_slice(target, &up.data, glow::DYNAMIC_DRAW);
            gl.bind_buffer(target, None);
        }
        self.buffers.insert(key, GpuBuf { rev: up.rev, buf });
        Some(buf)
    }

    fn ensure_draw_vao(
        &mut self,
        gl: &glow::Context,
        plugin: &str,
        pass_id: &str,
        vbuf: &BufUpload,
        ibuf: Option<&BufUpload>,
        ebuf: Option<&BufUpload>,
    ) -> Option<glow::VertexArray> {
        let v_gl = self.ensure_buffer(gl, plugin, vbuf)?;
        let i_gl = match ibuf {
            Some(ib) => Some((ib, self.ensure_buffer(gl, plugin, ib)?)),
            None => None,
        };
        let e_gl = match ebuf {
            Some(eb) => Some(self.ensure_buffer(gl, plugin, eb)?),
            None => None,
        };
        let key_ids = (
            vbuf.rev,
            ibuf.map_or(0, |b| b.rev),
            ebuf.map_or(0, |b| b.rev),
        );
        let map_key = (plugin.to_string(), pass_id.to_string());
        if let Some(cur) = self.vaos.get(&map_key)
            && cur.key == key_ids
        {
            return Some(cur.vao);
        }
        if let Some(old) = self.vaos.remove(&map_key) {
            // SAFETY: deleting stale VAO on layout/revision change.
            unsafe { gl.delete_vertex_array(old.vao) };
        }
        let v_layout = vbuf.layout.as_ref()?;
        // SAFETY: creating VAO and configuring validated vertex/instance/element buffer bindings.
        let vao = unsafe {
            let vao = gl.create_vertex_array().ok()?;
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(v_gl));
            for a in &v_layout.attrs {
                gl.enable_vertex_attrib_array(a.location);
                gl.vertex_attrib_pointer_f32(
                    a.location,
                    a.kind.components(),
                    glow::FLOAT,
                    false,
                    v_layout.stride as i32,
                    a.offset as i32,
                );
                gl.vertex_attrib_divisor(a.location, u32::from(v_layout.instanced));
            }
            if let Some((ib, buf)) = i_gl
                && let Some(il) = &ib.layout
            {
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(buf));
                for a in &il.attrs {
                    gl.enable_vertex_attrib_array(a.location);
                    gl.vertex_attrib_pointer_f32(
                        a.location,
                        a.kind.components(),
                        glow::FLOAT,
                        false,
                        il.stride as i32,
                        a.offset as i32,
                    );
                    gl.vertex_attrib_divisor(a.location, 1);
                }
            }
            if let Some(eb) = e_gl {
                gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(eb));
            }
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, None);
            vao
        };
        self.vaos.insert(map_key, CachedVao { key: key_ids, vao });
        Some(vao)
    }

    fn execute_pass(
        &mut self,
        gl: &glow::Context,
        painter: &egui_glow::Painter,
        info: &egui::PaintCallbackInfo,
        job: &PassJob,
        frame: &GpuFrameInfo,
    ) {
        let Some(prog) = self.ensure_program(
            gl,
            &job.plugin,
            &job.shader_id,
            job.shader_rev,
            &job.vert_src,
            &job.frag_src,
        ) else {
            return;
        };
        let vp_px = info.viewport_in_pixels();
        let clip_px = info.clip_rect_in_pixels();
        if vp_px.width_px <= 0 || vp_px.height_px <= 0 {
            return;
        }
        let target_fbo = painter.intermediate_fbo();
        let is_es = gl.version().is_embedded;

        // SAFETY: saving GL state modified by custom plugin shader pass.
        let saved = unsafe {
            let srgb = if !is_es {
                gl.is_enabled(glow::FRAMEBUFFER_SRGB)
            } else {
                false
            };
            let state = (
                gl.is_enabled(glow::BLEND),
                gl.is_enabled(glow::DEPTH_TEST),
                gl.is_enabled(glow::SCISSOR_TEST),
                gl.is_enabled(glow::CULL_FACE),
                gl.get_parameter_i32(glow::ACTIVE_TEXTURE),
                gl.get_parameter_i32(glow::CURRENT_PROGRAM),
                gl.get_parameter_i32(glow::VERTEX_ARRAY_BINDING),
                gl.get_parameter_i32(glow::ARRAY_BUFFER_BINDING),
                gl.get_parameter_i32(glow::ELEMENT_ARRAY_BUFFER_BINDING),
                srgb,
            );
            if !is_es && srgb {
                gl.disable(glow::FRAMEBUFFER_SRGB);
            }
            gl.disable(glow::CULL_FACE);
            if job.depth_test {
                gl.enable(glow::DEPTH_TEST);
            } else {
                gl.disable(glow::DEPTH_TEST);
            }
            state
        };

        let mut screen_bound = false;
        if job.capture_screen {
            let sw = vp_px.width_px.max(1);
            let sh = vp_px.height_px.max(1);
            let need_realloc = self.screen_tex.as_ref().is_none_or(|s| s.size != [sw, sh]);
            if need_realloc {
                if let Some(old) = self.screen_tex.take() {
                    // SAFETY: deleting resized screen scratch texture.
                    unsafe { gl.delete_texture(old.tex) };
                }
                if let Ok(tex) = make_rgba_tex(gl, sw, sh) {
                    self.screen_tex = Some(ScreenTex {
                        tex,
                        size: [sw, sh],
                    });
                }
            }
            if let Some(stex) = &self.screen_tex {
                let src_x0 = vp_px.left_px.max(0);
                let src_y0 = vp_px.from_bottom_px.max(0);
                let dst_x0 = src_x0 - vp_px.left_px;
                let dst_y0 = src_y0 - vp_px.from_bottom_px;
                let avail_w = (info.screen_size_px[0] as i32 - src_x0).max(0);
                let avail_h = (info.screen_size_px[1] as i32 - src_y0).max(0);
                let cw = (vp_px.width_px - dst_x0).min(avail_w).max(0);
                let ch = (vp_px.height_px - dst_y0).min(avail_h).max(0);
                if cw > 0 && ch > 0 {
                    // SAFETY: copying bounded current framebuffer region into matching scratch texture.
                    unsafe {
                        gl.bind_framebuffer(glow::READ_FRAMEBUFFER, target_fbo);
                        gl.active_texture(glow::TEXTURE7);
                        gl.bind_texture(glow::TEXTURE_2D, Some(stex.tex));
                        gl.copy_tex_sub_image_2d(
                            glow::TEXTURE_2D,
                            0,
                            dst_x0,
                            dst_y0,
                            src_x0,
                            src_y0,
                            cw,
                            ch,
                        );
                    }
                    screen_bound = true;
                }
            }
        }

        let mut offscreen_target: Option<[i32; 2]> = None;
        if let Some(rt_name) = &job.output_target
            && !job.feedback
        {
            let key = (job.plugin.clone(), rt_name.clone());
            let scale = job.resolution_scale.clamp(0.125, 1.0);
            let rw = ((vp_px.width_px as f32 * scale).round() as i32).max(1);
            let rh = ((vp_px.height_px as f32 * scale).round() as i32).max(1);
            let need_realloc = self
                .render_targets
                .get(&key)
                .is_none_or(|rt| rt.size != [rw, rh]);
            if need_realloc {
                if let Some(old) = self.render_targets.remove(&key) {
                    delete_offscreen_rt(gl, old);
                }
                if let Ok(rt) = make_offscreen_rt(gl, rw, rh) {
                    self.render_targets.insert(key.clone(), rt);
                }
            }
            if let Some(rt) = self.render_targets.get(&key) {
                // SAFETY: binding valid offscreen FBO and clearing full render target.
                unsafe {
                    gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(rt.fbo));
                    gl.viewport(0, 0, rw, rh);
                    gl.disable(glow::SCISSOR_TEST);
                    gl.clear_color(0.0, 0.0, 0.0, 0.0);
                    gl.clear(glow::COLOR_BUFFER_BIT);
                }
                offscreen_target = Some([rw, rh]);
            }
        }

        let mut feedback_key: Option<(String, String)> = None;
        if job.feedback {
            let fb_name = job
                .output_target
                .clone()
                .unwrap_or_else(|| job.pass_id.clone());
            let key = (job.plugin.clone(), fb_name);
            let (pw, ph) = if job.output_target.is_some() {
                let scale = job.resolution_scale.clamp(0.125, 1.0);
                let rw = ((vp_px.width_px as f32 * scale).round() as i32).max(1);
                let rh = ((vp_px.height_px as f32 * scale).round() as i32).max(1);
                offscreen_target = Some([rw, rh]);
                (rw, rh)
            } else {
                (vp_px.width_px.max(1), vp_px.height_px.max(1))
            };
            let need_realloc = self.feedback.get(&key).is_none_or(|p| p.size != [pw, ph]);
            if need_realloc {
                if let Some(old) = self.feedback.remove(&key) {
                    delete_ping_pong(gl, old);
                }
                if let Ok(pp) = make_ping_pong(gl, pw, ph) {
                    self.feedback.insert(key.clone(), pp);
                }
            }
            if let Some(pp) = self.feedback.get(&key) {
                let back = 1 - pp.front;
                // SAFETY: binding ping-pong textures and offscreen target FBO.
                unsafe {
                    gl.active_texture(glow::TEXTURE6);
                    gl.bind_texture(glow::TEXTURE_2D, Some(pp.texs[pp.front]));
                    gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(pp.fbos[back]));
                    gl.viewport(0, 0, pw, ph);
                    gl.disable(glow::SCISSOR_TEST);
                    gl.clear_color(0.0, 0.0, 0.0, 0.0);
                    gl.clear(glow::COLOR_BUFFER_BIT);
                }
                feedback_key = Some(key);
            }
        }

        set_blend(gl, job.blend);

        let vao = match &job.draw {
            PreparedDraw::Fullscreen => self.ensure_fullscreen_vao(gl).ok(),
            PreparedDraw::Arrays { vbuf, ibuf, .. } => {
                self.ensure_draw_vao(gl, &job.plugin, &job.pass_id, vbuf, ibuf.as_ref(), None)
            }
            PreparedDraw::Elements {
                vbuf, ibuf, ebuf, ..
            } => self.ensure_draw_vao(
                gl,
                &job.plugin,
                &job.pass_id,
                vbuf,
                ibuf.as_ref(),
                Some(ebuf),
            ),
        };

        if let Some(vao) = vao {
            // SAFETY: binding shader program, textures, host uniforms, plugin uniforms, and issuing validated draw.
            unsafe {
                gl.use_program(Some(prog));
                gl.bind_vertex_array(Some(vao));

                for (unit, src) in &job.tex_bindings {
                    let native_tex = match src {
                        TexSource::Asset(tex_id) => painter.texture(*tex_id),
                        TexSource::RenderTarget(rt_name) => {
                            if job.output_target.as_deref() == Some(rt_name.as_str()) {
                                None
                            } else {
                                let k = (job.plugin.clone(), rt_name.clone());
                                self.render_targets
                                    .get(&k)
                                    .map(|rt| rt.tex)
                                    .or_else(|| self.feedback.get(&k).map(|pp| pp.texs[pp.front]))
                            }
                        }
                    };
                    if let Some(nt) = native_tex {
                        gl.active_texture(glow::TEXTURE0 + u32::from(*unit));
                        gl.bind_texture(glow::TEXTURE_2D, Some(nt));
                        let uname = format!("u_tex{unit}");
                        if let Some(loc) = gl.get_uniform_location(prog, &uname) {
                            gl.uniform_1_i32(Some(&loc), i32::from(*unit));
                        }
                    }
                }
                if let Some(key) = &feedback_key
                    && let Some(pp) = self.feedback.get(key)
                    && let Some(loc) = gl.get_uniform_location(prog, "u_prev_frame")
                {
                    gl.active_texture(glow::TEXTURE6);
                    gl.bind_texture(glow::TEXTURE_2D, Some(pp.texs[pp.front]));
                    gl.uniform_1_i32(Some(&loc), 6);
                }
                if screen_bound
                    && let Some(stex) = &self.screen_tex
                    && let Some(loc) = gl.get_uniform_location(prog, "u_screen")
                {
                    gl.active_texture(glow::TEXTURE7);
                    gl.bind_texture(glow::TEXTURE_2D, Some(stex.tex));
                    gl.uniform_1_i32(Some(&loc), 7);
                }

                upload_builtin_uniforms(
                    gl,
                    prog,
                    info,
                    job.rect,
                    frame,
                    offscreen_target,
                    job.resolution_scale,
                );
                for (name, val) in &job.uniforms {
                    upload_custom_uniform(gl, prog, name, val);
                }

                match &job.draw {
                    PreparedDraw::Fullscreen => gl.draw_arrays(glow::TRIANGLES, 0, 3),
                    PreparedDraw::Arrays {
                        vbuf,
                        ibuf,
                        mode,
                        first,
                        count,
                        instances,
                    } => {
                        let v_stride = vbuf.layout.as_ref().map_or(0, |l| l.stride);
                        let end_v = (*first as usize)
                            .saturating_add(*count as usize)
                            .saturating_mul(v_stride);
                        let inst_ok = ibuf.as_ref().is_none_or(|ib| {
                            let s = ib.layout.as_ref().map_or(0, |l| l.stride);
                            (*instances as usize).saturating_mul(s) <= ib.data.len()
                        });
                        if v_stride > 0 && end_v <= vbuf.data.len() && inst_ok {
                            if *instances > 1 {
                                gl.draw_arrays_instanced(
                                    prim_mode(*mode),
                                    *first as i32,
                                    *count as i32,
                                    *instances as i32,
                                );
                            } else {
                                gl.draw_arrays(prim_mode(*mode), *first as i32, *count as i32);
                            }
                        }
                    }
                    PreparedDraw::Elements {
                        ibuf,
                        ebuf,
                        mode,
                        index_count,
                        instances,
                        ..
                    } => {
                        let idx_bytes = (*index_count as usize).saturating_mul(4);
                        let inst_ok = ibuf.as_ref().is_none_or(|ib| {
                            let s = ib.layout.as_ref().map_or(0, |l| l.stride);
                            (*instances as usize).saturating_mul(s) <= ib.data.len()
                        });
                        if idx_bytes <= ebuf.data.len() && inst_ok {
                            if *instances > 1 {
                                gl.draw_elements_instanced(
                                    prim_mode(*mode),
                                    *index_count as i32,
                                    glow::UNSIGNED_INT,
                                    0,
                                    *instances as i32,
                                );
                            } else {
                                gl.draw_elements(
                                    prim_mode(*mode),
                                    *index_count as i32,
                                    glow::UNSIGNED_INT,
                                    0,
                                );
                            }
                        }
                    }
                }
            }
        }

        let had_feedback = feedback_key.is_some();
        if let Some(key) = feedback_key
            && let Some(pp) = self.feedback.get_mut(&key)
        {
            let (front_tex, pw, ph) = {
                pp.front = 1 - pp.front;
                (pp.texs[pp.front], pp.size[0], pp.size[1])
            };
            if job.output_target.is_none()
                && let Ok(comp) = self.ensure_composite(gl)
                && let Ok(fs_vao) = self.ensure_fullscreen_vao(gl)
            {
                // SAFETY: compositing completed feedback texture back onto target framebuffer.
                unsafe {
                    gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, target_fbo);
                    gl.viewport(vp_px.left_px, vp_px.from_bottom_px, pw, ph);
                    gl.enable(glow::SCISSOR_TEST);
                    gl.scissor(
                        clip_px.left_px,
                        clip_px.from_bottom_px,
                        clip_px.width_px.max(0),
                        clip_px.height_px.max(0),
                    );
                    set_blend(gl, job.blend);
                    gl.use_program(Some(comp));
                    gl.active_texture(glow::TEXTURE0);
                    gl.bind_texture(glow::TEXTURE_2D, Some(front_tex));
                    if let Some(loc) = gl.get_uniform_location(comp, "u_tex") {
                        gl.uniform_1_i32(Some(&loc), 0);
                    }
                    gl.bind_vertex_array(Some(fs_vao));
                    gl.draw_arrays(glow::TRIANGLES, 0, 3);
                }
            }
        }

        // SAFETY: restoring GL state captured at entry.
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, target_fbo);
            if offscreen_target.is_some() || had_feedback {
                gl.viewport(
                    vp_px.left_px,
                    vp_px.from_bottom_px,
                    vp_px.width_px,
                    vp_px.height_px,
                );
                gl.scissor(
                    clip_px.left_px,
                    clip_px.from_bottom_px,
                    clip_px.width_px.max(0),
                    clip_px.height_px.max(0),
                );
            }
            if saved.0 {
                gl.enable(glow::BLEND);
            } else {
                gl.disable(glow::BLEND);
            }
            if saved.1 {
                gl.enable(glow::DEPTH_TEST);
            } else {
                gl.disable(glow::DEPTH_TEST);
            }
            if saved.2 {
                gl.enable(glow::SCISSOR_TEST);
            } else {
                gl.disable(glow::SCISSOR_TEST);
            }
            if saved.3 {
                gl.enable(glow::CULL_FACE);
            } else {
                gl.disable(glow::CULL_FACE);
            }
            if !is_es && saved.9 {
                gl.enable(glow::FRAMEBUFFER_SRGB);
            }
            gl.active_texture(saved.4 as u32);
            gl.use_program(non_zero_program(saved.5));
            gl.bind_vertex_array(non_zero_vao(saved.6));
            gl.bind_buffer(glow::ARRAY_BUFFER, non_zero_buffer(saved.7));
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, non_zero_buffer(saved.8));
        }
    }

    pub fn destroy(&mut self, gl: &glow::Context) {
        // SAFETY: freeing all GPU resources held by PluginGpu on shutdown.
        unsafe {
            for (_, cs) in self.programs.drain() {
                if let Some(p) = cs.program {
                    gl.delete_program(p);
                }
            }
            for (_, b) in self.buffers.drain() {
                gl.delete_buffer(b.buf);
            }
            for (_, v) in self.vaos.drain() {
                gl.delete_vertex_array(v.vao);
            }
            if let Some(p) = self.composite_prog.take() {
                gl.delete_program(p);
            }
            if let Some(v) = self.fullscreen_vao.take() {
                gl.delete_vertex_array(v);
            }
            if let Some(b) = self.fullscreen_vbo.take() {
                gl.delete_buffer(b);
            }
            if let Some(st) = self.screen_tex.take() {
                gl.delete_texture(st.tex);
            }
        }
        for (_, pp) in self.feedback.drain() {
            delete_ping_pong(gl, pp);
        }
        for (_, rt) in self.render_targets.drain() {
            delete_offscreen_rt(gl, rt);
        }
    }
}

fn non_zero_u32(v: i32) -> Option<std::num::NonZeroU32> {
    u32::try_from(v).ok().and_then(std::num::NonZeroU32::new)
}

fn non_zero_program(v: i32) -> Option<glow::Program> {
    non_zero_u32(v).map(glow::NativeProgram)
}

fn non_zero_vao(v: i32) -> Option<glow::VertexArray> {
    non_zero_u32(v).map(glow::NativeVertexArray)
}

fn non_zero_buffer(v: i32) -> Option<glow::Buffer> {
    non_zero_u32(v).map(glow::NativeBuffer)
}

unsafe fn upload_builtin_uniforms(
    gl: &glow::Context,
    prog: glow::Program,
    info: &egui::PaintCallbackInfo,
    rect: egui::Rect,
    f: &GpuFrameInfo,
    offscreen_target: Option<[i32; 2]>,
    resolution_scale: f32,
) {
    let vp_px = info.viewport_in_pixels();
    let (res, dpi) = match offscreen_target {
        Some([rw, rh]) => (
            [rw as f32, rh as f32],
            info.pixels_per_point * resolution_scale.clamp(0.125, 1.0),
        ),
        None => (
            [vp_px.width_px as f32, vp_px.height_px as f32],
            info.pixels_per_point,
        ),
    };
    let log = [rect.width().max(1.0), rect.height().max(1.0)];
    let (mx_norm, my_norm, mx_px, my_px) = match f.pointer {
        Some([px, py]) => (
            (px - rect.left()) / log[0],
            (py - rect.top()) / log[1],
            (px - rect.left()) * info.pixels_per_point,
            (py - rect.top()) * info.pixels_per_point,
        ),
        None => (-1.0, -1.0, -1.0, -1.0),
    };
    let caret = match f.caret_rect {
        Some([x, y, w, h]) => [
            (x - rect.left()) / log[0],
            (y - rect.top()) / log[1],
            w / log[0],
            h / log[1],
        ],
        None => [0.0, 0.0, 0.0, 0.0],
    };
    let f1 = |name: &str, v: f32| {
        // SAFETY: caller holds current GL context and active shader program.
        unsafe {
            if let Some(loc) = gl.get_uniform_location(prog, name) {
                gl.uniform_1_f32(Some(&loc), v);
            }
        }
    };
    let f2 = |name: &str, a: f32, b: f32| {
        // SAFETY: caller holds current GL context and active shader program.
        unsafe {
            if let Some(loc) = gl.get_uniform_location(prog, name) {
                gl.uniform_2_f32(Some(&loc), a, b);
            }
        }
    };
    let f4 = |name: &str, v: [f32; 4]| {
        // SAFETY: caller holds current GL context and active shader program.
        unsafe {
            if let Some(loc) = gl.get_uniform_location(prog, name) {
                gl.uniform_4_f32(Some(&loc), v[0], v[1], v[2], v[3]);
            }
        }
    };
    f1("u_time", f.time_s as f32);
    f1("u_dt", f.dt_s);
    // SAFETY: caller holds current GL context and active shader program.
    unsafe {
        if let Some(loc) = gl.get_uniform_location(prog, "u_frame") {
            gl.uniform_1_i32(Some(&loc), f.frame as i32);
        }
    }
    f2("u_resolution", res[0], res[1]);
    f2("u_logical_size", log[0], log[1]);
    f1("u_dpi", dpi);
    f2("u_mouse", mx_norm, my_norm);
    f2("u_mouse_px", mx_px, my_px);
    f1("u_mouse_down", if f.pointer_down { 1.0 } else { 0.0 });
    f4("u_caret", caret);
    f2("u_scroll", f.scroll[0], f.scroll[1]);
    f1("u_idle_s", f.idle_s);
    f1("u_dark", if f.dark { 1.0 } else { 0.0 });
    f4("u_theme_bg", f.theme_bg);
    f4("u_theme_panel", f.theme_panel);
    f4("u_theme_text", f.theme_text);
    f4("u_theme_accent", f.theme_accent);
    f4("u_theme_heading", f.theme_heading);
    f4("u_theme_link", f.theme_link);
    f4("u_theme_focus", f.theme_focus);
    f4("u_editor_edit", f.editor_edit);
    if let Some(cam) = &f.camera_3d {
        // SAFETY: caller holds current GL context and active shader program.
        unsafe {
            if let Some(loc) = gl.get_uniform_location(prog, "u_view_proj") {
                gl.uniform_matrix_4_f32_slice(Some(&loc), false, &cam.view_proj);
            }
            if let Some(loc) = gl.get_uniform_location(prog, "u_inv_view_proj") {
                gl.uniform_matrix_4_f32_slice(Some(&loc), false, &cam.inv_view_proj);
            }
            if let Some(loc) = gl.get_uniform_location(prog, "u_cam_pos") {
                gl.uniform_3_f32(Some(&loc), cam.cam_pos[0], cam.cam_pos[1], cam.cam_pos[2]);
            }
            if let Some(loc) = gl.get_uniform_location(prog, "u_cam_right") {
                gl.uniform_3_f32(
                    Some(&loc),
                    cam.cam_right[0],
                    cam.cam_right[1],
                    cam.cam_right[2],
                );
            }
            if let Some(loc) = gl.get_uniform_location(prog, "u_cam_up") {
                gl.uniform_3_f32(Some(&loc), cam.cam_up[0], cam.cam_up[1], cam.cam_up[2]);
            }
        }
    }
}

unsafe fn upload_custom_uniform(
    gl: &glow::Context,
    prog: glow::Program,
    name: &str,
    val: &UniformVal,
) {
    // SAFETY: caller holds current GL context and active shader program.
    unsafe {
        let Some(loc) = gl.get_uniform_location(prog, name) else {
            return;
        };
        match val {
            UniformVal::Float(v) => gl.uniform_1_f32(Some(&loc), *v),
            UniformVal::Vec2(v) => gl.uniform_2_f32(Some(&loc), v[0], v[1]),
            UniformVal::Vec3(v) => gl.uniform_3_f32(Some(&loc), v[0], v[1], v[2]),
            UniformVal::Vec4(v) => gl.uniform_4_f32(Some(&loc), v[0], v[1], v[2], v[3]),
            UniformVal::Int(v) => gl.uniform_1_i32(Some(&loc), *v),
            UniformVal::Mat4(m) => gl.uniform_matrix_4_f32_slice(Some(&loc), false, m),
            UniformVal::Color(s) => {
                let v = c4(s);
                gl.uniform_4_f32(Some(&loc), v[0], v[1], v[2], v[3]);
            }
        }
    }
}

fn buf_upload(host: &PluginHost, plugin: &str, id: &str) -> Option<BufUpload> {
    let b = host.gpu_buffer(plugin, id)?;
    Some(BufUpload {
        id: b.id.clone(),
        rev: b.rev,
        kind: b.kind,
        data: Arc::clone(&b.data),
        layout: b.layout.clone(),
    })
}

fn prepare_draw(host: &PluginHost, plugin: &str, p: &LoadedPass) -> Option<PreparedDraw> {
    match &p.draw {
        DrawCall::Fullscreen => Some(PreparedDraw::Fullscreen),
        DrawCall::Arrays {
            vertex_buf,
            instance_buf,
            mode,
            first,
            count,
            instances,
        } => Some(PreparedDraw::Arrays {
            vbuf: buf_upload(host, plugin, vertex_buf)?,
            ibuf: instance_buf
                .as_deref()
                .and_then(|id| buf_upload(host, plugin, id)),
            mode: *mode,
            first: *first,
            count: *count,
            instances: *instances,
        }),
        DrawCall::Elements {
            vertex_buf,
            instance_buf,
            index_buf,
            mode,
            index_count,
            instances,
        } => Some(PreparedDraw::Elements {
            vbuf: buf_upload(host, plugin, vertex_buf)?,
            ibuf: instance_buf
                .as_deref()
                .and_then(|id| buf_upload(host, plugin, id)),
            ebuf: buf_upload(host, plugin, index_buf)?,
            mode: *mode,
            index_count: *index_count,
            instances: *instances,
        }),
    }
}

pub fn paint_layer(
    painter: &egui::Painter,
    rect: egui::Rect,
    target: &LayerTarget,
    ctx: PluginRenderCtx<'_>,
) {
    let gen_id = ctx.host.shaders_gen();
    let prune = ctx.gpu.lock().needs_prune(gen_id).then(|| {
        let (s, b) = ctx.host.gpu_live_keys();
        let rts = ctx.host.gpu_live_render_targets();
        (s, b, rts, ctx.host.gpu_live_feedback_keys())
    });
    let passes = ctx.host.gpu_passes_for(target);
    if (passes.is_empty() && prune.is_none()) || !rect.is_positive() {
        return;
    }
    let mut jobs = Vec::with_capacity(passes.len());
    for (plugin, pass) in passes {
        let Some(shader) = ctx.host.gpu_shader(plugin, &pass.shader) else {
            continue;
        };
        let Some(draw) = prepare_draw(ctx.host, plugin, pass) else {
            continue;
        };
        let tex_bindings = pass
            .textures
            .iter()
            .filter_map(|tb| {
                if let Some(rt_name) = tb.tex.strip_prefix("rt:") {
                    (!rt_name.is_empty())
                        .then(|| (tb.unit, TexSource::RenderTarget(rt_name.to_string())))
                } else {
                    ctx.assets
                        .get(plugin, &tb.tex)
                        .or_else(|| ctx.assets.get_by_key(&tb.tex))
                        .map(|h| (tb.unit, TexSource::Asset(h.id())))
                }
            })
            .collect();
        jobs.push(PassJob {
            plugin: plugin.to_string(),
            pass_id: pass.id.clone(),
            shader_id: shader.id.clone(),
            shader_rev: shader.rev,
            vert_src: shader
                .vert
                .clone()
                .unwrap_or_else(|| DEFAULT_FULLSCREEN_VERT.to_string()),
            frag_src: shader.frag.clone(),
            blend: pass.blend,
            depth_test: pass.depth_test,
            uniforms: pass.uniforms.clone(),
            tex_bindings,
            draw,
            capture_screen: pass.capture_screen,
            feedback: pass.feedback,
            output_target: pass.output_target.clone(),
            resolution_scale: pass.resolution_scale,
            rect,
        });
    }
    if jobs.is_empty() && prune.is_none() {
        return;
    }
    let gpu = Arc::clone(ctx.gpu);
    let frame = ctx.frame.clone();
    let cb = egui_glow::CallbackFn::new(move |info, glow_painter| {
        let mut g = gpu.lock();
        let gl = glow_painter.gl();
        if let Some((ref live_s, ref live_b, ref live_rts, ref live_fb)) = prune {
            g.prune_live_keys(gen_id, live_s, live_b, live_rts, live_fb, gl);
        }
        for job in &jobs {
            g.execute_pass(gl, glow_painter, &info, job, &frame);
        }
    });
    painter.add(egui::PaintCallback {
        rect,
        callback: Arc::new(cb),
    });
}
