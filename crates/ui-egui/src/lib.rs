#![cfg_attr(
    not(test),
    warn(
        clippy::dbg_macro,
        clippy::expect_used,
        clippy::todo,
        clippy::unchecked_time_subtraction,
        clippy::undocumented_unsafe_blocks,
        clippy::unwrap_used
    )
)]

pub mod anim;
pub mod app;
pub mod aux_window;
pub mod caret;
#[cfg(feature = "collab")]
pub mod collab;
pub mod command;
#[cfg(feature = "d2")]
pub mod d2_export;
pub mod dialogs;
pub mod dock;
pub mod editor;
pub mod elide;
pub mod file_check;
#[cfg(feature = "git")]
pub mod git_dialogs;
#[cfg(feature = "git")]
pub mod git_hunk;
#[cfg(feature = "graph")]
pub mod graph;
pub mod icons;
pub(crate) mod image_grip;
pub mod ime_filter;
#[cfg(feature = "kanban")]
pub mod kanban;
pub mod keys_egui;
pub mod menu;
pub mod newtab;
#[cfg(all(windows, feature = "office", feature = "pdf-view"))]
pub mod office_exact;
pub mod os_clip;
pub mod os_drag;
pub mod os_motion;
#[cfg(windows)]
mod os_session;
#[cfg(target_os = "linux")]
mod os_signal;
pub mod palette;
#[cfg(feature = "pdf-view")]
pub mod pdf;
pub mod perf;
pub mod platform_egui;
#[cfg(feature = "plugins")]
pub mod plugin_assets;
#[cfg(feature = "plugins")]
pub mod plugin_decos;
#[cfg(feature = "plugins")]
pub mod plugin_draw;
#[cfg(feature = "plugins")]
pub mod plugin_gpu;
#[cfg(feature = "plugins")]
pub mod plugin_pane;
pub mod preview;
pub mod regex_help;
pub mod scrollsync_egui;
pub mod settings;
#[cfg(feature = "office")]
pub mod sheet_view;
pub mod sidebar;
pub(crate) mod skeleton;
pub mod state;
pub mod statusbar;
pub mod sysfont;
pub mod tab_ui;
#[cfg(feature = "terminal")]
pub mod terminal;
pub mod theme;
pub mod tiles;
pub mod titlebar;
#[cfg(all(feature = "excalidraw", feature = "typst"))]
pub mod to_math;
#[cfg(feature = "updater")]
pub mod update;
pub mod viewer;
#[cfg(feature = "webview")]
pub mod webtab;
#[cfg(all(feature = "webview", windows))]
pub mod webtab_win;

pub use iron_sheets_app_core::{
    docs, keymap, keys, palette_model, platform, scrollsync, services, settings_model,
    statusbar_model, tabs, theme_model,
};

pub use iron_sheets_md as md;

pub use app::{App, RunArgs, RunResult, run};
pub use state::{AppOptions, AppState};
