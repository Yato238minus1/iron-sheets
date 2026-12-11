pub mod abi;
pub mod galaxy;
pub mod host;
mod module;
#[cfg(test)]
mod tests;
pub mod visual;
mod worker;

pub use host::{Failure, Host, NoHost, Plugin};
pub(crate) use module::run;
pub use module::{
    GridCell, LOG_LINES, PaneState, PanelLine, PanelModel, PanelRow, PanelView, PluginCmd,
    PluginHost, PluginInfo, PluginSettingItem, PluginState, SLOW_MS, report,
};
pub use visual::{
    ActiveVisualEffects, CodeBlockStyle, ResolvedCodeBlockFx, ResolvedColorGlow, ResolvedCrtBoot,
    ResolvedCrtScreen, ResolvedEffectsPatch, ResolvedGalaxyPane, ResolvedSpotlight,
};
pub use worker::{DOC_DEBOUNCE, INDEX_DEBOUNCE};
