use egui::{
    Align2, Context, Id, LayerId, Order, Ui, Vec2, ViewportBuilder, ViewportClass, ViewportCommand,
    ViewportId,
};
use iron_sheets_app_core::i18n::tr;
use iron_sheets_core::config::AuxWindowGeom;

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

pub fn reset(ctx: &Context, spec: &AuxSpec) {
    let key = initial_key(spec);
    if ctx.data(|d| d.get_temp::<Initial>(key)).is_some() {
        ctx.data_mut(|d| d.remove::<Initial>(key));
    }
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
    x.is_finite() && y.is_finite() && x.abs() < 20_000.0 && (-50.0..20_000.0).contains(&y)
}

pub fn show(
    ctx: &Context,
    spec: &AuxSpec,
    geom: &mut AuxWindowGeom,
    focus: bool,
    mut add: impl FnMut(&mut Ui),
) -> Shown {
    if !is_native(ctx) {
        return show_embedded(ctx, spec, focus, add);
    }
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
            return Shown::default();
        }
        Some(Activation {
            stage: Stage::Create(t),
            ..
        }) => {
            ctx.data_mut(|d| d.remove::<Activation>(akey));
            // SAFETY: set on the UI thread right before egui-winit creates this window and removes it again; C `getenv` on other threads can still race (docs/issues/ui-aux-window-wayland-raise.md).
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
    let initial = first.unwrap_or_else(|| {
        let size = Vec2::new(geom.width, geom.height).max(spec.min_size);
        let pos = geom
            .x
            .zip(geom.y)
            .filter(|&(x, y)| sane_pos(x, y))
            .map(|(x, y)| egui::pos2(x, y));
        let i = Initial { size, pos };
        ctx.data_mut(|d| d.insert_temp(key, i));
        i
    });
    let builder = rezoom(
        ctx,
        ViewportBuilder::default()
            .with_title(spec.title)
            .with_app_id(crate::app::APP_ID)
            .with_min_inner_size(spec.min_size),
        initial.size,
        initial.pos,
    );
    let created = first.is_none();
    let mut out = Shown::default();
    let shown = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ctx.show_viewport_immediate(vid, builder, |ui, class| {
            let ctx = ui.ctx().clone();
            let (close_requested, inner, outer, minimized) = ctx.input(|i| {
                let v = i.viewport();
                (
                    v.close_requested(),
                    v.inner_rect.unwrap_or_else(|| i.viewport_rect()),
                    v.outer_rect,
                    v.minimized.unwrap_or(false),
                )
            });
            if focus && minimized {
                ctx.send_viewport_cmd_to(vid, ViewportCommand::Minimized(false));
            }
            if created || focus {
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
                let moved = (g.width - geom.width).abs() > 0.5
                    || (g.height - geom.height).abs() > 0.5
                    || g.x != geom.x
                    || g.y != geom.y;
                if moved {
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
                add(ui);
            });
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                out.close = true;
            }
        })
    }));
    if shown.is_err() {
        reset(ctx, spec);
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    out
}

fn show_embedded(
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
    use super::{Activation, Stage, step};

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
