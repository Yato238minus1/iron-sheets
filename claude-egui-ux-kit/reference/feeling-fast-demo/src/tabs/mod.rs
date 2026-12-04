pub mod home;
pub mod skeleton;
pub mod optimistic;
pub mod swr;
pub mod lazy;
pub mod prefetch;
pub mod offline;
pub mod metrics;

use eframe::egui::{self, Align2, FontId, Vec2};

use crate::demo_data::Post;
use crate::theme;

/// Shared post-row renderer. Its geometry is intentionally identical to
/// `skel::skel_post_row` so skeletons swap into content without any
/// layout shift (report rule: mirror the layout, then cross-fade).
pub fn render_post_row(ui: &mut egui::Ui, post: &Post) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 64.0), egui::Sense::hover());
    let p = ui.painter().clone();
    let av = egui::Pos2::new(rect.left() + 26.0, rect.top() + 24.0);
    p.circle_filled(av, 18.0, theme::hue_color(post.hue));
    center_text(ui, egui::Rect::from_center_size(av, Vec2::new(36.0, 36.0)),
        &post.author.chars().next().unwrap_or('?').to_string(), 14.0, egui::Color32::WHITE);
    p.text(
        egui::Pos2::new(rect.left() + 56.0, rect.top() + 17.0),
        Align2::LEFT_CENTER,
        post.author.clone(),
        FontId::proportional(12.5),
        theme::TEXT,
    );
    p.text(
        egui::Pos2::new(rect.left() + 56.0, rect.top() + 37.5),
        Align2::LEFT_CENTER,
        post.body.clone(),
        FontId::proportional(12.0),
        theme::MUTED,
    );
    p.text(
        egui::Pos2::new(rect.left() + 56.0, rect.top() + 55.0),
        Align2::LEFT_CENTER,
        format!("{} likes", post.likes),
        FontId::proportional(10.5),
        theme::ICON,
    );
}

fn center_text(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    text: &str,
    size: f32,
    color: egui::Color32,
) {
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(size),
        color,
    );
}
