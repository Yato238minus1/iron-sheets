use egui::{Color32, Painter, Pos2, Rect, Response, Sense, Stroke, Ui, WidgetInfo, vec2};
use std::sync::{Arc, LazyLock};

egui_phosphor::subset! {
    mod ph {
        use regular::{
            ARROW_COUNTER_CLOCKWISE, ARROW_LEFT, ARROW_LINE_DOWN, ARROW_LINE_UP, ARROW_RIGHT,
            ARROW_SQUARE_OUT, ARROW_U_UP_LEFT, ARROW_U_UP_RIGHT, ARROWS_DOWN_UP,
            ARROWS_OUT_LINE_HORIZONTAL, ARROWS_OUT_LINE_VERTICAL, APP_WINDOW, CALENDAR_BLANK,
            CALENDAR_DOT, CARET_DOWN, CARET_LEFT, CARET_RIGHT, CARET_UP, CHECK, CIRCLE_HALF, CLOCK,
            CODE, COPY, CORNERS_OUT, DOTS_SIX, DOTS_SIX_VERTICAL, DOTS_THREE, EYE, FOLDER,
            FRAME_CORNERS, GIT_BRANCH, GRAPH, HARD_DRIVES, HASH, LINK, LIST_BULLETS, LIST_PLUS,
            MAGNIFYING_GLASS, MAGNIFYING_GLASS_MINUS, MAGNIFYING_GLASS_PLUS, MINUS, NOTE_PENCIL,
            PAUSE, PENCIL_SIMPLE, PLAY, PLUS, SIDEBAR_SIMPLE, SIGMA, SORT_ASCENDING, SQUARE,
            SQUARE_SPLIT_HORIZONTAL, TEXT_AA, TRASH, TRAY_ARROW_DOWN, X,
        };
    }
}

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
    Play,
    Pause,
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
    Sidebar,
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
    Tags,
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

    fn circle(&self, x: f32, y: f32, r: f32) {
        self.p.circle_stroke(self.raw(x, y), r * self.h, self.s);
    }

    fn dot(&self, x: f32, y: f32, r: f32) {
        self.p
            .circle_filled(self.raw(x, y), r * self.h, self.s.color);
    }
}

static FAMILY: LazyLock<egui::FontFamily> =
    LazyLock::new(|| egui::FontFamily::Name(ph::regular::FONT_NAME.into()));

pub fn add_font(defs: &mut egui::FontDefinitions) {
    defs.font_data.insert(
        ph::regular::FONT_NAME.into(),
        Arc::new(egui::FontData::from_static(&ph::regular::FONT)),
    );
    defs.families
        .insert(FAMILY.clone(), vec![ph::regular::FONT_NAME.into()]);
}

fn glyph(icon: Icon) -> Option<&'static str> {
    use ph::regular as g;
    Some(match icon {
        Icon::Copy => g::COPY,
        Icon::Check => g::CHECK,
        Icon::Window => g::APP_WINDOW,
        Icon::Fullscreen => g::CORNERS_OUT,
        Icon::ZoomIn => g::MAGNIFYING_GLASS_PLUS,
        Icon::ZoomOut => g::MAGNIFYING_GLASS_MINUS,
        Icon::Reset => g::ARROW_COUNTER_CLOCKWISE,
        Icon::Up => g::CARET_UP,
        Icon::Down => g::CARET_DOWN,
        Icon::Close => g::X,
        Icon::Minimize | Icon::Minus => g::MINUS,
        Icon::Maximize => g::SQUARE,
        Icon::Folder => g::FOLDER,
        Icon::Search => g::MAGNIFYING_GLASS,
        Icon::List => g::LIST_BULLETS,
        Icon::Link => g::LINK,
        Icon::Sigma => g::SIGMA,
        Icon::Calendar => g::CALENDAR_BLANK,
        Icon::Today => g::CALENDAR_DOT,
        Icon::Clock => g::CLOCK,
        Icon::More => g::DOTS_THREE,
        Icon::Grip => g::DOTS_SIX_VERTICAL,
        Icon::GripH => g::DOTS_SIX,
        Icon::Plus => g::PLUS,
        Icon::Left => g::CARET_LEFT,
        Icon::Play => g::PLAY,
        Icon::Pause => g::PAUSE,
        Icon::Right => g::CARET_RIGHT,
        Icon::Back => g::ARROW_LEFT,
        Icon::Forward => g::ARROW_RIGHT,
        Icon::Undo => g::ARROW_U_UP_LEFT,
        Icon::Redo => g::ARROW_U_UP_RIGHT,
        Icon::Trash => g::TRASH,
        Icon::Edit => g::PENCIL_SIMPLE,
        Icon::External => g::ARROW_SQUARE_OUT,
        Icon::Source => g::CODE,
        Icon::Live => g::NOTE_PENCIL,
        Icon::Split => g::SQUARE_SPLIT_HORIZONTAL,
        Icon::Sidebar => g::SIDEBAR_SIMPLE,
        Icon::Preview => g::EYE,
        Icon::Sync => g::ARROWS_DOWN_UP,
        Icon::Sort => g::SORT_ASCENDING,
        Icon::Fit => g::FRAME_CORNERS,
        Icon::FitWidth => g::ARROWS_OUT_LINE_HORIZONTAL,
        Icon::FitHeight => g::ARROWS_OUT_LINE_VERTICAL,
        Icon::Contrast => g::CIRCLE_HALF,
        Icon::Case => g::TEXT_AA,
        #[cfg(feature = "git")]
        Icon::GitBranch => g::GIT_BRANCH,
        #[cfg(feature = "git")]
        Icon::Push => g::ARROW_LINE_UP,
        #[cfg(feature = "git")]
        Icon::Pull => g::ARROW_LINE_DOWN,
        #[cfg(feature = "git")]
        Icon::Fetch => g::TRAY_ARROW_DOWN,
        #[cfg(feature = "git")]
        Icon::Remotes => g::HARD_DRIVES,
        #[cfg(feature = "git")]
        Icon::Stage => g::LIST_PLUS,
        #[cfg(feature = "graph")]
        Icon::Graph => g::GRAPH,
        Icon::Tags => g::HASH,
        Icon::ActualSize | Icon::Word | Icon::Regex => return None,
    })
}

pub fn paint(p: &Painter, r: Rect, icon: Icon, color: Color32) {
    let Some(g) = glyph(icon) else {
        return drawn(p, r, icon, color);
    };
    let size = r.width().min(r.height()) * 0.8;
    p.text(
        r.center(),
        egui::Align2::CENTER_CENTER,
        g,
        egui::FontId::new(size, FAMILY.clone()),
        color,
    );
}

fn drawn(p: &Painter, r: Rect, icon: Icon, color: Color32) {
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
    match icon {
        Icon::ActualSize => {
            for x in [-0.8, 0.8] {
                pen.path(&[(x - 0.4, -0.6), (x, -1.0), (x, 1.0)]);
            }
            pen.dot(0.0, -0.4, 0.17);
            pen.dot(0.0, 0.45, 0.17);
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
        _ => {}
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
