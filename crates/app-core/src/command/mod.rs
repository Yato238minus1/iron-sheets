use crate::dialogs::{AfterSave, Dialog, PromptAction};
use crate::docs::DocStore;
use crate::editor::selection::Selections;
use crate::editor::transaction::{Edit, Origin, Transaction};
use crate::i18n::{fill, tr};
use crate::keys::{Key, Mods, Shortcut};
use crate::layout::{Area, DockOp, Side};
use crate::palette_model::PaletteMode;
use crate::platform::{Platform, Waker};
use crate::state::{AppState, CoreMut, RemovedRoot, SidebarView};
use crate::tabs::Tabs;
use iron_sheets_core::FileKind;
use iron_sheets_core::config::{ThemePref, ViewMode};
use iron_sheets_core::index::Indexer;
use iron_sheets_core::ops;
use iron_sheets_core::workspace::{AddRoot, Workspace};
pub use iron_sheets_md::table::{Align, Op as TableOp};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

mod clash;
mod copy;
#[cfg(feature = "d2")]
mod d2;
mod edit;
mod extract;
mod files;
mod github;
mod nav;
mod save;
mod tabs;
mod view;
pub(crate) use save::wait_for_saves;
pub(crate) use view::keep_top_lines;
mod workspace;

pub use clash::Clash;
pub(crate) use clash::{add as add_clash, refuse_replace};
pub(crate) use copy::asks_to_wait;
pub use copy::{CopyHow, CopyJobs, attachment_dir, finish_jobs, poll_copies};
pub use edit::nth_line_start;
use edit::{apply_transaction, put_cursor_on_line};
pub use extract::{NoteJobs, Source, link_name_problem, poll_note_jobs};
pub(crate) use files::focus_editor_on;
pub(crate) use files::trash_untitled;
pub use files::{clean_ext, name_problem, poll_trash};
pub(crate) use nav::open_created;
pub use nav::{
    LinkPrefetch, PendingLink, new_link_dir, open_shown, poll_open, prefetch_link_targets,
    prefetch_restored_tabs,
};
use nav::{create_linked_note, open_hit, open_link, open_path};
pub use save::{
    after_save, autosave_async, autosave_path, fix_cursors, poll_saves, rescue, save_all,
    save_all_async, save_all_force, save_one, save_path, save_path_async, stuck_text, tell_stuck,
};
use save::{
    autosave_active, autosave_path_inner, fix_cursors_parts, save_all_force_inner, save_all_inner,
    save_one_parts, save_path_inner, save_target, save_untitled_as,
};
pub use tabs::untitled_title;
use tabs::{close_tabs, do_close, drop_untitled, release_doc, request_close, untitled_is_empty};
#[cfg(feature = "plugins")]
pub(crate) use view::open_folder;
use workspace::{add_root, switch_workspace};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consent {
    Auto,
    Ask,
    Given,
}

#[derive(Debug, Clone)]
pub enum Command {
    Module {
        id: &'static str,
        path: PathBuf,
        arg: String,
    },
    #[cfg(feature = "plugins")]
    Plugin {
        id: Arc<str>,
        arg: String,
    },
    OpenPath {
        path: PathBuf,
        new_tab: bool,
        line: Option<u32>,
    },
    OpenHit {
        path: PathBuf,
        new_tab: bool,
        line: u32,
        col: u32,
        text: String,
    },
    OpenLink {
        note: String,
        heading: Option<String>,
        from: Option<PathBuf>,
        new_tab: bool,
    },
    #[cfg(feature = "pdf-view")]
    OpenPdf {
        path: PathBuf,
        page: Option<usize>,
        selection: Option<(usize, usize)>,
        new_tab: bool,
    },
    #[cfg(feature = "calendar")]
    OpenDaily(Option<crate::calendar::Ymd>),
    CreateLinkedNote {
        note: String,
        from: Option<PathBuf>,
        new_tab: bool,
    },
    OpenUrl(String),
    #[cfg(feature = "webview")]
    OpenWeb {
        url: String,
        new_tab: bool,
    },
    #[cfg(feature = "webview")]
    ShowRemote {
        url: String,
        from: PathBuf,
    },
    #[cfg(feature = "terminal")]
    NewTerminal,
    #[cfg(feature = "terminal")]
    CloseTerminal(u64),
    #[cfg(feature = "collab")]
    Collab(crate::collab::session::Op),
    #[cfg(feature = "updater")]
    Update(crate::update::Op),
    #[cfg(feature = "webview")]
    Web {
        tab: u64,
        op: crate::webview::WebOp,
    },
    NewTab,
    OpenRandomNote,
    StartUntitled {
        text: String,
    },
    CloseTab(usize),
    CloseActiveTab,
    RetryOpen(usize),
    CloseOtherTabs(usize),
    CloseTabsToRight(usize),
    CloseTabs(Vec<u64>),
    CloseAllTabs,
    ActivateTab(usize),
    NextTab,
    PrevTab,
    ReopenClosedTab,
    HistoryBack,
    HistoryForward,
    Save,
    SaveAs {
        path: PathBuf,
        after: AfterSave,
    },
    SaveAsTo {
        from: PathBuf,
        to: PathBuf,
        after: AfterSave,
    },
    SaveAll,
    SaveAllNow,
    NewNote {
        dir: Option<PathBuf>,
    },
    NewFolder {
        parent: Option<PathBuf>,
    },
    MoveTo(Vec<PathBuf>),
    Rename {
        path: PathBuf,
    },
    Move {
        from: PathBuf,
        to: PathBuf,
        links: Option<bool>,
        dnd: bool,
        over: crate::sidebar::moves::Over,
    },
    MoveMany {
        moves: Vec<(PathBuf, PathBuf)>,
        links: Option<bool>,
        dnd: bool,
    },
    Trash {
        path: PathBuf,
    },
    TrashMany(Vec<PathBuf>),
    Duplicate(PathBuf),
    CopyInto {
        dir: PathBuf,
        paths: Vec<PathBuf>,
        how: CopyHow,
    },
    AnswerClash(Vec<Clash>, Option<iron_sheets_core::config::NameConflict>),
    SetNameConflict(iron_sheets_core::config::NameConflict),
    EditorKey(&'static str),
    DropFolders(Vec<PathBuf>),
    DropExternal {
        doc: PathBuf,
        at: usize,
        paths: Vec<PathBuf>,
        copy: Option<bool>,
    },
    CopyAsFile(PathBuf),
    CopyRich,
    RevealInFileManager(PathBuf),
    RevealInTree(PathBuf),
    ShowOnlyFolder(PathBuf),
    OpenExternal(PathBuf),
    CopyPath(PathBuf),
    CopyText(String),
    CopyAppLink {
        path: PathBuf,
        at_caret: bool,
    },
    AppLinks(crate::applink::LinkJob),
    ClearUndoHistories,
    SelectiveUndo {
        path: PathBuf,
        step: usize,
        version: u64,
        closure: bool,
    },
    UndoStepOf {
        path: PathBuf,
        step: std::sync::Arc<Transaction>,
        closure: bool,
    },
    RestoreText {
        path: PathBuf,
        version: u64,
        text: Arc<str>,
    },
    RedoSteps {
        path: PathBuf,
        version: u64,
        count: usize,
    },
    RestoreFromTrash(Vec<PathBuf>),
    ToggleSidebar,
    FocusSidebar,
    ToggleWrap,
    ToggleTypewriter,
    SetSidebarView(SidebarView),
    SetViewMode(ViewMode),
    CycleViewMode,
    ToggleSyncScroll,
    TogglePreviewFullWidth,
    QuickOpen,
    SearchAll,
    CommandPalette,
    GlobalSearch {
        query: Option<String>,
    },
    FindInNote,
    ReplaceInNote,
    GoToLine,
    AddRootDialog,
    AddRootByPath,
    AddRoot(PathBuf),
    RemoveRoot(PathBuf),
    UndoRemoveRoot,
    RenameRoot(usize),
    MoveRoot {
        from: usize,
        to: usize,
    },
    SetTreeSort(iron_sheets_core::tree::TreeSort),
    CollapseTree,
    HideFolder(PathBuf),
    ExcludeFolder(PathBuf),
    LoadRemote {
        url: String,
        from: PathBuf,
    },
    #[cfg(feature = "remote-images")]
    LoadRemoteImage {
        url: String,
        from: PathBuf,
        consent: Consent,
    },
    TrustRemote {
        dir: PathBuf,
        on: bool,
    },
    TrustRemoteWorkspace,
    HideButton(&'static str),
    SwitchWorkspace(String),
    SwitchWorkspaceForce(String),
    SwitchWorkspaceUnstored(String),
    ListWorkspaces {
        new_window: bool,
    },
    OpenWorkspaceWindow(String),
    IdleNotes(
        crate::instances::IdleAnswer,
        Vec<iron_sheets_core::instance::IdleNote>,
    ),
    NewWorkspace,
    RenameWorkspace,
    DeleteWorkspace,
    Rescan,
    InsertText(String),
    ApplyEdit {
        path: PathBuf,
        range: Range<usize>,
        insert: String,
        select: Option<Range<usize>>,
    },
    Apply(PathBuf, Transaction),
    Table(iron_sheets_md::table::Op),
    InsertTable,
    #[cfg(feature = "calendar")]
    InsertTemplate,
    #[cfg(feature = "calendar")]
    InsertTemplateFile(PathBuf),
    ExtractSelection,
    ConvertVirtualLink,
    MakeGithubCompatible,
    #[cfg(feature = "d2")]
    FormatD2,
    #[cfg(feature = "d2")]
    ExportD2,
    #[cfg(feature = "git")]
    GitHunk {
        path: PathBuf,
        mark: crate::git::DiffMark,
        stage: bool,
    },
    ScrollToLine(u32),
    Fold(crate::fold::FoldOp),
    SetTheme(ThemePref),
    ZoomIn,
    ZoomOut,
    ZoomReset,
    FontZoom(i32),
    SetPreviewFont(String),
    TogglePerfOverlay,
    ToggleFullscreen,
    ToggleProfessional,
    OpenThemesFolder,
    OpenSnippetsFolder,
    ReloadThemes,
    Quit,
    Restart,
    OpenFileDialog,
    ExportSettings,
    ImportSettings,
    ExportPdf,
    Export,
    About,
    AskClearUndoHistories,
    EditMenu(EditMenuOp),
    RegexHelp,
    OpenSettings,
    OpenSettingsAt(crate::settings_model::Section),
    SetSetting {
        label: &'static str,
        value: Option<&'static str>,
    },
    #[cfg(feature = "graph")]
    OpenGraph,
    Dock(DockOp),
    #[cfg(feature = "typst")]
    ExcalidrawToMath,
    #[cfg(feature = "spell")]
    SpellFix,
    PromptSubmit(PromptAction, String),
    TrashConfirmed(PathBuf),
    TrashUnsaved(PathBuf),
    DropUntitled(PathBuf),
    SetConfirmTrash(bool),
    SetConfirmDropFolder(bool),
    #[cfg(feature = "plugins")]
    SetConfirmPluginReplace(bool),
    #[cfg(feature = "plugins")]
    ReplacePlugin {
        id: String,
        src: PathBuf,
    },
    SetDropExternal(iron_sheets_core::config::DropExternal),
    SetUpdateLinks(iron_sheets_core::config::UpdateLinks),
    NoteExt(String),
    AddNoteExt(String),
    DeleteWorkspaceConfirmed(String),
    DeleteWorkspaceForce(String),
    ResetWorkspace(String),
    CloseTabByPath {
        path: PathBuf,
        discard: bool,
    },
    ReloadDoc(PathBuf),
    KeepMine(PathBuf),
    SaveAgain(PathBuf),
    QuitNow,
    LeaveJobs,
    RecentMessages,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditMenuOp {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
}

pub struct CommandInfo {
    pub id: &'static str,
    pub title: &'static str,
    pub menu: Option<&'static str>,
    pub shortcut: Option<Shortcut>,
    pub extra_shortcut: Option<Shortcut>,
    pub make: fn(&Tabs) -> Option<Command>,
}

const fn sc(m: Mods, k: Key) -> Option<Shortcut> {
    Some(Shortcut::new(m, k))
}

const C: Mods = Mods::COMMAND;
const CS: Mods = Mods::COMMAND.plus(Mods::SHIFT);

#[cfg(feature = "git")]
fn git_cmd(id: &'static str, s: &Tabs) -> Command {
    Command::Module {
        id,
        path: s.active_path().map(Path::to_path_buf).unwrap_or_default(),
        arg: String::new(),
    }
}

fn md_cmd(s: &Tabs, op: crate::fold::FoldOp) -> Option<Command> {
    s.active_path()
        .filter(|p| FileKind::from_path(p) == FileKind::Markdown)
        .map(|_| Command::Fold(op))
}

fn table_cmd(s: &Tabs, op: TableOp) -> Option<Command> {
    s.active_path()
        .filter(|p| FileKind::from_path(p) == FileKind::Markdown)
        .map(|_| Command::Table(op))
}

#[cfg(feature = "typst")]
fn active(s: &Tabs) -> Option<PathBuf> {
    s.active_path().map(Path::to_path_buf)
}

fn active_real(s: &Tabs) -> Option<PathBuf> {
    s.active_path()
        .filter(|p| !s.is_untitled(p))
        .map(Path::to_path_buf)
}

fn active_text(s: &Tabs) -> Option<PathBuf> {
    s.active_path()
        .filter(|p| !FileKind::from_path(p).is_viewed())
        .map(Path::to_path_buf)
}

fn real_text(s: &Tabs) -> Option<PathBuf> {
    active_text(s).filter(|p| !s.is_untitled(p))
}

pub const TITLE_ALIASES: &[(&str, &str)] = &[
    ("file.quick_open", crate::tr_noop!("Quick open")),
    ("file.open", crate::tr_noop!("Open file...")),
    (
        "file.search_all",
        crate::tr_noop!("Search file names and contents"),
    ),
    ("view.history", crate::tr_noop!("Show change history")),
    ("view.git", crate::tr_noop!("Show Git changes")),
    ("view.plugins", crate::tr_noop!("Show plugin panels")),
    ("nav.back", crate::tr_noop!("Navigate back")),
    ("nav.forward", crate::tr_noop!("Navigate forward")),
    ("pane.next", crate::tr_noop!("Focus next pane")),
    ("pane.previous", crate::tr_noop!("Focus previous pane")),
    ("view.cycle", crate::tr_noop!("Cycle view mode")),
    (
        "view.sync",
        crate::tr_noop!("Toggle synchronized scrolling"),
    ),
    (
        "view.full_width",
        crate::tr_noop!("Toggle preview full width"),
    ),
    (
        "view.professional",
        crate::tr_noop!("Toggle professional mode"),
    ),
    ("view.wrap", crate::tr_noop!("Toggle line wrap")),
    ("view.typewriter", crate::tr_noop!("Toggle typewriter mode")),
    ("view.graph", crate::tr_noop!("Open graph view")),
    ("view.fullscreen", crate::tr_noop!("Toggle fullscreen")),
    ("view.perf", crate::tr_noop!("Toggle performance overlay")),
    (
        "ws.add_folder",
        crate::tr_noop!("Add folder to workspace..."),
    ),
    ("view.sidebar", crate::tr_noop!("Toggle sidebar")),
    ("pane.toggle_right", crate::tr_noop!("Toggle right sidebar")),
    ("pane.split_right", crate::tr_noop!("Side by side")),
    ("view.links", crate::tr_noop!("Backlinks")),
    #[cfg(feature = "calendar")]
    ("calendar.today", crate::tr_noop!("Daily note")),
];

macro_rules! cmd {
    ($id:expr, $title:expr, $menu:expr, $sc:expr, $make:expr) => {
        CommandInfo {
            id: $id,
            title: $title,
            menu: $menu,
            shortcut: $sc,
            extra_shortcut: None,
            make: $make,
        }
    };
    ($id:expr, $title:expr, $menu:expr, $sc:expr, $extra:expr, $make:expr) => {
        CommandInfo {
            id: $id,
            title: $title,
            menu: $menu,
            shortcut: $sc,
            extra_shortcut: $extra,
            make: $make,
        }
    };
}

pub(super) fn cannot_reload(path: &Path, error: &str) -> String {
    fill(
        tr("Cannot reload {path}: {error}"),
        &[
            ("path", &path.display().to_string()),
            ("error", &error_text(error)),
        ],
    )
}

pub fn error_text(e: &str) -> String {
    let parts = e.split_once(" (os error ");
    let (text, code, more) = match parts.and_then(|(t, r)| Some((t, r.split_once(')')?))) {
        Some((text, (code, more))) => (text, code.parse().ok(), more),
        None => (e, None, ""),
    };
    let known = match (text, code) {
        ("binary file, not opened", _) => tr("binary file, not opened"),
        ("file is too large to open", _) => tr("file is too large to open"),
        ("read-only file", _) => tr("read-only file"),
        ("it changed while it was copied", _) => tr("it changed while it was copied"),
        ("a link to another place cannot change the drive", _) => {
            tr("a link to another place cannot change the drive")
        }
        (_, Some(2)) => tr("it does not exist (any more)"),
        (_, Some(3)) if cfg!(windows) => tr("it does not exist (any more)"),
        (_, Some(5)) if cfg!(windows) => tr("no permission"),
        (_, Some(13)) if cfg!(unix) => tr("no permission"),
        (_, Some(28)) if cfg!(unix) => tr("the disk is full"),
        (_, Some(112)) if cfg!(windows) => tr("the disk is full"),
        _ => text,
    };
    format!("{known}{more}")
}

pub fn write_error_text(e: &str) -> String {
    let text = error_text(e);
    match text.strip_prefix(tr("it does not exist (any more)")) {
        Some(more) => format!(
            "{}{more}",
            tr("the file or its folder does not exist (any more)")
        ),
        None => text,
    }
}

fn cannot_open(path: &Path, error: &str) -> String {
    fill(
        tr("Cannot open {path}: {error}"),
        &[
            ("path", &path.display().to_string()),
            ("error", &error_text(error)),
        ],
    )
}

pub const FONT_MIN: f32 = 6.0;
pub const FONT_MAX: f32 = 60.0;

static COMMANDS: &[CommandInfo] = &[
    cmd!(
        "file.new_note",
        crate::tr_noop!("New note..."),
        Some("File"),
        sc(C, Key::N),
        |_| Some(Command::NewNote { dir: None })
    ),
    cmd!(
        "file.new_folder",
        crate::tr_noop!("New folder..."),
        Some("File"),
        None,
        |_| { Some(Command::NewFolder { parent: None }) }
    ),
    cmd!(
        "file.open",
        crate::tr_noop!("Open file from disk..."),
        Some("File"),
        None,
        |_| Some(Command::OpenFileDialog)
    ),
    cmd!(
        "app.settings",
        crate::tr_noop!("Settings..."),
        Some("File"),
        sc(C, Key::Comma),
        |_| Some(Command::OpenSettings)
    ),
    cmd!(
        "app.export_settings",
        crate::tr_noop!("Export settings..."),
        Some("File"),
        None,
        |_| Some(Command::ExportSettings)
    ),
    cmd!(
        "app.import_settings",
        crate::tr_noop!("Import settings..."),
        Some("File"),
        None,
        |_| Some(Command::ImportSettings)
    ),
    cmd!(
        "file.quick_open",
        crate::tr_noop!("Open note..."),
        Some("File"),
        sc(C, Key::O),
        |_| Some(Command::QuickOpen)
    ),
    cmd!(
        "file.search_all",
        crate::tr_noop!("Quick search..."),
        Some("Edit"),
        sc(Mods::COMMAND.plus(Mods::ALT), Key::O),
        |_| Some(Command::SearchAll)
    ),
    cmd!(
        "file.save",
        crate::tr_noop!("Save"),
        Some("File"),
        sc(C, Key::S),
        |s| s.active.is_some().then_some(Command::Save)
    ),
    #[cfg(feature = "pdf")]
    cmd!(
        "file.export_pdf",
        crate::tr_noop!("Export PDF..."),
        Some("File"),
        None,
        |s| active(s)
            .filter(|p| matches!(
                iron_sheets_core::FileKind::from_path(p),
                iron_sheets_core::FileKind::Typst | iron_sheets_core::FileKind::Markdown
            ))
            .map(|_| Command::ExportPdf)
    ),
    #[cfg(feature = "typst")]
    cmd!(
        "file.export",
        crate::tr_noop!("Export..."),
        Some("File"),
        None,
        |s| active(s)
            .filter(|p| matches!(
                iron_sheets_core::FileKind::from_path(p),
                iron_sheets_core::FileKind::Typst | iron_sheets_core::FileKind::Markdown
            ))
            .map(|_| Command::Export)
    ),
    cmd!(
        "file.save_as",
        crate::tr_noop!("Save as..."),
        Some("File"),
        sc(CS, Key::S),
        |s| active_text(s).map(|path| Command::SaveAs {
            path,
            after: AfterSave::Nothing
        })
    ),
    cmd!(
        "file.save_all",
        crate::tr_noop!("Save all"),
        Some("File"),
        None,
        |_| Some(Command::SaveAll)
    ),
    cmd!(
        "file.reload",
        crate::tr_noop!("Reload from disk"),
        None,
        None,
        |s| real_text(s).map(Command::ReloadDoc)
    ),
    cmd!(
        "file.keep_mine",
        crate::tr_noop!("Keep my version"),
        None,
        None,
        |s| real_text(s).map(Command::KeepMine)
    ),
    cmd!(
        "file.save_again",
        crate::tr_noop!("Save again"),
        None,
        None,
        |s| real_text(s).map(Command::SaveAgain)
    ),
    cmd!(
        "file.rename",
        crate::tr_noop!("Rename file..."),
        Some("File"),
        sc(Mods::NONE, Key::F2),
        |s| active_real(s).map(|path| Command::Rename { path })
    ),
    cmd!(
        "file.move",
        crate::tr_noop!("Move file to folder..."),
        Some("File"),
        None,
        |s| active_real(s).map(|path| Command::MoveTo(vec![path]))
    ),
    cmd!(
        "file.trash",
        crate::tr_noop!("Move file to trash"),
        Some("File"),
        None,
        |s| active_real(s).map(|path| Command::Trash { path })
    ),
    cmd!(
        "file.reveal",
        crate::tr_noop!("Reveal in file manager"),
        Some("File"),
        None,
        |s| active_real(s).map(Command::RevealInFileManager)
    ),
    cmd!(
        "file.reveal_tree",
        crate::tr_noop!("Reveal active note in file tree"),
        Some("File"),
        sc(CS, Key::R),
        |s| active_real(s).map(Command::RevealInTree)
    ),
    cmd!(
        "file.show_only_folder",
        crate::tr_noop!("Show only the active note's folder in the file tree"),
        Some("File"),
        None,
        |s| active_real(s)
            .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
            .map(Command::ShowOnlyFolder)
    ),
    cmd!(
        "file.open_external",
        crate::tr_noop!("Open in default app"),
        Some("File"),
        None,
        |s| active_real(s).map(Command::OpenExternal)
    ),
    cmd!(
        "file.duplicate",
        crate::tr_noop!("Duplicate"),
        Some("File"),
        None,
        |s| active_real(s).map(Command::Duplicate)
    ),
    cmd!(
        "file.copy_path",
        crate::tr_noop!("Copy path"),
        Some("File"),
        None,
        |s| { active_real(s).map(Command::CopyPath) }
    ),
    cmd!(
        "file.copy_app_link",
        crate::tr_noop!("Copy iron-sheets link"),
        Some("File"),
        None,
        |s| {
            active_real(s).map(|path| Command::CopyAppLink {
                path,
                at_caret: true,
            })
        }
    ),
    cmd!(
        "tab.new",
        crate::tr_noop!("New tab"),
        Some("File"),
        sc(C, Key::T),
        |_| Some(Command::NewTab)
    ),
    #[cfg(feature = "webview")]
    cmd!(
        "web.new",
        crate::tr_noop!("New browser tab"),
        Some("File"),
        sc(CS, Key::O),
        |_| Some(Command::OpenWeb {
            url: String::new(),
            new_tab: true
        })
    ),
    #[cfg(feature = "collab")]
    cmd!(
        "collab.share",
        crate::tr_noop!("Share note"),
        Some("Collaboration"),
        None,
        |s| { active_real(s).map(|_| Command::Collab(crate::collab::session::Op::Share)) }
    ),
    #[cfg(feature = "collab")]
    cmd!(
        "collab.share_note_folder",
        crate::tr_noop!("Share this note's folder"),
        Some("Collaboration"),
        None,
        |s| {
            active_real(s).map(|_| Command::Collab(crate::collab::session::Op::ShareActiveFolder))
        }
    ),
    #[cfg(feature = "collab")]
    cmd!(
        "collab.share_folder",
        crate::tr_noop!("Share folder..."),
        Some("Collaboration"),
        None,
        |_| Some(Command::Collab(crate::collab::session::Op::PickFolder))
    ),
    #[cfg(feature = "collab")]
    cmd!(
        "collab.join",
        crate::tr_noop!("Join shared note..."),
        Some("Collaboration"),
        None,
        |_| Some(Command::Collab(crate::collab::session::Op::OpenPanel))
    ),
    #[cfg(feature = "collab")]
    cmd!(
        "collab.stop",
        crate::tr_noop!("Stop sharing or leave this note"),
        Some("Collaboration"),
        None,
        |s| { active_real(s).map(|_| Command::Collab(crate::collab::session::Op::StopActive)) }
    ),
    #[cfg(feature = "collab")]
    cmd!(
        "collab.comment",
        crate::tr_noop!("Comment on the selection"),
        Some("Collaboration"),
        None,
        |s| { active_real(s).map(|_| Command::Collab(crate::collab::session::Op::StartComment)) }
    ),
    #[cfg(feature = "collab")]
    cmd!(
        "collab.window",
        crate::tr_noop!("Live collaboration panel"),
        Some("Collaboration"),
        None,
        |_| Some(Command::Collab(crate::collab::session::Op::OpenPanel))
    ),
    cmd!(
        "file.random_note",
        crate::tr_noop!("Open random note"),
        None,
        None,
        |_| Some(Command::OpenRandomNote)
    ),
    cmd!(
        "file.new_untitled",
        crate::tr_noop!("New untitled note"),
        Some("File"),
        None,
        |_| Some(Command::StartUntitled {
            text: String::new()
        })
    ),
    cmd!(
        "tab.close",
        crate::tr_noop!("Close tab"),
        Some("File"),
        sc(C, Key::W),
        |s| s.active.map(|_| Command::CloseActiveTab)
    ),
    cmd!(
        "tab.close_all",
        crate::tr_noop!("Close all tabs"),
        None,
        None,
        |s| (!s.tabs.is_empty()).then_some(Command::CloseAllTabs)
    ),
    cmd!(
        "tab.close_right",
        crate::tr_noop!("Close tabs to the right"),
        None,
        None,
        |s| s
            .active
            .filter(|&i| i + 1 < s.tabs.len())
            .map(Command::CloseTabsToRight)
    ),
    cmd!(
        "tab.reopen",
        crate::tr_noop!("Reopen closed tab"),
        Some("File"),
        sc(CS, Key::T),
        |s| (!s.closed.is_empty()).then_some(Command::ReopenClosedTab)
    ),
    cmd!(
        "app.quit",
        crate::tr_noop!("Quit"),
        Some("File"),
        sc(C, Key::Q),
        |_| Some(Command::Quit)
    ),
    cmd!(
        "app.restart",
        crate::tr_noop!("Restart iron sheets"),
        Some("File"),
        None,
        |_| Some(Command::Restart)
    ),
    cmd!(
        "edit.undo",
        crate::tr_noop!("Undo"),
        Some("Edit"),
        None,
        |s| s.active_path().map(|_| Command::EditMenu(EditMenuOp::Undo))
    ),
    cmd!(
        "edit.redo",
        crate::tr_noop!("Redo"),
        Some("Edit"),
        None,
        |s| s.active_path().map(|_| Command::EditMenu(EditMenuOp::Redo))
    ),
    cmd!(
        "edit.cut",
        crate::tr_noop!("Cut"),
        Some("Edit"),
        None,
        |s| s.active_path().map(|_| Command::EditMenu(EditMenuOp::Cut))
    ),
    cmd!(
        "edit.copy",
        crate::tr_noop!("Copy"),
        Some("Edit"),
        None,
        |s| s.active_path().map(|_| Command::EditMenu(EditMenuOp::Copy))
    ),
    cmd!(
        "edit.copy_rich",
        crate::tr_noop!("Copy note as rich text"),
        Some("Edit"),
        None,
        |s| s
            .active_path()
            .filter(|p| FileKind::from_path(p) == FileKind::Markdown)
            .map(|_| Command::CopyRich)
    ),
    cmd!(
        "edit.paste",
        crate::tr_noop!("Paste"),
        Some("Edit"),
        None,
        |s| s
            .active_path()
            .map(|_| Command::EditMenu(EditMenuOp::Paste))
    ),
    cmd!(
        "edit.select_all",
        crate::tr_noop!("Select all"),
        Some("Edit"),
        None,
        |s| s
            .active_path()
            .map(|_| Command::EditMenu(EditMenuOp::SelectAll))
    ),
    cmd!(
        "edit.find",
        crate::tr_noop!("Find in note"),
        Some("Edit"),
        sc(C, Key::F),
        |s| s.active.is_some().then_some(Command::FindInNote)
    ),
    cmd!(
        "edit.replace",
        crate::tr_noop!("Find and replace"),
        Some("Edit"),
        None,
        |s| active_text(s).map(|_| Command::ReplaceInNote)
    ),
    cmd!(
        "edit.go_to_line",
        crate::tr_noop!("Go to line..."),
        Some("Edit"),
        sc(C, Key::G),
        |s| active_text(s)
            .filter(|p| FileKind::from_path(p) != FileKind::Excalidraw)
            .map(|_| Command::GoToLine)
    ),
    cmd!(
        "edit.search",
        crate::tr_noop!("Search in workspace"),
        Some("Edit"),
        sc(CS, Key::F),
        |_| Some(Command::GlobalSearch { query: None })
    ),
    cmd!(
        "edit.palette",
        crate::tr_noop!("Command palette..."),
        Some("View"),
        sc(C, Key::P),
        sc(CS, Key::P),
        |_| Some(Command::CommandPalette)
    ),
    #[cfg(feature = "spell")]
    cmd!(
        "edit.spell_fix",
        crate::tr_noop!("Fix spelling at the caret"),
        Some("Edit"),
        sc(C, Key::Period),
        |s| s
            .active_path()
            .filter(|p| FileKind::from_path(p) == FileKind::Markdown)
            .map(|_| Command::SpellFix)
    ),
    cmd!(
        "edit.fold_all",
        crate::tr_noop!("Fold all headings"),
        None,
        None,
        |s| md_cmd(s, crate::fold::FoldOp::All)
    ),
    cmd!(
        "edit.unfold_all",
        crate::tr_noop!("Unfold all headings"),
        None,
        None,
        |s| md_cmd(s, crate::fold::FoldOp::None)
    ),
    cmd!(
        "edit.toggle_fold",
        crate::tr_noop!("Toggle fold at caret"),
        None,
        None,
        |s| md_cmd(s, crate::fold::FoldOp::Caret)
    ),
    cmd!(
        "table.row_above",
        crate::tr_noop!("Table: insert row above"),
        None,
        None,
        |s| table_cmd(s, TableOp::InsertRow { below: false })
    ),
    cmd!(
        "table.row_below",
        crate::tr_noop!("Table: insert row below"),
        None,
        None,
        |s| table_cmd(s, TableOp::InsertRow { below: true })
    ),
    cmd!(
        "table.delete_row",
        crate::tr_noop!("Table: delete row"),
        None,
        None,
        |s| { table_cmd(s, TableOp::DeleteRow) }
    ),
    cmd!(
        "table.col_left",
        crate::tr_noop!("Table: insert column left"),
        None,
        None,
        |s| table_cmd(s, TableOp::InsertCol { right: false })
    ),
    cmd!(
        "table.col_right",
        crate::tr_noop!("Table: insert column right"),
        None,
        None,
        |s| table_cmd(s, TableOp::InsertCol { right: true })
    ),
    cmd!(
        "table.delete_col",
        crate::tr_noop!("Table: delete column"),
        None,
        None,
        |s| table_cmd(s, TableOp::DeleteCol)
    ),
    cmd!(
        "table.clear_row",
        crate::tr_noop!("Table: clear row"),
        None,
        None,
        |s| { table_cmd(s, TableOp::ClearRow) }
    ),
    cmd!(
        "table.clear_col",
        crate::tr_noop!("Table: clear column"),
        None,
        None,
        |s| { table_cmd(s, TableOp::ClearCol) }
    ),
    cmd!(
        "table.align_left",
        crate::tr_noop!("Table: align column left"),
        None,
        None,
        |s| table_cmd(s, TableOp::Align(Align::Left))
    ),
    cmd!(
        "table.align_center",
        crate::tr_noop!("Table: align column center"),
        None,
        None,
        |s| table_cmd(s, TableOp::Align(Align::Center))
    ),
    cmd!(
        "table.align_right",
        crate::tr_noop!("Table: align column right"),
        None,
        None,
        |s| table_cmd(s, TableOp::Align(Align::Right))
    ),
    cmd!(
        "table.align_none",
        crate::tr_noop!("Table: remove column alignment"),
        None,
        None,
        |s| table_cmd(s, TableOp::Align(Align::None))
    ),
    cmd!(
        "table.format",
        crate::tr_noop!("Table: format"),
        None,
        None,
        |s| table_cmd(s, TableOp::Format)
    ),
    cmd!(
        "table.insert",
        crate::tr_noop!("Insert table"),
        None,
        None,
        |s| s
            .active_path()
            .filter(|p| FileKind::from_path(p) == FileKind::Markdown)
            .map(|_| Command::InsertTable)
    ),
    #[cfg(feature = "calendar")]
    cmd!(
        "note.insert_template",
        crate::tr_noop!("Insert template..."),
        None,
        None,
        |s| s
            .active_path()
            .filter(|p| FileKind::from_path(p) == FileKind::Markdown)
            .map(|_| Command::InsertTemplate)
    ),
    cmd!(
        "note.extract",
        crate::tr_noop!("Extract selection into a new note..."),
        None,
        None,
        |s| s
            .active_path()
            .filter(|p| FileKind::from_path(p) == FileKind::Markdown)
            .map(|_| Command::ExtractSelection)
    ),
    cmd!(
        "note.github",
        crate::tr_noop!("Make GitHub compatible"),
        None,
        sc(Mods::COMMAND.plus(Mods::ALT), Key::G),
        |s| s
            .active_path()
            .filter(|p| FileKind::from_path(p) == FileKind::Markdown)
            .map(|_| Command::MakeGithubCompatible)
    ),
    #[cfg(feature = "d2")]
    cmd!("d2.format", crate::tr_noop!("Format D2"), None, None, |s| s
        .active_path()
        .filter(|p| matches!(FileKind::from_path(p), FileKind::Markdown | FileKind::D2))
        .map(|_| Command::FormatD2)),
    #[cfg(feature = "d2")]
    cmd!(
        "d2.export",
        crate::tr_noop!("Export D2 diagram..."),
        Some("File"),
        None,
        |s| s
            .active_path()
            .filter(|p| matches!(FileKind::from_path(p), FileKind::Markdown | FileKind::D2))
            .map(|_| Command::ExportD2)
    ),
    cmd!(
        "vlinks.convert",
        crate::tr_noop!("Convert virtual link to real link"),
        None,
        None,
        |s| s
            .active_path()
            .filter(|p| FileKind::from_path(p) == FileKind::Markdown)
            .map(|_| Command::ConvertVirtualLink)
    ),
    cmd!(
        "nav.back",
        crate::tr_noop!("Back"),
        Some("Go"),
        sc(Mods::ALT, Key::ArrowLeft),
        |s| s
            .active_tab()
            .filter(|t| t.can_back())
            .map(|_| Command::HistoryBack)
    ),
    cmd!(
        "nav.forward",
        crate::tr_noop!("Forward"),
        Some("Go"),
        sc(Mods::ALT, Key::ArrowRight),
        |s| s
            .active_tab()
            .filter(|t| t.can_forward())
            .map(|_| Command::HistoryForward)
    ),
    cmd!(
        "tab.next",
        crate::tr_noop!("Next tab"),
        Some("Go"),
        sc(Mods::CTRL, Key::Tab),
        |_| Some(Command::NextTab)
    ),
    cmd!(
        "tab.prev",
        crate::tr_noop!("Previous tab"),
        Some("Go"),
        sc(Mods::CTRL.plus(Mods::SHIFT), Key::Tab),
        |_| Some(Command::PrevTab)
    ),
    #[cfg(feature = "terminal")]
    cmd!(
        "term.new",
        crate::tr_noop!("New terminal"),
        Some("View"),
        sc(CS, Key::Backtick),
        sc(C, Key::Semicolon),
        |_| Some(Command::NewTerminal)
    ),
    cmd!(
        "view.sidebar",
        crate::tr_noop!("Sidebar"),
        Some("View"),
        sc(C, Key::B),
        sc(C, Key::Backslash),
        |_| Some(Command::ToggleSidebar)
    ),
    cmd!(
        "view.focus_sidebar",
        crate::tr_noop!("Focus sidebar"),
        Some("View"),
        sc(CS, Key::E),
        |_| Some(Command::FocusSidebar)
    ),
    cmd!(
        "view.wrap",
        crate::tr_noop!("Line wrap"),
        Some("View"),
        sc(Mods::ALT, Key::Z),
        |_| Some(Command::ToggleWrap)
    ),
    cmd!(
        "view.typewriter",
        crate::tr_noop!("Typewriter mode"),
        Some("View"),
        None,
        |_| Some(Command::ToggleTypewriter)
    ),
    cmd!(
        "view.files",
        crate::tr_noop!("Show files"),
        Some("View"),
        None,
        |_| Some(Command::SetSidebarView(SidebarView::Files))
    ),
    cmd!(
        "view.another_tree",
        crate::tr_noop!("Open another file tree"),
        Some("View"),
        None,
        |_| Some(Command::Dock(DockOp::AnotherTree))
    ),
    cmd!(
        "view.search",
        crate::tr_noop!("Show search"),
        Some("View"),
        None,
        |_| Some(Command::SetSidebarView(SidebarView::Search))
    ),
    cmd!(
        "view.outline",
        crate::tr_noop!("Show outline"),
        Some("View"),
        None,
        |_| Some(Command::SetSidebarView(SidebarView::Outline))
    ),
    cmd!(
        "view.links",
        crate::tr_noop!("Show links"),
        Some("View"),
        None,
        |_| Some(Command::SetSidebarView(SidebarView::Links))
    ),
    cmd!(
        "view.symbols",
        crate::tr_noop!("Show symbols"),
        Some("View"),
        None,
        |_| Some(Command::SetSidebarView(SidebarView::Symbols))
    ),
    #[cfg(feature = "calendar")]
    cmd!(
        "view.calendar",
        crate::tr_noop!("Show calendar"),
        Some("View"),
        None,
        |_| { Some(Command::SetSidebarView(SidebarView::Calendar)) }
    ),
    cmd!(
        "view.history",
        crate::tr_noop!("Show history"),
        Some("View"),
        None,
        |_| Some(Command::SetSidebarView(SidebarView::History))
    ),
    cmd!(
        "view.tags",
        crate::tr_noop!("Show tags"),
        Some("View"),
        None,
        |_| Some(Command::SetSidebarView(SidebarView::Tags))
    ),
    cmd!(
        "pane.split_right",
        crate::tr_noop!("Split right"),
        Some("View"),
        None,
        |_| Some(Command::Dock(DockOp::Split(Side::Right)))
    ),
    cmd!(
        "pane.split_down",
        crate::tr_noop!("Split down"),
        Some("View"),
        None,
        |_| Some(Command::Dock(DockOp::Split(Side::Bottom)))
    ),
    cmd!(
        "pane.split_left",
        crate::tr_noop!("Split left"),
        Some("View"),
        None,
        |_| Some(Command::Dock(DockOp::Split(Side::Left)))
    ),
    cmd!(
        "pane.split_up",
        crate::tr_noop!("Split up"),
        Some("View"),
        None,
        |_| Some(Command::Dock(DockOp::Split(Side::Top)))
    ),
    cmd!(
        "pane.next",
        crate::tr_noop!("Next pane"),
        Some("Go"),
        sc(Mods::NONE, Key::F6),
        |_| Some(Command::Dock(DockOp::FocusStep { forward: true }))
    ),
    cmd!(
        "pane.previous",
        crate::tr_noop!("Previous pane"),
        Some("Go"),
        sc(Mods::SHIFT, Key::F6),
        |_| Some(Command::Dock(DockOp::FocusStep { forward: false }))
    ),
    cmd!(
        "pane.tab_left",
        crate::tr_noop!("Move tab left"),
        Some("View"),
        sc(Mods::COMMAND.plus(Mods::SHIFT), Key::PageUp),
        |_| Some(Command::Dock(DockOp::Shift { forward: false }))
    ),
    cmd!(
        "pane.tab_right",
        crate::tr_noop!("Move tab right"),
        Some("View"),
        sc(Mods::COMMAND.plus(Mods::SHIFT), Key::PageDown),
        |_| Some(Command::Dock(DockOp::Shift { forward: true }))
    ),
    cmd!(
        "pane.move_next",
        crate::tr_noop!("Move tab to next pane"),
        Some("View"),
        None,
        |_| Some(Command::Dock(DockOp::MoveStep { forward: true }))
    ),
    cmd!(
        "pane.move_previous",
        crate::tr_noop!("Move tab to previous pane"),
        Some("View"),
        None,
        |_| Some(Command::Dock(DockOp::MoveStep { forward: false }))
    ),
    cmd!(
        "pane.to_main",
        crate::tr_noop!("Move tab to the main area"),
        Some("View"),
        None,
        |_| Some(Command::Dock(DockOp::To(Area::Main)))
    ),
    cmd!(
        "pane.to_left",
        crate::tr_noop!("Move tab to the sidebar"),
        Some("View"),
        None,
        |_| Some(Command::Dock(DockOp::To(Area::Left)))
    ),
    cmd!(
        "pane.to_right",
        crate::tr_noop!("Move tab to the right sidebar"),
        Some("View"),
        None,
        |_| Some(Command::Dock(DockOp::To(Area::Right)))
    ),
    cmd!(
        "pane.to_window",
        crate::tr_noop!("Move tab to new window"),
        Some("View"),
        None,
        |_| Some(Command::Dock(DockOp::NewWindow))
    ),
    cmd!(
        "pane.toggle_right",
        crate::tr_noop!("Right sidebar"),
        Some("View"),
        None,
        |_| Some(Command::Dock(DockOp::ToggleRight))
    ),
    cmd!(
        "pane.reset",
        crate::tr_noop!("Reset pane layout"),
        Some("View"),
        None,
        |_| Some(Command::Dock(DockOp::Reset))
    ),
    #[cfg(feature = "graph")]
    cmd!(
        "view.graph",
        crate::tr_noop!("Graph view"),
        Some("View"),
        None,
        |_| Some(Command::OpenGraph)
    ),
    #[cfg(feature = "typst")]
    cmd!(
        "excalidraw.to_math",
        crate::tr_noop!("Convert drawing to math"),
        Some("Edit"),
        None,
        |s| active(s)
            .filter(|p| iron_sheets_core::FileKind::from_path(p)
                == iron_sheets_core::FileKind::Excalidraw)
            .map(|_| Command::ExcalidrawToMath)
    ),
    cmd!(
        "history.clear",
        crate::tr_noop!("Clear undo histories..."),
        Some("Edit"),
        None,
        |_| Some(Command::AskClearUndoHistories)
    ),
    #[cfg(feature = "plugins")]
    cmd!(
        "view.plugins",
        crate::tr_noop!("Show plugins"),
        Some("View"),
        None,
        |_| { Some(Command::SetSidebarView(SidebarView::Plugins)) }
    ),
    #[cfg(feature = "calendar")]
    cmd!(
        "calendar.today",
        crate::tr_noop!("Open today's daily note"),
        Some("File"),
        None,
        |_| Some(Command::OpenDaily(None))
    ),
    #[cfg(feature = "git")]
    cmd!(
        "view.git",
        crate::tr_noop!("Show Git"),
        Some("View"),
        None,
        |_| Some(Command::SetSidebarView(SidebarView::Git))
    ),
    cmd!(
        "view.collapse_tree",
        crate::tr_noop!("Collapse all folders in the file tree"),
        None,
        None,
        |_| Some(Command::CollapseTree)
    ),
    #[cfg(feature = "git")]
    cmd!("git.push", crate::tr_noop!("Git: push"), None, None, |s| {
        Some(git_cmd("git.push", s))
    }),
    #[cfg(feature = "git")]
    cmd!(
        "git.pull",
        crate::tr_noop!("Git: pull (fast-forward only)"),
        None,
        None,
        |s| Some(git_cmd("git.pull", s))
    ),
    #[cfg(feature = "git")]
    cmd!(
        "git.fetch",
        crate::tr_noop!("Git: fetch"),
        None,
        None,
        |s| Some(git_cmd("git.fetch", s))
    ),
    #[cfg(feature = "git")]
    cmd!(
        "git.branches",
        crate::tr_noop!("Git: switch branch..."),
        None,
        None,
        |s| { Some(git_cmd("git.branches", s)) }
    ),
    #[cfg(feature = "git")]
    cmd!(
        "git.stashes",
        crate::tr_noop!("Git: stash..."),
        None,
        None,
        |s| Some(git_cmd("git.stashes", s))
    ),
    #[cfg(feature = "git")]
    cmd!(
        "git.history",
        crate::tr_noop!("Git: file history"),
        None,
        None,
        |s| s.active_path().is_some().then(|| git_cmd("git.history", s))
    ),
    #[cfg(feature = "git")]
    cmd!(
        "git.remotes",
        crate::tr_noop!("Git: manage remotes..."),
        None,
        None,
        |s| { Some(git_cmd("git.remotes", s)) }
    ),
    #[cfg(feature = "git")]
    cmd!(
        "git.init",
        crate::tr_noop!("Git: initialize repository"),
        None,
        None,
        |s| { Some(git_cmd("git.init", s)) }
    ),
    #[cfg(feature = "git")]
    cmd!(
        "git.hunk",
        crate::tr_noop!("Git: show the change at the caret"),
        Some("Edit"),
        sc(Mods::ALT, Key::H),
        |s| Some(git_cmd("git.hunk", s))
    ),
    #[cfg(feature = "git")]
    cmd!(
        "git.hunk_next",
        crate::tr_noop!("Git: next change"),
        Some("Edit"),
        sc(Mods::ALT, Key::CloseBracket),
        |s| Some(git_cmd("git.hunk_next", s))
    ),
    #[cfg(feature = "git")]
    cmd!(
        "git.hunk_prev",
        crate::tr_noop!("Git: previous change"),
        Some("Edit"),
        sc(Mods::ALT, Key::OpenBracket),
        |s| Some(git_cmd("git.hunk_prev", s))
    ),
    #[cfg(feature = "git")]
    cmd!(
        "git.undo_discard",
        crate::tr_noop!("Git: undo last discard"),
        None,
        None,
        |s| Some(git_cmd("git.undo_discard", s))
    ),
    cmd!(
        "view.source",
        crate::tr_noop!("Source mode"),
        Some("View"),
        sc(Mods::ALT, Key::Num1),
        |_| Some(Command::SetViewMode(ViewMode::Source))
    ),
    cmd!(
        "view.split",
        crate::tr_noop!("Split mode"),
        Some("View"),
        sc(Mods::ALT, Key::Num3),
        |_| Some(Command::SetViewMode(ViewMode::Split))
    ),
    cmd!(
        "view.preview",
        crate::tr_noop!("Preview mode"),
        Some("View"),
        sc(Mods::ALT, Key::Num4),
        |_| Some(Command::SetViewMode(ViewMode::Preview))
    ),
    cmd!(
        "view.live",
        crate::tr_noop!("Live preview mode"),
        Some("View"),
        sc(Mods::ALT, Key::Num2),
        |_| Some(Command::SetViewMode(ViewMode::Live))
    ),
    cmd!(
        "view.cycle",
        crate::tr_noop!("Next view mode"),
        Some("View"),
        sc(C, Key::E),
        |_| Some(Command::CycleViewMode)
    ),
    cmd!(
        "view.sync",
        crate::tr_noop!("Synchronized scrolling"),
        Some("View"),
        None,
        |_| Some(Command::ToggleSyncScroll)
    ),
    cmd!(
        "view.full_width",
        crate::tr_noop!("Preview full width"),
        Some("View"),
        None,
        |_| Some(Command::TogglePreviewFullWidth)
    ),
    cmd!(
        "view.theme_system",
        crate::tr_noop!("Dark mode: follow the system"),
        Some("View"),
        None,
        |_| Some(Command::SetTheme(ThemePref::System))
    ),
    cmd!(
        "view.theme_light",
        crate::tr_noop!("Dark mode: light"),
        Some("View"),
        None,
        |_| Some(Command::SetTheme(ThemePref::Light))
    ),
    cmd!(
        "view.theme_dark",
        crate::tr_noop!("Dark mode: dark"),
        Some("View"),
        None,
        |_| { Some(Command::SetTheme(ThemePref::Dark)) }
    ),
    cmd!(
        "view.zoom_in",
        crate::tr_noop!("Zoom in"),
        Some("View"),
        sc(C, Key::Plus),
        sc(C, Key::Equals),
        |_| Some(Command::ZoomIn)
    ),
    cmd!(
        "view.zoom_out",
        crate::tr_noop!("Zoom out"),
        Some("View"),
        sc(C, Key::Minus),
        |_| Some(Command::ZoomOut)
    ),
    cmd!(
        "view.zoom_reset",
        crate::tr_noop!("Reset zoom and font sizes"),
        Some("View"),
        sc(C, Key::Num0),
        |_| Some(Command::ZoomReset)
    ),
    cmd!(
        "view.font_up",
        crate::tr_noop!("Larger editor and preview font"),
        None,
        None,
        |_| Some(Command::FontZoom(1))
    ),
    cmd!(
        "view.font_down",
        crate::tr_noop!("Smaller editor and preview font"),
        None,
        None,
        |_| Some(Command::FontZoom(-1))
    ),
    cmd!(
        "view.fullscreen",
        crate::tr_noop!("Full screen"),
        Some("View"),
        sc(Mods::NONE, Key::F11),
        |_| Some(Command::ToggleFullscreen)
    ),
    cmd!(
        "view.messages",
        crate::tr_noop!("Show recent messages"),
        None,
        None,
        |_| Some(Command::RecentMessages)
    ),
    cmd!(
        "view.perf",
        crate::tr_noop!("Performance overlay"),
        Some("View"),
        sc(Mods::NONE, Key::F12),
        |_| Some(Command::TogglePerfOverlay)
    ),
    cmd!(
        "view.professional",
        crate::tr_noop!("Professional mode"),
        Some("View"),
        None,
        |_| Some(Command::ToggleProfessional)
    ),
    cmd!(
        "view.themes_folder",
        crate::tr_noop!("Open themes folder"),
        Some("View"),
        None,
        |_| Some(Command::OpenThemesFolder)
    ),
    cmd!(
        "view.snippets_folder",
        crate::tr_noop!("Open snippets folder"),
        Some("View"),
        None,
        |_| Some(Command::OpenSnippetsFolder)
    ),
    cmd!(
        "view.reload_themes",
        crate::tr_noop!("Reload themes and snippets"),
        Some("View"),
        None,
        |_| Some(Command::ReloadThemes)
    ),
    cmd!(
        "ws.add_folder",
        crate::tr_noop!("Add folder..."),
        Some("Workspace"),
        None,
        |_| Some(Command::AddRootDialog)
    ),
    cmd!(
        "ws.add_folder_path",
        crate::tr_noop!("Add folder by path..."),
        Some("Workspace"),
        None,
        |_| Some(Command::AddRootByPath)
    ),
    cmd!(
        "ws.undo_remove",
        crate::tr_noop!("Undo remove folder"),
        Some("Workspace"),
        None,
        |_| Some(Command::UndoRemoveRoot)
    ),
    cmd!(
        "ws.switch",
        crate::tr_noop!("Switch workspace..."),
        Some("Workspace"),
        sc(C, Key::R),
        |_| Some(Command::ListWorkspaces { new_window: false })
    ),
    cmd!(
        "ws.new_window",
        crate::tr_noop!("Open workspace in new window..."),
        Some("Workspace"),
        None,
        |_| Some(Command::ListWorkspaces { new_window: true })
    ),
    cmd!(
        "ws.new",
        crate::tr_noop!("New workspace..."),
        Some("Workspace"),
        None,
        |_| Some(Command::NewWorkspace)
    ),
    cmd!(
        "ws.rename",
        crate::tr_noop!("Rename workspace..."),
        Some("Workspace"),
        None,
        |_| Some(Command::RenameWorkspace)
    ),
    cmd!(
        "ws.delete",
        crate::tr_noop!("Delete workspace..."),
        Some("Workspace"),
        None,
        |_| Some(Command::DeleteWorkspace)
    ),
    cmd!(
        "ws.rescan",
        crate::tr_noop!("Rescan workspace"),
        Some("Workspace"),
        None,
        |_| Some(Command::Rescan)
    ),
    #[cfg(feature = "plugins")]
    cmd!(
        "plugins.reload",
        crate::tr_noop!("Plugins: reload"),
        None,
        None,
        |_| Some(Command::Plugin {
            id: Arc::from("@reload"),
            arg: String::new()
        })
    ),
    #[cfg(feature = "plugins")]
    cmd!(
        "plugins.folder",
        crate::tr_noop!("Plugins: open folder"),
        None,
        None,
        |_| {
            Some(Command::Plugin {
                id: Arc::from("@folder"),
                arg: String::new(),
            })
        }
    ),
    #[cfg(feature = "updater")]
    cmd!(
        "help.check_updates",
        crate::tr_noop!("Check for updates..."),
        Some("Help"),
        None,
        |_| Some(Command::Update(crate::update::Op::Check))
    ),
    cmd!(
        "help.keys",
        crate::tr_noop!("Keyboard shortcuts"),
        Some("Help"),
        None,
        |_| Some(Command::OpenSettingsAt(
            crate::settings_model::Section::Keyboard
        ))
    ),
    cmd!(
        "help.readme",
        crate::tr_noop!("Open README"),
        Some("Help"),
        None,
        |_| Some(Command::OpenUrl(crate::readme_url()))
    ),
    cmd!(
        "help.regex",
        crate::tr_noop!("Regex help"),
        Some("Help"),
        None,
        |_| Some(Command::RegexHelp)
    ),
    cmd!(
        "help.about",
        crate::tr_noop!("About iron sheets"),
        Some("Help"),
        None,
        |_| Some(Command::About)
    ),
];

pub fn all_commands() -> &'static [CommandInfo] {
    COMMANDS
}

pub fn hidden(config: &iron_sheets_core::config::AppConfig, id: &str) -> bool {
    crate::modules::SWITCHES
        .iter()
        .any(|s| s.covers(id) && !(s.on)(config))
}

fn open_random_note(state: &mut CoreMut<'_>) {
    let index = state.indexer.index();
    let Some(ix) = index.try_read() else {
        state.status.info(tr("Index busy: try again"));
        return;
    };
    let active = state.tabs.active_path();
    let pick = |m: &&iron_sheets_core::index::NoteMeta| {
        matches!(m.kind, FileKind::Markdown | FileKind::Typst) && Some(m.path.as_path()) != active
    };
    let n = ix.notes().filter(pick).count() as u64;
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64 / 7);
    let path = (n > 0)
        .then(|| ix.notes().filter(pick).nth((seed % n) as usize))
        .flatten()
        .map(|m| m.path.clone());
    drop(ix);
    match path {
        Some(path) => state.commands.push(Command::OpenPath {
            path,
            new_tab: false,
            line: None,
        }),
        None => state.status.info(tr("No note to open yet")),
    }
}

fn parent_of(p: &Path) -> PathBuf {
    p.parent().map(Path::to_path_buf).unwrap_or_default()
}

fn prompt_submit(state: &mut CoreMut<'_>, action: PromptAction, value: String) {
    match action {
        PromptAction::SaveUntitled { path, dir, after } => {
            let exts = if state.tabs.is_untitled(&path) {
                files::note_ext_list(&state.config.note_exts)
            } else {
                let own = path.extension().map(|e| e.to_string_lossy().into_owned());
                own.into_iter().collect()
            };
            match save_target(&dir, &value, &exts) {
                Ok(to) => {
                    let ext = to.extension().and_then(|e| e.to_str());
                    if let Some(e) = ext.filter(|_| state.tabs.is_untitled(&path)) {
                        files::note_ext(state, e, true);
                    }
                    save_untitled_as(state, &path, &to, after);
                }
                Err(e) => state
                    .status
                    .error(fill(tr("Cannot save: {error}"), &[("error", &e)])),
            }
        }
        PromptAction::NewNote { dir } => files::create_note(state, &dir, &value),
        PromptAction::NewFolder { parent } => files::create_folder(state, &parent, &value),
        PromptAction::Extract { dir, source } => extract::extract(state, dir, source, &value),
        PromptAction::Rename { path } => files::rename(state, path, value),
        PromptAction::GoToLine { path } => {
            if let Some(line) = crate::dialogs::line_number(&value) {
                let doc = state.docs.get(&path);
                let tab = state.tabs.active_tab_mut().filter(|t| t.path == path);
                if let (Some(doc), Some(tab)) = (doc, tab) {
                    let at = nth_line_start(&doc.text, line - 1);
                    tab.drop_restore();
                    tab.pending_cursor = Some(at..at);
                } else {
                    nav::open_path(state, path.clone(), false, Some(line - 1));
                }
                files::focus_editor_on(state, &path);
            }
        }
        PromptAction::MoveTo { paths, dir } => files::move_into(state, &paths, &dir),
        PromptAction::Clash(c) => clash::named(state, c, value),
        PromptAction::NewWorkspace => workspace::create(state, value),
        PromptAction::RenameWorkspace => workspace::rename(state, value),
        PromptAction::RenameRoot { root } => workspace::set_root_label(state, &root, &value),
    }
}

#[must_use = "a returned command needs the frontend"]
pub fn execute<U>(
    state: &mut AppState<U>,
    platform: &mut dyn Platform,
    cmd: Command,
) -> Option<Command> {
    #[cfg(feature = "webview")]
    let cmd = crate::webview::execute(state, cmd)?;
    #[cfg(feature = "terminal")]
    let cmd = crate::terminal::execute(state, cmd)?;
    #[cfg(feature = "collab")]
    let cmd = crate::collab::session::execute(state, cmd)?;
    #[cfg(feature = "updater")]
    let cmd = crate::update::execute(state, cmd)?;
    let cmd = crate::restart::execute(state, cmd)?;
    let cmd = crate::applink::execute(state, platform, cmd)?;
    execute_inner(&mut state.core_mut(), platform, cmd)
}

fn execute_inner(
    state: &mut CoreMut<'_>,
    platform: &mut dyn Platform,
    cmd: Command,
) -> Option<Command> {
    match cmd {
        c @ (Command::AddRootDialog
        | Command::EditMenu(_)
        | Command::OpenFileDialog
        | Command::ExportSettings
        | Command::ImportSettings
        | Command::ExportPdf
        | Command::Export
        | Command::CopyAsFile(_)
        | Command::CopyRich
        | Command::EditorKey(_)
        | Command::RegexHelp
        | Command::Dock(_)) => Some(c),
        #[cfg(feature = "collab")]
        c @ Command::Collab(_) => Some(c),
        #[cfg(feature = "plugins")]
        c @ Command::ReplacePlugin { .. } => Some(c),
        #[cfg(feature = "graph")]
        c @ Command::OpenGraph => Some(c),
        #[cfg(feature = "d2")]
        c @ Command::ExportD2 => Some(c),
        #[cfg(feature = "typst")]
        c @ Command::ExcalidrawToMath => Some(c),
        #[cfg(feature = "spell")]
        c @ Command::SpellFix => Some(c),
        cmd => {
            execute_core(state, platform, cmd);
            state.ensure_tab();
            crate::instances::sync_claims(state);
            None
        }
    }
}

fn execute_core(state: &mut CoreMut<'_>, platform: &mut dyn Platform, cmd: Command) {
    use Command::*;
    if matches!(
        cmd,
        OpenPath { .. }
            | OpenHit { .. }
            | OpenLink { .. }
            | ActivateTab(_)
            | NextTab
            | PrevTab
            | CloseTab(_)
            | CloseActiveTab
            | NewTab
            | HistoryBack
            | HistoryForward
    ) {
        *state.pending_link = None;
    }
    #[cfg(feature = "pdf-view")]
    if matches!(cmd, OpenPdf { .. }) {
        *state.pending_link = None;
    }
    match cmd {
        Module { id, path, arg } => state.modules.on_command(
            id,
            &path,
            &arg,
            &mut crate::modules::ModuleCx {
                waker: state.waker,
                commands: state.commands,
            },
        ),
        #[cfg(feature = "plugins")]
        Plugin { id, arg } => crate::plugins::run(state, &id, arg),
        #[cfg(feature = "git")]
        GitHunk { path, mark, stage } => {
            let text = state.docs.get(&path).map(|d| d.text.clone());
            if let (Some(text), Some(g)) = (
                text,
                state
                    .modules
                    .get_mut::<crate::git::GitModule>(crate::modules::GIT),
            ) {
                g.hunk_op(&path, mark, text, stage);
            }
        }
        OpenPath {
            path,
            new_tab,
            line,
        } => open_path(state, path, new_tab, line),
        OpenHit {
            path,
            new_tab,
            line,
            col,
            text,
        } => open_hit(state, path, new_tab, line, (col, text)),
        OpenLink {
            note,
            heading,
            from,
            new_tab,
        } => {
            let new_tab = new_tab != state.config.links_new_tab;
            open_link(state, &note, heading.as_deref(), from, new_tab);
        }
        #[cfg(feature = "pdf-view")]
        OpenPdf {
            path,
            page,
            selection,
            new_tab,
        } => {
            let new_tab = new_tab != state.config.links_new_tab;
            nav::open_pdf(state, path, new_tab, page, selection);
        }
        #[cfg(feature = "calendar")]
        OpenDaily(date) => crate::calendar::open_daily(state, date),
        CreateLinkedNote {
            note,
            from,
            new_tab,
        } => create_linked_note(state, &note, from.as_deref(), new_tab),
        OpenUrl(url) => nav::open_url(state, &url),
        #[cfg(feature = "webview")]
        OpenWeb { .. } | ShowRemote { .. } | Web { .. } => {}
        #[cfg(feature = "terminal")]
        NewTerminal | CloseTerminal(_) => {}
        CopyAppLink { .. } | AppLinks(_) | Restart => {}
        AskClearUndoHistories => state.dialogs.confirm_safe(
            tr("Clear undo histories"),
            tr("Clear the undo history of all open notes? This cannot be undone.").into(),
            tr("Clear"),
            vec![Command::ClearUndoHistories],
        ),
        ClearUndoHistories => {
            state
                .docs
                .clear_undo_histories(state.dirs.cache.join("history"));
            state.journal.clear(state.waker);
            state
                .status
                .info(tr("Undo histories and the file-change list cleared"));
        }
        SelectiveUndo {
            path,
            step,
            version,
            closure,
        } => crate::change_history::selective_undo(state, &path, step, version, closure),
        UndoStepOf {
            path,
            step,
            closure,
        } => crate::change_history::undo_step_of(state, &path, step, closure),
        RestoreText {
            path,
            version,
            text,
        } => {
            if let Some(tx) = crate::change_history::restore_tx(state, &path, version, &text) {
                apply_transaction(state, &path, tx);
            }
        }
        RedoSteps {
            path,
            version,
            count,
        } => crate::change_history::redo_steps(state, &path, version, count),
        RestoreFromTrash(paths) => state.journal.restore(paths, state.waker),
        ReopenClosedTab => {
            if let Some(c) = state.tabs.closed.pop() {
                open_path(state, c.path.clone(), true, None);
                if let Some(t) = state
                    .tabs
                    .active
                    .and_then(|a| state.tabs.tabs.get_mut(a))
                    .filter(|t| t.path == c.path)
                {
                    t.set_history(c.history, c.spots, c.hist_pos);
                }
            }
        }
        HistoryBack | HistoryForward => nav::history(state, matches!(cmd, HistoryBack)),
        RetryOpen(i) => {
            if let Some(t) = state.tabs.tabs.get_mut(i) {
                t.load_error = None;
            }
        }
        NewTab => tabs::new_tab(state),
        OpenRandomNote => open_random_note(state),
        StartUntitled { text } => tabs::start_untitled(state, &text),
        CloseTab(i) => request_close(state, i),
        CloseActiveTab => {
            if let Some(i) = state.tabs.active {
                request_close(state, i);
            }
        }
        CloseOtherTabs(keep) => close_tabs(state, |j| j != keep),
        CloseTabsToRight(i) => close_tabs(state, |j| j > i),
        CloseTabs(ids) => {
            let order: Vec<u64> = state.tabs.tabs.iter().map(|t| t.id).collect();
            close_tabs(state, |j| ids.contains(&order[j]));
        }
        CloseAllTabs => close_tabs(state, |_| true),
        CloseTabByPath { path, discard } => tabs::close_by_path(state, &path, discard),
        ActivateTab(i) => tabs::activate(state, i),
        NextTab | PrevTab => tabs::cycle(state, matches!(cmd, NextTab)),
        Save => {
            if let Some(p) = state.active_path() {
                save_one_parts(state, p);
            }
        }
        SaveAs { path, after } => save::prompt_save_as(state, platform, path, after),
        SaveAsTo { from, to, after } => save_untitled_as(state, &from, &to, after),
        SaveAll => save::save_all_in_background(state),
        SaveAllNow => save_all_force_inner(state),
        ReloadDoc(p) => save::reload(state, p),
        SaveAgain(p) => save::save_again(state, &p),
        KeepMine(p) => save::keep_mine(state, &p),
        Quit => save::quit(state),
        QuitNow => save::quit_now(state, platform),
        LeaveJobs => state.copies.leave = true,
        RecentMessages => state.status.listed = true,
        NewNote { dir } => files::new_note_prompt(state, dir),
        NewFolder { parent } => files::new_folder_prompt(state, parent),
        Rename { .. } | MoveTo(_) | GoToLine if state.dialogs.current.is_some() => {}
        MoveTo(paths) => files::move_prompt(state, paths),
        GoToLine => nav::go_to_line_prompt(state),
        Rename { path } => files::rename_prompt(state, path),
        Move {
            from,
            to,
            links,
            dnd,
            over,
        } => crate::sidebar::moves::mv_inner(state, from, to, links, dnd, over),
        MoveMany { moves, links, dnd } => {
            crate::sidebar::moves::mv_many(state, moves, links, dnd);
        }
        Trash { path } => files::trash(state, vec![path]),
        TrashMany(paths) => files::trash(state, paths),
        CopyInto { dir, paths, how } => copy::copy_into(state, dir, paths, how, None),
        Duplicate(path) => copy::duplicate(state, path),
        AnswerClash(group, answer) => clash::answer(state, group, answer),
        SetNameConflict(c) => {
            state.config.name_conflict = c;
            state.touch_config();
        }
        DropFolders(paths) => copy::drop_folders(state, paths),
        DropExternal {
            doc,
            at,
            paths,
            copy,
        } => copy::drop_external(state, doc, at, paths, copy),
        SetConfirmDropFolder(on) => {
            state.config.confirm_drop_folder = on;
            state.touch_config();
        }
        #[cfg(feature = "plugins")]
        SetConfirmPluginReplace(on) => {
            state.config.confirm_plugin_replace = on;
            state.touch_config();
        }
        SetDropExternal(d) => {
            state.config.drop_external = d;
            state.touch_config();
        }
        SetUpdateLinks(u) => {
            state.config.update_links = u;
            state.touch_config();
        }
        SetConfirmTrash(on) => {
            state.config.confirm_trash = on;
            state.touch_config();
        }
        NoteExt(ext) => files::note_ext(state, &ext, true),
        AddNoteExt(ext) => files::note_ext(state, &ext, false),
        TrashConfirmed(path) => files::trash_confirmed(state, path, false),
        TrashUnsaved(path) => files::trash_confirmed(state, path, true),
        DropUntitled(path) => tabs::drop_written(state, &path),
        RevealInFileManager(p) => files::reveal(state, p),
        OpenExternal(p) => files::open_external(state, &p),
        ToggleFullscreen => platform.toggle_fullscreen(),
        CopyPath(p) => {
            platform.clipboard_set(&p.display().to_string());
            state.status.info(tr("Path copied"));
        }
        CopyText(t) => {
            platform.clipboard_set(&t);
            state
                .status
                .info(fill(tr("{text} copied"), &[("text", &t)]));
        }
        PromptSubmit(a, v) => prompt_submit(state, a, v),
        AddRootByPath => workspace::add_root_by_path(state),
        AddRoot(p) => add_root(state, &p),
        RemoveRoot(root) => workspace::remove_root(state, &root),
        UndoRemoveRoot => workspace::undo_remove_root(state),
        RenameRoot(_) if state.dialogs.current.is_some() => {}
        RenameRoot(i) => workspace::rename_root_prompt(state, i),
        MoveRoot { from, to } => workspace::move_root(state, from, to),
        SetTreeSort(sort) => {
            state.workspace.tree_sort = sort;
            state.tree.set_sort(sort);
            state.flush_session_async();
        }
        CollapseTree => state.tree.collapse_all(),
        HideFolder(dir) => files::hide_folder(state, &dir, false),
        ExcludeFolder(dir) => files::hide_folder(state, &dir, true),
        LoadRemote { url, from } => nav::load_remote(state, &url, &from),
        #[cfg(feature = "remote-images")]
        LoadRemoteImage { url, from, consent } => {
            nav::load_remote_image(state, &url, &from, consent);
        }
        TrustRemote { dir, on } => nav::trust_remote(state, &dir, on),
        TrustRemoteWorkspace => nav::trust_remote_workspace(state),
        HideButton(label) => crate::settings_model::hide_button(state, label),
        SwitchWorkspace(n) => switch_workspace(state, &n, false, false),
        SwitchWorkspaceForce(n) => switch_workspace(state, &n, true, false),
        SwitchWorkspaceUnstored(n) => switch_workspace(state, &n, true, true),
        ListWorkspaces { new_window } => workspace::list(state, new_window),
        OpenWorkspaceWindow(n) => crate::instances::open_window(state, &n),
        IdleNotes(answer, notes) => crate::instances::answer(state, answer, notes),
        NewWorkspace => state.dialogs.prompt(
            tr("New workspace"),
            tr("Workspace name"),
            "",
            PromptAction::NewWorkspace,
        ),
        RenameWorkspace => {
            let n = state.workspace.name.clone();
            state.dialogs.prompt(
                tr("Rename workspace"),
                tr("New name"),
                &n,
                PromptAction::RenameWorkspace,
            );
        }
        DeleteWorkspace => workspace::delete_prompt(state),
        DeleteWorkspaceConfirmed(n) => workspace::delete_confirmed(state, n),
        DeleteWorkspaceForce(n) => workspace::delete_force(state, &n),
        ResetWorkspace(n) => workspace::reset(state, n),
        Rescan => workspace::rescan(state),
        InsertText(text) => edit::insert_text(state, text),
        ApplyEdit {
            path,
            range,
            insert,
            select,
        } => edit::apply_edit(state, &path, range, insert, select),
        Apply(path, tx) => {
            apply_transaction(state, &path, tx);
        }
        Table(op) => edit::table(state, op),
        InsertTable => edit::insert_table(state),
        #[cfg(feature = "calendar")]
        InsertTemplate => extract::pick_template(state),
        #[cfg(feature = "calendar")]
        InsertTemplateFile(path) => extract::insert_template(state, path),
        ExtractSelection => extract::extract_prompt(state),
        ConvertVirtualLink => crate::vlinks::convert(state),
        MakeGithubCompatible => github::make_github_compatible(state),
        #[cfg(feature = "d2")]
        FormatD2 => d2::format_d2(state),
        ScrollToLine(l) => edit::scroll_to_line(state, l),
        Fold(op) => crate::fold::run(state, op),
        cmd => view::execute(state, cmd),
    }
}

#[cfg(test)]
mod tests;
