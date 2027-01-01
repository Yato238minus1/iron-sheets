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
#[cfg(windows)]
mod carry;
pub mod config;
pub mod crash;
pub mod fuzzy;
pub mod glob;
pub mod graph;
pub mod handoff;
pub mod index;
pub mod instance;
pub mod kind;
pub mod links;
mod merge;
#[cfg(feature = "office")]
pub mod office;
pub mod ops;
pub mod overrides;
pub mod paths;
pub mod plugins;
pub mod relink;
pub mod scrollsync;
pub mod search;
pub mod textio;
pub mod themes;
pub mod tree;
pub mod typst_main;
pub mod typst_paths;
pub mod untitled;
pub mod watch;
pub mod window_thread;
pub mod workspace;

pub use kind::FileKind;
