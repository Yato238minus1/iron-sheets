mod common;

#[path = "perf/aux_perf.rs"]
mod aux_perf;
#[path = "perf/big_perf.rs"]
mod big_perf;
#[path = "perf/bignote_perf.rs"]
mod bignote_perf;
#[cfg(feature = "d2")]
#[path = "perf/d2_perf.rs"]
mod d2_perf;
#[cfg(feature = "d2")]
#[path = "perf/d2_typing_perf.rs"]
mod d2_typing_perf;
#[path = "perf/dock_perf.rs"]
mod dock_perf;
#[path = "perf/editor_perf.rs"]
mod editor_perf;
#[path = "perf/feel_perf.rs"]
mod feel_perf;
#[path = "perf/general.rs"]
mod general;
#[cfg(feature = "graph")]
#[path = "perf/graph_perf.rs"]
mod graph_perf;
#[path = "perf/newtab_perf.rs"]
mod newtab_perf;
#[cfg(feature = "office")]
#[path = "perf/office_perf.rs"]
mod office_perf;
#[path = "perf/palette_perf.rs"]
mod palette_perf;
#[cfg(all(feature = "typst", feature = "pdf", feature = "pdf-view"))]
#[path = "perf/pdf_perf.rs"]
mod pdf_perf;
#[cfg(feature = "plugins")]
#[path = "perf/plugins_perf.rs"]
mod plugins_perf;
#[path = "perf/preview_perf.rs"]
mod preview_perf;
#[path = "perf/resize_perf.rs"]
mod resize_perf;
#[path = "perf/rich_perf.rs"]
mod rich_perf;
#[path = "perf/start_perf.rs"]
mod start_perf;
#[cfg(feature = "svg")]
#[path = "perf/svg_perf.rs"]
mod svg_perf;
#[cfg(all(feature = "terminal", unix))]
#[path = "perf/terminal_perf.rs"]
mod terminal_perf;
#[path = "perf/user_perf.rs"]
mod user_perf;
#[path = "perf/uxpolish_perf.rs"]
mod uxpolish_perf;
#[path = "perf/vlinks_perf.rs"]
mod vlinks_perf;
