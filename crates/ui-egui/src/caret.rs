use crate::anim::ease_out;
use egui::{Pos2, Vec2};

pub const FADE: f32 = 0.1;

pub const SNAP_VIEWPORTS: f32 = 1.0;

pub fn snap(delta: Vec2, view_h: f32) -> bool {
    delta.length() > view_h * SNAP_VIEWPORTS
}

pub fn bar(top: Pos2, h: f32, ppp: f32, min_x: f32) -> egui::Rect {
    let w = (1.5 * ppp).floor().max(1.0);
    let (x, left) = ((top.x * ppp - w / 2.0).round(), (min_x * ppp).ceil());
    let x = if x + w >= left { x.max(left) } else { x };
    let (y0, y1) = ((top.y * ppp).round(), ((top.y + h) * ppp).round());
    egui::Rect::from_min_max(egui::pos2(x, y0) / ppp, egui::pos2(x + w, y1) / ppp)
}

pub fn glide(from: Pos2, to: Pos2, t0: f64, now: f64, dur: f32) -> (Pos2, bool) {
    if dur <= 0.0 || from == to || now >= t0 + f64::from(dur) {
        return (to, false);
    }
    (
        from.lerp(to, ease_out(((now - t0) / f64::from(dur)) as f32)),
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
    if dur <= 0.0 || now >= t0 + f64::from(dur) {
        return to;
    }
    let e = ease_out(((now - t0) / f64::from(dur)) as f32);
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
    let (on, off) = (f64::from(on), f64::from(off));
    let fade = f64::from(fade).min(on).min(off);
    let total = on + off;
    let t = since.max(0.0) % total;
    let (alpha, until) = if t < on - fade {
        (1.0, on - fade)
    } else if t < on {
        (0.5, on)
    } else if t < total - fade {
        (0.0, total - fade)
    } else {
        (0.5, total)
    };
    (alpha, ((until - t) as f32).max(0.001))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub glide_ms: u32,
    pub trail_ms: u32,
    pub trail_opacity: f32,
    pub trail_width: f32,
    pub color: Option<egui::Color32>,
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
        let smooth = crate::anim::enabled(crate::anim::Group::Caret);
        let fade = if smooth && ui.style().animation_time > 0.0 {
            FADE
        } else {
            0.0
        };
        let (alpha, wake) = if style.blink {
            blink(self.since(now), style.on_duration, style.off_duration, fade)
        } else {
            (1.0, f32::INFINITY)
        };
        self.alpha = alpha;
        let top = p + origin.to_vec2();
        let bar = bar(top, r.height(), ui.pixels_per_point(), clip.left());
        if alpha > 0.0 {
            ui.painter_at(clip)
                .rect_filled(bar, 0.0, style.stroke.color.gamma_multiply(alpha));
        }
        self.trail_len = 0.0;
        let moving = lag > 0.0 && self.tail != self.to && now < self.t0 + f64::from(dur + lag);
        let t = tail(self.tail, self.to, self.t0, now, dur + lag) + origin.to_vec2();
        let h = r.height();
        let gap = bar.width() / 2.0 + TRAIL_GAP;
        let dx = t.x - top.x;
        let trailing = moving && trail_fits(self.to.y - self.tail.y, h) && dx.abs() > gap + 1.0;
        if trailing {
            self.trail_len = (top - t).length();
            let half = look.trail_width.clamp(0.0, 1.0) * h / 2.0;
            let cy = t.y + h / 2.0;
            let col = |a: f32| style.stroke.color.gamma_multiply(a);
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
        self.wants_frame = gliding || trailing;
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

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn bar_is_whole_pixels_and_stays_inside_the_clip() {
        for (ppp, w) in [(1.0, 1.0), (1.25, 1.0), (1.5, 2.0), (2.0, 3.0)] {
            for x in [10.0, 10.3, 10.5, 10.77] {
                let r = bar(pos2(x, 3.3), 17.0, ppp, 0.0);
                assert!((r.width() * ppp - w).abs() < 1e-3, "{ppp} {x} {r:?}");
                for v in [r.left(), r.top(), r.bottom()] {
                    assert!(
                        ((v * ppp) - (v * ppp).round()).abs() < 1e-3,
                        "{ppp} {x} {r:?}"
                    );
                }
                assert!(
                    (r.center().x - x).abs() <= 0.5 / ppp + w / ppp / 2.0,
                    "{ppp} {x} {r:?}"
                );
            }
            let off = bar(pos2(4.0, 0.0), 17.0, ppp, 10.0);
            assert!(off.right() <= 10.0, "scrolled off to the left: {off:?}");
            let r = bar(pos2(10.0, 0.0), 17.0, ppp, 10.0);
            assert!(
                r.left() >= 10.0 - 1e-4 && (r.width() * ppp - w).abs() < 1e-3,
                "column 0: {r:?}"
            );
        }
    }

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
        let now = 1.0 + f64::from(glide_d) + 0.005;
        assert_eq!(
            glide(a, b, 1.0, now, glide_d),
            (b, false),
            "head has arrived"
        );
        let t = tail(a, b, 1.0, now, glide_d + lag);
        assert!(t.x > 0.0 && t.x < 90.0, "tail still on its way: {t:?}");
        assert_eq!(
            tail(a, b, 1.0, 1.0 + f64::from(glide_d + lag), glide_d + lag),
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
    fn a_blink_is_solid_after_a_reset_and_needs_two_frames_for_a_change() {
        let frames = |fade| {
            let (mut now, mut seen) = (0.0, Vec::new());
            while now < 1.0 {
                let (alpha, wake) = blink(now, 0.5, 0.5, fade);
                seen.push(alpha);
                now += f64::from(wake) + 1e-4;
            }
            seen
        };
        assert_eq!(frames(0.1), [1.0, 0.5, 0.0, 0.5], "one step on the way");
        assert_eq!(frames(0.0), [1.0, 0.0], "without animation it switches");
        assert!((blink(0.3, 0.5, 0.5, 0.1).1 - 0.1).abs() < 1e-5);
        assert_eq!(blink(5.3, 0.5, 0.5, 0.1).0, 1.0, "a new cycle");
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
