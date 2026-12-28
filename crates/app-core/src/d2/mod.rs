pub mod arrange;
pub mod check;
mod complete;
pub mod ends;
mod filters;
mod format;
mod globs;
#[cfg(test)]
mod hostile_tests;
mod layouts;
pub mod limits;
pub mod newer;
mod outline;
pub mod own;
mod rank;
pub mod rewrite;
mod source;
pub mod tree;

pub use arrange::Arrange;
pub use check::{Imports, MAX_IMPORT_BYTES, Opener, Problem, check, prepare, too_deep};
pub use complete::{Item, complete};
pub use format::{follow, format};
pub use outline::outline;
pub use rewrite::rewrite;
pub use source::{Source, fences, source_at};

pub const MAX_BYTES: usize = 1 << 20;
pub const MAX_AT_ONCE: usize = 64 << 10;
pub const STACK: usize = 64 << 20;
