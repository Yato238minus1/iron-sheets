//! Skeleton painting helpers (report section 3.1) + tiny shared widgets.
//!
//! egui is immediate-mode, so a "skeleton" is not a widget you instantiate -
//! it is simply what you *paint* while the data has not arrived yet.
//! The helpers below keep the rules from the report:
//!   * one calm shimmer sweep per 1.6 s,
//!   * geometry mirrors the final content (no layout shift on arrival),
//!   * the caller decides when to reveal (the 300 ms rule) and how to
//!     cross-fade (the 200 ms rule).

use eframe::egui::{self, Align2, Color32, FontId, Vec2};

use crate::theme;

pub fn ease(current: f32, target: f32, dt: f32, rate: f32) -> f32 {
    current + (target - current) * (1.0 - (-rate * dt.max(0.0)).exp())
}

/// Skeleton block color: the base tone breathes toward white once per period.
pub fn shimmer(t: f64, period_s: f64) -> Color32 {
    let s = ((t / period_s) * std::f64::consts::TAU).sin() * 0.5 + 0.5;
    let k = 0.22 * s as f32;
    let mix = |c: u8| (c as f32 * (1.0 - k) + 255.0 * k) as u8;
    Color32::from_rgb(mix(theme::SKEL.r()), mix(theme::SKEL.g()), mix(theme::SKEL.b()))
}

/// One gray rounded block - the atom of every skeleton.
pub fn skel_block(ui: &mut egui::Ui, size: Vec2, t: f64) {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter().rect_filled(rect, 6.0, shimmer(t, 1.6));
}

/// A feed-row skeleton: avatar circle + two text bars, 64 px tall.
/// Position and size match `tabs::render_post_row` exactly.
pub fn skel_post_row(ui: &mut egui::Ui, t: f64) {
    let width = ui.available_width();
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(width, 64.0), egui::Sense::hover());
    let p = ui.painter().clone();
    let c = shimmer(t, 1.6);
    let av = egui::Pos2::new(rect.left() + 26.0, rect.top() + 24.0);
    p.circle_filled(av, 18.0, c);
    let bx = rect.left() + 56.0;
    p.rect_filled(
        egui::Rect::from_min_size(
            egui::Pos2::new(bx, rect.top() + 12.0),
            Vec2::new(140.0, 11.0),
        ),
        5.0,
        c,
    );
    p.rect_filled(
        egui::Rect::from_min_size(
            egui::Pos2::new(bx, rect.top() + 32.0),
            Vec2::new(width - bx + rect.left() - 120.0, 11.0),
        ),
        5.0,
        c,
    );
    p.rect_filled(
        egui::Rect::from_min_size(
            egui::Pos2::new(bx, rect.top() + 48.0),
            Vec2::new(96.0, 9.0),
        ),
        5.0,
        c,
    );
}

/// Status dot for message/note rows.
pub fn dot(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(10.0, 10.0), egui::Sense::hover());
    let center = rect.center();
    ui.painter()
        .circle_filled(center, 5.0, color);
}

/// Muted one-line hint text.
pub fn hint(ui: &mut egui::Ui, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .small()
            .color(theme::MUTED),
    );
}

/// Section heading in the report's h2 style: strong, mid-blue, accent rule.
pub fn section(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.add_space(4.0);
    ui.label(
        egui::RichText::new(title)
            .heading()
            .strong()
            .color(theme::MID),
    );
    if !subtitle.is_empty() {
        hint(ui, subtitle);
    }
    ui.add_space(2.0);
    let (rect, _) = ui
        .allocate_exact_size(Vec2::new(ui.available_width(), 2.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 1.0, theme::ACCENT);
    ui.add_space(4.0);
}

/// A card: rounded box with a title and body lines (used by Overview + Metrics).
pub fn card(ui: &mut egui::Ui, w: f32, title: &str, body: &str, tag: &str) {
    egui::Frame::default()
        .fill(theme::CARD)
        .stroke(egui::Stroke::new(1.0, theme::BORDER))
        .show(ui, |ui| {
            ui.set_width(w);
            ui.horizontal(|ui| {
                ui.strong(
                    egui::RichText::new(title).color(theme::MID),
                );
                theme::badge(ui, tag, theme::ACCENT);
            });
            ui.label(
                egui::RichText::new(body)
                    .size(12.5)
                    .color(theme::TEXT),
            );
            ui.add_space(2.0);
        });
}

/// Faded veil drawn over fresh content for the 200 ms cross-fade.
/// alpha: 1.0 right after arrival -> 0.0 when fully faded.
pub fn veil(ui: &mut egui::Ui, alpha: f32) {
    if alpha <= 0.001 {
        return;
    }
    let rect = ui.max_rect();
    let c = theme::BG;
    ui.painter().rect_filled(
        rect,
        0.0,
        Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (alpha * 255.0) as u8),
    );
}

pub fn mono(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).monospace().size(11.5).color(theme::MID));
}

pub fn center_text(ui: &mut egui::Ui, rect: egui::Rect, text: &str, size: f32, color: Color32) {
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(size),
        color,
    );
}
