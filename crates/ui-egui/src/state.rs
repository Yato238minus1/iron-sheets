use crate::editor::{EditorState, features::EditorFeatures};
use crate::palette::Palette;
#[cfg(any(feature = "excalidraw", feature = "svg"))]
use crate::preview::ExcalidrawPreview;
use crate::preview::{ImagePreview, PerTab, markdown::MarkdownPreview, typst::TypstPreview};
use crate::sidebar::{
    files::FilesPanel, links::LinksPanel, outline::OutlinePanel, search::SearchPanel,
    symbols::SymbolsPanel,
};
use crate::theme::Theme;
pub use iron_sheets_app_core::state::*;

#[cfg(feature = "plugins")]
pub struct PluginRuntime {
    pub app_start: std::time::Instant,
    pub last_activity: std::time::Instant,
    pub last_tab: Option<(u64, Option<std::path::PathBuf>)>,
    pub last_focus: bool,
    pub last_pointer_sent: Option<std::time::Instant>,
    pub frame_count: u64,
}

#[cfg(feature = "plugins")]
impl Default for PluginRuntime {
    fn default() -> Self {
        let now = std::time::Instant::now();
        Self {
            app_start: now,
            last_activity: now,
            last_tab: None,
            last_focus: true,
            last_pointer_sent: None,
            frame_count: 0,
        }
    }
}

#[derive(Default)]
pub struct EguiUi {
    pub theme: Theme,
    pub fonts_loading: std::sync::Arc<std::sync::atomic::AtomicBool>,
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
    #[cfg(feature = "plugins")]
    pub plugin_assets: crate::plugin_assets::PluginAssets,
    #[cfg(feature = "plugins")]
    pub last_theme_sent_gen: u64,
    #[cfg(feature = "plugins")]
    pub plugin_rt: PluginRuntime,
    #[cfg(feature = "plugins")]
    pub plugin_gpu: std::sync::Arc<parking_lot::Mutex<crate::plugin_gpu::PluginGpu>>,
    #[cfg(feature = "plugins")]
    pub gpu_frame: crate::plugin_gpu::GpuFrameInfo,
    pub palette: Palette,
    pub md_preview: MarkdownPreview,
    pub page_popup: crate::preview::popup::PagePopup,
    pub typst_preview: TypstPreview,
    #[cfg(feature = "d2")]
    pub d2_export: crate::d2_export::D2Export,
    pub editor_features: EditorFeatures,
    pub editor: EditorState,
    pub files: FilesPanel,
    pub tree_clip: Vec<std::path::PathBuf>,
    pub trees: crate::sidebar::trees::Trees,
    pub image_preview: PerTab<ImagePreview, std::path::PathBuf>,
    pub newtab: crate::newtab::NewTabUi,
    pub eff: iron_sheets_app_core::effective::EffCache,
    #[cfg(any(feature = "excalidraw", feature = "svg"))]
    pub excalidraw_preview: ExcalidrawPreview,
    #[cfg(all(feature = "excalidraw", feature = "typst"))]
    pub to_math: crate::to_math::ToMath,
    #[cfg(feature = "office")]
    pub sheets: crate::sheet_view::Sheets,
    #[cfg(feature = "pdf-view")]
    pub pdf_preview: crate::pdf::PdfPreview,
    pub dock: crate::dock::Dock,
    #[cfg(feature = "kanban")]
    pub kanban: crate::kanban::Boards,
    pub split_shadows: rustc_hash::FxHashMap<u64, iron_sheets_app_core::tabs::Tab>,
    pub regex_help: bool,
    #[cfg(feature = "graph")]
    pub graph: crate::graph::GraphUi,
    pub settings_win: Option<crate::settings::SettingsWindow>,
    pub menu_focus: Option<(egui::Id, Option<egui::text_edit::TextEditState>)>,
    pub return_focus: Option<egui::Id>,
    pub modal_shown: bool,
    pub focus_tab: Option<(u64, u64)>,
    pub modals_at: egui::ViewportId,
    pub modal_focus: Option<egui::Id>,
    pub typed_early: String,
}

pub type AppState = iron_sheets_app_core::state::AppState<EguiUi>;

pub fn new_state(
    waker: std::sync::Arc<dyn iron_sheets_app_core::platform::Waker>,
    opts: AppOptions,
) -> AppState {
    AppState::new(waker, opts, EguiUi::default())
}
