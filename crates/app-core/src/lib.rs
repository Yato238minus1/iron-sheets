pub mod applink;
#[cfg(feature = "calendar")]
pub mod calendar;
#[cfg(feature = "collab")]
pub mod collab;
pub mod change_history;
pub mod command;
pub mod dialogs;
pub mod docs;
pub mod editor;
pub mod effective;
pub mod fold;
#[cfg(feature = "graph")]
pub mod graph;
#[cfg(feature = "git")]
pub mod git;
#[cfg(feature = "git")]
pub mod git_hunks;
pub mod i18n;
pub mod keymap;
pub mod keys;
pub mod larp;
pub mod modules;
#[cfg(feature = "quotes")]
pub mod newtab;
pub mod palette_model;
pub mod perf;
pub mod platform;
#[cfg(feature = "plugins")]
pub mod plugins;
pub mod prefetch;
mod saver;
pub mod scrollsync;
pub mod services;
pub mod settings_model;
pub mod sidebar;
#[cfg(feature = "spell")]
pub mod spell;
pub mod state;
pub mod statusbar_model;
pub mod tabs;
#[cfg(feature = "terminal")]
pub mod terminal;
pub mod undo_store;
#[cfg(test)]
pub(crate) mod test_support;
pub mod theme_load;
pub mod theme_model;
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
