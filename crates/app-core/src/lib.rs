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

pub mod applink;
#[cfg(feature = "calendar")]
pub mod calendar;
pub mod change_history;
#[cfg(any(feature = "d2", feature = "git", all(windows, feature = "office")))]
pub mod child;
#[cfg(feature = "collab")]
pub mod collab;
pub mod command;
#[cfg(feature = "d2")]
pub mod d2;
pub mod dialogs;
pub mod docs;
pub mod editor;
pub mod effective;
pub mod fold;
#[cfg(feature = "git")]
pub mod git;
#[cfg(feature = "git")]
pub mod git_hunks;
#[cfg(feature = "graph")]
pub mod graph;
pub mod i18n;
pub mod instances;
pub mod keymap;
pub mod keys;
mod latest;
pub mod layout;
pub mod modules;
#[cfg(feature = "quotes")]
pub mod newtab;
pub mod opener;
pub mod palette_model;
pub mod perf;
pub mod platform;
#[cfg(feature = "plugins")]
pub mod plugins;
pub mod prefetch;
#[cfg(feature = "remote-images")]
pub mod remote_images;
pub mod restart;
#[cfg(all(test, any(target_os = "linux", windows)))]
mod run_folder;
#[cfg(all(test, any(target_os = "linux", windows)))]
mod run_folder_tests;
mod saver;
pub mod scrollsync;
pub mod services;
pub mod setting_cmds;
pub mod settings_model;
pub mod sidebar;
#[cfg(feature = "spell")]
pub mod spell;
pub mod state;
pub mod statusbar_model;
pub mod tabs;
#[cfg(feature = "terminal")]
pub mod terminal;
#[cfg(test)]
pub(crate) mod test_support;
pub mod theme_load;
pub mod theme_model;
pub mod undo_store;
#[cfg(feature = "updater")]
pub mod update;
pub mod vlinks;
#[cfg(feature = "webview")]
pub mod webview;

pub use state::{AppOptions, AppState};

pub const REPO: &str = "Yato238minus1/iron-sheets";

pub fn readme_url() -> String {
    format!("https://github.com/{REPO}/blob/main/README.md")
}
