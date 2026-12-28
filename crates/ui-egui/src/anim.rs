use egui::{
    Color32, Id, Painter, PopupCloseBehavior, Pos2, Shape, Stroke, Ui, emath::easing, vec2,
};

pub const DURATION: f32 = 0.08;

pub fn duration(animations: bool, speed: f32) -> f32 {
    if animations {
        DURATION / speed.clamp(0.25, 4.0)
    } else {
        0.0
    }
}

#[derive(Clone, Copy)]
pub enum Group {
    Menus,
    Slide,
    Tree,
    Zoom,
    Caret,
}

thread_local! {
    static GROUPS: std::cell::Cell<u8> = const { std::cell::Cell::new(0b11111) };
}

pub fn set_groups(c: &iron_sheets_core::config::AppConfig) {
    let bits = [
        c.anim_menus,
        c.anim_slide,
        c.anim_tree,
        c.anim_zoom,
        c.anim_caret,
    ]
    .iter()
    .enumerate()
    .fold(0, |m, (i, on)| m | u8::from(*on) << i);
    GROUPS.with(|g| g.set(bits));
}

pub fn enabled(g: Group) -> bool {
    GROUPS.with(|b| b.get() >> g as u8 & 1 == 1)
}

pub fn bool_t(ui: &Ui, id: Id, open: bool, group: Group) -> f32 {
    let time = if enabled(group) {
        ui.style().animation_time
    } else {
        0.0
    };
    ui.ctx()
        .animate_bool_with_time_and_easing(id, open, time, easing::cubic_out)
}

pub fn ease_out(t: f32) -> f32 {
    easing::cubic_out(t.clamp(0.0, 1.0))
}

pub const ARROW_R: f32 = 4.0;

pub fn chevron_points(c: Pos2, r: f32, t: f32) -> [Pos2; 3] {
    let base = [vec2(-0.7 * r, -r), vec2(0.7 * r, 0.0), vec2(-0.7 * r, r)];
    let a = t.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
    let (s, co) = a.sin_cos();
    base.map(|p| c + vec2(p.x * co - p.y * s, p.x * s + p.y * co))
}

pub fn arrow(painter: &Painter, c: Pos2, t: f32, color: Color32) {
    painter.add(Shape::convex_polygon(
        chevron_points(c, ARROW_R, t).to_vec(),
        color,
        Stroke::NONE,
    ));
}

pub const CHEVRON_SIZE: f32 = 12.0;

pub fn menu_button<R>(
    ui: &mut Ui,
    id: Id,
    label: &str,
    with_chevron: bool,
    content: impl FnOnce(&mut Ui) -> R,
) -> (egui::Response, Option<egui::InnerResponse<R>>) {
    menu_button_with(
        ui,
        id,
        label,
        with_chevron,
        PopupCloseBehavior::CloseOnClick,
        content,
    )
}

pub fn menu_button_with<R>(
    ui: &mut Ui,
    id: Id,
    label: &str,
    with_chevron: bool,
    close: PopupCloseBehavior,
    content: impl FnOnce(&mut Ui) -> R,
) -> (egui::Response, Option<egui::InnerResponse<R>>) {
    let cfg = egui::containers::menu::MenuConfig::new().close_behavior(close);
    let was_open: bool = ui.data(|d| d.get_temp(id)).unwrap_or(false);
    let fade_id = id.with("fade");
    let body = |ui: &mut Ui| {
        let a = popup_fade(ui, fade_id);
        ui.set_opacity(a);
        content(ui)
    };
    let (resp, inner) = if with_chevron {
        let t = bool_t(ui, id.with("chev"), was_open, Group::Menus);
        let color = ui.visuals().weak_text_color();
        let chev = egui::Atom::paint(vec2(CHEVRON_SIZE, CHEVRON_SIZE), move |ui, args| {
            arrow(ui.painter(), args.rect.center(), t, color);
        });
        egui::containers::menu::MenuButton::new((chev, label))
            .config(cfg)
            .ui(ui, body)
    } else {
        egui::containers::menu::MenuButton::new(label)
            .config(cfg)
            .ui(ui, body)
    };
    let open = inner.is_some();
    if open != was_open {
        if !open {
            popup_closed(ui, fade_id);
        }
        ui.data_mut(|d| d.insert_temp(id, open));
        ui.ctx().request_repaint();
    }
    ui.ctx()
        .accesskit_node_builder(resp.id, |b| b.set_expanded(open));
    (resp, inner)
}

pub fn icon_menu<R>(
    ui: &mut Ui,
    id: Id,
    icon: crate::icons::Icon,
    name: &str,
    close: PopupCloseBehavior,
    content: impl FnOnce(&mut Ui) -> R,
) -> (egui::Response, Option<egui::InnerResponse<R>>) {
    let was_open: bool = ui.data(|d| d.get_temp(id)).unwrap_or(false);
    let fade_id = id.with("fade");
    let (resp, inner) = crate::icons::menu(ui, icon, name, was_open, close, |ui| {
        let a = popup_fade(ui, fade_id);
        ui.set_opacity(a);
        content(ui)
    });
    let open = inner.is_some();
    if open != was_open {
        if !open {
            popup_closed(ui, fade_id);
        }
        ui.data_mut(|d| d.insert_temp(id, open));
        ui.ctx().request_repaint();
    }
    ui.ctx()
        .accesskit_node_builder(resp.id, |b| b.set_expanded(open));
    (resp, inner)
}

#[derive(Clone, Copy)]
struct KeyMenu {
    popup: Id,
    at: egui::Pos2,
    entry: Option<Id>,
    pass: u64,
}

pub fn menu_key(resp: &egui::Response) -> bool {
    resp.has_focus()
        && resp.ctx.input(|i| {
            i.key_pressed(egui::Key::Menu) || (i.modifiers.shift && i.key_pressed(egui::Key::F10))
        })
}

pub fn open_by_key(resp: &egui::Response, at: egui::Pos2) {
    let (ctx, popup) = (&resp.ctx, egui::Popup::default_response_id(resp));
    resp.surrender_focus();
    egui::Popup::open_id(ctx, popup);
    let pass = ctx.cumulative_pass_nr();
    let menu = KeyMenu {
        popup,
        at,
        entry: None,
        pass,
    };
    ctx.data_mut(|d| d.insert_temp(Id::NULL.with("key_menu"), menu));
    ctx.request_repaint();
}

pub fn key_menu(resp: &egui::Response) -> Option<egui::Pos2> {
    let (ctx, popup) = (&resp.ctx, egui::Popup::default_response_id(resp));
    let id = Id::NULL.with("key_menu");
    let mut menu = ctx
        .data(|d| d.get_temp::<KeyMenu>(id))
        .filter(|m| m.popup == popup)?;
    let (pass, focused) = (ctx.cumulative_pass_nr(), ctx.memory(egui::Memory::focused));
    let left = pass > menu.pass + 1 || resp.secondary_clicked();
    if left || !egui::Popup::is_id_open(ctx, popup) {
        ctx.data_mut(|d| d.remove::<KeyMenu>(id));
        if !left && (focused.is_none() || focused == menu.entry) {
            resp.request_focus();
        }
        return None;
    }
    if focused.is_some() {
        menu.entry = focused;
    } else if menu.entry.is_none() {
        ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::Down));
    }
    menu.pass = pass;
    ctx.data_mut(|d| d.insert_temp(id, menu));
    Some(menu.at)
}

pub fn context_menu(
    resp: &egui::Response,
    close: PopupCloseBehavior,
    content: impl FnOnce(&mut Ui),
) {
    let close = if resp.secondary_clicked() {
        PopupCloseBehavior::IgnoreClicks
    } else {
        close
    };
    if menu_key(resp) {
        open_by_key(resp, resp.rect.left_bottom());
    }
    let mut menu = egui::Popup::context_menu(resp).close_behavior(close);
    if let Some(at) = key_menu(resp) {
        menu = menu.at_position(at);
    }
    menu.show(content);
}

pub fn popup_fade(ui: &Ui, id: Id) -> f32 {
    let now = ui.input(|i| i.time);
    let t0: f64 = ui.data_mut(|d| *d.get_temp_mut_or_insert_with(id, || now));
    let dur = f64::from(ui.style().animation_time);
    if dur <= 0.0 || !enabled(Group::Menus) {
        return 1.0;
    }
    let t = ((now - t0) / dur).clamp(0.0, 1.0) as f32;
    if t < 1.0 {
        ui.ctx().request_repaint();
    }
    ease_out(t)
}

pub fn popup_closed(ui: &Ui, id: Id) {
    ui.data_mut(|d| d.remove::<f64>(id));
}

pub const HIT_PULSE_SECS: f64 = 0.9;

pub fn hit_pulse(age: f64, on: bool) -> Option<f32> {
    (on && (0.0..HIT_PULSE_SECS).contains(&age)).then(|| {
        let t = age / HIT_PULSE_SECS;
        ((t * 3.0 * std::f64::consts::PI).sin().powi(2) * (1.0 - 0.4 * t)) as f32
    })
}

pub fn hit_pulse_since(ctx: &egui::Context, since: f64, on: bool) -> f32 {
    let p = hit_pulse(ctx.input(|i| i.time) - since, on);
    if p.is_some() {
        ctx.request_repaint();
    }
    p.unwrap_or(0.0)
}

pub fn hit_pulse_now(
    ctx: &egui::Context,
    hit: &mut iron_sheets_app_core::tabs::HitMark,
    on: bool,
) -> f32 {
    let now = ctx.input(|i| i.time);
    hit_pulse_since(ctx, *hit.since.get_or_insert(now), on)
}

pub const HIT_FILL: Color32 = Color32::from_rgba_premultiplied(110, 60, 0, 110);

pub fn hit_rect(r: egui::Rect, pulse: f32) -> egui::Rect {
    r.expand(3.0 * pulse.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn hit_pulse_beats_three_times_then_rests_and_off_never_pulses() {
        let p = |t| hit_pulse(t, true);
        let peaks = [0.15, 0.45, 0.75].map(|t| p(t).unwrap_or(0.0));
        assert!(peaks.iter().all(|&x| x > 0.5), "{peaks:?}");
        assert!(p(0.0).unwrap_or(1.0) < 0.01, "starts at the steady fill");
        assert!(p(0.3).unwrap_or(1.0) < 0.01, "a trough between beats");
        assert_eq!(p(HIT_PULSE_SECS), None, "done: the steady fill stays");
        assert_eq!(hit_pulse(0.15, false), None);
        let r = egui::Rect::from_min_max(pos2(10.0, 10.0), pos2(20.0, 20.0));
        assert_eq!(hit_rect(r, 0.0), r, "at rest the mark hugs the text");
        assert_eq!(
            hit_rect(r, 1.0).width(),
            16.0,
            "a beat grows it on every side"
        );
        assert_eq!(hit_rect(r, -1.0), r);
    }

    #[test]
    fn easing_is_monotone_with_fixed_ends() {
        assert_eq!(ease_out(0.0), 0.0);
        assert_eq!(ease_out(1.0), 1.0);
        let mut prev = 0.0;
        for i in 1..=20 {
            let v = ease_out(i as f32 / 20.0);
            assert!(v >= prev);
            prev = v;
        }
        assert!(ease_out(0.5) > 0.5, "ease-out starts fast");
    }

    #[test]
    fn chevron_rotates_from_right_to_down() {
        let c = pos2(10.0, 10.0);
        let closed = chevron_points(c, 4.0, 0.0);
        let open = chevron_points(c, 4.0, 1.0);
        assert!(closed[1].x > closed[0].x && (closed[1].y - c.y).abs() < 1e-4);
        assert!(open[1].y > open[0].y && (open[1].x - c.x).abs() < 1e-4);
        let half = chevron_points(c, 4.0, 0.5);
        assert!(
            half[1].x > c.x && half[1].y > c.y,
            "in between: pointing down-right"
        );
    }

    #[test]
    fn bool_animation_runs_then_requests_no_more_frames() {
        for reduce in [false, true] {
            let ctx = egui::Context::default();
            ctx.all_styles_mut(|s| s.animation_time = duration(!reduce, 1.0));
            let id = Id::NULL.with("t");
            let mut values = Vec::new();
            let mut repaint_frames = 0;
            for frame in 0..30 {
                let raw = egui::RawInput {
                    time: Some(f64::from(frame) / 60.0),
                    predicted_dt: 1.0 / 60.0,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(raw, |ui| {
                    values.push(bool_t(ui, id, frame >= 5, Group::Tree));
                });
                out.textures_delta.clear();
                if frame >= 2
                    && out
                        .viewport_output
                        .values()
                        .any(|v| v.repaint_delay == std::time::Duration::ZERO)
                {
                    repaint_frames += 1;
                }
            }
            assert!(
                values.windows(2).all(|w| w[1] >= w[0] - 1e-6),
                "monotone: {values:?}"
            );
            assert_eq!(values[4], 0.0);
            assert_eq!(*values.last().unwrap(), 1.0);
            if reduce {
                assert_eq!(values[5], 1.0, "instant");
                assert_eq!(repaint_frames, 0, "no frame requested");
            } else {
                assert!(
                    values[5] > 0.0 && values[5] < 1.0,
                    "in between on the first frame: {}",
                    values[5]
                );
                assert!(
                    (4..=8).contains(&repaint_frames),
                    "{repaint_frames} frames asked for a repaint"
                );
                assert!(values[15..].iter().all(|v| *v == 1.0));
            }
        }
    }

    #[test]
    fn reduced_motion_is_instant() {
        assert_eq!(duration(false, 1.0), 0.0);
        assert_eq!(duration(true, 1.0), DURATION);
        assert_eq!(duration(true, 2.0), DURATION / 2.0);
        assert!(duration(true, 0.0).is_finite() && duration(true, 0.0) > DURATION);
    }
}
