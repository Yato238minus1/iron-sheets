//! Report palette ("Feeling Fast", cold steel-blue cascade) + global style.

use eframe::egui::{self, Color32, FontId};

pub const BG: Color32 = Color32::from_rgb(0xef, 0xf0, 0xf1);
pub const CARD: Color32 = Color32::from_rgb(0xe4, 0xe7, 0xe8);
pub const STRIPE: Color32 = Color32::from_rgb(0xeb, 0xed, 0xee);
pub const BORDER: Color32 = Color32::from_rgb(0xb8, 0xc8, 0xcf);
pub const MID: Color32 = Color32::from_rgb(0x33, 0x46, 0x50);
pub const ICON: Color32 = Color32::from_rgb(0x52, 0x79, 0x8c);
pub const ACCENT: Color32 = Color32::from_rgb(0x36, 0x81, 0xa6);
pub const ACCENT_2: Color32 = Color32::from_rgb(0xb4, 0x3a, 0x4e);
pub const TEXT: Color32 = Color32::from_rgb(0x1a, 0x1b, 0x1c);
pub const MUTED: Color32 = Color32::from_rgb(0x6f, 0x75, 0x78);
pub const OK: Color32 = Color32::from_rgb(0x46, 0x87, 0x5c);
pub const WARN: Color32 = Color32::from_rgb(0xa1, 0x83, 0x47);
/// Base tone of the skeleton placeholder blocks (shimmer animates around it).
pub const SKEL: Color32 = Color32::from_rgb(0xd6, 0xe1, 0xe9);

pub fn apply(ctx: &egui::Context) {
    // Deterministic light theme so the report palette always applies.
    ctx.set_theme(egui::Theme::Light);
    ctx.style_mut_of(egui::Theme::Light, |style| {
        let v = &mut style.visuals;
        v.panel_fill = BG;
        v.window_fill = BG;
        v.faint_bg_color = STRIPE;
        v.extreme_bg_color = Color32::WHITE;
        v.selection.bg_fill = ACCENT;
        v.selection.stroke = egui::Stroke::new(1.0, MID);
        v.widgets.inactive.bg_fill = CARD;
        v.widgets.inactive.weak_bg_fill = CARD;
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0xd8, 0xe2, 0xe8);
        v.widgets.hovered.bg_fill = Color32::from_rgb(0xd8, 0xe2, 0xe8);
        v.widgets.active.bg_fill = ACCENT;
        v.widgets.active.weak_bg_fill = ACCENT;
        style.spacing.item_spacing = egui::vec2(9.0, 8.0);
    });
}

/// Deterministic hue -> pastel-ish color (h in 0..=360).
pub fn hue_color(h: f32) -> Color32 {
    let h = (h.rem_euclid(360.0)) / 60.0;
    let c = 0.35f32;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let m = 0.42f32;
    let (r1, g1, b1) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    Color32::from_rgb(
        ((r1 + m) * 255.0) as u8,
        ((g1 + m) * 255.0) as u8,
        ((b1 + m) * 255.0) as u8,
    )
}

/// Small rounded status chip with text (used for badges all over the demo).
pub fn badge(ui: &mut egui::Ui, text: &str, color: Color32) {
    let font = FontId::proportional(11.5);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, Color32::WHITE);
    let pad = egui::vec2(9.0, 5.0);
    let size = galley.size() + 2.0 * pad;
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let a = ui.painter().clone();
    a.rect_filled(rect, size.y * 0.5, color);
    a.galley(
        rect.left_top() + pad + egui::vec2(0.0, 1.0),
        galley,
        Color32::WHITE,
    );
}
