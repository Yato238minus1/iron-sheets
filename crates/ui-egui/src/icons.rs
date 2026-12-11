use egui::{Color32, Painter, Pos2, Rect, Response, Sense, Stroke, Ui, WidgetInfo, vec2};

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
    Clock,
    #[cfg(feature = "git")]
    GitBranch,
    More,
    Grip,
    GripH,
    Plus,
    Minus,
    Left,
    Right,
    Back,
    Forward,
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
    FitHeight,
    ActualSize,
    Contrast,
    Case,
    Word,
    Regex,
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
    #[cfg(feature = "graph")]
    Graph,
}

struct Pen<'a> {
    p: &'a Painter,
    c: Pos2,
    h: f32,
    ppp: f32,
    off: f32,
    s: Stroke,
}

impl Pen<'_> {
    fn snap(&self, x: f32) -> f32 {
        ((x * self.ppp - self.off).round() + self.off) / self.ppp
    }

    fn at(&self, x: f32, y: f32) -> Pos2 {
        let q = self.c + vec2(x, y) * self.h;
        Pos2::new(self.snap(q.x), self.snap(q.y))
    }

    fn raw(&self, x: f32, y: f32) -> Pos2 {
        self.c + vec2(x, y) * self.h
    }

    fn joints(&self, pts: &[Pos2]) {
        if self.s.width * self.ppp >= 2.0 {
            for &q in pts {
                self.p.circle_filled(q, self.s.width * 0.5, self.s.color);
            }
        }
    }

    fn polyline(&self, pts: Vec<Pos2>) {
        self.joints(&pts);
        self.p.add(egui::Shape::line(pts, self.s));
    }

    fn path(&self, pts: &[(f32, f32)]) {
        self.polyline(pts.iter().map(|&(x, y)| self.at(x, y)).collect());
    }

    fn closed(&self, pts: &[(f32, f32)]) {
        let pts: Vec<Pos2> = pts.iter().map(|&(x, y)| self.at(x, y)).collect();
        self.joints(&pts);
        self.p.add(egui::Shape::closed_line(pts, self.s));
    }

    fn rect(&self, x0: f32, y0: f32, x1: f32, y1: f32, round: f32) {
        self.p.rect_stroke(
            Rect::from_min_max(self.at(x0, y0), self.at(x1, y1)),
            round * self.h,
            self.s,
            egui::StrokeKind::Middle,
        );
    }

    fn circle(&self, x: f32, y: f32, r: f32) {
        self.p.circle_stroke(self.raw(x, y), r * self.h, self.s);
    }

    fn dot(&self, x: f32, y: f32, r: f32) {
        self.p
            .circle_filled(self.raw(x, y), r * self.h, self.s.color);
    }

    fn arc(&self, x: f32, y: f32, r: f32, a0: f32, a1: f32) -> Vec<Pos2> {
        let n = ((a1 - a0).abs() * 6.0).ceil().max(2.0) as usize;
        (0..=n)
            .map(|i| {
                let a = a0 + (a1 - a0) * i as f32 / n as f32;
                self.raw(x + r * a.cos(), y + r * a.sin())
            })
            .collect()
    }

    fn head(&self, tip: (f32, f32), dir: (f32, f32)) {
        let (dx, dy) = dir;
        let len = (dx * dx + dy * dy).sqrt().max(1e-3);
        let (ux, uy) = (dx / len * 0.5, dy / len * 0.5);
        self.path(&[
            (tip.0 - ux - uy, tip.1 - uy + ux),
            tip,
            (tip.0 - ux + uy, tip.1 - uy - ux),
        ]);
    }

    fn arrow(&self, from: (f32, f32), to: (f32, f32)) {
        self.path(&[from, to]);
        self.head(to, (to.0 - from.0, to.1 - from.1));
    }
}

pub fn paint(p: &Painter, r: Rect, icon: Icon, color: Color32) {
    let ppp = p.pixels_per_point();
    let side = r.width().min(r.height());
    let w = (side * ppp / 15.0).round().max(1.0);
    let off = if w as i32 % 2 == 1 { 0.5 } else { 0.0 };
    let mut pen = Pen {
        p,
        c: r.center(),
        h: side * 0.24,
        ppp,
        off: 0.0,
        s: Stroke::new(w / ppp, color),
    };
    pen.c = pen.at(0.0, 0.0);
    pen.off = off;
    let pen = pen;
    let pi = std::f32::consts::PI;
    match icon {
        Icon::Close => {
            pen.path(&[(-1.0, -1.0), (1.0, 1.0)]);
            pen.path(&[(-1.0, 1.0), (1.0, -1.0)]);
        }
        Icon::Minimize => pen.path(&[(-1.1, 0.8), (1.1, 0.8)]),
        Icon::Maximize => pen.rect(-1.1, -1.1, 1.1, 1.1, 0.15),
        Icon::Up => pen.path(&[(-1.1, 0.55), (0.0, -0.55), (1.1, 0.55)]),
        Icon::Down => pen.path(&[(-1.1, -0.55), (0.0, 0.55), (1.1, -0.55)]),
        Icon::ZoomIn | Icon::ZoomOut => {
            pen.circle(-0.25, -0.25, 1.05);
            pen.path(&[(0.55, 0.55), (1.3, 1.3)]);
            pen.path(&[(-0.75, -0.25), (0.25, -0.25)]);
            if icon == Icon::ZoomIn {
                pen.path(&[(-0.25, -0.75), (-0.25, 0.25)]);
            }
        }
        Icon::Folder => pen.closed(&[
            (-1.35, 1.1),
            (-1.35, -1.0),
            (-0.45, -1.0),
            (-0.05, -0.55),
            (1.35, -0.55),
            (1.35, 1.1),
        ]),
        Icon::Search => {
            pen.circle(-0.25, -0.25, 0.95);
            pen.path(&[(0.45, 0.45), (1.25, 1.25)]);
        }
        Icon::List => {
            for y in [-0.9, 0.0, 0.9] {
                pen.dot(-1.15, y, 0.2);
                pen.path(&[(-0.45, y), (1.3, y)]);
            }
        }
        Icon::Link => {
            for d in [-1.0f32, 1.0] {
                let mut pts = vec![pen.at(0.25 * d, -0.6)];
                pts.extend(pen.arc(
                    0.75 * d,
                    0.0,
                    0.6,
                    -0.5 * pi,
                    if d > 0.0 { 0.5 * pi } else { -1.5 * pi },
                ));
                pts.push(pen.at(0.25 * d, 0.6));
                pen.polyline(pts);
            }
            pen.path(&[(-0.5, 0.0), (0.5, 0.0)]);
        }
        Icon::Sigma => pen.path(&[
            (1.1, -1.2),
            (-1.1, -1.2),
            (0.15, 0.0),
            (-1.1, 1.2),
            (1.1, 1.2),
        ]),
        Icon::Calendar | Icon::Today => {
            pen.rect(-1.3, -0.95, 1.3, 1.3, 0.2);
            pen.path(&[(-1.3, -0.2), (1.3, -0.2)]);
            pen.path(&[(-0.6, -1.4), (-0.6, -0.6)]);
            pen.path(&[(0.6, -1.4), (0.6, -0.6)]);
            if icon == Icon::Today {
                pen.dot(0.0, 0.55, 0.35);
            }
        }
        Icon::Clock => {
            pen.circle(0.0, 0.0, 1.3);
            pen.path(&[(0.0, -0.8), (0.0, 0.0), (0.6, 0.45)]);
        }
        Icon::Check => pen.path(&[(-1.2, 0.05), (-0.4, 0.85), (1.2, -0.85)]),
        Icon::Copy => {
            pen.rect(-0.5, -0.5, 1.3, 1.3, 0.2);
            pen.path(&[(-1.3, 0.5), (-1.3, -1.3), (0.5, -1.3)]);
        }
        Icon::Window => {
            pen.rect(-1.3, -1.1, 1.3, 1.1, 0.2);
            pen.path(&[(-1.3, -0.4), (1.3, -0.4)]);
        }
        Icon::Fullscreen => {
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                pen.path(&[
                    (sx * 1.3, sy * 0.5),
                    (sx * 1.3, sy * 1.3),
                    (sx * 0.5, sy * 1.3),
                ]);
            }
        }
        Icon::Reset => {
            let a0 = -0.5 * pi;
            let mut pts = pen.arc(0.0, 0.15, 1.15, a0, a0 + 1.6 * pi);
            pts.reverse();
            pen.polyline(pts);
            pen.head((0.0, -1.0), (-1.0, 0.0));
        }
        Icon::More => {
            for x in [-1.1, 0.0, 1.1] {
                pen.dot(x, 0.0, 0.25);
            }
        }
        Icon::Grip | Icon::GripH => {
            for a in [-1.1, 0.0, 1.1] {
                for b in [-0.5, 0.5] {
                    let (x, y) = if icon == Icon::Grip { (b, a) } else { (a, b) };
                    pen.dot(x, y, 0.24);
                }
            }
        }
        Icon::Plus | Icon::Minus => {
            pen.path(&[(-1.1, 0.0), (1.1, 0.0)]);
            if icon == Icon::Plus {
                pen.path(&[(0.0, -1.1), (0.0, 1.1)]);
            }
        }
        Icon::Left => pen.path(&[(0.5, -1.1), (-0.6, 0.0), (0.5, 1.1)]),
        Icon::Right => pen.path(&[(-0.5, -1.1), (0.6, 0.0), (-0.5, 1.1)]),
        Icon::Back => pen.arrow((1.2, 0.0), (-1.2, 0.0)),
        Icon::Forward => pen.arrow((-1.2, 0.0), (1.2, 0.0)),
        Icon::Undo | Icon::Redo => {
            let d = if icon == Icon::Redo { -1.0 } else { 1.0 };
            let mut pts = vec![pen.at(-1.1 * d, -0.45)];
            let arc = if d > 0.0 {
                pen.arc(0.35, 0.3, 0.75, -0.5 * pi, 0.5 * pi)
            } else {
                pen.arc(-0.35, 0.3, 0.75, -0.5 * pi, -1.5 * pi)
            };
            pts.extend(arc);
            pts.push(pen.at(-0.5 * d, 1.05));
            pen.polyline(pts);
            pen.head((-1.1 * d, -0.45), (-d, 0.0));
        }
        Icon::Trash => {
            pen.path(&[(-1.3, -0.75), (1.3, -0.75)]);
            pen.path(&[(-0.45, -0.75), (-0.45, -1.2), (0.45, -1.2), (0.45, -0.75)]);
            pen.path(&[(-0.95, -0.75), (-0.8, 1.25), (0.8, 1.25), (0.95, -0.75)]);
            pen.path(&[(-0.3, -0.2), (-0.3, 0.7)]);
            pen.path(&[(0.3, -0.2), (0.3, 0.7)]);
        }
        Icon::Edit => {
            pen.closed(&[
                (0.45, -1.25),
                (1.25, -0.45),
                (-0.55, 1.35),
                (-1.35, 1.35),
                (-1.35, 0.55),
            ]);
            pen.path(&[(0.0, -0.8), (0.8, 0.0)]);
        }
        Icon::External => {
            pen.path(&[
                (-0.1, -1.1),
                (-1.2, -1.1),
                (-1.2, 1.2),
                (1.1, 1.2),
                (1.1, 0.1),
            ]);
            pen.path(&[(-0.2, 0.2), (1.3, -1.3)]);
            pen.path(&[(0.3, -1.3), (1.3, -1.3), (1.3, -0.3)]);
        }
        Icon::Source => {
            pen.path(&[(-0.65, -0.9), (-1.4, 0.0), (-0.65, 0.9)]);
            pen.path(&[(0.65, -0.9), (1.4, 0.0), (0.65, 0.9)]);
            pen.path(&[(0.35, -1.15), (-0.35, 1.15)]);
        }
        Icon::Live => {
            let lid = |sign: f32| -> Vec<Pos2> {
                (0..=10)
                    .map(|i| {
                        let t = 2.0 * i as f32 / 10.0 - 1.0;
                        pen.raw(1.2 * t, -0.55 + sign * 0.65 * (1.0 - t * t))
                    })
                    .collect()
            };
            let mut eye = lid(-1.0);
            eye.extend(lid(1.0).into_iter().rev().skip(1));
            pen.polyline(eye);
            pen.dot(0.0, -0.55, 0.25);
            pen.path(&[(-1.3, 0.75), (1.3, 0.75)]);
            pen.path(&[(-1.3, 1.35), (0.3, 1.35)]);
        }
        Icon::Split => {
            pen.rect(-1.35, -1.05, 1.35, 1.05, 0.2);
            pen.path(&[(0.0, -1.05), (0.0, 1.05)]);
        }
        Icon::Preview => {
            let lid = |sign: f32| -> Vec<Pos2> {
                (0..=14)
                    .map(|i| {
                        let t = 2.0 * i as f32 / 14.0 - 1.0;
                        pen.raw(1.4 * t, sign * 0.95 * (1.0 - t * t))
                    })
                    .collect()
            };
            let mut eye = lid(-1.0);
            eye.extend(lid(1.0).into_iter().rev().skip(1));
            pen.polyline(eye);
            pen.circle(0.0, 0.0, 0.42);
        }
        Icon::Sync => {
            for x in [-0.6, 0.6] {
                pen.arrow((x, -1.2), (x, 1.15));
            }
        }
        Icon::Sort => {
            pen.path(&[(-1.25, -0.85), (1.25, -0.85)]);
            pen.path(&[(-1.25, 0.0), (0.35, 0.0)]);
            pen.path(&[(-1.25, 0.85), (-0.55, 0.85)]);
        }
        Icon::Fit => {
            pen.rect(-0.55, -0.75, 0.55, 0.75, 0.1);
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                pen.path(&[
                    (sx * 1.35, sy * 0.75),
                    (sx * 1.35, sy * 1.35),
                    (sx * 0.75, sy * 1.35),
                ]);
            }
        }
        Icon::FitWidth => {
            pen.rect(-0.35, -1.25, 0.35, 1.25, 0.1);
            pen.arrow((-0.75, 0.0), (-1.4, 0.0));
            pen.arrow((0.75, 0.0), (1.4, 0.0));
        }
        Icon::FitHeight => {
            pen.rect(-1.25, -0.35, 1.25, 0.35, 0.1);
            pen.arrow((0.0, -0.75), (0.0, -1.4));
            pen.arrow((0.0, 0.75), (0.0, 1.4));
        }
        Icon::ActualSize => {
            for x in [-0.8, 0.8] {
                pen.path(&[(x - 0.4, -0.6), (x, -1.0), (x, 1.0)]);
            }
            pen.dot(0.0, -0.4, 0.17);
            pen.dot(0.0, 0.45, 0.17);
        }
        Icon::Contrast => {
            pen.circle(0.0, 0.0, 1.2);
            let pts = pen.arc(0.0, 0.0, 1.2, -0.5 * pi, 0.5 * pi);
            p.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::Case => {
            pen.path(&[(-1.45, 1.1), (-0.75, -1.1), (-0.05, 1.1)]);
            pen.path(&[(-1.2, 0.35), (-0.3, 0.35)]);
            pen.circle(0.8, 0.6, 0.5);
            pen.path(&[(1.3, 0.1), (1.3, 1.1)]);
        }
        Icon::Regex => {
            pen.dot(-0.9, 0.95, 0.25);
            pen.path(&[(0.55, -1.2), (0.55, 0.4)]);
            pen.path(&[(-0.15, -0.8), (1.25, -0.0)]);
            pen.path(&[(-0.15, -0.0), (1.25, -0.8)]);
        }
        Icon::Word => {
            pen.path(&[(-1.3, 1.3), (1.3, 1.3)]);
            pen.circle(-0.65, 0.35, 0.45);
            pen.path(&[(-0.2, -0.1), (-0.2, 0.8)]);
            pen.path(&[(0.3, -1.1), (0.3, 0.8)]);
            pen.circle(0.75, 0.35, 0.45);
        }
        #[cfg(feature = "git")]
        Icon::Push | Icon::Pull | Icon::Fetch => {
            pen.path(&[(-1.2, -1.25), (1.2, -1.25)]);
            if icon == Icon::Push {
                pen.arrow((0.0, 1.2), (0.0, -0.55));
            } else {
                pen.arrow((0.0, -0.55), (0.0, 1.2));
            }
            if icon == Icon::Fetch {
                pen.path(&[(-1.1, 0.55), (-1.1, 1.3), (1.1, 1.3), (1.1, 0.55)]);
            }
        }
        #[cfg(feature = "git")]
        Icon::Remotes => {
            for y in [-0.85, 0.0, 0.85] {
                pen.rect(-1.3, y - 0.3, 1.3, y + 0.3, 0.15);
            }
            pen.dot(-0.8, -0.85, 0.13);
        }
        #[cfg(feature = "git")]
        Icon::Stage => {
            for y in [-0.9, 0.0, 0.9] {
                pen.path(&[(-1.3, y), (0.1, y)]);
            }
            pen.path(&[(0.4, 0.0), (1.4, 0.0)]);
            pen.path(&[(0.9, -0.5), (0.9, 0.5)]);
        }
        #[cfg(feature = "git")]
        Icon::GitBranch => {
            pen.path(&[(-0.65, -1.0), (-0.65, 1.0)]);
            pen.path(&[(-0.65, 0.45), (0.65, -0.15), (0.65, -0.9)]);
            for (x, y) in [(-0.65, -1.05), (-0.65, 1.05), (0.65, -0.95)] {
                pen.dot(x, y, 0.36);
            }
        }
        #[cfg(feature = "graph")]
        Icon::Graph => {
            pen.path(&[(-0.8, 0.7), (0.0, -0.8), (0.8, 0.5), (-0.8, 0.7)]);
            for (x, y) in [(-0.8, 0.7), (0.0, -0.8), (0.8, 0.5)] {
                pen.dot(x, y, 0.36);
            }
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
