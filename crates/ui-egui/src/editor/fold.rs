use super::view::Canvas;
use egui::{Color32, CursorIcon, Id, Pos2, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use iron_sheets_app_core::docs::Doc;
use iron_sheets_app_core::fold::{has_body, heading_level};
use iron_sheets_app_core::i18n::tr;
use std::ops::Range;

pub(crate) const FOLD_W: f32 = 14.0;

pub(crate) fn arrow(painter: &egui::Painter, r: Rect, open: bool, color: Color32) {
    let (c, s) = (r.center(), r.width().min(r.height()) * 0.28);
    let pts = if open {
        vec![
            c + vec2(-s, -s * 0.6),
            c + vec2(s, -s * 0.6),
            c + vec2(0.0, s * 0.7),
        ]
    } else {
        vec![
            c + vec2(-s * 0.6, -s),
            c + vec2(0.7 * s, 0.0),
            c + vec2(-s * 0.6, s),
        ]
    };
    painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
}

pub(crate) fn ellipsis(
    painter: &egui::Painter,
    at: Pos2,
    h: f32,
    color: Color32,
    bg: Color32,
) -> Rect {
    let r = Rect::from_min_size(at, vec2(h * 1.4, h * 0.7)).translate(vec2(0.0, h * 0.15));
    painter.rect_filled(r, r.height() * 0.4, bg);
    let d = r.width() / 4.0;
    for k in 1..=3 {
        painter.circle_filled(pos2(r.left() + d * k as f32, r.center().y), 1.4, color);
    }
    r
}

pub(crate) fn clicked(ui: &Ui, r: Rect, id: Id, folded: bool) -> bool {
    let rs = ui.interact(r, id, Sense::click());
    let label = if folded {
        tr("Unfold heading")
    } else {
        tr("Fold heading")
    };
    rs.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if rs.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    rs.clicked()
}

pub(super) fn paint(
    ui: &Ui,
    canvas: &Canvas<'_>,
    visible: Range<usize>,
    doc: &Doc,
    (x, band): (f32, Rect),
    id: Id,
) -> Option<usize> {
    let text = canvas.text;
    let painter = ui.painter_at(band);
    let weak = ui.visuals().weak_text_color();
    let mut out = None;
    for i in visible {
        let (Some((y, g)), Some(r)) = (canvas.lines.paragraph(i), canvas.lines.range(i)) else {
            continue;
        };
        let start = r.start;
        if canvas.lines.hidden(i)
            || (start > 0 && text.as_bytes().get(start - 1) != Some(&b'\n'))
            || heading_level(&text[r]).is_none()
        {
            continue;
        }
        let Some(row) = g.rows.first() else { continue };
        let top = canvas.origin.y + y;
        let toggle = Rect::from_min_size(pos2(x, top + row.min_y()), vec2(FOLD_W, row.height()));
        let line = Rect::from_x_y_ranges(band.x_range(), toggle.y_range());
        let folded = doc.folds.shows_folded(text, doc.version, start);
        let hovered = !folded
            && ui.rect_contains_pointer(line)
            && has_body(text, start)
            && doc.folds.is_heading(text, doc.version, start);
        if !folded && !hovered {
            continue;
        }
        let tid = id.with(("heading-fold", start));
        let hot = ui.rect_contains_pointer(toggle);
        arrow(
            &painter,
            toggle,
            !folded,
            if hot {
                ui.visuals().strong_text_color()
            } else {
                weak
            },
        );
        let mut hit = clicked(ui, toggle, tid, folded);
        if folded && let Some(last) = g.rows.last() {
            let at = pos2(
                canvas.origin.x + last.pos.x + last.size.x + 6.0,
                top + last.min_y(),
            );
            let r = ellipsis(
                &painter,
                at,
                last.height(),
                weak,
                ui.visuals().faint_bg_color,
            );
            hit |= clicked(ui, r, tid.with("more"), true);
        }
        if hit {
            out = Some(start);
        }
    }
    out
}
