use super::abi::color_rgba;
use serde::{Deserialize, Serialize};

pub const MAX_LAYERS_PER_PLUGIN: usize = 16;
pub const MAX_DRAW_CMDS_PER_LAYER: usize = 4_096;
pub const MAX_DRAW_CMDS_TOTAL: usize = 16_384;
pub const MAX_POLY_PTS: usize = 2_048;
pub const MAX_MESH_VERTS: usize = 8_192;
pub const MAX_MESH_INDICES: usize = 24_576;
pub const MAX_TEXT_DRAW_LEN: usize = 1_024;
pub const MAX_STATUS_ITEMS: usize = 8;
pub const MAX_TOOLBAR_BUTTONS: usize = 8;
pub const MAX_CTX_MENU_ITEMS: usize = 16;
pub const MAX_HUDS: usize = 4;
pub const MAX_WIDGET_DEPTH: usize = 4;
pub const MAX_WIDGETS: usize = 256;
pub const MAX_SPARKLINE_PTS: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LayerTarget {
    WindowBg,
    EditorUnderlay,
    EditorOverlay,
    PreviewUnderlay,
    PreviewOverlay,
    WindowOverlay,
    Pane(String),
}

impl LayerTarget {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "window_bg" => Ok(Self::WindowBg),
            "editor_underlay" => Ok(Self::EditorUnderlay),
            "editor_overlay" => Ok(Self::EditorOverlay),
            "preview_underlay" => Ok(Self::PreviewUnderlay),
            "preview_overlay" => Ok(Self::PreviewOverlay),
            "window_overlay" => Ok(Self::WindowOverlay),
            other => {
                if let Some(id) = other.strip_prefix("pane:")
                    && !id.is_empty()
                    && id.len() <= 64
                    && !id.chars().any(char::is_control)
                {
                    Ok(Self::Pane(id.to_string()))
                } else {
                    Err(format!("unknown layer target {other:?}"))
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoordSpace {
    #[default]
    Px,
    Norm,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LayerPatch {
    pub id: String,
    pub target: String,
    pub z: i32,
    pub space: CoordSpace,
    pub clear: bool,
    pub cmds: Vec<DrawCmd>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum DrawCmd {
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        #[serde(default)]
        fill: Option<String>,
        #[serde(default)]
        stroke: Option<String>,
        #[serde(default)]
        stroke_w: f32,
        #[serde(default)]
        rounding: f32,
    },
    Circle {
        cx: f32,
        cy: f32,
        r: f32,
        #[serde(default)]
        fill: Option<String>,
        #[serde(default)]
        stroke: Option<String>,
        #[serde(default)]
        stroke_w: f32,
    },
    Line {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        color: String,
        #[serde(default = "default_one")]
        width: f32,
    },
    Polyline {
        pts: Vec<[f32; 2]>,
        color: String,
        #[serde(default = "default_one")]
        width: f32,
        #[serde(default)]
        closed: bool,
    },
    Polygon {
        pts: Vec<[f32; 2]>,
        #[serde(default)]
        fill: Option<String>,
        #[serde(default)]
        stroke: Option<String>,
        #[serde(default)]
        stroke_w: f32,
    },
    CubicBezier {
        pts: [[f32; 2]; 4],
        color: String,
        #[serde(default = "default_one")]
        width: f32,
    },
    Text {
        x: f32,
        y: f32,
        text: String,
        #[serde(default = "default_font_size")]
        size: f32,
        color: String,
        #[serde(default)]
        font: Option<String>,
        #[serde(default)]
        align: Option<String>,
    },
    Image {
        tex: String,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        #[serde(default)]
        uv: Option<[f32; 4]>,
        #[serde(default)]
        tint: Option<String>,
        #[serde(default)]
        rounding: f32,
    },
    Mesh {
        verts: Vec<[f32; 2]>,
        #[serde(default)]
        uvs: Vec<[f32; 2]>,
        #[serde(default)]
        colors: Vec<String>,
        indices: Vec<u32>,
        #[serde(default)]
        tex: Option<String>,
    },
    Clip {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    },
    ResetClip,
}

fn default_one() -> f32 {
    1.0
}

fn default_font_size() -> f32 {
    14.0
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusSide {
    #[default]
    Left,
    Right,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatusItem {
    pub id: String,
    pub text: String,
    pub tooltip: Option<String>,
    pub side: StatusSide,
    pub priority: i32,
    pub color: Option<String>,
    pub cmd: Option<String>,
    pub arg: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolbarLocation {
    #[default]
    MenuBar,
    TabBar,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolbarButton {
    pub id: String,
    pub label: String,
    pub icon: Option<String>,
    pub tooltip: Option<String>,
    pub location: ToolbarLocation,
    pub active: bool,
    pub cmd: String,
    pub arg: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ContextMenuItem {
    pub id: String,
    pub label: String,
    pub target: String,
    pub when_selection: bool,
    pub cmd: String,
    pub arg: String,
}

impl ContextMenuItem {
    pub fn shown_on(&self, surface: super::abi::Surface) -> bool {
        match self.target.as_str() {
            "" | "editor" => surface != super::abi::Surface::Preview,
            "all" => true,
            t => t == surface.name(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HudAnchor {
    #[default]
    TopRight,
    TopLeft,
    BottomLeft,
    BottomRight,
    Center,
    Caret,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HudWidget {
    pub id: String,
    pub anchor: HudAnchor,
    pub offset: [f32; 2],
    pub width: Option<f32>,
    pub title: Option<String>,
    pub interactive: bool,
    pub widgets: Vec<UiWidget>,
    pub clear: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UiWidget {
    Label {
        text: String,
        #[serde(default)]
        color: Option<String>,
        #[serde(default)]
        weak: bool,
    },
    Heading {
        text: String,
    },
    Button {
        id: String,
        label: String,
        #[serde(default = "default_true")]
        enabled: bool,
    },
    Toggle {
        id: String,
        label: String,
        value: bool,
    },
    Slider {
        id: String,
        label: String,
        value: f32,
        min: f32,
        max: f32,
        #[serde(default)]
        step: Option<f32>,
    },
    Select {
        id: String,
        label: String,
        value: String,
        options: Vec<String>,
    },
    TextInput {
        id: String,
        label: String,
        value: String,
        #[serde(default)]
        hint: Option<String>,
    },
    ColorPicker {
        id: String,
        label: String,
        value: String,
    },
    Progress {
        fraction: f32,
        #[serde(default)]
        text: Option<String>,
    },
    Sparkline {
        values: Vec<f32>,
        #[serde(default)]
        color: Option<String>,
        #[serde(default = "default_spark_h")]
        height: f32,
    },
    Canvas {
        id: String,
        #[serde(default)]
        width: Option<f32>,
        #[serde(default)]
        height: Option<f32>,
        layer: String,
    },
    Separator,
    Row {
        children: Vec<UiWidget>,
    },
    Column {
        children: Vec<UiWidget>,
    },
}

fn default_true() -> bool {
    true
}

fn default_spark_h() -> f32 {
    28.0
}

fn check_col(s: &str) -> Result<(), String> {
    if color_rgba(s).is_some() {
        Ok(())
    } else {
        Err(format!(
            "invalid colour {s:?}; expected #rrggbb or #rrggbbaa"
        ))
    }
}

fn check_f32s(vals: &[f32]) -> Result<(), String> {
    if vals.iter().all(|v| v.is_finite()) {
        Ok(())
    } else {
        Err("non-finite float in draw command".to_string())
    }
}

pub fn check_draw_layers(layers: &[LayerPatch]) -> Result<(), String> {
    if layers.len() > MAX_LAYERS_PER_PLUGIN {
        return Err(format!(
            "{} draw layers exceed limit {MAX_LAYERS_PER_PLUGIN}",
            layers.len()
        ));
    }
    let mut total = 0usize;
    for l in layers {
        if l.id.is_empty() || l.id.len() > 64 || l.id.chars().any(char::is_control) {
            return Err(format!("invalid draw layer id {:?}", l.id));
        }
        if !l.clear || !l.target.is_empty() {
            LayerTarget::parse(&l.target)?;
        }
        if l.cmds.len() > MAX_DRAW_CMDS_PER_LAYER {
            return Err(format!(
                "layer {:?} has {} cmds, limit is {MAX_DRAW_CMDS_PER_LAYER}",
                l.id,
                l.cmds.len()
            ));
        }
        total += l.cmds.len();
        if total > MAX_DRAW_CMDS_TOTAL {
            return Err(format!("total draw cmds exceed {MAX_DRAW_CMDS_TOTAL}"));
        }
        for cmd in &l.cmds {
            check_draw_cmd(cmd)?;
        }
    }
    Ok(())
}

fn check_draw_cmd(cmd: &DrawCmd) -> Result<(), String> {
    match cmd {
        DrawCmd::Rect {
            x,
            y,
            w,
            h,
            fill,
            stroke,
            stroke_w,
            rounding,
        } => {
            check_f32s(&[*x, *y, *w, *h, *stroke_w, *rounding])?;
            if let Some(c) = fill {
                check_col(c)?;
            }
            if let Some(c) = stroke {
                check_col(c)?;
            }
        }
        DrawCmd::Circle {
            cx,
            cy,
            r,
            fill,
            stroke,
            stroke_w,
        } => {
            check_f32s(&[*cx, *cy, *r, *stroke_w])?;
            if let Some(c) = fill {
                check_col(c)?;
            }
            if let Some(c) = stroke {
                check_col(c)?;
            }
        }
        DrawCmd::Line {
            x1,
            y1,
            x2,
            y2,
            color,
            width,
        } => {
            check_f32s(&[*x1, *y1, *x2, *y2, *width])?;
            check_col(color)?;
        }
        DrawCmd::Polyline {
            pts, color, width, ..
        } => {
            if pts.len() > MAX_POLY_PTS {
                return Err(format!("polyline exceeds {MAX_POLY_PTS} points"));
            }
            check_f32s(&[*width])?;
            for p in pts {
                check_f32s(p)?;
            }
            check_col(color)?;
        }
        DrawCmd::Polygon {
            pts,
            fill,
            stroke,
            stroke_w,
        } => {
            if pts.len() > MAX_POLY_PTS {
                return Err(format!("polygon exceeds {MAX_POLY_PTS} points"));
            }
            check_f32s(&[*stroke_w])?;
            for p in pts {
                check_f32s(p)?;
            }
            if let Some(c) = fill {
                check_col(c)?;
            }
            if let Some(c) = stroke {
                check_col(c)?;
            }
        }
        DrawCmd::CubicBezier { pts, color, width } => {
            check_f32s(&[*width])?;
            for p in pts {
                check_f32s(p)?;
            }
            check_col(color)?;
        }
        DrawCmd::Text {
            x,
            y,
            text,
            size,
            color,
            ..
        } => {
            check_f32s(&[*x, *y, *size])?;
            if text.chars().count() > MAX_TEXT_DRAW_LEN {
                return Err(format!("draw text exceeds {MAX_TEXT_DRAW_LEN} characters"));
            }
            check_col(color)?;
        }
        DrawCmd::Image {
            tex,
            x,
            y,
            w,
            h,
            uv,
            tint,
            rounding,
        } => {
            if tex.is_empty() || tex.len() > 128 {
                return Err("draw image tex id must be 1..=128 chars".to_string());
            }
            check_f32s(&[*x, *y, *w, *h, *rounding])?;
            if let Some(uv) = uv {
                check_f32s(uv)?;
            }
            if let Some(c) = tint {
                check_col(c)?;
            }
        }
        DrawCmd::Mesh {
            verts,
            uvs,
            colors,
            indices,
            ..
        } => {
            if verts.len() > MAX_MESH_VERTS {
                return Err(format!("mesh verts exceed {MAX_MESH_VERTS}"));
            }
            if indices.len() > MAX_MESH_INDICES || !indices.len().is_multiple_of(3) {
                return Err("mesh indices must be <= 24576 and a multiple of 3".to_string());
            }
            if !uvs.is_empty() && uvs.len() != verts.len() {
                return Err("mesh uvs length must be 0 or match verts".to_string());
            }
            if !colors.is_empty() && colors.len() != verts.len() {
                return Err("mesh colors length must be 0 or match verts".to_string());
            }
            for v in verts {
                check_f32s(v)?;
            }
            for uv in uvs {
                check_f32s(uv)?;
            }
            for c in colors {
                check_col(c)?;
            }
            let n = verts.len() as u32;
            if let Some(&bad) = indices.iter().find(|&&i| i >= n) {
                return Err(format!("mesh index {bad} out of bounds ({n} verts)"));
            }
        }
        DrawCmd::Clip { x, y, w, h } => check_f32s(&[*x, *y, *w, *h])?,
        DrawCmd::ResetClip => {}
    }
    Ok(())
}

pub fn check_status_items(items: &[StatusItem]) -> Result<(), String> {
    if items.len() > MAX_STATUS_ITEMS {
        return Err(format!("status_items exceed limit {MAX_STATUS_ITEMS}"));
    }
    for it in items {
        if it.id.is_empty() || it.id.len() > 64 {
            return Err("status item id must be 1..=64 chars".to_string());
        }
        if it.text.chars().count() > 120 {
            return Err("status item text exceeds 120 chars".to_string());
        }
        if let Some(c) = &it.color {
            check_col(c)?;
        }
    }
    Ok(())
}

pub fn check_toolbar_buttons(items: &[ToolbarButton]) -> Result<(), String> {
    if items.len() > MAX_TOOLBAR_BUTTONS {
        return Err(format!(
            "toolbar_buttons exceed limit {MAX_TOOLBAR_BUTTONS}"
        ));
    }
    for it in items {
        if it.id.is_empty()
            || it.id.len() > 64
            || it.label.chars().count() > 64
            || it.cmd.is_empty()
        {
            return Err("invalid toolbar button".to_string());
        }
    }
    Ok(())
}

pub fn check_context_menu(items: &[ContextMenuItem]) -> Result<(), String> {
    if items.len() > MAX_CTX_MENU_ITEMS {
        return Err(format!("context_menu exceeds limit {MAX_CTX_MENU_ITEMS}"));
    }
    for it in items {
        if it.id.is_empty()
            || it.id.len() > 64
            || it.label.chars().count() > 80
            || it.cmd.is_empty()
        {
            return Err("invalid context menu item".to_string());
        }
        if !matches!(
            it.target.as_str(),
            "" | "editor" | "all" | "source" | "live" | "preview"
        ) {
            return Err(format!("invalid context menu target {:?}", it.target));
        }
    }
    Ok(())
}

pub fn check_huds(huds: &[HudWidget]) -> Result<(), String> {
    if huds.len() > MAX_HUDS {
        return Err(format!("huds exceed limit {MAX_HUDS}"));
    }
    for h in huds {
        if h.id.is_empty() || h.id.len() > 64 {
            return Err("hud id must be 1..=64 chars".to_string());
        }
        check_f32s(&h.offset)?;
        if let Some(w) = h.width {
            check_f32s(&[w])?;
        }
        let mut count = 0usize;
        check_widgets(&h.widgets, 1, &mut count)?;
    }
    Ok(())
}

pub fn check_widgets(widgets: &[UiWidget], depth: usize, count: &mut usize) -> Result<(), String> {
    if depth > MAX_WIDGET_DEPTH {
        return Err(format!(
            "widget nesting exceeds max depth {MAX_WIDGET_DEPTH}"
        ));
    }
    for w in widgets {
        *count += 1;
        if *count > MAX_WIDGETS {
            return Err(format!("widget tree exceeds max {MAX_WIDGETS} widgets"));
        }
        match w {
            UiWidget::Label { text, color, .. } => {
                if text.chars().count() > MAX_TEXT_DRAW_LEN {
                    return Err("widget label text exceeds limit".to_string());
                }
                if let Some(c) = color {
                    check_col(c)?;
                }
            }
            UiWidget::Heading { text } => {
                if text.chars().count() > 200 {
                    return Err("widget heading exceeds 200 chars".to_string());
                }
            }
            UiWidget::Button { id, label, .. } => {
                if id.is_empty() || id.len() > 64 || label.chars().count() > 120 {
                    return Err("invalid widget button".to_string());
                }
            }
            UiWidget::Toggle { id, label, .. } => {
                if id.is_empty() || id.len() > 64 || label.chars().count() > 120 {
                    return Err("invalid widget toggle".to_string());
                }
            }
            UiWidget::Slider {
                id,
                value,
                min,
                max,
                step,
                ..
            } => {
                if id.is_empty() || id.len() > 64 {
                    return Err("invalid widget slider id".to_string());
                }
                check_f32s(&[*value, *min, *max])?;
                if *min >= *max || step.is_some_and(|s| !s.is_finite() || s <= 0.0) {
                    return Err("invalid widget slider range".to_string());
                }
            }
            UiWidget::Select { id, options, .. } => {
                if id.is_empty() || id.len() > 64 || options.len() > 64 {
                    return Err("invalid widget select".to_string());
                }
            }
            UiWidget::TextInput { id, value, .. } => {
                if id.is_empty() || id.len() > 64 || value.len() > 4_096 {
                    return Err("invalid widget text_input".to_string());
                }
            }
            UiWidget::ColorPicker { id, value, .. } => {
                if id.is_empty() || id.len() > 64 {
                    return Err("invalid widget color_picker id".to_string());
                }
                check_col(value)?;
            }
            UiWidget::Progress { fraction, .. } => check_f32s(&[*fraction])?,
            UiWidget::Sparkline {
                values,
                color,
                height,
            } => {
                if values.len() > MAX_SPARKLINE_PTS {
                    return Err("sparkline exceeds 512 points".to_string());
                }
                check_f32s(values)?;
                check_f32s(&[*height])?;
                if let Some(c) = color {
                    check_col(c)?;
                }
            }
            UiWidget::Canvas {
                id,
                width,
                height,
                layer,
            } => {
                if id.is_empty() || id.len() > 64 || layer.is_empty() || layer.len() > 64 {
                    return Err("invalid widget canvas".to_string());
                }
                if let Some(w) = width {
                    check_f32s(&[*w])?;
                }
                if let Some(h) = height {
                    check_f32s(&[*h])?;
                }
            }
            UiWidget::Separator => {}
            UiWidget::Row { children } | UiWidget::Column { children } => {
                check_widgets(children, depth + 1, count)?;
            }
        }
    }
    Ok(())
}
