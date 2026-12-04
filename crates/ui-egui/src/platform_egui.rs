use crate::platform::{Platform, Waker};
use std::sync::Arc;

pub struct EguiWaker(pub egui::Context);

impl Waker for EguiWaker {
    fn wake(&self) {
        self.0.request_repaint();
    }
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
}
