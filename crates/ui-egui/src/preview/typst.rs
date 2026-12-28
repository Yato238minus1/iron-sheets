#[cfg(not(all(feature = "pdf", feature = "typst")))]
use crate::state::AppState;

#[cfg(feature = "typst")]
#[path = "../typst_ui/preview.rs"]
mod imp;
#[cfg(feature = "typst")]
#[path = "../typst_ui/md_feed.rs"]
mod md_feed;
#[cfg(feature = "pdf")]
pub use imp::export_pdf;
#[cfg(feature = "typst")]
pub use imp::{TypstPreview, cancel_exports, export_dialog, line_col_to_byte, poll};
#[cfg(feature = "typst")]
pub use iron_sheets_typst::ExportFormat;

#[cfg(not(feature = "typst"))]
#[derive(Default)]
pub struct TypstPreview {}

#[cfg(not(feature = "typst"))]
impl TypstPreview {
    pub fn show(&mut self, ui: &mut egui::Ui, _state: &mut AppState, _tab_index: usize) {
        ui.label(iron_sheets_app_core::i18n::tr(
            "Typst support is not built in (cargo feature `typst`).",
        ));
    }
}

#[cfg(not(feature = "typst"))]
pub fn poll(_state: &mut AppState, _ctx: &egui::Context) {}

#[cfg(not(feature = "typst"))]
pub fn export_dialog(_state: &mut AppState) {}

#[cfg(not(feature = "pdf"))]
pub fn export_pdf(state: &mut AppState, _waker: &std::sync::Arc<dyn crate::platform::Waker>) {
    state.status.error(iron_sheets_app_core::i18n::tr(
        "PDF export is not built in (cargo feature `pdf`)",
    ));
}
