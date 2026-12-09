use egui::{Color32, Rect, Vec2};
use iron_sheets_app_core::i18n::tr;
use std::ops::Range;

const SIDE: f32 = 14.0;

pub struct Grip {
    pub shown: Rect,
    pub done: Option<Vec2>,
    pub paint: Option<(Rect, egui::Stroke, Color32)>,
}

pub fn grip(
    ui: &egui::Ui,
    r: Rect,
    max_w: f32,
    salt: impl std::hash::Hash + std::fmt::Debug,
) -> Grip {
    let handle = Rect::from_min_max(r.max - egui::vec2(SIDE, SIDE), r.max);
    let resp = ui
        .interact(
            handle,
            ui.scope_id().with(("image_resize", salt)),
            egui::Sense::drag(),
        )
        .on_hover_cursor(egui::CursorIcon::ResizeNwSe);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Splitter, true, tr("Resize image")));
    let id = resp.id;
    let mut w = ui.data(|d| d.get_temp::<f32>(id));
    if resp.drag_started() {
        w = Some(r.width());
    }
    if let Some(cur) = w.as_mut() {
        *cur = (*cur + resp.drag_delta().x).clamp(16.0, max_w.max(16.0));
        ui.data_mut(|d| d.insert_temp(id, *cur));
    }
    if !(resp.dragged() || resp.drag_started()) {
        ui.data_mut(|d| d.remove::<f32>(id));
    }
    let shown = match w {
        Some(w) if r.width() > 0.0 => {
            Rect::from_min_size(r.min, egui::vec2(w, r.height() * w / r.width()))
        }
        _ => r,
    };
    let v = ui.style().interact(&resp);
    Grip {
        shown,
        done: w.filter(|_| resp.drag_stopped()).map(|_| shown.size()),
        paint: (w.is_some() || ui.rect_contains_pointer(r)).then(|| {
            (
                Rect::from_min_max(shown.max - egui::vec2(SIDE, SIDE), shown.max),
                v.fg_stroke,
                v.bg_fill,
            )
        }),
    }
}

pub fn paint(painter: &egui::Painter, (g, stroke, fill): (Rect, egui::Stroke, Color32)) {
    painter.rect_filled(g, 2.0, fill);
    for k in [4.0, 8.0] {
        painter.line_segment(
            [
                egui::pos2(g.right() - k - 2.0, g.bottom() - 2.0),
                egui::pos2(g.right() - 2.0, g.bottom() - k - 2.0),
            ],
            stroke,
        );
    }
}

pub fn px(size: Vec2) -> (u32, u32) {
    (
        size.x.round().max(1.0) as u32,
        size.y.round().max(1.0) as u32,
    )
}

pub fn edit(text: &str, alt: Range<usize>, wiki: bool, size: Vec2) -> (Range<usize>, String) {
    let (w, h) = px(size);
    iron_sheets_md::imgsize::resize(text, alt, wiki, w, h)
}
