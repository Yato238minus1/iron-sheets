use std::sync::Arc;

pub trait Waker: Send + Sync {
    fn wake(&self);
}

pub trait Platform {
    fn waker(&self) -> Arc<dyn Waker>;
    fn clipboard_set(&mut self, text: &str);
    fn close_window(&mut self);
    fn set_title(&mut self, title: &str);
    fn toggle_fullscreen(&mut self) {}
}
