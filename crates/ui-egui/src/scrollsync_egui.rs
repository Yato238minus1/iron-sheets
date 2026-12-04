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
    if let Some(x) = force_x {
        area = area.horizontal_scroll_offset(x.max(0.0));
    }
    let out = area.show_viewport(ui, |ui, _| add_contents(ui));
    let off = out.state.clamped_offset().y;
    let (viewport_h, content_h) = (out.inner_rect.height(), out.content_size.y);
    let max = (content_h - viewport_h).max(0.0);
    let clamped = scroll.last_offset > max && (off - max).abs() <= 0.01;
    scroll.user_scrolled = forced.is_none() && !clamped && (off - scroll.last_offset).abs() > 0.01;
    scroll.last_offset = off;
    scroll.offset = off;
    scroll.viewport_h = viewport_h;
    scroll.content_h = content_h;
    if let Some(f) = want.filter(|&f| f > off + 0.5 && max > off + 0.5) {
        scroll.force = Some(f);
        ui.ctx().request_repaint();
    }
    (out.inner, out.inner_rect, out.state.clamped_offset().x)
}
