use crate::scrollsync::PaneScroll;

pub fn scroll_pane<R>(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    scroll: &mut PaneScroll,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    scroll_pane_viewport(ui, id_salt, scroll, false, None, add_contents).0
}

pub fn scroll_pane_viewport<R>(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    scroll: &mut PaneScroll,
    horizontal: bool,
    force_x: Option<f32>,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> (R, egui::Rect, f32) {
    let mut area = if horizontal {
        egui::ScrollArea::both()
    } else {
        egui::ScrollArea::vertical()
    }
    .id_salt(id_salt)
    .auto_shrink(false);
    let want = scroll.force.take();
    let forced = want.map(|f| {
        if scroll.content_h > 0.0 {
            f.clamp(0.0, scroll.max_offset())
        } else {
            f.max(0.0)
        }
    });
    if let Some(f) = forced {
        area = area.vertical_scroll_offset(f);
    }
    let want_x = scroll.force_x.filter(|_| horizontal);
    if let Some(x) = force_x.or(want_x) {
        area = area.horizontal_scroll_offset(x.max(0.0));
    }
    let wheel = ui.input(|i| i.smooth_scroll_delta);
    let mut shown = 0.0;
    let rubber = ui.spacing().scroll.kinetic.rubber_band;
    ui.spacing_mut().scroll.kinetic.rubber_band &= forced.is_none();
    let out = area.show_viewport(ui, |ui, vp| {
        shown = vp.min.y;
        add_contents(ui)
    });
    ui.spacing_mut().scroll.kinetic.rubber_band = rubber;
    let bar = ui.ctx().read_response(out.id.with(1usize));
    let input = (wheel != egui::Vec2::ZERO && ui.input(|i| i.smooth_scroll_delta) != wheel)
        || ui.ctx().is_being_dragged(out.id.with(1usize))
        || ui.ctx().is_being_dragged(out.id.with(0usize))
        || bar.is_some_and(|r| r.is_pointer_button_down_on())
        || ui.ctx().is_being_dragged(out.id.with("area"));
    let off = out.state.clamped_offset().y;
    let (viewport_h, content_h) = (out.inner_rect.height(), out.content_size.y);
    let max = (content_h - viewport_h).max(0.0);
    let expected = forced.unwrap_or(scroll.last_offset);
    let clamped = expected > max && (off - max).abs() <= 0.01;
    let shown_clamped = (scroll.shown > max && (shown - max).abs() <= 0.01)
        || (scroll.clamped && (shown - scroll.last_offset).abs() <= 0.01);
    let shown_moved = forced.is_none() && !shown_clamped && (shown - scroll.shown).abs() > 0.01;
    scroll.user_scrolled =
        shown_moved || (forced.is_none() || input) && !clamped && (off - expected).abs() > 0.01;
    scroll.touched |= input;
    scroll.input = input;
    scroll.clamped = clamped && !input;
    scroll.shown = shown;
    scroll.last_offset = off;
    scroll.offset = off;
    scroll.viewport_h = viewport_h;
    scroll.content_h = content_h;
    let x = out.state.clamped_offset().x;
    let room = out.content_size.x > out.inner_rect.width() + 0.5;
    if want_x.is_none_or(|w| room || input || x >= w - 0.5) {
        scroll.force_x = None;
    }
    scroll.x = if horizontal { x } else { 0.0 };
    let cut_short = |f: f32| forced.is_some_and(|c| f > c + 0.5);
    if let Some(f) = want.filter(|&f| cut_short(f) && !input && f > off + 0.5 && max > off + 0.5) {
        scroll.force = Some(f);
        ui.ctx().request_repaint();
    }
    (out.inner, out.inner_rect, x)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(ctx: &egui::Context, s: &mut PaneScroll, h: f32) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(400.0, 300.0),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            scroll_pane(ui, "pane", s, |ui| {
                ui.allocate_space(egui::vec2(100.0, h));
            });
        });
        out.textures_delta.clear();
    }

    #[test]
    fn a_clamp_that_shows_a_frame_later_is_not_a_user_scroll() {
        let ctx = egui::Context::default();
        let mut s = PaneScroll::default();
        frame(&ctx, &mut s, 2000.0);
        s.force = Some(1500.0);
        frame(&ctx, &mut s, 2000.0);
        assert!(
            (s.shown - 1500.0).abs() < 1.0,
            "forced to 1500: {}",
            s.shown
        );
        frame(&ctx, &mut s, 1000.0);
        assert!(!s.user_scrolled, "the content shrank");
        frame(&ctx, &mut s, 2000.0);
        assert!(s.shown < 1000.0, "the clamp shows now: {}", s.shown);
        assert!(!s.user_scrolled, "a clamp is not a user scroll");
        frame(&ctx, &mut s, 2000.0);
        assert!(!s.user_scrolled);
    }
}
