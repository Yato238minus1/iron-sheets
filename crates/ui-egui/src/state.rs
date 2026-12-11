use crate::editor::{EditorState, features::EditorFeatures};
use crate::palette::Palette;
#[cfg(feature = "excalidraw")]
use crate::preview::ExcalidrawPreview;
use crate::preview::{ImagePreview, PerTab, markdown::MarkdownPreview, typst::TypstPreview};
use crate::sidebar::{
    files::FilesPanel, links::LinksPanel, outline::OutlinePanel, search::SearchPanel,
    symbols::SymbolsPanel,
};
use crate::theme::Theme;
pub use iron_sheets_app_core::state::*;

#[derive(Default)]
pub struct EguiUi {
    pub theme: Theme,
    pub search: SearchPanel,
    pub outline: OutlinePanel,
    pub history: crate::sidebar::history::HistoryPanel,
    pub links: LinksPanel,
    pub symbols: SymbolsPanel,
    #[cfg(feature = "git")]
    pub git: crate::sidebar::git::GitPanel,
    #[cfg(feature = "git")]
    pub git_dialogs: crate::git_dialogs::GitDialogs,
    #[cfg(feature = "git")]
    pub git_hunk: crate::git_hunk::HunkPopup,
    #[cfg(feature = "calendar")]
    pub calendar: iron_sheets_app_core::calendar::CalendarModel,
    #[cfg(feature = "plugins")]
    pub plugins: crate::sidebar::plugins::PluginsPanel,
    pub palette: Palette,
    pub md_preview: MarkdownPreview,
    pub page_popup: crate::preview::popup::PagePopup,
    pub typst_preview: TypstPreview,
    pub editor_features: EditorFeatures,
    pub editor: EditorState,
    pub files: FilesPanel,
    pub image_preview: PerTab<ImagePreview, std::path::PathBuf>,
    pub newtab: crate::newtab::NewTabUi,
    pub eff: iron_sheets_app_core::effective::EffCache,
    #[cfg(feature = "excalidraw")]
    pub excalidraw_preview: ExcalidrawPreview,
    #[cfg(all(feature = "excalidraw", feature = "typst"))]
    pub to_math: crate::to_math::ToMath,
    #[cfg(feature = "pdf-view")]
    pub pdf_preview: crate::pdf::PdfPreview,
    pub dock: crate::dock::Dock,
    #[cfg(feature = "kanban")]
    pub kanban: crate::kanban::Boards,
    pub split_shadows: rustc_hash::FxHashMap<u64, iron_sheets_app_core::tabs::Tab>,
    pub regex_help: bool,
    pub has_gl: bool,
    pub galaxy: crate::larp::galaxy::GalaxyPanel,
    pub typewriter: crate::larp::typewriter::TypewriterOverlay,
    #[cfg(feature = "graph")]
    pub graph: crate::graph::GraphUi,
}

pub type AppState = iron_sheets_app_core::state::AppState<EguiUi>;

pub fn new_state(
    waker: std::sync::Arc<dyn iron_sheets_app_core::platform::Waker>,
    opts: AppOptions,
) -> AppState {
    AppState::new(waker, opts, EguiUi::default())
}
