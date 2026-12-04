#[cfg(not(feature = "typst"))]
use crate::state::AppState;

#[cfg(feature = "typst")]
#[path = "../typst_ui/symbols.rs"]
mod imp;
#[cfg(feature = "typst")]
pub use imp::{InsertMode, SymbolsPanel, insertion_text, typst_in_math};

#[cfg(not(feature = "typst"))]
#[derive(Default)]
pub struct SymbolsPanel {}

#[cfg(not(feature = "typst"))]
impl SymbolsPanel {
    pub fn show(&mut self, ui: &mut egui::Ui, _state: &mut AppState) {
        ui.label(iron_sheets_app_core::i18n::tr("Typst support is not built in (cargo feature `typst`), so the symbol panel is unavailable."));
    }
}
