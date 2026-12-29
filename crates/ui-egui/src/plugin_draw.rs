use crate::plugin_assets::PluginAssets;
use crate::plugin_gpu::PluginRenderCtx;
use crate::state::AppState;
use egui::{
    Align2, Color32, FontFamily, FontId, Id, Mesh, Pos2, Rect, Sense, Shape, Stroke, StrokeKind,
    TextureId, Ui, pos2, vec2,
};
use iron_sheets_app_core::modules::PLUGINS;
use iron_sheets_app_core::plugins::abi::color_rgba;
use iron_sheets_app_core::plugins::{
    CoordSpace, DrawCmd, Event, HudAnchor, HudWidget, LayerTarget, PluginHost, UiWidget,
};

fn c32(s: &str) -> Color32 {
    color_rgba(s).map_or(Color32::WHITE, |[r, g, b, a]| {
        Color32::from_rgba_unmultiplied(r, g, b, a)
    })
}

fn map_pos(p: [f32; 2], rect: Rect, space: CoordSpace) -> Pos2 {
    match space {
        CoordSpace::Px => rect.min + vec2(p[0], p[1]),
        CoordSpace::Norm => rect.min + vec2(p[0] * rect.width(), p[1] * rect.height()),
    }
}

fn map_size(w: f32, h: f32, rect: Rect, space: CoordSpace) -> egui::Vec2 {
    match space {
        CoordSpace::Px => vec2(w, h),
        CoordSpace::Norm => vec2(w * rect.width(), h * rect.height()),
    }
}

fn map_scalar(v: f32, rect: Rect, space: CoordSpace) -> f32 {
    match space {
        CoordSpace::Px => v,
        CoordSpace::Norm => v * rect.width().min(rect.height()),
    }
}

fn resolve_font(plugin: &str, size: f32, spec: Option<&str>) -> FontId {
    match spec {
        Some("monospace") => FontId::monospace(size),
        Some("proportional") | None => FontId::proportional(size),
        Some(other) => {
            let fam = if other.starts_with("plugin:") {
                other.to_string()
            } else {
                format!("plugin:{plugin}/{other}")
            };
            FontId::new(size, FontFamily::Name(fam.into()))
        }
    }
}

fn resolve_align(spec: Option<&str>) -> Align2 {
    match spec {
        Some("center") => Align2::CENTER_CENTER,
        Some("right_top") => Align2::RIGHT_TOP,
        Some("right_center") => Align2::RIGHT_CENTER,
        Some("right_bottom") => Align2::RIGHT_BOTTOM,
        Some("left_center") => Align2::LEFT_CENTER,
        Some("left_bottom") => Align2::LEFT_BOTTOM,
        Some("center_top") => Align2::CENTER_TOP,
        Some("center_bottom") => Align2::CENTER_BOTTOM,
        _ => Align2::LEFT_TOP,
    }
}

pub fn paint_layer(
    painter: &egui::Painter,
    rect: Rect,
    target: &LayerTarget,
    host: &PluginHost,
    assets: &PluginAssets,
) {
    let layers = host.draw_layers_for(target);
    if layers.is_empty() {
        return;
    }
    let clip_base = painter.clip_rect().intersect(rect);
    let base_painter = painter.with_clip_rect(clip_base);
    for (plugin, layer) in layers {
        let mut cur = base_painter.clone();
        let sp = layer.space;
        for cmd in &layer.cmds {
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
                    let min = map_pos([*x, *y], rect, sp);
                    let r = Rect::from_min_size(min, map_size(*w, *h, rect, sp));
                    if let Some(f) = fill {
                        cur.rect_filled(r, *rounding, c32(f));
                    }
                    if let Some(s) = stroke {
                        cur.rect_stroke(
                            r,
                            *rounding,
                            Stroke::new((*stroke_w).max(0.5), c32(s)),
                            StrokeKind::Middle,
                        );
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
                    let c = map_pos([*cx, *cy], rect, sp);
                    let rad = map_scalar(*r, rect, sp).max(0.0);
                    if let Some(f) = fill {
                        cur.circle_filled(c, rad, c32(f));
                    }
                    if let Some(s) = stroke {
                        cur.circle_stroke(c, rad, Stroke::new((*stroke_w).max(0.5), c32(s)));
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
                    let a = map_pos([*x1, *y1], rect, sp);
                    let b = map_pos([*x2, *y2], rect, sp);
                    cur.line_segment([a, b], Stroke::new((*width).max(0.5), c32(color)));
                }
                DrawCmd::Polyline {
                    pts,
                    color,
                    width,
                    closed,
                } => {
                    if pts.len() >= 2 {
                        let mapped: Vec<Pos2> = pts.iter().map(|p| map_pos(*p, rect, sp)).collect();
                        let stroke = egui::epaint::PathStroke::new((*width).max(0.5), c32(color));
                        let shape = if *closed {
                            egui::epaint::PathShape::closed_line(mapped, stroke)
                        } else {
                            egui::epaint::PathShape::line(mapped, stroke)
                        };
                        cur.add(Shape::Path(shape));
                    }
                }
                DrawCmd::Polygon {
                    pts,
                    fill,
                    stroke,
                    stroke_w,
                } => {
                    if pts.len() >= 3 {
                        let mapped: Vec<Pos2> = pts.iter().map(|p| map_pos(*p, rect, sp)).collect();
                        let fcol = fill.as_deref().map_or(Color32::TRANSPARENT, c32);
                        let scol = stroke
                            .as_deref()
                            .map_or(Stroke::NONE, |s| Stroke::new((*stroke_w).max(0.5), c32(s)));
                        cur.add(Shape::convex_polygon(mapped, fcol, scol));
                    }
                }
                DrawCmd::CubicBezier { pts, color, width } => {
                    let mapped = [
                        map_pos(pts[0], rect, sp),
                        map_pos(pts[1], rect, sp),
                        map_pos(pts[2], rect, sp),
                        map_pos(pts[3], rect, sp),
                    ];
                    let bez = egui::epaint::CubicBezierShape::from_points_stroke(
                        mapped,
                        false,
                        Color32::TRANSPARENT,
                        Stroke::new((*width).max(0.5), c32(color)),
                    );
                    cur.add(Shape::CubicBezier(bez));
                }
                DrawCmd::Text {
                    x,
                    y,
                    text,
                    size,
                    color,
                    font,
                    align,
                } => {
                    let p = map_pos([*x, *y], rect, sp);
                    let f = resolve_font(plugin, size.clamp(4.0, 200.0), font.as_deref());
                    let a = resolve_align(align.as_deref());
                    cur.text(p, a, text, f, c32(color));
                }
                DrawCmd::Image {
                    tex,
                    x,
                    y,
                    w,
                    h,
                    uv,
                    tint,
                    rounding: _,
                } => {
                    if let Some(handle) = assets.get(plugin, tex).or_else(|| assets.get_by_key(tex))
                    {
                        let min = map_pos([*x, *y], rect, sp);
                        let r = Rect::from_min_size(min, map_size(*w, *h, rect, sp));
                        let uv_rect = uv
                            .map_or(Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), |u| {
                                Rect::from_min_max(pos2(u[0], u[1]), pos2(u[2], u[3]))
                            });
                        let col = tint.as_deref().map_or(Color32::WHITE, c32);
                        cur.image(handle.id(), r, uv_rect, col);
                    }
                }
                DrawCmd::Mesh {
                    verts,
                    uvs,
                    colors,
                    indices,
                    tex,
                } => {
                    if !verts.is_empty() && !indices.is_empty() {
                        let tex_id = tex
                            .as_deref()
                            .and_then(|t| assets.get(plugin, t).or_else(|| assets.get_by_key(t)))
                            .map_or(TextureId::default(), egui::TextureHandle::id);
                        let mut mesh = Mesh::with_texture(tex_id);
                        mesh.vertices = verts
                            .iter()
                            .enumerate()
                            .map(|(i, v)| egui::epaint::Vertex {
                                pos: map_pos(*v, rect, sp),
                                uv: uvs.get(i).map_or(pos2(0.0, 0.0), |u| pos2(u[0], u[1])),
                                color: colors.get(i).map_or(Color32::WHITE, |c| c32(c)),
                            })
                            .collect();
                        mesh.indices = indices.clone();
                        cur.add(Shape::mesh(mesh));
                    }
                }
                DrawCmd::Clip { x, y, w, h } => {
                    let min = map_pos([*x, *y], rect, sp);
                    let r = Rect::from_min_size(min, map_size(*w, *h, rect, sp));
                    cur = base_painter.with_clip_rect(clip_base.intersect(r));
                }
                DrawCmd::ResetClip => {
                    cur = base_painter.clone();
                }
            }
        }
    }
}

pub enum WidgetAct {
    Click {
        surface: String,
        id: String,
    },
    Bool {
        surface: String,
        id: String,
        val: bool,
    },
    Float {
        surface: String,
        id: String,
        val: f32,
    },
    Str {
        surface: String,
        id: String,
        val: String,
    },
    Pointer(Event),
}

pub fn render_widgets(
    ui: &mut Ui,
    plugin: &str,
    surface: &str,
    widgets: &[UiWidget],
    render: PluginRenderCtx<'_>,
    acts: &mut Vec<WidgetAct>,
) {
    for (idx, w) in widgets.iter().enumerate() {
        ui.push_id(("pwidget", plugin, surface, idx), |ui| match w {
            UiWidget::Label { text, color, weak } => {
                let mut rt = egui::RichText::new(text);
                if let Some(c) = color {
                    rt = rt.color(c32(c));
                } else if *weak {
                    rt = rt.weak();
                }
                ui.label(rt);
            }
            UiWidget::Heading { text } => {
                ui.heading(text);
            }
            UiWidget::Button { id, label, enabled } => {
                if ui.add_enabled(*enabled, egui::Button::new(label)).clicked() {
                    acts.push(WidgetAct::Click {
                        surface: surface.to_string(),
                        id: id.clone(),
                    });
                }
            }
            UiWidget::Toggle { id, label, value } => {
                let key = Id::NULL.with(("pw_tog", plugin, surface, id));
                let last_key = Id::NULL.with(("pw_tog_host", plugin, surface, id));
                let last_host: Option<bool> = ui.data(|d| d.get_temp(last_key));
                let mut v = ui.data(|d| d.get_temp(key)).unwrap_or(*value);
                if last_host != Some(*value) {
                    v = *value;
                    ui.data_mut(|d| {
                        d.insert_temp(last_key, *value);
                        d.insert_temp(key, v);
                    });
                }
                if ui.checkbox(&mut v, label).changed() {
                    ui.data_mut(|d| d.insert_temp(key, v));
                    acts.push(WidgetAct::Bool {
                        surface: surface.to_string(),
                        id: id.clone(),
                        val: v,
                    });
                }
            }
            UiWidget::Slider {
                id,
                label,
                value,
                min,
                max,
                step,
            } => {
                let key = Id::NULL.with(("pw_sld", plugin, surface, id));
                let last_key = Id::NULL.with(("pw_sld_host", plugin, surface, id));
                let drag_key = Id::NULL.with(("pw_sld_drag", plugin, surface, id));
                let last_host: Option<f32> = ui.data(|d| d.get_temp(last_key));
                let was_dragged: bool = ui.data(|d| d.get_temp(drag_key)).unwrap_or(false);
                let mut v = ui.data(|d| d.get_temp(key)).unwrap_or(*value);
                if !was_dragged && last_host.is_none_or(|h| (h - *value).abs() > 1e-5) {
                    v = *value;
                    ui.data_mut(|d| {
                        d.insert_temp(last_key, *value);
                        d.insert_temp(key, v);
                    });
                }
                let mut slider = egui::Slider::new(&mut v, *min..=*max)
                    .clamping(egui::SliderClamping::Edits)
                    .text(label);
                if let Some(st) = step {
                    slider = slider.step_by(f64::from(*st));
                }
                let resp = ui.add(slider);
                ui.data_mut(|d| d.insert_temp(drag_key, resp.dragged()));
                if resp.changed() {
                    ui.data_mut(|d| d.insert_temp(key, v));
                    acts.push(WidgetAct::Float {
                        surface: surface.to_string(),
                        id: id.clone(),
                        val: v,
                    });
                }
            }
            UiWidget::Select {
                id,
                label,
                value,
                options,
            } => {
                let mut cur = value.clone();
                ui.horizontal(|ui| {
                    if !label.is_empty() {
                        ui.label(label);
                    }
                    egui::ComboBox::from_id_salt(("pw_sel", plugin, surface, id))
                        .selected_text(&cur)
                        .show_ui(ui, |ui| {
                            for opt in options {
                                if ui.selectable_value(&mut cur, opt.clone(), opt).changed() {
                                    acts.push(WidgetAct::Str {
                                        surface: surface.to_string(),
                                        id: id.clone(),
                                        val: opt.clone(),
                                    });
                                }
                            }
                        });
                });
            }
            UiWidget::TextInput {
                id,
                label,
                value,
                hint,
            } => {
                let key = Id::NULL.with(("pw_txt", plugin, surface, id));
                let last_key = Id::NULL.with(("pw_txt_host", plugin, surface, id));
                let last_host: Option<String> = ui.data(|d| d.get_temp(last_key));
                let mut buf = ui
                    .data(|d| d.get_temp(key))
                    .unwrap_or_else(|| value.clone());
                if last_host.as_ref() != Some(value) {
                    buf = value.clone();
                    ui.data_mut(|d| {
                        d.insert_temp(last_key, value.clone());
                        d.insert_temp(key, buf.clone());
                    });
                }
                ui.horizontal(|ui| {
                    if !label.is_empty() {
                        ui.label(label);
                    }
                    let mut ed = egui::TextEdit::singleline(&mut buf);
                    if let Some(h) = hint {
                        ed = ed.hint_text(h);
                    }
                    if ui.add(ed).changed() {
                        ui.data_mut(|d| d.insert_temp(key, buf.clone()));
                        acts.push(WidgetAct::Str {
                            surface: surface.to_string(),
                            id: id.clone(),
                            val: buf,
                        });
                    }
                });
            }
            UiWidget::ColorPicker { id, label, value } => {
                let mut c = c32(value);
                ui.horizontal(|ui| {
                    if !label.is_empty() {
                        ui.label(label);
                    }
                    if egui::color_picker::color_edit_button_srgba(
                        ui,
                        &mut c,
                        egui::color_picker::Alpha::OnlyBlend,
                    )
                    .changed()
                    {
                        let [r, g, b, a] = c.to_array();
                        acts.push(WidgetAct::Str {
                            surface: surface.to_string(),
                            id: id.clone(),
                            val: format!("#{r:02x}{g:02x}{b:02x}{a:02x}"),
                        });
                    }
                });
            }
            UiWidget::Progress { fraction, text } => {
                let mut bar = egui::ProgressBar::new(fraction.clamp(0.0, 1.0));
                if let Some(t) = text {
                    bar = bar.text(t);
                }
                ui.add(bar);
            }
            UiWidget::Sparkline {
                values,
                color,
                height,
            } => {
                let h = height.clamp(8.0, 160.0);
                let w = ui.available_width().max(32.0);
                let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
                if values.len() >= 2 {
                    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
                    for &v in values {
                        lo = lo.min(v);
                        hi = hi.max(v);
                    }
                    let span = (hi - lo).max(1e-5);
                    let pts: Vec<Pos2> = values
                        .iter()
                        .enumerate()
                        .map(|(i, &v)| {
                            let tx = i as f32 / (values.len() - 1) as f32;
                            let ty = 1.0 - (v - lo) / span;
                            pos2(
                                rect.left() + tx * rect.width(),
                                rect.top() + 2.0 + ty * (rect.height() - 4.0),
                            )
                        })
                        .collect();
                    let col = color
                        .as_deref()
                        .map_or_else(|| ui.visuals().selection.stroke.color, c32);
                    ui.painter().add(Shape::Path(egui::epaint::PathShape::line(
                        pts,
                        egui::epaint::PathStroke::new(1.5, col),
                    )));
                }
            }
            UiWidget::Canvas {
                id,
                width,
                height,
                layer,
            } => {
                let w = width.unwrap_or_else(|| ui.available_width()).max(32.0);
                let h = height.unwrap_or(160.0).max(32.0);
                let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click_and_drag());
                let painter = ui.painter_at(rect);
                let target = LayerTarget::Pane(layer.clone());
                crate::plugin_gpu::paint_layer(&painter, rect, &target, render);
                paint_layer(&painter, rect, &target, render.host, render.assets);
                collect_canvas_pointer(ui, id, rect, &resp, acts);
            }
            UiWidget::Separator => {
                ui.separator();
            }
            UiWidget::Row { children } => {
                ui.horizontal(|ui| render_widgets(ui, plugin, surface, children, render, acts));
            }
            UiWidget::Column { children } => {
                ui.vertical(|ui| render_widgets(ui, plugin, surface, children, render, acts));
            }
        });
    }
}

pub fn collect_canvas_pointer(
    ui: &Ui,
    pane_id: &str,
    rect: Rect,
    resp: &egui::Response,
    acts: &mut Vec<WidgetAct>,
) {
    let norm = |p: Pos2| {
        [
            ((p.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0),
            ((p.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0),
        ]
    };
    if resp.clicked()
        && let Some(p) = resp.interact_pointer_pos()
    {
        acts.push(WidgetAct::Pointer(Event::Pointer {
            kind: "click".to_string(),
            pos: [p.x, p.y],
            delta: [0.0, 0.0],
            button: Some("primary".to_string()),
            pane: Some(pane_id.to_string()),
            norm: Some(norm(p)),
        }));
    }
    if resp.dragged()
        && let Some(p) = resp.interact_pointer_pos()
    {
        let d = resp.drag_delta();
        let button = if resp.dragged_by(egui::PointerButton::Secondary) {
            "secondary"
        } else if resp.dragged_by(egui::PointerButton::Middle) {
            "middle"
        } else if ui.input(|i| i.modifiers.shift) {
            "primary_shift"
        } else {
            "primary"
        };
        acts.push(WidgetAct::Pointer(Event::Pointer {
            kind: "drag".to_string(),
            pos: [p.x, p.y],
            delta: [d.x, d.y],
            button: Some(button.to_string()),
            pane: Some(pane_id.to_string()),
            norm: Some(norm(p)),
        }));
    }
    if resp.hovered() {
        let delta = ui.input(|i| i.smooth_scroll_delta);
        if delta != egui::Vec2::ZERO
            && let Some(p) = ui.ctx().pointer_latest_pos()
        {
            acts.push(WidgetAct::Pointer(Event::Pointer {
                kind: "scroll".to_string(),
                pos: [p.x, p.y],
                delta: [delta.x, delta.y],
                button: None,
                pane: Some(pane_id.to_string()),
                norm: Some(norm(p)),
            }));
        }
    }
}

pub fn dispatch_acts(host: &mut PluginHost, plugin: &str, acts: Vec<WidgetAct>) {
    for act in acts {
        match act {
            WidgetAct::Click { surface, id } => host.send_widget_click(plugin, &surface, &id),
            WidgetAct::Bool { surface, id, val } => {
                host.send_widget_bool(plugin, &surface, &id, val);
            }
            WidgetAct::Float { surface, id, val } => {
                host.send_widget_f32(plugin, &surface, &id, val);
            }
            WidgetAct::Str { surface, id, val } => {
                host.send_widget_string(plugin, &surface, &id, &val);
            }
            WidgetAct::Pointer(ev) => host.send_input_event(ev),
        }
    }
}

pub(crate) fn window_overlay_layer() -> egui::LayerId {
    let id = Id::NULL.with("plugin_window_overlay");
    egui::LayerId::new(egui::Order::Foreground, id)
}

fn hud_pos(
    anchor: HudAnchor,
    offset: [f32; 2],
    screen: Rect,
    caret: Option<[f32; 4]>,
) -> (Pos2, Align2) {
    let off = vec2(offset[0], offset[1]);
    let pad = 12.0;
    match anchor {
        HudAnchor::TopLeft => (screen.left_top() + vec2(pad, pad) + off, Align2::LEFT_TOP),
        HudAnchor::TopRight => (
            screen.right_top() + vec2(-pad, pad) + off,
            Align2::RIGHT_TOP,
        ),
        HudAnchor::BottomLeft => (
            screen.left_bottom() + vec2(pad, -pad) + off,
            Align2::LEFT_BOTTOM,
        ),
        HudAnchor::BottomRight => (
            screen.right_bottom() + vec2(-pad, -pad) + off,
            Align2::RIGHT_BOTTOM,
        ),
        HudAnchor::Center => (screen.center() + off, Align2::CENTER_CENTER),
        HudAnchor::Caret => match caret {
            Some(c) => (pos2(c[0], c[1] + c[3] + 4.0) + off, Align2::LEFT_TOP),
            None => (
                screen.right_top() + vec2(-pad, pad) + off,
                Align2::RIGHT_TOP,
            ),
        },
    }
}

pub fn show_huds(ctx: &egui::Context, state: &mut AppState) {
    let huds: Vec<(String, HudWidget)> = {
        let Some(host) = state.modules.get::<PluginHost>(PLUGINS) else {
            return;
        };
        let list = host.huds();
        if list.is_empty() {
            return;
        }
        list.into_iter()
            .map(|(p, h)| (p.to_string(), h.clone()))
            .collect()
    };
    let screen = ctx.content_rect();
    let caret = crate::plugin_decos::caret(state, ctx.cumulative_pass_nr());
    let mut dispatched: Vec<(String, Vec<WidgetAct>)> = Vec::new();
    {
        let Some(host) = state.modules.get::<PluginHost>(PLUGINS) else {
            return;
        };
        let render = PluginRenderCtx {
            host,
            assets: &state.ui.plugin_assets,
            gpu: &state.ui.plugin_gpu,
            frame: &state.ui.gpu_frame,
        };
        for (plugin, hud) in &huds {
            let (pos, pivot) = hud_pos(hud.anchor, hud.offset, screen, caret);
            let mut acts = Vec::new();
            let area = egui::Area::new(Id::NULL.with(("plugin_hud", plugin, &hud.id)))
                .order(egui::Order::Foreground)
                .interactable(hud.interactive)
                .pivot(pivot)
                .fixed_pos(pos);
            let shown = area.show(ctx, |ui| {
                let frame = egui::Frame::window(ui.style())
                    .fill(ui.visuals().window_fill.gamma_multiply(0.92));
                frame.show(ui, |ui| {
                    if let Some(w) = hud.width {
                        ui.set_width(w.clamp(80.0, 800.0));
                    } else {
                        ui.set_max_width(ui.spacing().tooltip_width);
                    }
                    if let Some(title) = &hud.title {
                        ui.strong(title);
                        ui.separator();
                    }
                    let surf = format!("hud:{}", hud.id);
                    render_widgets(ui, plugin, &surf, &hud.widgets, render, &mut acts);
                });
            });
            if hud.interactive {
                ctx.set_sublayer(window_overlay_layer(), shown.response.layer_id);
            }
            if !acts.is_empty() {
                dispatched.push((plugin.clone(), acts));
            }
        }
    }
    if let Some(host) = state.modules.get_mut::<PluginHost>(PLUGINS) {
        for (plugin, acts) in dispatched {
            dispatch_acts(host, &plugin, acts);
        }
    }
}
