use crate::anim::ease_out;
use egui::{Pos2, Vec2};

pub const FADE: f32 = 0.1;

pub const SNAP_VIEWPORTS: f32 = 1.0;

pub fn snap(delta: Vec2, view_h: f32) -> bool {
    delta.length() > view_h * SNAP_VIEWPORTS
}

pub fn glide(from: Pos2, to: Pos2, t0: f64, now: f64, dur: f32) -> (Pos2, bool) {
    if dur <= 0.0 || from == to || now >= t0 + dur as f64 {
        return (to, false);
    }
    (
        from.lerp(to, ease_out(((now - t0) / dur as f64) as f32)),
        true,
    )
}

pub fn duration(ms: u32, anim_time: f32) -> f32 {
    if ms == 0 {
        return 0.0;
    }
    ms.clamp(10, 200) as f32 / 1000.0 * anim_time / crate::anim::DURATION
}

pub fn tail(from: Pos2, to: Pos2, t0: f64, now: f64, dur: f32) -> Pos2 {
    if dur <= 0.0 || now >= t0 + dur as f64 {
        return to;
    }
    let e = ease_out(((now - t0) / dur as f64) as f32);
    from.lerp(to, e * e)
}

pub const TRAIL_MAX_MS: u32 = 300;
pub const TRAIL_ROWS: f32 = 3.0;
pub const TRAIL_GAP: f32 = 2.0;

pub fn trail_lag(ms: u32, anim_time: f32) -> f32 {
    ms.min(TRAIL_MAX_MS) as f32 / 1000.0 * anim_time / crate::anim::DURATION
}

pub fn trail_fits(dy: f32, row_h: f32) -> bool {
    dy.abs() <= row_h * TRAIL_ROWS
}

pub fn blink(since: f64, on: f32, off: f32, fade: f32) -> (f32, f32) {
    let total = on + off;
    let fade = fade.min(on).min(off).max(f32::EPSILON);
    let t = (since.max(0.0) % total as f64) as f32;
    let smooth = |x: f32| {
        let x = (x / fade).clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    if t < on - fade {
        (1.0, on - fade - t)
    } else if t < on {
        (1.0 - smooth(t - (on - fade)), 0.0)
    } else if t < total - fade {
        (0.0, total - fade - t)
    } else {
        (smooth(t - (total - fade)), 0.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub glide_ms: u32,
    pub trail_ms: u32,
    pub trail_opacity: f32,
    pub trail_width: f32,
    pub color: Option<egui::Color32>,
    pub glow: Option<egui::Color32>,
    pub blink: bool,
}

#[derive(Default)]
pub struct Caret {
    key: Option<(u64, u64)>,
    idx: usize,
    from: Pos2,
    to: Pos2,
    tail: Pos2,
    t0: f64,
    reset: f64,
    pub painted: Pos2,
    pub animating: bool,
    pub alpha: f32,
    pub trail_len: f32,
    pub wants_frame: bool,
}

impl Caret {
    pub fn hide(&mut self) {
        self.key = None;
        self.animating = false;
        self.trail_len = 0.0;
        self.alpha = 0.0;
        self.wants_frame = false;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        now: f64,
        dur: f32,
        lag: f32,
        (key, idx): ((u64, u64), usize),
        changed: bool,
        target: Pos2,
        view_h: f32,
    ) -> (Pos2, bool) {
        let same = self.key == Some(key);
        if !same || idx != self.idx || changed {
            self.reset = now;
        }
        if !same {
            (self.from, self.to, self.tail) = (target, target, target);
        } else if target != self.to {
            let (cur, _) = glide(self.from, self.to, self.t0, now, dur);
            let left = tail(self.tail, self.to, self.t0, now, dur + lag);
            let moved = idx != self.idx || changed;
            (self.from, self.tail) = if moved && dur > 0.0 && !snap(target - cur, view_h) {
                (cur, left)
            } else {
                (target, target)
            };
            (self.to, self.t0) = (target, now);
        }
        (self.key, self.idx) = (Some(key), idx);
        let (p, animating) = glide(self.from, self.to, self.t0, now, dur);
        (self.painted, self.animating) = (p, animating);
        (p, animating)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn paint_row(
        &mut self,
        ui: &egui::Ui,
        row: Option<egui::Rect>,
        key_idx: ((u64, u64), usize),
        changed: bool,
        view_h: f32,
        clip: egui::Rect,
        look: Look,
        origin: Pos2,
    ) {
        let Some(r) = row else {
            self.hide();
            return;
        };
        let mut style = ui.visuals().text_cursor;
        style.blink &= look.blink;
        if let Some(c) = look.color {
            style.stroke.color = c;
        }
        let now = ui.input(|i| i.time);
        let dur = duration(look.glide_ms, ui.style().animation_time);
        let lag = trail_lag(look.trail_ms, ui.style().animation_time);
        let (p, gliding) = self.update(now, dur, lag, key_idx, changed, r.center_top(), view_h);
        let (alpha, wake) = if style.blink {
            blink(self.since(now), style.on_duration, style.off_duration, FADE)
        } else {
            (1.0, f32::INFINITY)
        };
        self.alpha = alpha;
        let top = p + origin.to_vec2();
        let h = r.height();
        if alpha > 0.0 {
            let painter = ui.painter_at(clip);
            if let Some(gc) = look.glow {
                let bot = top + egui::vec2(0.0, h);
                let bw = style.stroke.width;
                let mut mesh = egui::Mesh::default();
                add_feathered_caret_glow(&mut mesh, top, bot, bw, gc, alpha);
                painter.add(egui::Shape::mesh(mesh));
            }
            let core_color = match look.glow {
                Some(_) => style.stroke.color.lerp_to_gamma(egui::Color32::WHITE, 0.65),
                None => style.stroke.color,
            };
            let stroke = egui::Stroke::new(style.stroke.width, core_color.gamma_multiply(alpha));
            painter.line_segment([top, top + egui::vec2(0.0, h)], stroke);
        }
        self.trail_len = 0.0;
        let moving = lag > 0.0 && self.tail != self.to && now < self.t0 + (dur + lag) as f64;
        let t = tail(self.tail, self.to, self.t0, now, dur + lag) + origin.to_vec2();
        let gap = style.stroke.width / 2.0 + TRAIL_GAP;
        let dx = t.x - top.x;
        let trailing = moving && trail_fits(self.to.y - self.tail.y, h) && dx.abs() > gap + 1.0;
        if trailing {
            self.trail_len = (top - t).length();
            let half = look.trail_width.clamp(0.0, 1.0) * h / 2.0;
            let cy = t.y + h / 2.0;
            let col = |a: f32| look.glow.unwrap_or(style.stroke.color).gamma_multiply(a);
            let head =
                col(look.trail_opacity.clamp(0.1, 1.0) * ((top.y - t.y) / h).abs().clamp(0.6, 1.0));
            let edge = top + egui::vec2(gap * dx.signum(), 0.0);
            let mut m = egui::Mesh::default();
            m.colored_vertex(edge, head);
            m.colored_vertex(edge + egui::vec2(0.0, h), head);
            m.colored_vertex(egui::pos2(t.x, cy + half), col(0.0));
            m.colored_vertex(egui::pos2(t.x, cy - half), col(0.0));
            m.add_triangle(0, 1, 2);
            m.add_triangle(0, 2, 3);
            ui.painter_at(clip).add(m);
        }
        self.wants_frame = gliding || trailing || wake == 0.0;
        if self.wants_frame {
            ui.request_repaint();
        } else if wake.is_finite() {
            ui.request_repaint_after_secs(wake);
        }
    }

    pub fn since(&self, now: f64) -> f64 {
        now - self.reset
    }
}

fn add_feathered_caret_glow(
    mesh: &mut egui::Mesh,
    top: Pos2,
    bot: Pos2,
    bw: f32,
    color: egui::Color32,
    alpha: f32,
) {
    use std::f32::consts::PI;
    const SEMI_STEPS: usize = 7;
    const RING_LEN: usize = 2 * (SEMI_STEPS + 1);
    const RINGS: [(f32, f32); 4] = [(0.6, 0.36), (2.2, 0.16), (4.8, 0.055), (8.5, 0.0)];

    let core_half_w = (bw * 0.5).max(0.6);
    let mid = egui::pos2(top.x, (top.y + bot.y) * 0.5);
    let mid_idx = mesh.vertices.len() as u32;
    mesh.colored_vertex(mid, color.gamma_multiply(alpha * 0.44));

    let mut ring_starts = [0u32; RINGS.len()];
    for (ri, &(ext, a)) in RINGS.iter().enumerate() {
        ring_starts[ri] = mesh.vertices.len() as u32;
        let rad = core_half_w + ext;
        let c = color.gamma_multiply(alpha * a);
        for s in 0..=SEMI_STEPS {
            let ang = PI + (s as f32 / SEMI_STEPS as f32) * PI;
            mesh.colored_vertex(top + egui::vec2(ang.cos(), ang.sin()) * rad, c);
        }
        for s in 0..=SEMI_STEPS {
            let ang = (s as f32 / SEMI_STEPS as f32) * PI;
            mesh.colored_vertex(bot + egui::vec2(ang.cos(), ang.sin()) * rad, c);
        }
    }

    let r0 = ring_starts[0];
    for i in 0..RING_LEN {
        let j = (i + 1) % RING_LEN;
        mesh.add_triangle(mid_idx, r0 + i as u32, r0 + j as u32);
    }
    for pair in ring_starts.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        for i in 0..RING_LEN {
            let j = (i + 1) % RING_LEN;
            mesh.add_triangle(a + i as u32, b + i as u32, b + j as u32);
            mesh.add_triangle(a + i as u32, b + j as u32, a + j as u32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn glide_eases_from_old_to_new_and_ends() {
        let (a, b) = (pos2(0.0, 0.0), pos2(10.0, 0.0));
        assert_eq!(glide(a, b, 1.0, 1.0, 0.08), (a, true));
        let (mid, on) = glide(a, b, 1.0, 1.04, 0.08);
        assert!(
            on && mid.x > 5.0 && mid.x < 10.0,
            "ease-out is past half way at half time: {mid:?}"
        );
        assert_eq!(glide(a, b, 1.0, 1.08, 0.08), (b, false));
        assert_eq!(
            glide(a, b, 1.0, 1.0, 0.0),
            (b, false),
            "zero duration snaps"
        );
    }

    #[test]
    fn duration_follows_setting_and_speed() {
        assert!((duration(45, crate::anim::DURATION) - 0.045).abs() < 1e-6);
        assert!(
            (duration(45, crate::anim::DURATION / 2.0) - 0.0225).abs() < 1e-6,
            "speed 2 halves it"
        );
        assert_eq!(duration(45, 0.0), 0.0, "animations off");
        assert_eq!(
            duration(0, crate::anim::DURATION),
            0.0,
            "0 ms is no glide, not the 10 ms floor"
        );
    }

    #[test]
    fn tail_lags_the_head_and_both_arrive() {
        let (a, b) = (pos2(0.0, 0.0), pos2(100.0, 0.0));
        for now in [1.01, 1.02, 1.03, 1.04] {
            let (head, _) = glide(a, b, 1.0, now, 0.05);
            assert!(
                tail(a, b, 1.0, now, 0.05).x < head.x,
                "tail behind at {now}"
            );
        }
        assert_eq!(tail(a, b, 1.0, 1.0, 0.05), a);
        assert_eq!(tail(a, b, 1.0, 1.05, 0.05), b);
        assert_eq!(
            tail(a, a, 1.0, 1.02, 0.05),
            a,
            "no move, no trail (snaps leave from == to)"
        );
    }

    #[test]
    fn tail_with_lag_trails_after_the_head_arrives_and_arrives_at_lag() {
        let (a, b) = (pos2(0.0, 0.0), pos2(100.0, 0.0));
        let (glide_d, lag) = (0.045_f32, 0.11_f32);
        let now = 1.0 + glide_d as f64 + 0.005;
        assert_eq!(
            glide(a, b, 1.0, now, glide_d),
            (b, false),
            "head has arrived"
        );
        let t = tail(a, b, 1.0, now, glide_d + lag);
        assert!(t.x > 0.0 && t.x < 90.0, "tail still on its way: {t:?}");
        assert_eq!(
            tail(a, b, 1.0, 1.0 + (glide_d + lag) as f64, glide_d + lag),
            b,
            "arrives after glide + lag"
        );
    }

    #[test]
    fn trail_options_are_clamped_and_gated() {
        let d = crate::anim::DURATION;
        assert_eq!(trail_lag(0, d), 0.0, "0 = no trail");
        assert!((trail_lag(110, d) - 0.11).abs() < 1e-6);
        assert!((trail_lag(9999, d) - 0.3).abs() < 1e-6, "clamped to 300 ms");
        assert_eq!(trail_lag(110, 0.0), 0.0, "animations off");
        assert!(
            (trail_lag(110, d / 2.0) - 0.055).abs() < 1e-6,
            "speed 2 halves it"
        );
        assert!(trail_fits(0.0, 20.0) && trail_fits(-60.0, 20.0));
        assert!(!trail_fits(61.0, 20.0), "more than 3 rows: no trail");
    }

    #[test]
    fn far_moves_snap() {
        assert!(!snap(Vec2::new(8.0, 0.0), 600.0));
        assert!(!snap(Vec2::new(0.0, 500.0), 600.0));
        assert!(snap(Vec2::new(0.0, 700.0), 600.0));
    }

    #[test]
    fn blink_is_solid_after_reset_fades_and_cycles() {
        let b = |t| blink(t, 0.5, 0.5, 0.1);
        assert_eq!(b(0.0).0, 1.0);
        let (a, wake) = b(0.3);
        assert_eq!(a, 1.0);
        assert!(
            (wake - 0.1).abs() < 1e-5,
            "next change is the fade-out start: {wake}"
        );
        let (a, wake) = b(0.45);
        assert!(a > 0.0 && a < 1.0 && wake == 0.0, "fading out: {a}");
        assert_eq!(b(0.7).0, 0.0);
        let (a, wake) = b(0.95);
        assert!(a > 0.0 && a < 1.0 && wake == 0.0, "fading in: {a}");
        assert_eq!(b(1.0).0, 1.0, "a new cycle starts solid");
        assert_eq!(b(5.3), (1.0, b(0.3).1));
    }

    #[test]
    fn a_new_move_keeps_the_trail_where_it_was() {
        let mut c = Caret::default();
        let k = (1, 0);
        let (dur, lag) = (0.05, 0.2);
        c.update(0.0, dur, lag, (k, 0), false, pos2(0.0, 0.0), 600.0);
        c.update(1.0, dur, lag, (k, 1), true, pos2(8.0, 0.0), 600.0);
        let left = tail(c.tail, c.to, c.t0, 1.04, dur + lag);
        assert!(
            left.x > 0.0 && left.x < 8.0,
            "the tail is on its way: {left:?}"
        );
        c.update(1.04, dur, lag, (k, 2), true, pos2(16.0, 0.0), 600.0);
        assert_eq!(
            c.tail, left,
            "the next move starts the tail where it was, not at the head"
        );
        assert!(c.from.x > left.x, "the head is ahead of the tail");
        c.update(9.0, dur, lag, (k, 3), true, pos2(0.0, 900.0), 600.0);
        assert_eq!(c.tail, pos2(0.0, 900.0), "a far move snaps the tail too");
    }

    #[test]
    fn update_glides_on_a_step_snaps_on_tab_change_and_far_move() {
        let mut c = Caret::default();
        let k = (1, 0);
        assert_eq!(
            c.update(0.0, 0.08, 0.0, (k, 0), false, pos2(0.0, 0.0), 600.0),
            (pos2(0.0, 0.0), false)
        );
        let (p, on) = c.update(1.0, 0.08, 0.0, (k, 1), true, pos2(8.0, 0.0), 600.0);
        assert!(on && p.x == 0.0);
        let (p, on) = c.update(1.04, 0.08, 0.0, (k, 1), false, pos2(8.0, 0.0), 600.0);
        assert!(on && p.x > 0.0 && p.x < 8.0);
        assert_eq!(
            c.update(1.1, 0.08, 0.0, (k, 1), false, pos2(8.0, 0.0), 600.0),
            (pos2(8.0, 0.0), false)
        );
        assert!(
            !c.update(2.0, 0.08, 0.0, (k, 9), false, pos2(8.0, 900.0), 600.0)
                .1
        );
        assert!(
            !c.update(3.0, 0.08, 0.0, ((2, 0), 9), false, pos2(8.0, 20.0), 600.0)
                .1
        );
        assert!(
            !c.update(4.0, 0.08, 0.0, ((2, 0), 9), false, pos2(40.0, 20.0), 600.0)
                .1
        );
        assert!(
            c.update(6.0, 0.08, 0.0, ((2, 0), 10), false, pos2(48.0, 20.0), 600.0)
                .1
        );
        c.hide();
        assert!(
            !c.update(6.0, 0.0, 0.0, ((2, 0), 31), true, pos2(90.0, 40.0), 600.0)
                .1
        );
        assert!(
            !c.update(7.0, 0.0, 0.0, ((2, 0), 32), true, pos2(98.0, 40.0), 600.0)
                .1
        );
    }
}
