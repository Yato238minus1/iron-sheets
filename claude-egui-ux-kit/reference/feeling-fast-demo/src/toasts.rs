//! Minimal toast stack (bottom-right corner). Toasts are the failure/rollback
//! surface for optimistic writes (report section 3.2: "a silent revert is a
//! bug report waiting to happen").

use eframe::egui::{self, Align2, Color32, FontId, Vec2};

use crate::theme;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Info,
    Success,
    Error,
}

impl Kind {
    fn color(self) -> Color32 {
        match self {
            Kind::Info => theme::ICON,
            Kind::Success => theme::OK,
            Kind::Error => theme::ACCENT_2,
        }
    }
}

pub struct Toast {
    pub msg: String,
    pub born: f64,
    pub kind: Kind,
}

pub struct Toasts {
    pub items: Vec<Toast>,
}

impl Toasts {
    pub fn new() -> Self {
        Self { items: Vec::new() }
    }

    pub fn push(&mut self, now: f64, kind: Kind, msg: impl Into<String>) {
        self.items.push(Toast {
            msg: msg.into(),
            born: now,
            kind,
        });
        if self.items.len() > 5 {
            self.items.remove(0);
        }
    }
}

const TTL: f64 = 4.0;

pub fn draw(ctx: &egui::Context, toasts: &mut Toasts, now: f64) {
    toasts.items.retain(|t| now - t.born < TTL);
    if toasts.items.is_empty() {
        return;
    }
    egui::Area::new(egui::Id::unique("pp-toasts"))
        .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-16.0, -46.0))
        .order(egui::Order::Foreground)
        .movable(false)
        .show(ctx, |ui| {
            let mut drawn = 0;
            for t in &toasts.items {
                let age = now - t.born;
                let alpha = ((TTL - age) / 0.5).clamp(0.0, 1.0);
                let c = t.kind.color();
                let bg = theme::MID;
                let size = Vec2::new(340.0, 36.0);
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                let a8 = (alpha * 255.0) as u8;
                ui.painter().rect_filled(
                    rect,
                    8.0,
                    Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), a8),
                );
                ui.painter().rect_filled(
                    egui::Rect::from_min_size(rect.left_top() + Vec2::new(0.0, 4.0), Vec2::new(3.0, 28.0)),
                    2.0,
                    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a8),
                );
                ui.painter().text(
                    rect.left_center() + Vec2::new(14.0, 0.0),
                    Align2::LEFT_CENTER,
                    t.msg.clone(),
                    FontId::proportional(12.5),
                    Color32::from_rgba_unmultiplied(255, 255, 255, a8),
                );
                drawn += 1;
                if drawn >= 4 {
                    break;
                }
            }
        });
    ctx.request_repaint();
}
