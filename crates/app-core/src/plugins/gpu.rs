use super::abi::color_rgba;
use super::draw::LayerTarget;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

pub const MAX_SHADERS: usize = 32;
pub const MAX_SHADER_SRC: usize = 64 << 10;
pub const MAX_BUFFERS: usize = 32;
pub const MAX_BUFFER_BYTES_PER_PLUGIN: usize = 16 << 20;
pub const MAX_PASSES: usize = 32;
pub const MAX_RENDER_TARGETS: usize = 12;
pub const MAX_UNIFORMS: usize = 64;
pub const MAX_VERTEX_ATTRS: usize = 8;

pub const DEFAULT_FULLSCREEN_VERT: &str = r#"
layout(location = 0) in vec2 a_pos;
out vec2 v_uv;
void main() {
    v_uv = a_pos * 0.5 + 0.5;
    gl_Position = vec4(a_pos, 0.0, 1.0);
}
"#;

pub fn prepare_glsl(src: &str, is_es: bool, _is_fragment: bool) -> String {
    let mut lines: Vec<&str> = Vec::new();
    let mut skipping_header = true;
    for line in src.lines() {
        let t = line.trim();
        if skipping_header {
            if t.is_empty() || t.starts_with("#version") || t.starts_with("precision ") {
                continue;
            }
            skipping_header = false;
        }
        lines.push(line);
    }
    let body = lines.join("\n");
    if is_es {
        format!("#version 300 es\nprecision highp float;\nprecision highp int;\n{body}\n")
    } else {
        format!("#version 330 core\n{body}\n")
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
    #[default]
    Alpha,
    Premultiplied,
    Additive,
    Multiply,
    Screen,
    Replace,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrimitiveMode {
    #[default]
    Triangles,
    TriangleStrip,
    Lines,
    LineStrip,
    Points,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttrType {
    Float,
    Vec2,
    Vec3,
    Vec4,
}

impl AttrType {
    pub fn components(self) -> i32 {
        match self {
            Self::Float => 1,
            Self::Vec2 => 2,
            Self::Vec3 => 3,
            Self::Vec4 => 4,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VertexAttr {
    pub location: u32,
    pub kind: AttrType,
    pub offset: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BufferLayout {
    pub stride: usize,
    pub attrs: Vec<VertexAttr>,
    #[serde(default)]
    pub instanced: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BufferKind {
    Vertex,
    Instance,
    Index,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", content = "v", rename_all = "snake_case")]
pub enum UniformVal {
    Float(f32),
    Vec2([f32; 2]),
    Vec3([f32; 3]),
    Vec4([f32; 4]),
    Int(i32),
    Mat4([f32; 16]),
    Color(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DrawCall {
    #[default]
    Fullscreen,
    Arrays {
        vertex_buf: String,
        #[serde(default)]
        instance_buf: Option<String>,
        #[serde(default)]
        mode: PrimitiveMode,
        #[serde(default)]
        first: u32,
        count: u32,
        #[serde(default = "default_one_u32")]
        instances: u32,
    },
    Elements {
        vertex_buf: String,
        #[serde(default)]
        instance_buf: Option<String>,
        index_buf: String,
        #[serde(default)]
        mode: PrimitiveMode,
        index_count: u32,
        #[serde(default = "default_one_u32")]
        instances: u32,
    },
}

fn default_one_u32() -> u32 {
    1
}

fn default_true() -> bool {
    true
}

fn default_fps() -> u32 {
    60
}

fn default_one_f32() -> f32 {
    1.0
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TexBinding {
    pub unit: u8,
    pub tex: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ShaderOp {
    RegisterShader {
        id: String,
        #[serde(default)]
        vert: Option<String>,
        frag: String,
    },
    RemoveShader {
        id: String,
    },
    UploadBuffer {
        id: String,
        kind: BufferKind,
        data_b64: String,
        #[serde(default)]
        layout: Option<BufferLayout>,
    },
    RemoveBuffer {
        id: String,
    },
    SetPass {
        id: String,
        target: String,
        #[serde(default)]
        z: i32,
        shader: String,
        #[serde(default)]
        blend: BlendMode,
        #[serde(default)]
        depth_test: bool,
        #[serde(default)]
        uniforms: BTreeMap<String, UniformVal>,
        #[serde(default)]
        textures: Vec<TexBinding>,
        #[serde(default)]
        draw: DrawCall,
        #[serde(default)]
        capture_screen: bool,
        #[serde(default)]
        feedback: bool,
        #[serde(default)]
        output_target: Option<String>,
        #[serde(default = "default_one_f32")]
        resolution_scale: f32,
        #[serde(default)]
        animated: bool,
        #[serde(default = "default_fps")]
        fps: u32,
        #[serde(default = "default_true")]
        enabled: bool,
    },
    RemovePass {
        id: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedShader {
    pub id: String,
    pub vert: Option<String>,
    pub frag: String,
    pub rev: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedBuffer {
    pub id: String,
    pub kind: BufferKind,
    pub data: Arc<Vec<u8>>,
    pub layout: Option<BufferLayout>,
    pub rev: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LoadedPass {
    pub id: String,
    pub target: LayerTarget,
    pub z: i32,
    pub shader: String,
    pub blend: BlendMode,
    pub depth_test: bool,
    pub uniforms: BTreeMap<String, UniformVal>,
    pub textures: Vec<TexBinding>,
    pub draw: DrawCall,
    pub capture_screen: bool,
    pub feedback: bool,
    pub output_target: Option<String>,
    pub resolution_scale: f32,
    pub animated: bool,
    pub fps: u32,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ReadyShaderOp {
    RegisterShader {
        id: String,
        vert: Option<String>,
        frag: String,
    },
    RemoveShader {
        id: String,
    },
    UploadBuffer {
        id: String,
        kind: BufferKind,
        data: Arc<Vec<u8>>,
        layout: Option<BufferLayout>,
    },
    RemoveBuffer {
        id: String,
    },
    SetPass(LoadedPass),
    RemovePass {
        id: String,
    },
}

fn valid_gpu_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && !id.chars().any(char::is_control)
}

fn check_layout(layout: &BufferLayout) -> Result<(), String> {
    if layout.stride == 0 || layout.stride > 256 {
        return Err("buffer stride must be in 1..=256".to_string());
    }
    if layout.attrs.len() > MAX_VERTEX_ATTRS {
        return Err(format!("vertex attrs exceed limit {MAX_VERTEX_ATTRS}"));
    }
    for a in &layout.attrs {
        if a.location >= 16 {
            return Err(format!("vertex attr location {} exceeds 15", a.location));
        }
        let end = a.offset.saturating_add((a.kind.components() as usize) * 4);
        if end > layout.stride {
            return Err("vertex attribute extends past buffer stride".to_string());
        }
    }
    Ok(())
}

fn check_uniform(v: &UniformVal) -> Result<(), String> {
    let finite = |xs: &[f32]| {
        if xs.iter().all(|f| f.is_finite()) {
            Ok(())
        } else {
            Err("non-finite float in shader uniform".to_string())
        }
    };
    match v {
        UniformVal::Float(x) => finite(&[*x]),
        UniformVal::Vec2(v) => finite(v),
        UniformVal::Vec3(v) => finite(v),
        UniformVal::Vec4(v) => finite(v),
        UniformVal::Int(_) => Ok(()),
        UniformVal::Mat4(m) => finite(m),
        UniformVal::Color(s) => {
            if color_rgba(s).is_none() {
                Err(format!("invalid shader colour {s:?}"))
            } else {
                Ok(())
            }
        }
    }
}

pub fn check_shader_ops(ops: &[ShaderOp]) -> Result<(), String> {
    if ops.len() > 64 {
        return Err("too many shader ops in one reply".to_string());
    }
    for op in ops {
        match op {
            ShaderOp::RegisterShader { id, vert, frag } => {
                if !valid_gpu_id(id) {
                    return Err(format!("invalid shader id {id:?}"));
                }
                if frag.is_empty() || frag.len() > MAX_SHADER_SRC {
                    return Err("fragment shader exceeds 64 KB limit or is empty".to_string());
                }
                if let Some(v) = vert
                    && (v.is_empty() || v.len() > MAX_SHADER_SRC)
                {
                    return Err("vertex shader exceeds 64 KB limit or is empty".to_string());
                }
            }
            ShaderOp::RemoveShader { id }
            | ShaderOp::RemoveBuffer { id }
            | ShaderOp::RemovePass { id } => {
                if !valid_gpu_id(id) {
                    return Err(format!("invalid gpu id {id:?}"));
                }
            }
            ShaderOp::UploadBuffer {
                id,
                data_b64,
                layout,
                ..
            } => {
                if !valid_gpu_id(id) {
                    return Err(format!("invalid buffer id {id:?}"));
                }
                if data_b64.len() > MAX_BUFFER_BYTES_PER_PLUGIN * 2 {
                    return Err("buffer base64 exceeds 16 MB limit".to_string());
                }
                if let Some(l) = layout {
                    check_layout(l)?;
                }
            }
            ShaderOp::SetPass {
                id,
                target,
                shader,
                uniforms,
                textures,
                draw,
                output_target,
                resolution_scale,
                ..
            } => {
                if !valid_gpu_id(id) || !valid_gpu_id(shader) {
                    return Err("invalid pass or shader id".to_string());
                }
                LayerTarget::parse(target)?;
                if let Some(rt) = output_target
                    && !valid_gpu_id(rt)
                {
                    return Err(format!("invalid output_target id {rt:?}"));
                }
                if !resolution_scale.is_finite() || !(0.125..=1.0).contains(resolution_scale) {
                    return Err("resolution_scale must be in 0.125..=1.0".to_string());
                }
                if uniforms.len() > MAX_UNIFORMS {
                    return Err(format!("pass uniforms exceed limit {MAX_UNIFORMS}"));
                }
                for (name, val) in uniforms {
                    if name.is_empty() || name.len() > 64 {
                        return Err("invalid uniform name".to_string());
                    }
                    check_uniform(val)?;
                }
                if textures.len() > 6 {
                    return Err(
                        "shader pass supports at most 6 plugin texture units (0..=5)".to_string(),
                    );
                }
                for t in textures {
                    if t.unit > 5 || t.tex.is_empty() || t.tex.len() > 128 {
                        return Err("invalid texture binding (unit must be 0..=5)".to_string());
                    }
                }
                match draw {
                    DrawCall::Fullscreen => {}
                    DrawCall::Arrays {
                        vertex_buf,
                        instance_buf,
                        ..
                    } => {
                        if !valid_gpu_id(vertex_buf)
                            || instance_buf.as_ref().is_some_and(|b| !valid_gpu_id(b))
                        {
                            return Err("invalid draw buffer id".to_string());
                        }
                    }
                    DrawCall::Elements {
                        vertex_buf,
                        instance_buf,
                        index_buf,
                        ..
                    } => {
                        if !valid_gpu_id(vertex_buf)
                            || !valid_gpu_id(index_buf)
                            || instance_buf.as_ref().is_some_and(|b| !valid_gpu_id(b))
                        {
                            return Err("invalid draw buffer id".to_string());
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepare_glsl_adapts_desktop_and_es_headers() {
        let src = "#version 330 core\nprecision mediump float;\nin vec2 v_uv;\nout vec4 fragColor;\nvoid main() { fragColor = vec4(v_uv, 0.0, 1.0); }";
        let desktop = prepare_glsl(src, false, true);
        assert!(desktop.starts_with("#version 330 core\n"));
        assert!(!desktop.contains("#version 300 es"));
        assert!(!desktop.contains("precision mediump float"));

        let es = prepare_glsl(src, true, true);
        assert!(es.starts_with("#version 300 es\nprecision highp float;\nprecision highp int;\n"));
        assert!(!es.contains("#version 330 core"));
    }

    #[test]
    fn shader_ops_validation_checks_bounds_and_units() {
        let ops = vec![
            ShaderOp::RegisterShader {
                id: "crt".into(),
                vert: None,
                frag: "out vec4 o; void main() { o = vec4(1.0); }".into(),
            },
            ShaderOp::SetPass {
                id: "p1".into(),
                target: "window_overlay".into(),
                z: 10,
                shader: "crt".into(),
                blend: BlendMode::Alpha,
                depth_test: false,
                uniforms: BTreeMap::from([("u_strength".into(), UniformVal::Float(0.5))]),
                textures: vec![TexBinding {
                    unit: 0,
                    tex: "noise".into(),
                }],
                draw: DrawCall::Fullscreen,
                capture_screen: true,
                feedback: false,
                output_target: Some("bloom_h".into()),
                resolution_scale: 0.5,
                animated: true,
                fps: 60,
                enabled: true,
            },
        ];
        assert!(check_shader_ops(&ops).is_ok());

        let rt_feedback = vec![ShaderOp::SetPass {
            id: "p".into(),
            target: "window_bg".into(),
            z: 0,
            shader: "crt".into(),
            blend: BlendMode::Alpha,
            depth_test: false,
            uniforms: BTreeMap::new(),
            textures: vec![],
            draw: DrawCall::Fullscreen,
            capture_screen: false,
            feedback: true,
            output_target: Some("rt1".into()),
            resolution_scale: 1.0,
            animated: false,
            fps: 60,
            enabled: true,
        }];
        assert!(check_shader_ops(&rt_feedback).is_ok());

        let bad_scale = vec![ShaderOp::SetPass {
            id: "p".into(),
            target: "window_bg".into(),
            z: 0,
            shader: "crt".into(),
            blend: BlendMode::Alpha,
            depth_test: false,
            uniforms: BTreeMap::new(),
            textures: vec![],
            draw: DrawCall::Fullscreen,
            capture_screen: false,
            feedback: false,
            output_target: None,
            resolution_scale: 2.0,
            animated: false,
            fps: 60,
            enabled: true,
        }];
        assert!(check_shader_ops(&bad_scale).is_err());

        let bad_unit = vec![ShaderOp::SetPass {
            id: "p".into(),
            target: "window_bg".into(),
            z: 0,
            shader: "crt".into(),
            blend: BlendMode::Alpha,
            depth_test: false,
            uniforms: BTreeMap::new(),
            textures: vec![TexBinding {
                unit: 7,
                tex: "noise".into(),
            }],
            draw: DrawCall::Fullscreen,
            capture_screen: false,
            feedback: false,
            output_target: None,
            resolution_scale: 1.0,
            animated: false,
            fps: 60,
            enabled: true,
        }];
        assert!(check_shader_ops(&bad_unit).is_err());

        assert!(
            check_layout(&BufferLayout {
                stride: 8,
                attrs: vec![VertexAttr {
                    location: 0,
                    kind: AttrType::Vec3,
                    offset: 0,
                }],
                instanced: false,
            })
            .is_err()
        );
    }
}
