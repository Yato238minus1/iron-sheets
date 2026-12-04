#[cfg(not(feature = "ui-egui"))]
compile_error!(
    "no frontend selected: enable the cargo feature `ui-egui` (on by default; e.g. `--no-default-features --features ui-egui,wayland,x11`)"
);

#[cfg(feature = "ui-egui")]
pub use iron_sheets_ui_egui::*;

#[cfg(all(feature = "webview", not(windows)))]
pub mod webview_helper;

pub use iron_sheets_app_core as core;
