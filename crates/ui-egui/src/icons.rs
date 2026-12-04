use egui::{Color32, Painter, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2, WidgetInfo, vec2};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Copy,
    Check,
    Window,
    Fullscreen,
    ZoomIn,
    ZoomOut,
    Reset,
    Up,
    Down,
    Close,
    Minimize,
    Maximize,
    Folder,
    Search,
    List,
    Link,
    Sigma,
    Calendar,
    #[cfg(feature = "git")]
    GitBranch,
    More,
    Grip,
    GripH,
    Plus,
    Minus,
    Left,
    Right,
    Undo,
    Redo,
    Trash,
    Edit,
    External,
    Source,
    Live,
    Split,
    Preview,
    Sync,
    Sort,
    Fit,
    FitWidth,
    ActualSize,
    Contrast,
    Case,
    Word,
    Today,
    #[cfg(feature = "git")]
    Push,
    #[cfg(feature = "git")]
    Pull,
    #[cfg(feature = "git")]
    Fetch,
    #[cfg(feature = "git")]
    Remotes,
    #[cfg(feature = "git")]
    Stage,
}

pub fn paint(p: &Painter, r: Rect, icon: Icon, color: Color32) {
    let s = Stroke::new(1.5, color);
    let c = r.center();
    let h = r.width().min(r.height()) * 0.28;
    let line = |a: Vec2, b: Vec2| p.line_segment([c + a * h, c + b * h], s);
    let v = |x: f32, y: f32| vec2(x, y);
    match icon {
        Icon::Close => {
            line(v(-1.0, -1.0), v(1.0, 1.0));
            line(v(-1.0, 1.0), v(1.0, -1.0));
        }
        Icon::Minimize => {
            line(v(-1.2, 0.8), v(1.2, 0.8));
        }
        Icon::Maximize => {
            p.rect_stroke(
                Rect::from_center_size(c, v(2.4, 2.4) * h),
                0.0,
                s,
                egui::StrokeKind::Middle,
            );
        }
        Icon::Up | Icon::Down => {
            let d = if icon == Icon::Up { 1.0 } else { -1.0 };
            line(v(-1.2, 0.6 * d), v(0.0, -0.6 * d));
            line(v(0.0, -0.6 * d), v(1.2, 0.6 * d));
        }
        Icon::ZoomIn | Icon::ZoomOut => {
            line(v(-1.2, 0.0), v(1.2, 0.0));
            if icon == Icon::ZoomIn {
                line(v(0.0, -1.2), v(0.0, 1.2));
            }
        }
        Icon::Folder => {
            p.rect_stroke(
                Rect::from_min_max(c + v(-1.4, -0.5) * h, c + v(1.4, 1.0) * h),
                1.0,
                s,
                egui::StrokeKind::Middle,
            );
            for (a, b) in [
                (v(-1.4, -0.5), v(-1.4, -1.0)),
                (v(-1.4, -1.0), v(-0.4, -1.0)),
                (v(-0.4, -1.0), v(-0.1, -0.5)),
            ] {
                line(a, b);
            }
        }
        Icon::Search => {
            p.circle_stroke(c + v(-0.3, -0.3) * h, 0.9 * h, s);
            line(v(0.35, 0.35), v(1.35, 1.35));
        }
        Icon::List => {
            for y in [-0.9, 0.0, 0.9] {
                p.circle_filled(c + v(-1.1, y) * h, 0.2 * h, color);
                line(v(-0.4, y), v(1.3, y));
            }
        }
        Icon::Link => {
            for x in [-0.6, 0.6] {
                p.rect_stroke(
                    Rect::from_center_size(c + v(x, 0.0) * h, v(1.9, 1.1) * h),
                    0.55 * h,
                    s,
                    egui::StrokeKind::Middle,
                );
            }
        }
        Icon::Sigma => {
            line(v(1.1, -1.2), v(-1.1, -1.2));
            line(v(-1.1, -1.2), v(0.1, 0.0));
            line(v(0.1, 0.0), v(-1.1, 1.2));
            line(v(-1.1, 1.2), v(1.1, 1.2));
        }
        Icon::Calendar => {
            p.rect_stroke(
                Rect::from_min_max(c + v(-1.3, -1.0) * h, c + v(1.3, 1.3) * h),
                1.0,
                s,
                egui::StrokeKind::Middle,
            );
            line(v(-1.3, -0.2), v(1.3, -0.2));
            line(v(-0.6, -1.5), v(-0.6, -0.6));
            line(v(0.6, -1.5), v(0.6, -0.6));
        }
        Icon::Check => {
            line(v(-1.2, 0.1), v(-0.4, 0.9));
            line(v(-0.4, 0.9), v(1.3, -0.9));
        }
        Icon::Copy => {
            let (a, b) = (
                Rect::from_min_size(c + v(-0.4, -0.4) * h, v(1.5, 1.7) * h),
                c + v(-1.3, -1.3) * h,
            );
            p.rect_stroke(a, 1.0, s, egui::StrokeKind::Middle);
            p.line_segment([b + v(0.0, 1.7) * h, b], s);
            p.line_segment([b, b + v(1.7, 0.0) * h], s);
        }
        Icon::Window => {
            let w = Rect::from_center_size(c, v(2.6, 2.2) * h);
            p.rect_stroke(w, 1.0, s, egui::StrokeKind::Middle);
            p.line_segment(
                [
                    w.left_top() + v(0.0, 0.7) * h,
                    w.right_top() + v(0.0, 0.7) * h,
                ],
                s,
            );
        }
        Icon::Fullscreen => {
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let k = c + v(sx, sy) * 1.3 * h;
                p.line_segment([k, k + v(-sx, 0.0) * 0.8 * h], s);
                p.line_segment([k, k + v(0.0, -sy) * 0.8 * h], s);
            }
        }
        Icon::Reset => {
            let rad = 1.3 * h;
            let at = |t: f32| c + rad * v(t.cos(), t.sin());
            let pts: Vec<Pos2> = (0..=20).map(|i| at(-1.2 + 5.2 * i as f32 / 20.0)).collect();
            p.add(egui::Shape::line(pts, s));
            let tip = at(-1.2);
            p.line_segment([tip, tip + v(0.9, 0.2) * h], s);
            p.line_segment([tip, tip + v(0.1, 0.95) * h], s);
        }
        Icon::More => {
            for x in [-1.2, 0.0, 1.2] {
                p.circle_filled(c + v(x, 0.0) * h, 0.3 * h, color);
            }
        }
        Icon::Grip | Icon::GripH => {
            for a in [-1.2, 0.0, 1.2] {
                for b in [-0.55, 0.55] {
                    let (x, y) = if icon == Icon::Grip { (b, a) } else { (a, b) };
                    p.circle_filled(c + v(x, y) * h, 0.28 * h, color);
                }
            }
        }
        Icon::Plus | Icon::Minus => {
            line(v(-1.1, 0.0), v(1.1, 0.0));
            if icon == Icon::Plus {
                line(v(0.0, -1.1), v(0.0, 1.1));
            }
        }
        Icon::Left | Icon::Right => {
            let d = if icon == Icon::Right { 1.0 } else { -1.0 };
            line(v(-0.6 * d, -1.2), v(0.6 * d, 0.0));
            line(v(0.6 * d, 0.0), v(-0.6 * d, 1.2));
        }
        Icon::Undo | Icon::Redo => {
            let d = if icon == Icon::Redo { -1.0 } else { 1.0 };
            let (ac, tip) = (c + v(0.0, 0.1) * h, c + v(-1.1 * d, 0.1) * h);
            let at = |i: i32| {
                ac + h * v(
                    1.1 * d * (std::f32::consts::PI * i as f32 / 16.0).cos(),
                    -0.9 * (std::f32::consts::PI * i as f32 / 16.0).sin(),
                )
            };
            for i in 0..16 {
                p.line_segment([at(i), at(i + 1)], s);
            }
            p.line_segment([tip, tip + v(0.55 * d, -0.55) * h], s);
            p.line_segment([tip, tip + v(0.55 * d, 0.55) * h], s);
        }
        Icon::Trash => {
            line(v(-1.3, -0.7), v(1.3, -0.7));
            line(v(-0.35, -1.1), v(0.35, -1.1));
            p.rect_stroke(
                Rect::from_min_max(c + v(-0.95, -0.7) * h, c + v(0.95, 1.25) * h),
                1.0,
                s,
                egui::StrokeKind::Middle,
            );
            line(v(-0.35, -0.2), v(-0.35, 0.8));
            line(v(0.35, -0.2), v(0.35, 0.8));
        }
        Icon::Edit => {
            for (a, b) in [
                (v(-1.07, 0.43), v(0.43, -1.07)),
                (v(-0.43, 1.07), v(1.07, -0.43)),
                (v(0.43, -1.07), v(1.07, -0.43)),
                (v(-1.07, 0.43), v(-1.2, 1.2)),
                (v(-1.2, 1.2), v(-0.43, 1.07)),
            ] {
                line(a, b);
            }
        }
        Icon::External => {
            for (a, b) in [
                (v(0.3, -0.7), v(-1.3, -0.7)),
                (v(-1.3, -0.7), v(-1.3, 1.3)),
                (v(-1.3, 1.3), v(1.3, 1.3)),
                (v(1.3, 1.3), v(1.3, 0.3)),
                (v(0.0, 1.1), v(1.3, -0.6)),
                (v(1.3, -0.6), v(0.5, -0.6)),
                (v(1.3, -0.6), v(1.3, 0.2)),
            ] {
                line(a, b);
            }
        }
        Icon::Source => {
            line(v(-0.65, -0.9), v(-1.4, 0.0));
            line(v(-1.4, 0.0), v(-0.65, 0.9));
            line(v(0.65, -0.9), v(1.4, 0.0));
            line(v(1.4, 0.0), v(0.65, 0.9));
            line(v(0.35, -1.15), v(-0.35, 1.15));
        }
        Icon::Live => {
            for sign in [-1.0, 1.0] {
                let lid = |i: i32| {
                    c + h * v(
                        -1.2 + 2.4 * i as f32 / 8.0,
                        -0.6 + sign
                            * 0.7
                            * (1.0 - (2.0 * i as f32 / 8.0 - 1.0) * (2.0 * i as f32 / 8.0 - 1.0)),
                    )
                };
                for i in 0..8 {
                    p.line_segment([lid(i), lid(i + 1)], s);
                }
            }
            p.circle_stroke(c + h * v(0.0, -0.6), 0.3 * h, s);
            line(v(-1.4, 0.8), v(1.4, 0.8));
            line(v(-1.4, 1.4), v(0.4, 1.4));
        }
        Icon::Split => {
            p.rect_stroke(
                Rect::from_center_size(c, v(2.7, 2.1) * h),
                1.0,
                s,
                egui::StrokeKind::Middle,
            );
            line(v(0.0, -1.05), v(0.0, 1.05));
        }
        Icon::Preview => {
            for sign in [-1.0, 1.0] {
                let lid = |i: i32| {
                    c + h * v(
                        -1.45 + 2.9 * i as f32 / 12.0,
                        sign * 1.05
                            * (1.0 - (2.0 * i as f32 / 12.0 - 1.0) * (2.0 * i as f32 / 12.0 - 1.0)),
                    )
                };
                for i in 0..12 {
                    p.line_segment([lid(i), lid(i + 1)], s);
                }
            }
            p.circle_stroke(c, 0.5 * h, s);
        }
        Icon::Sync => {
            for x in [-0.7, 0.7] {
                line(v(x, -1.15), v(x, 1.0));
                line(v(x, 1.0), v(x - 0.45, 0.55));
                line(v(x, 1.0), v(x + 0.45, 0.55));
            }
        }
        Icon::Sort => {
            line(v(-1.25, -0.85), v(1.25, -0.85));
            line(v(-1.25, 0.0), v(0.35, 0.0));
            line(v(-1.25, 0.85), v(-0.55, 0.85));
        }
        Icon::Fit => {
            p.rect_stroke(
                Rect::from_center_size(c, v(1.2, 1.6) * h),
                1.0,
                s,
                egui::StrokeKind::Middle,
            );
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let k = c + v(sx, sy) * 1.4 * h;
                p.line_segment([k, k + v(-sx, 0.0) * 0.6 * h], s);
                p.line_segment([k, k + v(0.0, -sy) * 0.6 * h], s);
            }
        }
        Icon::FitWidth => {
            p.rect_stroke(
                Rect::from_center_size(c, v(1.0, 2.5) * h),
                1.0,
                s,
                egui::StrokeKind::Middle,
            );
            for d in [-1.0, 1.0] {
                line(v(d * 1.45, 0.0), v(d * 0.85, 0.0));
                line(v(d * 0.85, 0.0), v(d * 1.1, -0.25));
                line(v(d * 0.85, 0.0), v(d * 1.1, 0.25));
            }
        }
        Icon::ActualSize => {
            for x in [-0.8, 0.8] {
                line(v(x, -1.0), v(x, 1.0));
                line(v(x, -1.0), v(x - 0.35, -0.65));
            }
            p.circle_filled(c + v(0.0, -0.45) * h, 0.16 * h, color);
            p.circle_filled(c + v(0.0, 0.45) * h, 0.16 * h, color);
        }
        Icon::Contrast => {
            let rad = 1.2 * h;
            p.circle_stroke(c, rad, s);
            let pts: Vec<Pos2> = (0..=12)
                .map(|i| {
                    let a = -std::f32::consts::FRAC_PI_2
                        + std::f32::consts::PI * (i as f32 / 12.0);
                    c + vec2(a.cos(), a.sin()) * rad
                })
                .collect();
            p.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::Case => {
            for (a, b) in [
                (v(-0.7, -1.1), v(-1.4, 1.1)),
                (v(-0.7, -1.1), v(0.0, 1.1)),
                (v(-1.13, 0.35), v(-0.27, 0.35)),
                (v(1.35, 0.15), v(1.35, 1.15)),
            ] {
                line(a, b);
            }
            p.circle_stroke(c + v(0.85, 0.65) * h, 0.5 * h, s);
        }
        Icon::Word => {
            line(v(-1.2, 1.2), v(1.2, 1.2));
            line(v(-0.25, -0.1), v(-0.25, 0.9));
            p.circle_stroke(c + v(-0.7, 0.45) * h, 0.45 * h, s);
            line(v(0.35, -1.1), v(0.35, 0.9));
            p.circle_stroke(c + v(0.75, 0.5) * h, 0.4 * h, s);
        }
        Icon::Today => {
            p.rect_stroke(
                Rect::from_min_max(c + v(-1.3, -1.0) * h, c + v(1.3, 1.3) * h),
                1.0,
                s,
                egui::StrokeKind::Middle,
            );
            line(v(-1.3, -0.2), v(1.3, -0.2));
            line(v(-0.6, -1.5), v(-0.6, -0.6));
            line(v(0.6, -1.5), v(0.6, -0.6));
            p.circle_filled(c + v(0.0, 0.55) * h, 0.38 * h, color);
        }
        #[cfg(feature = "git")]
        Icon::Push | Icon::Pull | Icon::Fetch => {
            let down = icon != Icon::Push;
            let (tip, tail) = if down {
                (v(0.0, 1.2), v(0.0, -0.55))
            } else {
                (v(0.0, -0.55), v(0.0, 1.2))
            };
            line(v(-1.2, -1.25), v(1.2, -1.25));
            line(tail, tip);
            let y = tip.y - 0.65 * if down { 1.0 } else { -1.0 };
            line(tip, v(-0.6, y));
            line(tip, v(0.6, y));
            if icon == Icon::Fetch {
                for (a, b) in [
                    (v(-1.1, 0.55), v(-1.1, 1.3)),
                    (v(-1.1, 1.3), v(1.1, 1.3)),
                    (v(1.1, 1.3), v(1.1, 0.55)),
                ] {
                    line(a, b);
                }
            }
        }
        #[cfg(feature = "git")]
        Icon::Remotes => {
            for y in [-0.85, 0.0, 0.85] {
                p.rect_stroke(
                    Rect::from_center_size(c + v(0.0, y) * h, v(2.6, 0.62) * h),
                    2.0,
                    s,
                    egui::StrokeKind::Middle,
                );
            }
            p.circle_filled(c + v(-0.8, -0.85) * h, 0.13 * h, color);
        }
        #[cfg(feature = "git")]
        Icon::Stage => {
            for y in [-0.9, 0.0, 0.9] {
                line(v(-1.3, y), v(0.1, y));
            }
            line(v(0.4, 0.0), v(1.4, 0.0));
            line(v(0.9, -0.5), v(0.9, 0.5));
        }
        #[cfg(feature = "git")]
        Icon::GitBranch => {
            let trunk_x = -0.65;
            let branch_x = 0.65;
            line(v(trunk_x, -1.0), v(trunk_x, 1.0));
            line(v(trunk_x, 0.45), v(branch_x, -0.15));
            line(v(branch_x, -0.15), v(branch_x, -0.9));
            let r_dot = 0.36 * h;
            p.circle_filled(c + v(trunk_x, -1.05) * h, r_dot, color);
            p.circle_filled(c + v(trunk_x, 1.05) * h, r_dot, color);
            p.circle_filled(c + v(branch_x, -0.95) * h, r_dot, color);
        }
    }
}

pub fn name(r: &Response, label: &str) {
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, label));
}

fn hit_target(ui: &mut Ui, size: egui::Vec2) -> (egui::Rect, Response) {
    let (id, rect) = ui.allocate_space(size);
    let r = ui.interact(
        rect.expand2(vec2(ui.spacing().item_spacing.x * 0.5, 0.0)),
        id,
        Sense::click(),
    );
    (rect, r)
}

pub fn icon_button(ui: &mut Ui, icon: Icon, name: &str) -> Response {
    let side = ui.spacing().interact_size.y;
    let (rect, r) = hit_target(ui, vec2(side, side));
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, name));
    if ui.is_rect_visible(rect) {
        let v = ui.style().interact(&r);
        ui.painter().rect(
            rect,
            v.corner_radius,
            v.weak_bg_fill,
            v.bg_stroke,
            egui::StrokeKind::Inside,
        );
        paint(ui.painter(), rect, icon, v.fg_stroke.color);
        crate::theme::focus_ring(ui, rect, &r);
    }
    r
}

pub fn flat_button(ui: &mut Ui, icon: Icon, name: &str) -> Response {
    let side = ui.spacing().interact_size.y;
    let (rect, r) = hit_target(ui, vec2(side, side));
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, name));
    if ui.is_rect_visible(rect) {
        let v = ui.style().interact(&r);
        if r.hovered() || r.has_focus() {
            ui.painter()
                .rect_filled(rect, v.corner_radius, v.weak_bg_fill);
        }
        paint(ui.painter(), rect, icon, v.fg_stroke.color);
        crate::theme::focus_ring(ui, rect, &r);
    }
    r
}

pub fn button(ui: &mut Ui, icon: Icon, tip: &str) -> Response {
    icon_button(ui, icon, tip).on_hover_text(tip)
}

pub fn tab(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    selected: bool,
    hover_fill: Option<Color32>,
) -> Response {
    let side = ui.spacing().interact_size.y;
    let (rect, r) = hit_target(ui, vec2(side + 4.0, side));
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, selected, label));
    if ui.is_rect_visible(rect) {
        let v = ui.style().interact_selectable(&r, selected);
        let fill = match hover_fill {
            Some(f) if selected && r.hovered() => f,
            None if selected && r.hovered() => v
                .weak_bg_fill
                .lerp_to_gamma(ui.visuals().strong_text_color(), 0.18),
            _ => v.weak_bg_fill,
        };
        let t = crate::theme::tokens::RADIUS;
        ui.painter().rect_filled(rect.shrink(2.0), t - 1.0, fill);
        paint(ui.painter(), rect, icon, v.fg_stroke.color);
        crate::theme::focus_ring(ui, rect, &r);
    }
    r
}

pub fn tab_width(ui: &Ui) -> f32 {
    ui.spacing().interact_size.y + 4.0
}

pub fn toggle(ui: &mut Ui, icon: Icon, name: &str, on: bool) -> Response {
    let r = tab(ui, icon, name, on, None);
    r.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, true, on, name));
    r
}

pub fn menu<R>(
    ui: &mut Ui,
    icon: Icon,
    name: &str,
    open: bool,
    close: egui::PopupCloseBehavior,
    content: impl FnOnce(&mut Ui) -> R,
) -> (Response, Option<egui::InnerResponse<R>>) {
    let side = ui.spacing().interact_size.y;
    let (rect, r) = ui.allocate_exact_size(vec2(side + 4.0, side), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, name));
    if ui.is_rect_visible(rect) {
        let v = ui.style().interact(&r);
        let fill = if r.hovered() || open {
            ui.visuals().widgets.hovered.weak_bg_fill
        } else {
            v.weak_bg_fill
        };
        ui.painter().rect(
            rect,
            v.corner_radius,
            fill,
            v.bg_stroke,
            egui::StrokeKind::Inside,
        );
        paint(ui.painter(), rect, icon, v.fg_stroke.color);
        crate::theme::focus_ring(ui, rect, &r);
    }
    let inner = egui::Popup::menu(&r).close_behavior(close).show(content);
    (r, inner)
}

pub fn fit_row(avail: f32, fixed: f32, widths: &[f32], gap: f32, more: f32) -> usize {
    let used = |n: usize| fixed + widths[..n].iter().sum::<f32>() + gap * n as f32;
    if used(widths.len()) <= avail {
        return widths.len();
    }
    (0..widths.len())
        .take_while(|&n| used(n + 1) + gap + more <= avail)
        .count()
}
