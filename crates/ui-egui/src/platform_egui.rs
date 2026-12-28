use crate::platform::{Platform, Waker};
use std::sync::Arc;

pub struct EguiWaker(pub egui::Context);

impl Waker for EguiWaker {
    fn wake(&self) {
        wake_root(&self.0);
    }

    fn wake_after(&self, d: std::time::Duration) {
        self.0.request_repaint_after_for(d, egui::ViewportId::ROOT);
    }
}

fn wakes_id() -> egui::Id {
    egui::Id::NULL.with("iron_sheets_worker_wakes")
}

pub fn wake_root(ctx: &egui::Context) {
    ctx.data_mut(|d| *d.get_temp_mut_or_default::<u64>(wakes_id()) += 1);
    ctx.request_repaint_of(egui::ViewportId::ROOT);
}

pub fn wakes(ctx: &egui::Context) -> u64 {
    ctx.data(|d| d.get_temp::<u64>(wakes_id()).unwrap_or(0))
}

pub struct EguiPlatform<'a> {
    pub ctx: &'a egui::Context,
    waker: Arc<dyn Waker>,
}

impl<'a> EguiPlatform<'a> {
    pub fn new(ctx: &'a egui::Context, waker: Arc<dyn Waker>) -> Self {
        Self { ctx, waker }
    }
}

impl Platform for EguiPlatform<'_> {
    fn waker(&self) -> Arc<dyn Waker> {
        self.waker.clone()
    }
    fn clipboard_set(&mut self, text: &str) {
        self.ctx.copy_text(text.to_owned());
    }
    fn close_window(&mut self) {
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
    fn set_title(&mut self, title: &str) {
        self.ctx
            .send_viewport_cmd(egui::ViewportCommand::Title(title.to_owned()));
    }
    fn toggle_fullscreen(&mut self) {
        let full = self
            .ctx
            .input_for(egui::ViewportId::ROOT, |i| i.viewport().fullscreen)
            .unwrap_or(false);
        self.ctx.send_viewport_cmd_to(
            egui::ViewportId::ROOT,
            egui::ViewportCommand::Fullscreen(!full),
        );
    }
}
