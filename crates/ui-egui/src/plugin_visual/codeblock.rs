use egui::{Align2, Color32, CornerRadius, FontId, Id, Mesh, Rect, Response, Sense, Stroke, StrokeKind, pos2, vec2};
use iron_sheets_app_core::plugins::{CodeBlockStyle, ResolvedCodeBlockFx};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodeBlockPalette {
    pub bg: Color32,
    pub primary: Color32,
    pub secondary: Color32,
    pub badge_bg: Color32,
}

impl CodeBlockPalette {
    pub fn for_style(
        style: CodeBlockStyle,
        theme_bg: Color32,
        theme_accent: Color32,
        theme_secondary: Color32,
        dark: bool,
    ) -> Self {
        match style {
            CodeBlockStyle::Holo => Self {
                bg: if dark {
                    Color32::from_rgba_unmultiplied(0, 3, 26, 232)
                } else {
                    theme_bg
                },
                primary: Color32::from_rgb(69, 208, 255),
                secondary: Color32::from_rgb(119, 110, 255),
                badge_bg: Color32::from_rgba_unmultiplied(8, 18, 56, 220),
            },
            CodeBlockStyle::Ember => Self {
                bg: if dark {
                    Color32::from_rgba_unmultiplied(26, 14, 0, 232)
                } else {
                    theme_bg
                },
                primary: Color32::from_rgb(255, 176, 0),
                secondary: Color32::from_rgb(255, 83, 15),
                badge_bg: Color32::from_rgba_unmultiplied(45, 22, 0, 220),
            },
            CodeBlockStyle::Cyberpunk => Self {
                bg: if dark {
                    Color32::from_rgba_unmultiplied(8, 18, 12, 232)
                } else {
                    theme_bg
                },
                primary: Color32::from_rgb(0, 255, 127),
                secondary: Color32::from_rgb(51, 255, 102),
                badge_bg: Color32::from_rgba_unmultiplied(11, 33, 20, 220),
            },
            CodeBlockStyle::Theme => Self {
                bg: theme_bg,
                primary: theme_accent,
                secondary: theme_secondary,
                badge_bg: theme_bg.lerp_to_gamma(
                    if dark {
                        Color32::BLACK
                    } else {
                        Color32::WHITE
                    },
                    0.28,
                ),
            },
        }
    }
}

pub fn flicker_factor(now_s: f64, enabled: bool) -> f32 {
    if !enabled {
        return 1.0;
    }
    let phase = (now_s % 8.0) as f32 / 8.0;
    let glitch = if (0.975..0.978).contains(&phase) {
        0.78
    } else if (0.978..0.985).contains(&phase) {
        1.14
    } else {
        0.96
    };
    let shimmer = 0.96 + 0.04 * (now_s * std::f64::consts::TAU / 0.15).sin() as f32;
    (glitch * shimmer).clamp(0.72, 1.15)
}

pub fn request_fx_repaint(ui: &egui::Ui, fx: ResolvedCodeBlockFx, hovered: bool, animations: bool) {
    if !animations {
        return;
    }
    let anim_hover = hovered && (fx.hover_scan || fx.border_glow);
    if anim_hover || fx.flicker {
        ui.ctx().request_repaint_after(Duration::from_millis(33));
    }
}

pub fn paint_frame_bg(
    ui: &egui::Ui,
    rect: Rect,
    fx: ResolvedCodeBlockFx,
    pal: CodeBlockPalette,
    animations: bool,
    hovered: bool,
) {
    let now_s = ui.ctx().input(|i| i.time);
    let flick = flicker_factor(now_s, fx.flicker && animations);
    let fill = pal.bg.gamma_multiply(if hovered { 1.0 } else { flick.min(1.0) });
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);

    if hovered && fx.hover_scan {
        paint_hover_scan(ui, rect, pal, animations, now_s);
    }

    paint_frame_border(ui, rect, fx, pal, animations, hovered, now_s);
    request_fx_repaint(ui, fx, hovered, animations);
}

fn paint_hover_scan(
    ui: &egui::Ui,
    rect: Rect,
    pal: CodeBlockPalette,
    animations: bool,
    now_s: f64,
) {
    let inner = rect.shrink(2.0);
    if inner.width() < 4.0 || inner.height() < 4.0 {
        return;
    }
    let phase = if animations {
        ((now_s * 0.25 + 0.35) % 1.0) as f32
    } else {
        0.42
    };
    let h = inner.height();
    let beam_y = inner.top() + h * phase;
    let trail_top = (beam_y - h * 0.22).max(inner.top());
    let trail_bot = (beam_y + h * 0.06).min(inner.bottom());

    let mut mesh = Mesh::default();
    let add_band = |mesh: &mut Mesh, y0: f32, y1: f32, c0: Color32, c1: Color32| {
        if y1 <= y0 + 0.25 {
            return;
        }
        let i0 = mesh.vertices.len() as u32;
        mesh.colored_vertex(pos2(inner.left(), y0), c0);
        mesh.colored_vertex(pos2(inner.right(), y0), c0);
        mesh.colored_vertex(pos2(inner.right(), y1), c1);
        mesh.colored_vertex(pos2(inner.left(), y1), c1);
        mesh.add_triangle(i0, i0 + 1, i0 + 2);
        mesh.add_triangle(i0, i0 + 2, i0 + 3);
    };

    let c_clear = Color32::TRANSPARENT;
    let c_trail = pal.secondary.gamma_multiply(0.14);
    let c_beam = pal.primary.gamma_multiply(0.36);
    add_band(&mut mesh, trail_top, (beam_y - 1.5).max(trail_top), c_clear, c_trail);
    add_band(
        &mut mesh,
        (beam_y - 1.5).max(inner.top()),
        (beam_y + 1.5).min(inner.bottom()),
        c_beam,
        c_beam,
    );
    add_band(&mut mesh, (beam_y + 1.5).min(trail_bot), trail_bot, c_trail, c_clear);

    if !mesh.indices.is_empty() {
        ui.painter_at(inner).add(egui::Shape::mesh(mesh));
    }
}

fn paint_frame_border(
    ui: &egui::Ui,
    rect: Rect,
    fx: ResolvedCodeBlockFx,
    pal: CodeBlockPalette,
    animations: bool,
    hovered: bool,
    now_s: f64,
) {
    let painter = ui.painter();
    if hovered && fx.border_glow {
        let pulse = if animations {
            0.55 + 0.45 * (now_s * 1.6).sin().abs() as f32
        } else {
            0.8
        };
        for step in 0..4u8 {
            let inset = 1.0 + f32::from(step) * 2.5;
            let r = rect.shrink(inset);
            if r.width() <= 4.0 || r.height() <= 4.0 {
                break;
            }
            let alpha = (0.24 - f32::from(step) * 0.055).max(0.02) * pulse;
            painter.rect_stroke(
                r,
                CornerRadius::same(8u8.saturating_sub(step)),
                Stroke::new(2.0, pal.secondary.gamma_multiply(alpha)),
                StrokeKind::Inside,
            );
        }
    }
    let border_alpha = if hovered { 0.74 } else { 0.24 };
    painter.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(2.0, pal.primary.gamma_multiply(border_alpha)),
        StrokeKind::Inside,
    );
}

pub fn paint_lang_badge(
    painter: &egui::Painter,
    rect: Rect,
    lang: &str,
    pal: CodeBlockPalette,
    right_inset: f32,
) -> f32 {
    let text = if lang.trim().is_empty() {
        "CODE".to_string()
    } else {
        lang.trim().to_ascii_uppercase()
    };
    let font = FontId::monospace(10.0);
    let g = painter.layout_no_wrap(text, font, pal.primary);
    let w = (g.size().x + 12.0).max(32.0);
    let h = 18.0;
    let badge = Rect::from_min_size(
        pos2((rect.right() - right_inset - w).max(rect.left() + 4.0), rect.top() + 4.0),
        vec2(w, h),
    );
    painter.rect(
        badge,
        CornerRadius::same(6),
        pal.badge_bg,
        Stroke::new(1.0, pal.secondary.gamma_multiply(0.55)),
        StrokeKind::Inside,
    );
    painter.galley(
        pos2(badge.center().x - g.size().x * 0.5, badge.center().y - g.size().y * 0.5),
        g,
        pal.primary,
    );
    w + 6.0
}

pub fn paint_copy_button(
    ui: &mut egui::Ui,
    rect: Rect,
    id: Id,
    just_copied: bool,
    pal: CodeBlockPalette,
    label_copy: &str,
    label_copied: &str,
) -> (f32, Response) {
    let label = if just_copied {
        label_copied
    } else {
        label_copy
    };
    let font = FontId::monospace(10.0);
    let g = ui.painter().layout_no_wrap(label.to_ascii_uppercase(), font, pal.primary);
    let w = (g.size().x + 14.0).max(40.0);
    let r = Rect::from_min_size(
        pos2((rect.right() - 6.0 - w).max(rect.left() + 4.0), rect.top() + 4.0),
        vec2(w, 18.0),
    );
    let rs = ui.interact(r, id, Sense::click());
    if rs.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let fill = if just_copied || rs.hovered() {
        pal.primary.gamma_multiply(0.22)
    } else {
        pal.badge_bg
    };
    let border = if just_copied || rs.hovered() {
        pal.primary
    } else {
        pal.primary.gamma_multiply(0.5)
    };
    ui.painter().rect(
        r,
        CornerRadius::same(6),
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        label.to_ascii_uppercase(),
        FontId::monospace(10.0),
        pal.primary,
    );
    (w + 6.0, rs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codeblock_idle_unhovered_with_flicker_off_triggers_no_repaints() {
        let ctx = egui::Context::default();
        let fx = ResolvedCodeBlockFx {
            enabled: true,
            style: CodeBlockStyle::Holo,
            flicker: false,
            hover_scan: true,
            border_glow: true,
            lang_badge: true,
            copy_button: true,
        };
        let pal = CodeBlockPalette::for_style(
            fx.style,
            Color32::from_rgb(20, 20, 30),
            Color32::from_rgb(130, 80, 255),
            Color32::from_rgb(90, 200, 255),
            true,
        );
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 200.0))),
            ..Default::default()
        };
        let mut out = egui::FullOutput::default();
        for _ in 0..3 {
            out = ctx.run_ui(input.clone(), |ui| {
                paint_frame_bg(
                    ui,
                    Rect::from_min_size(pos2(10.0, 10.0), vec2(300.0, 120.0)),
                    fx,
                    pal,
                    true,
                    false,
                );
            });
            out.textures_delta.clear();
        }
        assert_eq!(
            out.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
            Duration::MAX
        );
        assert_eq!(flicker_factor(1.23, false), 1.0);
    }
}
