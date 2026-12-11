mod common;

#[path = "perf/bignote_perf.rs"]
mod bignote_perf;
#[path = "perf/dock_perf.rs"]
mod dock_perf;
#[path = "perf/editor_perf.rs"]
mod editor_perf;
#[path = "perf/general.rs"]
mod general;
#[path = "perf/larp_perf.rs"]
mod larp_perf;
#[cfg(feature = "graph")]
#[path = "perf/graph_perf.rs"]
mod graph_perf;
#[cfg(feature = "plugins")]
#[path = "perf/plugins_perf.rs"]
mod plugins_perf;
#[path = "perf/preview_perf.rs"]
mod preview_perf;
#[cfg(all(feature = "terminal", unix))]
#[path = "perf/terminal_perf.rs"]
mod terminal_perf;
#[path = "perf/uxpolish_perf.rs"]
mod uxpolish_perf;
#[path = "perf/vlinks_perf.rs"]
mod vlinks_perf;
