use egui::{
    Align2, Context, Id, LayerId, Order, Ui, Vec2, ViewportBuilder, ViewportClass, ViewportCommand,
    ViewportId,
};
use iron_sheets_app_core::i18n::tr;
use iron_sheets_core::config::{AuxWindowGeom, ScreenRect};

pub struct AuxSpec<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub default_size: Vec2,
    pub min_size: Vec2,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Shown {
    pub close: bool,
    pub geom_changed: bool,
}

#[derive(Clone, Copy)]
struct Initial {
    size: Vec2,
    pos: Option<egui::Pos2>,
}

fn initial_key(spec: &AuxSpec) -> Id {
    Id::unique(("aux_window_initial", spec.id))
}

pub fn viewport_id(spec_id: &str) -> ViewportId {
    ViewportId::from_hash_of(("aux_window", spec_id))
}

fn main_key(spec: &AuxSpec) -> Id {
    Id::unique(("aux_window_main", spec.id))
}

pub fn reset(ctx: &Context, spec: &AuxSpec) {
    let key = initial_key(spec);
    if ctx.data(|d| d.get_temp::<Initial>(key)).is_some() {
        ctx.data_mut(|d| d.remove::<Initial>(key));
    }
    let key = main_key(spec);
    if ctx.data(|d| d.get_temp::<MainSeen>(key)).is_some() {
        ctx.data_mut(|d| d.remove::<MainSeen>(key));
    }
}

fn main_rect(ctx: &Context) -> Option<egui::Rect> {
    ctx.input(|i| {
        i.viewport()
            .outer_rect
            .filter(|_| i.viewport().minimized != Some(true))
    })
    .filter(|_| ctx.viewport_id() == ViewportId::ROOT)
    .map(|r| unzoom(ctx, r))
    .filter(|r| r.is_finite() && r.width() > 0.0)
}

#[derive(Clone, Copy)]
struct MainSeen {
    rect: egui::Rect,
    scale: Option<f32>,
}

fn screen(r: egui::Rect) -> ScreenRect {
    ScreenRect {
        x: r.min.x,
        y: r.min.y,
        w: r.width(),
        h: r.height(),
    }
}

fn follow(
    prev: egui::Rect,
    now: egui::Rect,
    aux: egui::Rect,
    monitor: Option<Vec2>,
) -> Option<egui::Pos2> {
    if prev.intersects(now) {
        return None;
    }
    let m = monitor.unwrap_or(prev.size()).max(prev.size());
    if !egui::Rect::from_min_max(prev.max - m, prev.min + m).intersects(aux) {
        return None;
    }
    let to = aux.min + (now.min - prev.min);
    let g = AuxWindowGeom {
        width: aux.width(),
        height: aux.height(),
        x: Some(to.x),
        y: Some(to.y),
        open: true,
    }
    .place(Some(screen(now)), monitor.map(|m| (m.x, m.y)));
    Some(egui::pos2(g.x?, g.y?))
}

#[derive(Clone, Debug, PartialEq)]
enum Stage {
    Want,
    Waiting,
    Close(String),
    Create(String),
}

#[derive(Clone, Debug, PartialEq)]
struct Activation {
    id: String,
    end: f64,
    stage: Stage,
}

fn activation_key() -> Id {
    Id::unique("aux_window_activation")
}

fn wayland() -> bool {
    cfg!(all(target_os = "linux", feature = "wayland"))
        && ["WAYLAND_DISPLAY", "WAYLAND_SOCKET"]
            .iter()
            .any(|v| std::env::var_os(v).is_some_and(|v| !v.is_empty()))
}

fn step(a: Activation, now: f64, token: Option<String>) -> Option<Activation> {
    let (stage, end) = match (a.stage, token) {
        (Stage::Want, _) => (Stage::Waiting, now + 1.0),
        (Stage::Waiting, Some(t)) => (Stage::Close(t), now + 1.0),
        (stage, _) => (stage, a.end),
    };
    (now < end).then_some(Activation {
        id: a.id,
        end,
        stage,
    })
}

pub fn activate(ctx: &Context, frame: &mut eframe::Frame) {
    let key = activation_key();
    let Some(a) = ctx.data(|d| d.get_temp::<Activation>(key)) else {
        return;
    };
    if a.stage == Stage::Want {
        frame.request_activation_token();
    }
    let next = step(a, ctx.input(|i| i.time), frame.take_activation_token());
    if next.is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
    ctx.data_mut(|d| match next {
        Some(n) => {
            d.insert_temp(key, n);
        }
        None => d.remove::<Activation>(key),
    });
}

pub fn is_native(ctx: &Context) -> bool {
    !ctx.embed_viewports()
}

pub(crate) fn unzoom(ctx: &Context, r: egui::Rect) -> egui::Rect {
    r * ctx.zoom_factor()
}

pub(crate) fn rezoom(
    ctx: &Context,
    b: ViewportBuilder,
    size: Vec2,
    pos: Option<egui::Pos2>,
) -> ViewportBuilder {
    let z = ctx.zoom_factor();
    let b = b.with_inner_size(size / z);
    match pos {
        Some(p) => b.with_position(egui::pos2(p.x / z, p.y / z)),
        None => b,
    }
}

pub(crate) fn sane_pos(x: f32, y: f32) -> bool {
    let top = if cfg!(windows) { -20_000.0 } else { -50.0 };
    x.is_finite() && y.is_finite() && x.abs() < 20_000.0 && (top..20_000.0).contains(&y)
}

#[cfg(not(windows))]
pub(crate) fn on_a_monitor(_: egui::Pos2, _: f32, _: f32) -> bool {
    true
}

#[cfg(windows)]
pub(crate) fn on_a_monitor(pos: egui::Pos2, width: f32, scale: f32) -> bool {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromRect};
    let px = |v: f32| (v * scale) as i32;
    let title_bar = RECT {
        left: px(pos.x),
        top: px(pos.y),
        right: px(pos.x + width),
        bottom: px(pos.y + 30.0),
    };
    // SAFETY: the pointer is to a live RECT that the call only reads.
    !unsafe { MonitorFromRect(&title_bar, MONITOR_DEFAULTTONULL) }.is_null()
}

#[derive(Clone, Copy, Debug)]
pub struct Placed {
    vid: ViewportId,
    focus: bool,
    created: bool,
    jump: Option<(egui::Rect, egui::Rect)>,
    monitor: Option<Vec2>,
}

impl Placed {
    pub fn merge(self, newer: Placed) -> Placed {
        Placed {
            focus: self.focus || newer.focus,
            created: self.created || newer.created,
            jump: newer.jump.or(self.jump),
            ..newer
        }
    }

    pub fn pending(&self) -> bool {
        self.focus || self.created || self.jump.is_some()
    }

    pub fn consumed(&mut self) {
        self.focus = false;
        self.created = false;
        self.jump = None;
    }

    pub fn viewport(&self) -> ViewportId {
        self.vid
    }
}

pub fn prepare(
    ctx: &Context,
    spec: &AuxSpec,
    geom: &AuxWindowGeom,
    focus: bool,
) -> Option<(ViewportBuilder, Placed)> {
    let akey = activation_key();
    match ctx
        .data(|d| d.get_temp::<Activation>(akey))
        .filter(|a| a.id == spec.id)
    {
        Some(Activation {
            id,
            end,
            stage: Stage::Close(t),
        }) => {
            let stage = Stage::Create(t);
            ctx.data_mut(|d| d.insert_temp(akey, Activation { id, end, stage }));
            reset(ctx, spec);
            ctx.request_repaint();
            return None;
        }
        Some(Activation {
            stage: Stage::Create(t),
            ..
        }) => {
            ctx.data_mut(|d| d.remove::<Activation>(akey));
            // SAFETY: set on the UI thread right before egui-winit creates this window and removes it again; C `getenv` on other threads can still race.
            unsafe { std::env::set_var("XDG_ACTIVATION_TOKEN", t) };
        }
        _ => {}
    }
    let vid = viewport_id(spec.id);
    let key = initial_key(spec);
    let first = ctx.data(|d| d.get_temp::<Initial>(key));
    if focus && first.is_some() && wayland() {
        let (id, end, stage) = (spec.id.to_owned(), 0.0, Stage::Want);
        ctx.data_mut(|d| d.insert_temp(akey, Activation { id, end, stage }));
        ctx.request_repaint();
    }
    let main = main_rect(ctx);
    let monitor = ctx
        .input(|i| i.viewport().monitor_size)
        .map(|m| m * ctx.zoom_factor());
    let initial = first.unwrap_or_else(|| {
        let g = geom.place(main.map(screen), monitor.map(|m| (m.x, m.y)));
        let size = Vec2::new(g.width, g.height).max(spec.min_size);
        let pos = g.x.zip(g.y).map(|(x, y)| egui::pos2(x, y));
        let i = Initial { size, pos };
        ctx.data_mut(|d| d.insert_temp(key, i));
        i
    });
    let mkey = main_key(spec);
    let scale = ctx.input(|i| i.viewport().native_pixels_per_point);
    let jump = ctx
        .data(|d| d.get_temp::<MainSeen>(mkey))
        .filter(|p| p.scale == scale)
        .zip(main)
        .map(|(prev, now)| (prev.rect, now))
        .filter(|(prev, now)| prev != now);
    if let Some(rect) = main {
        ctx.data_mut(|d| d.insert_temp(mkey, MainSeen { rect, scale }));
    }
    let builder = rezoom(
        ctx,
        ViewportBuilder::default()
            .with_title(spec.title)
            .with_app_id(crate::app::APP_ID)
            .with_min_inner_size(spec.min_size),
        initial.size,
        initial.pos,
    );
    let placed = Placed {
        vid,
        focus,
        created: first.is_none(),
        jump,
        monitor,
    };
    Some((builder, placed))
}

pub fn window_ui(
    ui: &mut Ui,
    class: ViewportClass,
    p: &Placed,
    geom: &mut AuxWindowGeom,
    add: impl FnOnce(&mut Ui),
) -> Shown {
    let vid = p.vid;
    let ctx = ui.ctx().clone();
    let mut out = Shown::default();
    let (close_requested, inner, outer, minimized) = ctx.input(|i| {
        let v = i.viewport();
        (
            v.close_requested(),
            v.inner_rect.unwrap_or_else(|| i.viewport_rect()),
            v.outer_rect,
            v.minimized.unwrap_or(false),
        )
    });
    if p.focus && minimized {
        ctx.send_viewport_cmd_to(vid, ViewportCommand::Minimized(false));
    }
    if p.created || p.focus {
        ctx.send_viewport_cmd_to(vid, ViewportCommand::Focus);
    }
    let (inner, outer) = (unzoom(&ctx, inner), outer.map(|o| unzoom(&ctx, o)));
    if !minimized {
        let mut g = *geom;
        if let Some(r) = Some(inner).filter(|r| r.width() >= 100.0 && r.height() >= 100.0) {
            g.width = r.width();
            g.height = r.height();
        }
        if let Some(o) = outer {
            g.x = Some(o.min.x);
            g.y = Some(o.min.y);
        }
        if let Some(to) = p
            .jump
            .zip(outer)
            .and_then(|((prev, now), o)| follow(prev, now, o, p.monitor))
        {
            let to = to / ctx.zoom_factor();
            ctx.send_viewport_cmd_to(vid, ViewportCommand::OuterPosition(to));
        }
        if g.moved_from(geom) {
            *geom = g;
            out.geom_changed = true;
        }
    }
    if close_requested {
        out.close = true;
    }
    egui::CentralPanel::default().show(ui, |ui| {
        if class == ViewportClass::EmbeddedWindow {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                if ui.button(tr("Close")).clicked() {
                    out.close = true;
                }
            });
        }
        if !minimized {
            add(ui);
        }
    });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        out.close = true;
    }
    out
}

pub(crate) fn show_embedded(
    ctx: &Context,
    spec: &AuxSpec,
    focus: bool,
    mut add: impl FnMut(&mut Ui),
) -> Shown {
    let screen = ctx.content_rect();
    let room = screen.shrink(6.0);
    let size = Vec2::new(
        spec.default_size.x.min(room.width()),
        spec.default_size.y.min(room.height()),
    );
    let mut open = true;
    let win_id = Id::unique(("aux_window_embedded", spec.id));
    let layer = LayerId::new(Order::Middle, win_id);
    if focus {
        ctx.move_to_top(layer);
    }
    egui::Window::new(spec.title)
        .id(win_id)
        .open(&mut open)
        .pivot(Align2::CENTER_CENTER)
        .default_pos(screen.center())
        .default_size(size)
        .min_size(size.min(spec.min_size))
        .max_size(room.size())
        .constrain_to(room)
        .collapsible(false)
        .show(ctx, |ui| add(ui));
    let mut out = Shown {
        close: !open,
        geom_changed: false,
    };
    if ctx.top_layer_id() == Some(layer)
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        out.close = true;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{Activation, Stage, follow, step};

    #[cfg(windows)]
    #[test]
    fn a_title_bar_counts_as_seen_only_on_a_monitor() {
        use super::{on_a_monitor, sane_pos};
        assert!(on_a_monitor(egui::pos2(10.0, 10.0), 300.0, 1.0));
        assert!(on_a_monitor(egui::pos2(-200.0, 10.0), 300.0, 1.5));
        assert!(!on_a_monitor(egui::pos2(19_000.0, 19_000.0), 300.0, 1.0));
        assert!(!on_a_monitor(egui::pos2(10.0, -19_000.0), 300.0, 1.0));
        assert!(sane_pos(10.0, -900.0), "a monitor above the first one");
    }

    #[test]
    fn the_window_follows_the_main_window_only_when_it_jumps_to_another_place() {
        let main =
            |x: f32| egui::Rect::from_min_size(egui::pos2(x, 10.0), egui::vec2(1200.0, 800.0));
        let aux =
            |x: f32| egui::Rect::from_min_size(egui::pos2(x, 100.0), egui::vec2(760.0, 560.0));
        let fhd = Some(egui::vec2(1920.0, 1080.0));
        assert_eq!(
            follow(main(0.0), main(1920.0), aux(100.0), fhd),
            Some(egui::pos2(2020.0, 100.0))
        );
        assert_eq!(
            follow(main(1920.0), main(0.0), aux(2020.0), fhd),
            Some(egui::pos2(100.0, 100.0))
        );
        assert_eq!(
            follow(main(0.0), main(1920.0), aux(2500.0), fhd),
            None,
            "a window on the other monitor stays"
        );
        assert_eq!(
            follow(main(0.0), main(30.0), aux(100.0), fhd),
            None,
            "a drag"
        );
        assert_eq!(
            follow(main(0.0), main(600.0), aux(100.0), fhd),
            None,
            "a snap"
        );
    }

    #[test]
    fn a_saved_window_reopens_at_its_saved_size_and_place_under_zoom() {
        let ctx = egui::Context::default();
        ctx.set_zoom_factor(1.25);
        let inner = egui::Rect::from_min_size(egui::pos2(40.0, 30.0), egui::vec2(600.0, 400.0));
        let saved = super::unzoom(&ctx, inner);
        let b = super::rezoom(
            &ctx,
            egui::ViewportBuilder::default(),
            saved.size(),
            Some(saved.min),
        );
        assert_eq!(b.inner_size, Some(inner.size()));
        assert_eq!(b.position, Some(inner.min));
    }

    fn at(stage: Stage, end: f64) -> Activation {
        let id = "s".into();
        Activation { id, end, stage }
    }

    #[test]
    fn activation_waits_for_the_token_then_closes_and_creates_once() {
        let waiting = at(Stage::Waiting, 11.0);
        assert_eq!(
            step(at(Stage::Want, 0.0), 10.0, None),
            Some(waiting.clone())
        );
        assert_eq!(step(waiting.clone(), 10.5, None), Some(waiting.clone()));
        assert_eq!(
            step(waiting.clone(), 11.5, None),
            None,
            "gives up without a token"
        );
        let close = at(Stage::Close("t".into()), 11.9);
        assert_eq!(
            step(waiting, 10.9, Some("t".into())),
            Some(close),
            "a token restarts the clock"
        );
        let create = at(Stage::Create("t".into()), 11.9);
        assert_eq!(step(create.clone(), 11.0, None), Some(create.clone()));
        assert_eq!(
            step(create, 12.0, None),
            None,
            "a recreate nobody took expires"
        );
    }
}
