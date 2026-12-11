use crate::command::all_commands;
use crate::i18n::{fill, tr};
use crate::keymap::{Captured, Keymap};
use crate::keys::{Shortcut, bindable, format_shortcut};
use crate::state::{AppState, CoreMut, SidebarView};
pub use iron_sheets_core::config::SymbolInsertMode as InsertMode;
use iron_sheets_core::config::{AppConfig, ChoiceId, MathSyntax, SyncAlign};
use iron_sheets_core::glob::ExcludeSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Section {
    #[default]
    General,
    Appearance,
    Editor,
    Preview,
    Toolbars,
    Files,
    Typst,
    Extensions,
    #[cfg(feature = "plugins")]
    Plugins,
    Keyboard,
}

impl Section {
    pub const ALL: [Section; 9 + cfg!(feature = "plugins") as usize] = [
        Section::General,
        Section::Appearance,
        Section::Editor,
        Section::Preview,
        Section::Toolbars,
        Section::Files,
        Section::Typst,
        Section::Extensions,
        #[cfg(feature = "plugins")]
        Section::Plugins,
        Section::Keyboard,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Section::General => crate::tr_noop!("General"),
            Section::Appearance => crate::tr_noop!("Appearance"),
            Section::Editor => crate::tr_noop!("Editor"),
            Section::Preview => crate::tr_noop!("Preview"),
            Section::Toolbars => crate::tr_noop!("Toolbars"),
            Section::Files => crate::tr_noop!("Files & links"),
            Section::Typst => crate::tr_noop!("Typst"),
            Section::Extensions => crate::tr_noop!("Extensions"),
            #[cfg(feature = "plugins")]
            Section::Plugins => crate::tr_noop!("Plugins"),
            Section::Keyboard => crate::tr_noop!("Keyboard"),
        }
    }
}

pub enum Kind {
    Bool(fn(&mut AppConfig) -> &mut bool),
    F32(fn(&mut AppConfig) -> &mut f32, f32, f32),
    U32(fn(&mut AppConfig) -> &mut u32, u32, u32),
    Slider(fn(&mut AppConfig) -> &mut u8, u8, u8),
    DailyRoot,
    Theme,
    Snippets,
    View,
    MathSyntax,
    Lines(fn(&mut AppConfig) -> &mut Vec<String>, Option<PathKind>),
    Path(fn(&mut AppConfig) -> &mut String, PathKind),
    #[cfg(feature = "spell")]
    SpellLangs,
    #[cfg(feature = "spell-download")]
    SpellDownload,
    #[cfg(feature = "spell")]
    SpellWords,
    #[cfg(feature = "plugins")]
    Plugins,
    SidebarViews,
    Choice(
        fn(&mut AppConfig) -> &mut dyn ChoiceId,
        &'static [(&'static str, &'static str)],
    ),
    Text(fn(&mut AppConfig) -> &mut String),
    Action(&'static str, fn() -> crate::command::Command),
    Rgb(fn(&mut AppConfig) -> &mut String),
    Color(&'static str),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum PathKind {
    File,
    Folder,
    WsFile,
    WsFolder,
}

pub fn parse_rgb(s: &str) -> Option<[u8; 3]> {
    let h = s.trim().strip_prefix('#')?;
    if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let d = |i: usize| u8::from_str_radix(&h[i..=i], 16).ok();
    match h.len() {
        3 => Some([d(0)? * 17, d(1)? * 17, d(2)? * 17]),
        6 => Some([d(0)? * 16 + d(1)?, d(2)? * 16 + d(3)?, d(4)? * 16 + d(5)?]),
        _ => None,
    }
}

pub const EDITOR_FONTS: &[(&str, &str)] = &[
    ("", "Hack"),
    ("lilex", crate::tr_noop!("Lilex (ligatures)")),
    ("sans", crate::tr_noop!("Ubuntu (sans-serif)")),
];
pub const PREVIEW_FONTS: &[(&str, &str)] = &[
    ("", crate::tr_noop!("Ubuntu (sans-serif)")),
    ("lilex", crate::tr_noop!("Lilex (ligatures)")),
    ("mono", "Hack"),
];

pub const DARK_MODES: &[(&str, &str)] = &[
    ("", crate::tr_noop!("Follow the system")),
    ("light", crate::tr_noop!("Light")),
    ("dark", crate::tr_noop!("Dark")),
];

pub const PRO_THEMES: &[(&str, &str)] = &[
    ("", crate::tr_noop!("Light")),
    ("system", crate::tr_noop!("Follow the system")),
    ("keep", crate::tr_noop!("Unchanged")),
];

pub const EMBED_MODES: &[(&str, &str)] = &[
    ("", crate::tr_noop!("Inline")),
    ("collapsed", crate::tr_noop!("Collapsed")),
    ("link", crate::tr_noop!("Link only")),
];

pub const PAGE_PREVIEWS: &[(&str, &str)] = &[
    ("", crate::tr_noop!("With Ctrl")),
    ("always", crate::tr_noop!("Always")),
    ("off", crate::tr_noop!("Off")),
];

#[cfg(feature = "mermaid")]
pub const MERMAID_RENDER: &[(&str, &str)] = &[
    ("", crate::tr_noop!("While typing")),
    ("save", crate::tr_noop!("On save")),
];

#[cfg(all(feature = "pdf", feature = "pdf-view"))]
pub const MD_PREVIEW_ENGINES: &[(&str, &str)] = &[
    ("", crate::tr_noop!("Built-in")),
    ("typst", crate::tr_noop!("Typst (PDF)")),
];

#[cfg(all(feature = "pdf", feature = "pdf-view"))]
pub const TYPST_EMBEDS: &[(&str, &str)] = &[
    ("", crate::tr_noop!("Pages")),
    ("source", crate::tr_noop!("Source")),
];

pub const VLINK_WORDS: &[(&str, &str)] = &[
    ("", crate::tr_noop!("Whole words")),
    ("start", crate::tr_noop!("Word starts")),
    ("any", crate::tr_noop!("Any part of a word")),
];

pub const UPDATE_LINKS: &[(&str, &str)] = &[
    ("", crate::tr_noop!("Ask")),
    ("always", crate::tr_noop!("Always")),
    ("never", crate::tr_noop!("Never")),
];

pub const ATTACHMENT_MODES: &[(&str, &str)] = &[
    ("", crate::tr_noop!("Subfolder of the note's folder")),
    ("same", crate::tr_noop!("Same folder as the note")),
    ("root", crate::tr_noop!("Workspace root folder of the note")),
    ("folder", crate::tr_noop!("Specific folder")),
];

pub const SOURCE_CODE_BG: &[(&str, &str)] = &[
    ("", crate::tr_noop!("Behind the text only")),
    ("line", crate::tr_noop!("Whole line")),
];

#[cfg(feature = "webview")]
pub const SEARCH_ENGINES: &[(&str, &str)] = &[
    ("", "Brave"),
    ("duckduckgo", "DuckDuckGo"),
    ("google", "Google"),
    ("startpage", "Startpage"),
    ("custom", crate::tr_noop!("Custom")),
];

pub const SYNC_ALIGN: &[(&str, &str)] = &[
    ("top", crate::tr_noop!("Top of viewport")),
    ("caret", crate::tr_noop!("Caret position")),
];

#[cfg(feature = "updater")]
pub const UPDATE_MODES: &[(&str, &str)] = &[
    ("off", crate::tr_noop!("Off")),
    ("", crate::tr_noop!("Check and notify")),
    (
        "auto",
        crate::tr_noop!("Download and install automatically"),
    ),
];

pub const COLLAB_ON_END: &[(&str, &str)] = &[
    ("", crate::tr_noop!("Ask")),
    ("delete", crate::tr_noop!("Delete the copy")),
    ("keep", crate::tr_noop!("Keep the copy")),
];

pub const UNTITLED_VIEWS: &[(&str, &str)] = &[
    ("live", crate::tr_noop!("Live")),
    ("source", crate::tr_noop!("Source")),
    ("split", crate::tr_noop!("Split")),
];

pub struct Item {
    pub section: Section,
    pub label: &'static str,
    pub help: &'static str,
    pub restart: bool,
    pub kind: Kind,
}

const fn item(
    section: Section,
    label: &'static str,
    help: &'static str,
    restart: bool,
    kind: Kind,
) -> Item {
    Item {
        section,
        label,
        help,
        restart,
        kind,
    }
}

use Section as S;
pub type Heading = (&'static str, &'static [&'static str]);

pub static LAYOUT: &[(Section, &[Heading])] = &[
    (
        S::General,
        &[
            (
                crate::tr_noop!("Startup & session"),
                &[
                    "Restore session",
                    "Default view mode",
                    "Untitled notes when the default view is Preview",
                ],
            ),
            (
                crate::tr_noop!("Saving"),
                &[
                    "Autosave",
                    "Autosave delay (ms)",
                    "Confirm before moving to trash",
                    "Keep the tab of a deleted note",
                ],
            ),
            (
                crate::tr_noop!("Panes & views"),
                &[
                    "Split view: a mode for each half",
                    "Unfocused panes keep their view mode",
                    "Synchronized scrolling",
                    "Synchronized scroll alignment",
                    "Scroll speed",
                ],
            ),
            (
                crate::tr_noop!("Links"),
                &[
                    "Open links in a new tab",
                    "Open web links in a browser tab",
                    "Search engine",
                    "    Custom search address",
                    "Mouse back/forward buttons",
                    "iron-sheets links",
                ],
            ),
            (
                crate::tr_noop!("Collaboration"),
                &[
                    "Name shown to collaborators",
                    "Your caret colour",
                    "Animate other people's carets",
                    "Show other people's carets in the preview",
                    "When a host stops sharing",
                ],
            ),
            (crate::tr_noop!("Terminal"), &["Terminal shell"]),
            (crate::tr_noop!("Updates"), &["Automatic updates"]),
        ],
    ),
    (
        S::Appearance,
        &[
            (
                crate::tr_noop!("Theme"),
                &[
                    "Theme",
                    "Dark mode",
                    "Snippets",
                    "Professional mode",
                    "    Professional theme",
                    "    Default fonts and sizes",
                    "    No colour overrides, themes or snippets",
                    "    No caret trail",
                    "    No performance overlay",
                    "    No new-tab image or quotes",
                    "    No larp mode",
                    "High contrast",
                ],
            ),
            (
                crate::tr_noop!("Interface"),
                &["Language", "UI font size", "UI zoom", "Custom title bar"],
            ),
            (
                crate::tr_noop!("Colors"),
                &[
                    "Accent",
                    "Editor background",
                    "Editor text",
                    "Link colour",
                    "Heading colour",
                    "Emphasis colour",
                    "Strong colour",
                    "Code colour",
                    "Quote colour",
                    "Markup colour",
                    "Comment colour",
                    "Keyword colour",
                    "String colour",
                    "Number colour",
                    "Tag colour",
                    "Math colour",
                ],
            ),
            (
                crate::tr_noop!("Animations"),
                &[
                    "Animations",
                    "Animation speed",
                    "Animations: menus",
                    "Animations: sidebar slide",
                    "Animations: file tree",
                    "Animations: zoom",
                    "Animations: caret",
                    "Caret glide (ms)",
                    "Caret trail",
                    "Trail length (ms)",
                    "Trail opacity",
                    "Trail width (fraction of caret height)",
                ],
            ),
            (
                crate::tr_noop!("New-tab page"),
                &[
                    "New-tab quotes",
                    "Quotes file",
                    "New-tab background images",
                    "Show 'Open random note'",
                ],
            ),
        ],
    ),
    (
        S::Editor,
        &[
            (
                crate::tr_noop!("Font"),
                &["Editor font size", "Editor font", "Editor font file"],
            ),
            (
                crate::tr_noop!("Layout"),
                &[
                    "Wrap long lines",
                    "Readable line length in editor",
                    "Code block background in Source view",
                    "Show line numbers",
                    "Indent guides",
                    "End space (fraction of viewport)",
                    "Top space (fraction of viewport)",
                ],
            ),
            (
                crate::tr_noop!("Typing"),
                &[
                    "Tab width",
                    "Insert spaces for Tab",
                    "Auto-close brackets and quotes",
                    "Middle-click pastes the selection",
                    "Double-click on a table opens its source",
                    "Keep undo history after closing",
                    "Clear undo histories",
                ],
            ),
            (
                crate::tr_noop!("Completion"),
                &[
                    "Complete links and tags while typing",
                    "Arrow keys navigate completion popup",
                    "Math autocomplete",
                ],
            ),
            (
                crate::tr_noop!("Caret"),
                &[
                    "Typewriter mode",
                    "Typewriter caret height (fraction of viewport)",
                    "Animations: caret",
                    "Caret glide (ms)",
                    "Caret trail",
                    "Trail length (ms)",
                    "Trail opacity",
                    "Trail width (fraction of caret height)",
                ],
            ),
            (
                crate::tr_noop!("Big notes"),
                &[
                    "Highlighting size limit (KiB)",
                    "Highlight the visible part of big notes",
                ],
            ),
            (
                crate::tr_noop!("Embeds"),
                &[
                    "Editable embed depth",
                    "Show embeds in Source",
                    "Maximum embed height (rows)",
                    "Typst embeds show",
                ],
            ),
        ],
    ),
    (
        S::Preview,
        &[
            (
                crate::tr_noop!("Font"),
                &[
                    "Preview font size",
                    "Use editor font in preview",
                    "Preview font",
                    "Preview font file",
                ],
            ),
            (
                crate::tr_noop!("Layout"),
                &[
                    "Preview full width",
                    "Line breaks as typed",
                    "Show cursor in preview",
                    "Markdown preview engine",
                ],
            ),
            (
                crate::tr_noop!("Embeds & hover"),
                &[
                    "Embeds",
                    "Typst embeds show",
                    "Page preview on hover",
                    "Maximum embed depth",
                    "Maximum embed height (rows)",
                    "Page embed width (% of pane)",
                    "Default page embed height (px, 0 = natural)",
                ],
            ),
            (
                crate::tr_noop!("Math"),
                &[
                    "Render math in Markdown",
                    "Math syntax",
                    "Fallback math syntax for empty blocks",
                    "Lenient inline math",
                    "Label display math with its syntax",
                    "Label inline math with its syntax",
                    "Syntax labels only in Auto mode",
                    "Syntax labels in the source view too",
                ],
            ),
            (
                crate::tr_noop!("Diagrams"),
                &["Render Mermaid diagrams", "Re-render Mermaid diagrams"],
            ),
        ],
    ),
    (
        S::Toolbars,
        &[
            (
                crate::tr_noop!("Tab bar"),
                &[
                    "Toolbar: view mode buttons",
                    "    Source button",
                    "    Live button",
                    "    Split button",
                    "    Preview button",
                    "Ctrl+E skips hidden view buttons",
                    "Toolbar: sync button",
                    "Toolbar: new tab button",
                    "Toolbar: back and forward buttons",
                ],
            ),
            (
                crate::tr_noop!("Title bar"),
                &["Custom title bar", "Menu bar: sidebar button"],
            ),
            (crate::tr_noop!("Sidebar"), &["Sidebar views"]),
            (
                crate::tr_noop!("Status bar"),
                &[
                    "Status bar: word and character count",
                    "Status bar: cursor position",
                    "Status bar: save state",
                    "Status bar: note count",
                    "Status bar: workspace name",
                ],
            ),
        ],
    ),
    (
        S::Files,
        &[
            (
                crate::tr_noop!("Files"),
                &[
                    "Show hidden files",
                    "Hide files hidden by the OS",
                    "Show non-note files",
                    "Exclude patterns",
                    "Hidden folders",
                    "Search folders",
                    "New note extensions",
                    "Folder notes",
                    "Hide folder notes",
                ],
            ),
            (
                crate::tr_noop!("File tree"),
                &[
                    "Highlight the link target in the tree",
                    "Hide extensions in file tree",
                    "Ellipsis position (%)",
                    "Folder indent (px)",
                    "Animations: file tree",
                ],
            ),
            (crate::tr_noop!("Links"), &["Update links on rename"]),
            (
                crate::tr_noop!("Attachments"),
                &[
                    "Attachment location",
                    "Attachment subfolder name",
                    "Attachment specific folder",
                ],
            ),
        ],
    ),
    (
        S::Typst,
        &[
            (
                crate::tr_noop!("Typst in Markdown notes"),
                &[
                    "Markdown preview engine",
                    "Typst embeds show",
                    "Render math in Markdown",
                    "Math syntax",
                ],
            ),
            (
                crate::tr_noop!("Symbols & fonts"),
                &[
                    "Symbol panel insert mode",
                    "Fallback math syntax for empty blocks",
                    "Use system fonts",
                ],
            ),
        ],
    ),
    (
        S::Extensions,
        &[
            (crate::tr_noop!("Live preview"), &["Live preview"]),
            (crate::tr_noop!("Inline HTML"), &["Inline HTML"]),
            (
                crate::tr_noop!("Ligatures"),
                &[
                    "Ligatures",
                    "    Ligatures in code",
                    "    Ligatures in preview",
                ],
            ),
            (crate::tr_noop!("Code highlighting"), &["Code highlighting"]),
            (crate::tr_noop!("Kanban boards"), &["Kanban boards"]),
            (crate::tr_noop!("Git"), &["Git integration"]),
            (
                crate::tr_noop!("Calendar"),
                &[
                    "Calendar",
                    "    Daily notes folder",
                    "    Daily notes workspace folder",
                    "    Daily note name",
                    "    Daily note template",
                ],
            ),
            (
                crate::tr_noop!("Spell check"),
                &[
                    "Spell check",
                    "    Check spelling inside quotation marks",
                    "    Check spelling in quote callouts",
                    "    Dictionary folders",
                    "    Spell check languages",
                    "    Download dictionaries",
                    "    Personal word list",
                ],
            ),
            (
                crate::tr_noop!("Graph view"),
                &[
                    "Graph colour groups",
                    "Graph: show orphans",
                    "Graph: attachments and missing notes",
                    "Graph: colour by tag",
                    "Graph: tag gravity",
                ],
            ),
            (
                crate::tr_noop!("Virtual links"),
                &[
                    crate::tr_noop!("Virtual links"),
                    crate::tr_noop!("    Match case"),
                    crate::tr_noop!("    Match words"),
                    crate::tr_noop!("    Link a note to itself"),
                    crate::tr_noop!("    Match headings"),
                    crate::tr_noop!("    Minimum length"),
                    crate::tr_noop!("    Excluded words"),
                    crate::tr_noop!("    Only these folders"),
                    crate::tr_noop!("    Excluded folders"),
                ],
            ),
            (
                crate::tr_noop!("Larp mode"),
                &[
                    crate::tr_noop!("Larp mode"),
                    crate::tr_noop!("    Galaxy graph"),
                    crate::tr_noop!("    Galaxy solar systems"),
                    crate::tr_noop!("    Typewriter mode"),
                ],
            ),
        ],
    ),
    #[cfg(feature = "plugins")]
    (
        S::Plugins,
        &[(
            crate::tr_noop!("Plugins"),
            &["Plugins", "Installed plugins"],
        )],
    ),
];

#[cfg(feature = "i18n")]
pub const LANGUAGES: &[(&str, &str)] = &[
    ("", crate::tr_noop!("Automatic")),
    ("en", "English"),
    ("de", "Deutsch"),
];

pub static ITEMS: &[Item] = &[
    #[cfg(feature = "i18n")]
    item(
        S::Appearance,
        crate::tr_noop!("Language"),
        crate::tr_noop!("Language of the interface; Automatic follows the system language"),
        false,
        Kind::Choice(|c| &mut c.language, LANGUAGES),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Theme"),
        crate::tr_noop!(
            "Colours of the app: Default, a built-in theme or a file from the themes folder; every theme has a light and a dark variant"
        ),
        false,
        Kind::Theme,
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Dark mode"),
        crate::tr_noop!("Light or dark variant of the theme, or follow the system"),
        false,
        Kind::Choice(|c| &mut c.theme, DARK_MODES),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Snippets"),
        crate::tr_noop!(
            "Colour files from the snippets folder, applied on top of the theme in name order"
        ),
        false,
        Kind::Snippets,
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Professional mode"),
        crate::tr_noop!(
            "Present the app clean: light theme, default fonts and sizes, no caret trail, perf overlay or new-tab extras (each can be left alone below). Your settings stay saved; UI zoom and high contrast (accessibility) are kept"
        ),
        false,
        Kind::Bool(|c| &mut c.professional),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("    Professional theme"),
        crate::tr_noop!("Dark mode while professional mode is on"),
        false,
        Kind::Choice(|c| &mut c.pro_theme, PRO_THEMES),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("    Default fonts and sizes"),
        crate::tr_noop!("Professional mode uses the default fonts and font sizes"),
        false,
        Kind::Bool(|c| &mut c.pro_fonts),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("    No colour overrides, themes or snippets"),
        crate::tr_noop!("Professional mode ignores your colours, theme file and snippets"),
        false,
        Kind::Bool(|c| &mut c.pro_colors),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("    No caret trail"),
        crate::tr_noop!("Professional mode turns the caret trail off"),
        false,
        Kind::Bool(|c| &mut c.pro_effects),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("    No performance overlay"),
        crate::tr_noop!("Professional mode hides the F12 performance overlay"),
        false,
        Kind::Bool(|c| &mut c.pro_overlay),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("    No new-tab image or quotes"),
        crate::tr_noop!("Professional mode hides the new-tab background image and quote"),
        false,
        Kind::Bool(|c| &mut c.pro_newtab),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("    No larp mode"),
        crate::tr_noop!("Professional mode turns larp mode off"),
        false,
        Kind::Bool(|c| &mut c.pro_larp),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("High contrast"),
        crate::tr_noop!("Stronger text and border colours"),
        false,
        Kind::Bool(|c| &mut c.high_contrast),
    ),
    item(
        S::General,
        crate::tr_noop!("Scroll speed"),
        crate::tr_noop!("Mouse-wheel scrolling in all panes (1 = default)"),
        false,
        Kind::F32(|c| &mut c.scroll_speed, 0.1, 10.0),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("UI zoom"),
        crate::tr_noop!("Scale factor of the whole interface"),
        false,
        Kind::F32(|c| &mut c.ui_zoom, 0.5, 3.0),
    ),
    item(
        S::General,
        crate::tr_noop!("Autosave"),
        crate::tr_noop!("Save changed notes automatically"),
        false,
        Kind::Bool(|c| &mut c.autosave),
    ),
    item(
        S::General,
        crate::tr_noop!("Autosave delay (ms)"),
        crate::tr_noop!("Idle time before a note is saved"),
        false,
        Kind::U32(|c| &mut c.autosave_delay_ms, 100, 600_000),
    ),
    item(
        S::General,
        crate::tr_noop!("Restore session"),
        crate::tr_noop!("Reopen the tabs of the last session when a workspace opens"),
        true,
        Kind::Bool(|c| &mut c.restore_session),
    ),
    item(
        S::General,
        crate::tr_noop!("Confirm before moving to trash"),
        crate::tr_noop!("Ask first; the dialog's checkbox turns this off"),
        false,
        Kind::Bool(|c| &mut c.confirm_trash),
    ),
    item(
        S::General,
        crate::tr_noop!("Keep the tab of a deleted note"),
        crate::tr_noop!("A note deleted while open leaves its tab showing the new-tab page instead of closing it"),
        false,
        Kind::Bool(|c| &mut c.keep_tab_on_delete),
    ),
    item(
        S::General,
        crate::tr_noop!("Default view mode"),
        crate::tr_noop!("View used when a note is opened"),
        false,
        Kind::View,
    ),
    item(
        S::General,
        crate::tr_noop!("Untitled notes when the default view is Preview"),
        crate::tr_noop!(
            "View for a new untitled note while the default view mode is Preview, so you can type into it; Live without the Live preview extension is Source"
        ),
        false,
        Kind::Choice(|c| &mut c.untitled_view, UNTITLED_VIEWS),
    ),
    #[cfg(feature = "updater")]
    item(
        S::General,
        crate::tr_noop!("Automatic updates"),
        crate::tr_noop!(
            "Looks for a new release on GitHub at most once a day, after the window is shown; Check for updates in the command palette looks now"
        ),
        false,
        Kind::Choice(|c| &mut c.update_mode, UPDATE_MODES),
    ),
    item(
        S::General,
        crate::tr_noop!("Split view: a mode for each half"),
        crate::tr_noop!(
            "Each half of Split view gets its own switch (Source, Live or Preview), e.g. Live | Preview or Source | Live; off, Split is Source | Preview"
        ),
        false,
        Kind::Bool(|c| &mut c.split_each_half),
    ),
    item(
        S::General,
        crate::tr_noop!("Unfocused panes keep their view mode"),
        crate::tr_noop!(
            "A note shown in a dock pane without the focus keeps Source, Live or Split; off, it shows only its preview until you click into it"
        ),
        false,
        Kind::Bool(|c| &mut c.unfocused_keep_mode),
    ),
    item(
        S::General,
        crate::tr_noop!("Synchronized scrolling"),
        crate::tr_noop!("Scroll source and preview together"),
        false,
        Kind::Bool(|c| &mut c.sync_scroll),
    ),
    item(
        S::General,
        crate::tr_noop!("Synchronized scroll alignment"),
        crate::tr_noop!(
            "Which point in split view stays aligned: the top of the pane or the caret line"
        ),
        false,
        Kind::Choice(|c| &mut c.sync_align, SYNC_ALIGN),
    ),
    item(
        S::General,
        crate::tr_noop!("Open links in a new tab"),
        crate::tr_noop!("Shift flips the choice for one click"),
        false,
        Kind::Bool(|c| &mut c.links_new_tab),
    ),
    #[cfg(feature = "terminal")]
    item(
        S::General,
        crate::tr_noop!("Terminal shell"),
        crate::tr_noop!(
            "Program a new terminal runs; empty: your default shell ($SHELL, on Windows PowerShell)"
        ),
        false,
        Kind::Text(|c| &mut c.terminal_shell),
    ),
    item(
        S::General,
        crate::tr_noop!("Mouse back/forward buttons"),
        crate::tr_noop!("Mouse buttons 4 and 5 go back and forward in the tab's history"),
        false,
        Kind::Bool(|c| &mut c.mouse_nav_buttons),
    ),
    #[cfg(feature = "webview")]
    item(
        S::General,
        crate::tr_noop!("Open web links in a browser tab"),
        crate::tr_noop!(
            "Off: the system browser. On: a browser tab, whose page shows in a separate window"
        ),
        false,
        Kind::Bool(|c| &mut c.web_links_in_tab),
    ),
    #[cfg(feature = "webview")]
    item(
        S::General,
        crate::tr_noop!("Search engine"),
        crate::tr_noop!(
            "Words typed in a browser tab's address bar that are not a web address are searched here"
        ),
        false,
        Kind::Choice(|c| &mut c.web_search, SEARCH_ENGINES),
    ),
    #[cfg(feature = "webview")]
    item(
        S::General,
        crate::tr_noop!("    Custom search address"),
        crate::tr_noop!(
            "Used when the search engine is Custom; %s stands for the search words, e.g. https://example.org/search?q=%s"
        ),
        false,
        Kind::Text(|c| &mut c.web_search_url),
    ),
    item(
        S::General,
        crate::tr_noop!("iron-sheets links"),
        crate::tr_noop!(
            "Lets the system open links like iron-sheets://open?root=Notes&path=a.md in this program. Windows: writes HKCU\\Software\\Classes\\iron-sheets; Linux: writes ~/.local/share/applications/iron-sheets-links.desktop and runs xdg-mime. Nothing is written until you press the button"
        ),
        false,
        Kind::Action(crate::tr_noop!("Register iron-sheets links"), || {
            crate::command::Command::RegisterAppLinks
        }),
    ),
    #[cfg(feature = "collab")]
    item(
        S::General,
        crate::tr_noop!("Name shown to collaborators"),
        crate::tr_noop!("Shown at your caret in shared notes; empty = \"Guest\""),
        false,
        Kind::Text(|c| &mut c.collab_name),
    ),
    #[cfg(feature = "collab")]
    item(
        S::General,
        crate::tr_noop!("Your caret colour"),
        crate::tr_noop!(
            "Everyone in a shared note sees your caret and name flag in this colour; empty = a colour picked for you"
        ),
        false,
        Kind::Rgb(|c| &mut c.collab_color),
    ),
    #[cfg(feature = "collab")]
    item(
        S::General,
        crate::tr_noop!("Animate other people's carets"),
        crate::tr_noop!(
            "Off: collaborators' carets do not glide or blink; your own caret keeps its animation"
        ),
        false,
        Kind::Bool(|c| &mut c.collab_caret_anim),
    ),
    #[cfg(feature = "collab")]
    item(
        S::General,
        crate::tr_noop!("Show other people's carets in the preview"),
        crate::tr_noop!(
            "Collaborators' carets in a shared note are also drawn in the Markdown preview, in their colours"
        ),
        false,
        Kind::Bool(|c| &mut c.collab_preview_carets),
    ),
    #[cfg(feature = "collab")]
    item(
        S::General,
        crate::tr_noop!("When a host stops sharing"),
        crate::tr_noop!(
            "What happens to your copy of a note or folder someone stopped sharing with you"
        ),
        false,
        Kind::Choice(|c| &mut c.collab_on_end, COLLAB_ON_END),
    ),
    #[cfg(feature = "quotes")]
    item(
        S::Appearance,
        crate::tr_noop!("New-tab quotes"),
        crate::tr_noop!("Show a random quote at the bottom of an empty tab"),
        false,
        Kind::Bool(|c| &mut c.newtab_quotes),
    ),
    #[cfg(feature = "quotes")]
    item(
        S::Appearance,
        crate::tr_noop!("Quotes file"),
        crate::tr_noop!(
            "Text file for the new-tab quotes, one per line, optional ' - author'; empty = built-in quotes"
        ),
        false,
        Kind::Path(|c| &mut c.newtab_quotes_file, PathKind::File),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("New-tab background images"),
        crate::tr_noop!(
            "Images shown dimmed behind an empty tab; each new tab picks one at random and keeps it"
        ),
        false,
        Kind::Lines(|c| &mut c.newtab_images, Some(PathKind::File)),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Show 'Open random note'"),
        crate::tr_noop!("A row in an empty tab and an entry in the command palette"),
        false,
        Kind::Bool(|c| &mut c.newtab_random_note),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("UI font size"),
        crate::tr_noop!("Text size of the interface in points; UI zoom scales everything on top"),
        false,
        Kind::F32(|c| &mut c.ui_font_size, 8.0, 32.0),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Animations"),
        crate::tr_noop!(
            "Master switch: off makes every transition instant, whatever the switches below say"
        ),
        false,
        Kind::Bool(|c| &mut c.animations),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Animation speed"),
        crate::tr_noop!("Higher makes every transition faster, lower slower (1 = default)"),
        false,
        Kind::F32(|c| &mut c.anim_speed, 0.5, 3.0),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Animations: menus"),
        crate::tr_noop!("Dropdown arrows and the fade-in of menus"),
        false,
        Kind::Bool(|c| &mut c.anim_menus),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Animations: sidebar slide"),
        crate::tr_noop!("The sidebar sliding out and in with Ctrl+B"),
        false,
        Kind::Bool(|c| &mut c.anim_slide),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Animations: file tree"),
        crate::tr_noop!("Folders opening and closing, with the arrow turning"),
        false,
        Kind::Bool(|c| &mut c.anim_tree),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Animations: zoom"),
        crate::tr_noop!("The interface growing or shrinking to a new UI zoom"),
        false,
        Kind::Bool(|c| &mut c.anim_zoom),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Animations: caret"),
        crate::tr_noop!("The text caret gliding to its new place and fading as it blinks"),
        false,
        Kind::Bool(|c| &mut c.anim_caret),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Caret glide (ms)"),
        crate::tr_noop!(
            "How long the caret takes to glide to its new place (lower is snappier, scaled by Animation speed)"
        ),
        false,
        Kind::U32(|c| &mut c.caret_glide_ms, 10, 200),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Caret trail"),
        crate::tr_noop!("A smear behind the moving caret, like Zed or Neovide"),
        false,
        Kind::Bool(|c| &mut c.caret_trail),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Trail length (ms)"),
        crate::tr_noop!(
            "How long the smear's tail lags behind the caret (0 = no trail, scaled by Animation speed)"
        ),
        false,
        Kind::U32(|c| &mut c.caret_trail_ms, 0, 300),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Trail opacity"),
        crate::tr_noop!("How solid the smear is next to the caret"),
        false,
        Kind::F32(|c| &mut c.caret_trail_opacity, 0.1, 1.0),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Trail width (fraction of caret height)"),
        crate::tr_noop!("Thickness of the smear's tail relative to the caret height, 0 to 1"),
        false,
        Kind::F32(|c| &mut c.caret_trail_width, 0.0, 1.0),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Custom title bar"),
        crate::tr_noop!(
            "The menu bar becomes the window title bar, without the system frame. Applies after a restart"
        ),
        false,
        Kind::Bool(|c| &mut c.custom_title_bar),
    ),
    item(
        S::Toolbars,
        crate::tr_noop!("Status bar: word and character count"),
        crate::tr_noop!("Shown for the active note"),
        false,
        Kind::Bool(|c| &mut c.status_counts),
    ),
    item(
        S::Toolbars,
        crate::tr_noop!("Status bar: cursor position"),
        crate::tr_noop!("Line and column"),
        false,
        Kind::Bool(|c| &mut c.status_position),
    ),
    item(
        S::Toolbars,
        crate::tr_noop!("Status bar: save state"),
        crate::tr_noop!("Saved, Unsaved, Draft, Read-only"),
        false,
        Kind::Bool(|c| &mut c.status_badge),
    ),
    item(
        S::Toolbars,
        crate::tr_noop!("Status bar: note count"),
        crate::tr_noop!("Number of indexed notes (indexing progress always shows)"),
        false,
        Kind::Bool(|c| &mut c.status_notes),
    ),
    item(
        S::Toolbars,
        crate::tr_noop!("Status bar: workspace name"),
        crate::tr_noop!("The workspace button; the Workspace menu stays"),
        false,
        Kind::Bool(|c| &mut c.status_workspace),
    ),
    item(
        S::Toolbars,
        crate::tr_noop!("Toolbar: view mode buttons"),
        crate::tr_noop!("Source, Split and Preview; the View menu and the palette stay"),
        false,
        Kind::Bool(|c| &mut c.toolbar_view_buttons),
    ),
    item(
        S::Toolbars,
        crate::tr_noop!("    Source button"),
        crate::tr_noop!("View mode switch: the Source button"),
        false,
        Kind::Bool(|c| &mut c.toolbar_mode_source),
    ),
    item(
        S::Toolbars,
        crate::tr_noop!("    Live button"),
        crate::tr_noop!(
            "View mode switch: the Live button (Markdown, with the Live preview extension)"
        ),
        false,
        Kind::Bool(|c| &mut c.toolbar_mode_live),
    ),
    item(
        S::Toolbars,
        crate::tr_noop!("    Split button"),
        crate::tr_noop!("View mode switch: the Split button"),
        false,
        Kind::Bool(|c| &mut c.toolbar_mode_split),
    ),
    item(
        S::Toolbars,
        crate::tr_noop!("    Preview button"),
        crate::tr_noop!("View mode switch: the Preview button"),
        false,
        Kind::Bool(|c| &mut c.toolbar_mode_preview),
    ),
    item(
        S::Toolbars,
        crate::tr_noop!("Ctrl+E skips hidden view buttons"),
        crate::tr_noop!(
            "Cycle view mode leaves out the modes whose button is turned off; off, it visits all modes"
        ),
        false,
        Kind::Bool(|c| &mut c.cycle_skips_hidden),
    ),
    item(
        S::Toolbars,
        crate::tr_noop!("Toolbar: sync button"),
        crate::tr_noop!("Synchronized scrolling; the View menu and the palette stay"),
        false,
        Kind::Bool(|c| &mut c.toolbar_sync_button),
    ),
    item(
        S::Toolbars,
        crate::tr_noop!("Sidebar views"),
        crate::tr_noop!(
            "Order and visibility of the views in the sidebar header; hidden views stay in the palette and the View menu"
        ),
        false,
        Kind::SidebarViews,
    ),
    item(
        S::Toolbars,
        crate::tr_noop!("Toolbar: new tab button"),
        crate::tr_noop!("The + next to the tabs; Ctrl+T stays"),
        false,
        Kind::Bool(|c| &mut c.toolbar_new_tab),
    ),
    item(
        S::Toolbars,
        crate::tr_noop!("Toolbar: back and forward buttons"),
        crate::tr_noop!("The arrows left of the tabs; Alt+Left and Alt+Right stay"),
        false,
        Kind::Bool(|c| &mut c.toolbar_nav_buttons),
    ),
    item(
        S::Toolbars,
        crate::tr_noop!("Menu bar: sidebar button"),
        crate::tr_noop!(
            "Shows and hides the sidebar, left of the File menu; Ctrl+B and the View menu stay"
        ),
        false,
        Kind::Bool(|c| &mut c.status_sidebar_button),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Editor font size"),
        crate::tr_noop!("Points"),
        false,
        Kind::F32(|c| &mut c.editor_font_size, 6.0, 60.0),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Editor font"),
        crate::tr_noop!("Families that ship with the app"),
        false,
        Kind::Choice(|c| &mut c.editor_font, EDITOR_FONTS),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Editor font file"),
        crate::tr_noop!(
            "Optional TTF or OTF file used instead; read only when set. Bold and italic use the same file"
        ),
        false,
        Kind::Path(|c| &mut c.editor_font_file, PathKind::File),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Wrap long lines"),
        crate::tr_noop!("Off gives a horizontal scroll bar"),
        false,
        Kind::Bool(|c| &mut c.editor_wrap),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Readable line length in editor"),
        crate::tr_noop!(
            "Source, Live and the Split editor wrap in a centred 900 px column like the preview; Toggle preview full width turns it off for both"
        ),
        false,
        Kind::Bool(|c| &mut c.editor_readable_width),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Code block background in Source view"),
        crate::tr_noop!(
            "Whole line fills the row behind a fenced code block, as in Live; also in the Split editor"
        ),
        false,
        Kind::Choice(|c| &mut c.source_code_bg, SOURCE_CODE_BG),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Tab width"),
        crate::tr_noop!(
            "Spaces per indent level (Tab, Shift+Tab, lists); a tab character is painted this wide in the editor and the preview"
        ),
        false,
        Kind::Slider(|c| &mut c.tab_width, 1, 8),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Insert spaces for Tab"),
        crate::tr_noop!("On: Tab types spaces. Off: Tab types a tab character"),
        false,
        Kind::Bool(|c| &mut c.tab_spaces),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Show line numbers"),
        crate::tr_noop!("A gutter left of the source editor"),
        false,
        Kind::Bool(|c| &mut c.show_line_numbers),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Indent guides"),
        crate::tr_noop!(
            "Thin vertical lines at each indentation level (tab width) in the Source and Live editor"
        ),
        false,
        Kind::Bool(|c| &mut c.indent_guides),
    ),
    item(
        S::Editor,
        crate::tr_noop!("End space (fraction of viewport)"),
        crate::tr_noop!(
            "Scrollable space below the last line in the editor and preview, as a fraction of viewport height (0 = off)"
        ),
        false,
        Kind::F32(|c| &mut c.end_space, 0.0, 0.9),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Top space (fraction of viewport)"),
        crate::tr_noop!(
            "Scrollable space above the first line in the editor and preview, as a fraction of viewport height (0 = off)"
        ),
        false,
        Kind::F32(|c| &mut c.top_space, 0.0, 0.9),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Typewriter mode"),
        crate::tr_noop!(
            "Keep the caret line at a fixed height in the viewport when typing or moving the caret"
        ),
        false,
        Kind::Bool(|c| &mut c.typewriter),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Typewriter caret height (fraction of viewport)"),
        crate::tr_noop!(
            "Vertical position of the caret in typewriter mode, from 0.1 (top) to 0.9 (bottom); 0.5 is centred"
        ),
        false,
        Kind::F32(|c| &mut c.typewriter_height, 0.1, 0.9),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Editable embed depth"),
        crate::tr_noop!(
            "![[Note]] embeds can be edited in place down to this depth; 0 shows them read-only"
        ),
        false,
        Kind::U32(|c| &mut c.embed_edit_depth, 0, 4),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Show embeds in Source"),
        crate::tr_noop!("Source view shows the embedded note in a box below its ![[...]] line"),
        false,
        Kind::Bool(|c| &mut c.embed_in_source),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Keep undo history after closing"),
        crate::tr_noop!(
            "Stores each note's undo steps next to the cache, so Undo still works after a restart; used only while the note was not changed by another program. Off deletes the stored histories"
        ),
        false,
        Kind::Bool(|c| &mut c.keep_undo_history),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Clear undo histories"),
        crate::tr_noop!(
            "Deletes the stored undo histories, the undo steps of the open notes and the list of file changes"
        ),
        false,
        Kind::Action(crate::tr_noop!("Clear undo histories"), || {
            crate::command::Command::ClearUndoHistories
        }),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Auto-close brackets and quotes"),
        crate::tr_noop!("Typing ( [ { \" ' ` or $ adds the closing one"),
        false,
        Kind::Bool(|c| &mut c.auto_close_brackets),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Complete links and tags while typing"),
        crate::tr_noop!(
            "Open the completion popup automatically when typing [[ or #; Ctrl+Space always opens it at the caret"
        ),
        false,
        Kind::Bool(|c| &mut c.completion_on_type),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Arrow keys navigate completion popup"),
        crate::tr_noop!(
            "Up and Down choose an item when the popup is open; off, they move the caret and close the popup (Ctrl+N and Ctrl+P always navigate it)"
        ),
        false,
        Kind::Bool(|c| &mut c.completion_arrow_keys),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Math autocomplete"),
        crate::tr_noop!(
            "Inside $...$ a popup completes Typst symbols and functions or LaTeX commands; Tab or Enter accepts, Tab then jumps to the next placeholder"
        ),
        false,
        Kind::Bool(|c| &mut c.math_autocomplete),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Middle-click pastes the selection"),
        crate::tr_noop!(
            "Linux: a middle click pastes the text last selected anywhere on the desktop (the primary selection). Off: it pastes nothing"
        ),
        false,
        Kind::Bool(|c| &mut c.middle_click_paste),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Double-click on a table opens its source"),
        crate::tr_noop!(
            "Live: a double click in a table cell shows the table's Markdown. Off: it selects the word in the cell"
        ),
        false,
        Kind::Bool(|c| &mut c.table_dblclick_source),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Highlighting size limit (KiB)"),
        crate::tr_noop!(
            "Larger notes are highlighted only around the viewport (or not at all, see below)"
        ),
        false,
        Kind::U32(|c| &mut c.highlight_limit_kb, 1, 100_000),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Highlight the visible part of big notes"),
        crate::tr_noop!(
            "Notes above the size limit: highlighted around the viewport only (Markdown). Off shows them as plain text"
        ),
        false,
        Kind::Bool(|c| &mut c.highlight_big_partial),
    ),
    item(
        S::Preview,
        crate::tr_noop!("Preview font size"),
        crate::tr_noop!("Points"),
        false,
        Kind::F32(|c| &mut c.preview_font_size, 6.0, 60.0),
    ),
    item(
        S::Preview,
        crate::tr_noop!("Use editor font in preview"),
        crate::tr_noop!("Preview prose uses the editor font family instead of the preview font"),
        false,
        Kind::Bool(|c| &mut c.preview_same_font),
    ),
    item(
        S::Preview,
        crate::tr_noop!("Show cursor in preview"),
        crate::tr_noop!(
            "The editor's caret is drawn in the preview too: in the text, in a table cell, next to a formula's symbol; a Mermaid diagram outlines the label on the caret's line"
        ),
        false,
        Kind::Bool(|c| &mut c.preview_show_caret),
    ),
    item(
        S::Preview,
        crate::tr_noop!("Preview full width"),
        crate::tr_noop!("Markdown preview fills the pane instead of a 900 px column"),
        false,
        Kind::Bool(|c| &mut c.preview_full_width),
    ),
    item(
        S::Preview,
        crate::tr_noop!("Line breaks as typed"),
        crate::tr_noop!(
            "A single newline inside a paragraph shows as a line break (Obsidian); off joins the lines with a space (CommonMark)"
        ),
        false,
        Kind::Bool(|c| &mut c.preview_soft_breaks),
    ),
    item(
        S::Preview,
        crate::tr_noop!("Embeds"),
        crate::tr_noop!(
            "How ![[note]] shows: inline, collapsed to its title row (click to expand), or as a link only"
        ),
        false,
        Kind::Choice(|c| &mut c.embed_mode, EMBED_MODES),
    ),
    item(
        S::Preview,
        crate::tr_noop!("Page preview on hover"),
        crate::tr_noop!(
            "Hovering a link to a note shows that note in a popup: only while Ctrl is held, always, or never"
        ),
        false,
        Kind::Choice(|c| &mut c.page_preview, PAGE_PREVIEWS),
    ),
    item(
        S::Preview,
        crate::tr_noop!("Maximum embed depth"),
        crate::tr_noop!("Embeds inside embeds are drawn down to this depth"),
        false,
        Kind::U32(|c| &mut c.embed_max_depth, 1, 8),
    ),
    item(
        S::Preview,
        crate::tr_noop!("Maximum embed height (rows)"),
        crate::tr_noop!(
            "![[Note]] embeds show at most this many rows: the editor box scrolls, the preview ends with a link to the note"
        ),
        false,
        Kind::U32(|c| &mut c.embed_max_rows, 4, 400),
    ),
    #[cfg(feature = "pdf-view")]
    item(
        S::Preview,
        crate::tr_noop!("Page embed width (% of pane)"),
        crate::tr_noop!(
            "Embedded PDF and Typst pages are at most this wide, in both the editor and the preview"
        ),
        false,
        Kind::U32(|c| &mut c.page_embed_width, 10, 100),
    ),
    #[cfg(feature = "pdf-view")]
    item(
        S::Preview,
        crate::tr_noop!("Default page embed height (px, 0 = natural)"),
        crate::tr_noop!(
            "Height of embedded PDF and Typst pages without a #height= or |WxH size; 0 keeps the page's own size"
        ),
        false,
        Kind::U32(|c| &mut c.page_embed_height, 0, 4000),
    ),
    item(
        S::Preview,
        crate::tr_noop!("Preview font"),
        crate::tr_noop!("Families that ship with the app"),
        false,
        Kind::Choice(|c| &mut c.preview_font, PREVIEW_FONTS),
    ),
    item(
        S::Preview,
        crate::tr_noop!("Preview font file"),
        crate::tr_noop!(
            "Optional TTF or OTF file used instead; read only when set. Bold and italic use the same file"
        ),
        false,
        Kind::Path(|c| &mut c.preview_font_file, PathKind::File),
    ),
    item(
        S::Preview,
        crate::tr_noop!("Render math in Markdown"),
        crate::tr_noop!("Typst math in $...$ and $$...$$"),
        false,
        Kind::Bool(|c| &mut c.math_in_markdown),
    ),
    #[cfg(feature = "mermaid")]
    item(
        S::Preview,
        crate::tr_noop!("Render Mermaid diagrams"),
        crate::tr_noop!("```mermaid blocks as images; off shows the code"),
        false,
        Kind::Bool(|c| &mut c.render_mermaid),
    ),
    #[cfg(feature = "mermaid")]
    item(
        S::Preview,
        crate::tr_noop!("Re-render Mermaid diagrams"),
        crate::tr_noop!(
            "While typing: after a short pause. On save: the last picture stays until the note is saved (autosave counts). A syntax error keeps the last picture and shows the message below it"
        ),
        false,
        Kind::Choice(|c| &mut c.mermaid_render, MERMAID_RENDER),
    ),
    #[cfg(all(feature = "pdf", feature = "pdf-view"))]
    item(
        S::Preview,
        crate::tr_noop!("Markdown preview engine"),
        crate::tr_noop!(
            "Built-in: the fast native preview. Typst (PDF): the note is converted to Typst and shown as pages, like its PDF export, with find, zoom and click-to-source"
        ),
        false,
        Kind::Choice(|c| &mut c.md_preview_engine, MD_PREVIEW_ENGINES),
    ),
    #[cfg(all(feature = "pdf", feature = "pdf-view"))]
    item(
        S::Preview,
        crate::tr_noop!("Typst embeds show"),
        crate::tr_noop!(
            "Pages: embeds and hover previews of .typ files show the compiled pages. Source: they show the Typst code"
        ),
        false,
        Kind::Choice(|c| &mut c.typst_embed, TYPST_EMBEDS),
    ),
    item(
        S::Preview,
        crate::tr_noop!("Math syntax"),
        crate::tr_noop!(
            "Auto detects LaTeX or Typst per formula; inside $...$, $$...$$ and ```math; .typ notes stay Typst"
        ),
        false,
        Kind::MathSyntax,
    ),
    item(
        S::Preview,
        crate::tr_noop!("Fallback math syntax for empty blocks"),
        crate::tr_noop!(
            "With Math syntax Auto, a symbol inserted into an empty formula ($$ $$) has nothing to detect the syntax from; it is written in this one"
        ),
        false,
        Kind::Choice(|c| &mut c.math_empty_syntax, MATH_FALLBACKS),
    ),
    item(
        S::Preview,
        crate::tr_noop!("Lenient inline math"),
        crate::tr_noop!(
            "$NN dot $ is a formula too (plain words with a space before the closing $, as Typst symbol names are); off, such text stays text, as $PATH are $ should. Markdown itself never takes a $ after a space as a closer"
        ),
        false,
        Kind::Bool(|c| &mut c.math_lenient_inline),
    ),
    item(
        S::Preview,
        crate::tr_noop!("Label display math with its syntax"),
        crate::tr_noop!("\"LaTeX\" or \"Typst\" over each $$...$$ formula"),
        false,
        Kind::Bool(|c| &mut c.math_badge_block),
    ),
    item(
        S::Preview,
        crate::tr_noop!("Label inline math with its syntax"),
        crate::tr_noop!("\"L\" or \"T\" at the corner of each $...$ formula"),
        false,
        Kind::Bool(|c| &mut c.math_badge_inline),
    ),
    item(
        S::Preview,
        crate::tr_noop!("Syntax labels only in Auto mode"),
        crate::tr_noop!("With a fixed math syntax every formula has it anyway"),
        false,
        Kind::Bool(|c| &mut c.math_badge_auto_only),
    ),
    item(
        S::Preview,
        crate::tr_noop!("Syntax labels in the source view too"),
        crate::tr_noop!("The labels switched on above, next to the formulas' source in the editor"),
        false,
        Kind::Bool(|c| &mut c.math_badge_source),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Accent"),
        crate::tr_noop!("Selected rows, selection and quote bar"),
        false,
        Kind::Color("accent"),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Editor background"),
        crate::tr_noop!("Background of text fields and of the tab strip"),
        false,
        Kind::Color("editor_bg"),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Editor text"),
        crate::tr_noop!("Plain text in the editor"),
        false,
        Kind::Color("editor_text"),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Link colour"),
        crate::tr_noop!("Links in the editor, the preview and the interface"),
        false,
        Kind::Color("link"),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Heading colour"),
        crate::tr_noop!("Headings in the editor and the preview"),
        false,
        Kind::Color("heading"),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Emphasis colour"),
        crate::tr_noop!("Italic text in the editor"),
        false,
        Kind::Color("emphasis"),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Strong colour"),
        crate::tr_noop!("Bold text in the editor"),
        false,
        Kind::Color("strong"),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Code colour"),
        crate::tr_noop!("Inline code and fences in the editor"),
        false,
        Kind::Color("code"),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Quote colour"),
        crate::tr_noop!("Block quotes in the editor"),
        false,
        Kind::Color("quote"),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Markup colour"),
        crate::tr_noop!("Markup punctuation in the editor"),
        false,
        Kind::Color("marker"),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Comment colour"),
        crate::tr_noop!("Comments in the editor"),
        false,
        Kind::Color("comment"),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Keyword colour"),
        crate::tr_noop!("Keywords in the editor"),
        false,
        Kind::Color("keyword"),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("String colour"),
        crate::tr_noop!("Strings in the editor"),
        false,
        Kind::Color("string"),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Number colour"),
        crate::tr_noop!("Numbers in the editor"),
        false,
        Kind::Color("number"),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Tag colour"),
        crate::tr_noop!("Tags in the editor"),
        false,
        Kind::Color("tag"),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Math colour"),
        crate::tr_noop!("Math in the editor"),
        false,
        Kind::Color("math"),
    ),
    item(
        S::Typst,
        crate::tr_noop!("Symbol panel insert mode"),
        crate::tr_noop!("What clicking a symbol inserts"),
        false,
        Kind::Choice(|c| &mut c.symbol_insert_mode, SYMBOL_MODES),
    ),
    item(
        S::Typst,
        crate::tr_noop!("Use system fonts"),
        crate::tr_noop!("Also load installed fonts for Typst"),
        true,
        Kind::Bool(|c| &mut c.typst_system_fonts),
    ),
    item(
        S::Files,
        crate::tr_noop!("Update links on rename"),
        crate::tr_noop!("Rewrite links to a note or folder that is renamed or moved"),
        false,
        Kind::Choice(|c| &mut c.update_links, UPDATE_LINKS),
    ),
    item(
        S::Files,
        crate::tr_noop!("Attachment location"),
        crate::tr_noop!("Where pasted images are saved"),
        false,
        Kind::Choice(|c| &mut c.attachment_mode, ATTACHMENT_MODES),
    ),
    item(
        S::Files,
        crate::tr_noop!("Attachment subfolder name"),
        crate::tr_noop!("Used by \"Subfolder of the note's folder\"; default assets"),
        false,
        Kind::Text(|c| &mut c.attachment_subfolder),
    ),
    item(
        S::Files,
        crate::tr_noop!("Attachment specific folder"),
        crate::tr_noop!("Used by \"Specific folder\": a path on disk"),
        false,
        Kind::Path(|c| &mut c.attachment_folder, PathKind::Folder),
    ),
    item(
        S::Files,
        crate::tr_noop!("Show hidden files"),
        crate::tr_noop!("Dot files and folders in the tree"),
        false,
        Kind::Bool(|c| &mut c.show_hidden_files),
    ),
    #[cfg(windows)]
    item(
        S::Files,
        crate::tr_noop!("Hide files hidden by the OS"),
        crate::tr_noop!("Files and folders with the hidden or system attribute, such as desktop.ini"),
        false,
        Kind::Bool(|c| &mut c.hide_os_hidden_files),
    ),
    item(
        S::Files,
        crate::tr_noop!("Show non-note files"),
        crate::tr_noop!("Files that are not Markdown, Typst or images"),
        false,
        Kind::Bool(|c| &mut c.show_other_files),
    ),
    item(
        S::Files,
        crate::tr_noop!("Folder notes"),
        crate::tr_noop!("Clicking a folder with a note named like it (Foo/Foo.md) opens that note"),
        false,
        Kind::Bool(|c| &mut c.folder_notes),
    ),
    item(
        S::Files,
        crate::tr_noop!("Hide folder notes"),
        crate::tr_noop!("Leave the folder note out of its folder's rows"),
        false,
        Kind::Bool(|c| &mut c.folder_note_hide),
    ),
    item(
        S::Files,
        crate::tr_noop!("Highlight the link target in the tree"),
        crate::tr_noop!(
            "Outline the file of the link under the caret, or its nearest shown folder"
        ),
        false,
        Kind::Bool(|c| &mut c.tree_highlight_link),
    ),
    item(
        S::Files,
        crate::tr_noop!("Hide extensions in file tree"),
        crate::tr_noop!("Names in the file tree are shown without these extensions: md, typ"),
        false,
        Kind::Lines(|c| &mut c.tree_hide_exts, None),
    ),
    item(
        S::Files,
        crate::tr_noop!("Ellipsis position (%)"),
        crate::tr_noop!(
            "Where a long name in the file tree is shortened: 0 at the start, 100 at the end"
        ),
        false,
        Kind::U32(|c| &mut c.tree_ellipsis_pct, 0, 100),
    ),
    item(
        S::Files,
        crate::tr_noop!("Folder indent (px)"),
        crate::tr_noop!("How far each folder level is indented in the file tree"),
        false,
        Kind::U32(|c| &mut c.tree_indent, 4, 40),
    ),
    item(
        S::Files,
        crate::tr_noop!("New note extensions"),
        crate::tr_noop!(
            "Extensions offered next to the name when you create a note; the last one used is preselected"
        ),
        false,
        Kind::Lines(|c| &mut c.note_exts, None),
    ),
    item(
        S::Files,
        crate::tr_noop!("Exclude patterns"),
        crate::tr_noop!(
            "Left out of everything: tree, quick open, index, links and search. Globs such as node_modules, *.bak, drafts/**"
        ),
        false,
        Kind::Lines(|c| &mut c.exclude_globs, None),
    ),
    item(
        S::Files,
        crate::tr_noop!("Hidden folders"),
        crate::tr_noop!(
            "Not shown in the tree or quick open, but still indexed, so links and embeds into them work (e.g. assets). Same globs as Exclude patterns"
        ),
        false,
        Kind::Lines(|c| &mut c.tree_hide_globs, None),
    ),
    item(
        S::Files,
        crate::tr_noop!("Search folders"),
        crate::tr_noop!("Quick open also lists folders; opening one shows it in the file tree"),
        false,
        Kind::Bool(|c| &mut c.quick_open_folders),
    ),
    #[cfg(feature = "kanban")]
    item(
        S::Extensions,
        crate::tr_noop!("Kanban boards"),
        crate::tr_noop!(
            "Notes with front matter kanban-plugin show as a board in Preview; off shows them as plain Markdown"
        ),
        false,
        Kind::Bool(|c| &mut c.module_kanban),
    ),
    #[cfg(feature = "graph")]
    item(
        S::Extensions,
        crate::tr_noop!("Graph colour groups"),
        crate::tr_noop!(
            "Graph view: one group per line, a query and a colour, e.g. tag:project #f28e2b, path:journal #4e79a7 or a name part; the first matching group colours a note"
        ),
        false,
        Kind::Lines(|c| &mut c.graph_groups, None),
    ),
    #[cfg(feature = "graph")]
    item(
        S::Extensions,
        crate::tr_noop!("Graph: show orphans"),
        crate::tr_noop!("Graph view: notes without links"),
        false,
        Kind::Bool(|c| &mut c.graph_orphans),
    ),
    #[cfg(feature = "graph")]
    item(
        S::Extensions,
        crate::tr_noop!("Graph: attachments and missing notes"),
        crate::tr_noop!(
            "Graph view: linked files that are not notes, and links to notes that do not exist yet"
        ),
        false,
        Kind::Bool(|c| &mut c.graph_attachments),
    ),
    #[cfg(feature = "graph")]
    item(
        S::Extensions,
        crate::tr_noop!("Graph: colour by tag"),
        crate::tr_noop!(
            "Graph view: a note outside every colour group gets a fixed colour for its first tag"
        ),
        false,
        Kind::Bool(|c| &mut c.graph_tag_colors),
    ),
    #[cfg(feature = "graph")]
    item(
        S::Extensions,
        crate::tr_noop!("Graph: tag gravity"),
        crate::tr_noop!("Graph view: notes with the same first tag or colour group pull together"),
        false,
        Kind::Bool(|c| &mut c.graph_tag_gravity),
    ),
    #[cfg(feature = "codehl")]
    item(
        S::Extensions,
        crate::tr_noop!("Code highlighting"),
        crate::tr_noop!(
            "Colours fenced code blocks in Preview by language (Rust, Bash, and many more); off shows them as plain text"
        ),
        false,
        Kind::Bool(|c| &mut c.module_codehl),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("Live preview"),
        crate::tr_noop!(
            "The Live view mode: one editor that shows the Markdown rendered outside the caret line. Off: no Live mode; tabs in it show Source"
        ),
        false,
        Kind::Bool(|c| &mut c.module_live),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("Inline HTML"),
        crate::tr_noop!(
            "Show <kbd>Ctrl</kbd> as a key and <sup>, <sub>, <mark>, <u>, <s>, <b>, <i>, <code> as formatting in Preview and Live preview; off shows the tags as written"
        ),
        false,
        Kind::Bool(|c| &mut c.module_inline_html),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("Ligatures"),
        crate::tr_noop!(
            "Arrows and operators as one glyph: with a ligature font such as Lilex in the editor, and as Unicode glyphs in preview text; off draws every character on its own"
        ),
        false,
        Kind::Bool(|c| &mut c.module_ligatures),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("    Ligatures in code"),
        crate::tr_noop!(
            "Ligatures: also in code spans and code blocks (editor and preview; the preview needs the editor font to ligate)"
        ),
        false,
        Kind::Bool(|c| &mut c.ligatures_in_code),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("    Ligatures in preview"),
        crate::tr_noop!(
            "Ligatures: show -> => <= >= != <-> <=> in preview text as arrows and operators; copying gives the typed characters"
        ),
        false,
        Kind::Bool(|c| &mut c.ligatures_in_preview),
    ),
    #[cfg(feature = "git")]
    item(
        S::Extensions,
        crate::tr_noop!("Git integration"),
        crate::tr_noop!(
            "Show the active branch and dirty count in the status bar, file status badges in the tree, and diff markers in the editor gutter (uses system git)"
        ),
        false,
        Kind::Bool(|c| &mut c.module_git),
    ),
    #[cfg(feature = "calendar")]
    item(
        S::Extensions,
        crate::tr_noop!("Calendar"),
        crate::tr_noop!(
            "Month grid in the sidebar; clicking a day opens or creates its daily note (command: Open today's daily note)"
        ),
        false,
        Kind::Bool(|c| &mut c.module_calendar),
    ),
    #[cfg(feature = "spell")]
    item(
        S::Extensions,
        crate::tr_noop!("Spell check"),
        crate::tr_noop!(
            "Red underline under unknown words in the Markdown source editor (not in code, math, links, tags or front matter); right-click a word for suggestions. Uses the Hunspell dictionaries found in the folders below; none are bundled"
        ),
        false,
        Kind::Bool(|c| &mut c.module_spell),
    ),
    #[cfg(feature = "plugins")]
    item(
        S::Plugins,
        crate::tr_noop!("Plugins"),
        crate::tr_noop!(
            "Run the WASM plugins in the plugins folder of the settings folder; each one runs only after you enable it below, sandboxed and without network"
        ),
        false,
        Kind::Bool(|c| &mut c.module_plugins),
    ),
    #[cfg(feature = "plugins")]
    item(
        S::Plugins,
        crate::tr_noop!("Installed plugins"),
        crate::tr_noop!(
            "A plugin asks for its permissions in its plugin.toml; a new plugin, or one that asks for more, waits for Enable. Reload reads the folder again"
        ),
        false,
        Kind::Plugins,
    ),
    #[cfg(feature = "spell")]
    item(
        S::Extensions,
        crate::tr_noop!("    Check spelling inside quotation marks"),
        crate::tr_noop!(
            "Spell check: also check words between double quotes (\"…\", “…”, „…“); off (the default), quoted text is not underlined"
        ),
        false,
        Kind::Bool(|c| &mut c.spell_quotes),
    ),
    #[cfg(feature = "spell")]
    item(
        S::Extensions,
        crate::tr_noop!("    Check spelling in quote callouts"),
        crate::tr_noop!(
            "Spell check: also check > [!quote] and > [!cite] callouts; off (the default), they are not underlined"
        ),
        false,
        Kind::Bool(|c| &mut c.spell_quote_callouts),
    ),
    #[cfg(feature = "spell")]
    item(
        S::Extensions,
        crate::tr_noop!("    Dictionary folders"),
        crate::tr_noop!(
            "Spell check: folders searched for xx_XX.dic + xx_XX.aff pairs (UTF-8, ISO8859-1 or ISO8859-15); ~ is your home folder; an earlier folder wins when a language is in several"
        ),
        false,
        Kind::Lines(|c| &mut c.spell_dirs, Some(PathKind::Folder)),
    ),
    #[cfg(feature = "spell")]
    item(
        S::Extensions,
        crate::tr_noop!("    Spell check languages"),
        crate::tr_noop!("Spell check: a word is right if any checked dictionary accepts it"),
        false,
        Kind::SpellLangs,
    ),
    #[cfg(feature = "spell-download")]
    item(
        S::Extensions,
        crate::tr_noop!("    Download dictionaries"),
        crate::tr_noop!(
            "Spell check: downloads the LibreOffice Hunspell dictionary of a language into the dictionaries folder of the settings folder, which is searched before the folders above"
        ),
        false,
        Kind::SpellDownload,
    ),
    #[cfg(feature = "spell")]
    item(
        S::Extensions,
        crate::tr_noop!("    Personal word list"),
        crate::tr_noop!(
            "Spell check: words you added with Add to dictionary; they are right in every language. One entry per line in this file; a word with its forms is the word, a slash and the endings: zeilenbasiert/e,es,en,er,em"
        ),
        false,
        Kind::SpellWords,
    ),
    #[cfg(feature = "calendar")]
    item(
        S::Extensions,
        crate::tr_noop!("    Daily notes folder"),
        crate::tr_noop!(
            "Calendar: folder under the first workspace folder; empty = the folder itself"
        ),
        false,
        Kind::Path(|c| &mut c.daily_folder, PathKind::WsFolder),
    ),
    #[cfg(feature = "calendar")]
    item(
        S::Extensions,
        crate::tr_noop!("    Daily notes workspace folder"),
        crate::tr_noop!(
            "Calendar: which workspace folder holds the daily notes and the template; empty = the first"
        ),
        false,
        Kind::DailyRoot,
    ),
    #[cfg(feature = "calendar")]
    item(
        S::Extensions,
        crate::tr_noop!("    Daily note name"),
        crate::tr_noop!(
            "Calendar: file name without .md; YYYY, MM, DD and the other Moment.js date tokens (dddd weekday, Do 1st, MMMM month, WW ISO week; [text] stays literal); the name must pin down one day; / makes subfolders"
        ),
        false,
        Kind::Text(|c| &mut c.daily_format),
    ),
    #[cfg(feature = "calendar")]
    item(
        S::Extensions,
        crate::tr_noop!("    Daily note template"),
        crate::tr_noop!(
            "Calendar: note whose text starts a new daily note (path under the first workspace folder); empty = a heading with the date"
        ),
        false,
        Kind::Path(|c| &mut c.daily_template, PathKind::WsFile),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("Virtual links"),
        crate::tr_noop!(
            "Text that matches a note name, title or alias is shown as a link in the editor (Ctrl+click) and in Preview (click). Nothing is written to the note and it is not a backlink; the command Convert virtual link to real link writes [[...]]"
        ),
        false,
        Kind::Bool(|c| &mut c.module_vlinks),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("    Match case"),
        crate::tr_noop!(
            "Virtual links: only text with the same upper and lower case as the note name"
        ),
        false,
        Kind::Bool(|c| &mut c.vlinks_case_sensitive),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("    Match words"),
        crate::tr_noop!(
            "Virtual links: a name must be a whole word, the start of a word, or may be any part of a word"
        ),
        false,
        Kind::Choice(|c| &mut c.vlinks_words, VLINK_WORDS),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("    Link a note to itself"),
        crate::tr_noop!("Virtual links: also link a note's own name and headings inside that note"),
        false,
        Kind::Bool(|c| &mut c.vlinks_self_links),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("    Match headings"),
        crate::tr_noop!(
            "Virtual links: headings of all notes are names too; a match opens the note at that heading"
        ),
        false,
        Kind::Bool(|c| &mut c.vlinks_headings),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("    Minimum length"),
        crate::tr_noop!("Virtual links: shorter names (in characters) are never matched"),
        false,
        Kind::U32(|c| &mut c.vlinks_min_len, 1, 100),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("    Excluded words"),
        crate::tr_noop!("Virtual links: names that are never shown as a link (any case)"),
        false,
        Kind::Lines(|c| &mut c.vlinks_exclude, None),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("    Only these folders"),
        crate::tr_noop!(
            "Virtual links: link only to notes in these folders, relative to their workspace folder; empty = all"
        ),
        false,
        Kind::Lines(|c| &mut c.vlinks_folders, Some(PathKind::WsFolder)),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("    Excluded folders"),
        crate::tr_noop!(
            "Virtual links: never link to notes in these folders, relative to their workspace folder"
        ),
        false,
        Kind::Lines(|c| &mut c.vlinks_exclude_folders, Some(PathKind::WsFolder)),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("Larp mode"),
        crate::tr_noop!(
            "Experimental visual effects and views; off while professional mode is on"
        ),
        false,
        Kind::Bool(|c| &mut c.module_larp),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("    Galaxy graph"),
        crate::tr_noop!(
            "Larp mode: interactive 3D GPU galaxy graph of all notes and links around a black hole"
        ),
        false,
        Kind::Bool(|c| &mut c.larp_galaxy),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("    Galaxy solar systems"),
        crate::tr_noop!(
            "Larp mode: organize note clusters into orbiting suns, planets, moons, and rings"
        ),
        false,
        Kind::Bool(|c| &mut c.larp_galaxy_solar_systems),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("    Typewriter mode"),
        crate::tr_noop!(
            "Larp mode: hide chrome, center text, and cast an upward glow above the writing line"
        ),
        false,
        Kind::Bool(|c| &mut c.larp_typewriter),
    ),
];

pub const DEFAULT_HIGHLIGHT_LIMIT: usize = 300 * 1024;
static HIGHLIGHT_LIMIT: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(DEFAULT_HIGHLIGHT_LIMIT);

pub fn highlight_limit() -> usize {
    HIGHLIGHT_LIMIT.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_highlight_limit(bytes: usize) {
    HIGHLIGHT_LIMIT.store(bytes, std::sync::atomic::Ordering::Relaxed);
}

pub const MATH_FALLBACKS: &[(&str, &str)] = &[("latex", "LaTeX"), ("typst", "Typst")];

pub const SYMBOL_MODES: &[(&str, &str)] = &[
    ("auto", crate::tr_noop!("Auto")),
    ("name", crate::tr_noop!("Name")),
    ("sym", crate::tr_noop!("#sym.name")),
    ("char", crate::tr_noop!("Character")),
];

#[derive(Clone, PartialEq, Default)]
pub(crate) struct Applied {
    keep_undo: bool,
    show_hidden: bool,
    hide_os: bool,
    show_other: bool,
    folder_notes: bool,
    folder_note_hide: bool,
    excludes: Vec<String>,
    hidden: Vec<String>,
    symbol_mode: InsertMode,
    sync_align: SyncAlign,
    highlight_limit_kb: u32,
    highlight_big_partial: bool,
    math_syntax: MathSyntax,
    module_kanban: bool,
    module_codehl: bool,
    module_git: bool,
    module_calendar: bool,
    module_spell: bool,
    spell_dirs: Vec<String>,
    spell_langs_off: Vec<String>,
    spell_scope: (bool, bool),
    module_plugins: bool,
    plugins: std::collections::BTreeMap<String, iron_sheets_core::config::PluginGrant>,
    module_vlinks: bool,
    vlinks: crate::vlinks::Opts,
    module_larp: bool,
    larp_galaxy: bool,
    larp_galaxy_solar_systems: bool,
    larp_typewriter: bool,
    ui_font_size: u32,
    anim: [bool; 6],
    anim_speed: u32,
    fonts: [String; 4],
    preview_same_font: bool,
    ligatures: [bool; 3],
    inline_html: bool,
    lenient_math: bool,
    live: bool,
    soft_breaks: bool,
    colors: [std::collections::BTreeMap<String, String>; 2],
    theme_file: String,
    dark: iron_sheets_core::config::ThemePref,
    snippets: Vec<String>,
    professional: (bool, iron_sheets_core::config::ProTheme, [bool; 6]),
    language: String,
}

impl Applied {
    fn of(c: &AppConfig) -> Applied {
        Applied {
            keep_undo: c.keep_undo_history,
            show_hidden: c.show_hidden_files,
            hide_os: c.hide_os_hidden_files,
            show_other: c.show_other_files,
            folder_notes: c.folder_notes,
            folder_note_hide: c.folder_note_hide,
            excludes: c.exclude_globs.clone(),
            hidden: c.tree_hide_globs.clone(),
            symbol_mode: c.symbol_insert_mode,
            sync_align: c.sync_align,
            highlight_limit_kb: c.highlight_limit_kb,
            highlight_big_partial: c.highlight_big_partial,
            math_syntax: c.math_syntax,
            module_kanban: c.module_kanban,
            module_codehl: c.module_codehl,
            module_git: c.module_git,
            module_calendar: c.module_calendar,
            module_spell: c.module_spell,
            spell_dirs: c.spell_dirs.clone(),
            spell_langs_off: c.spell_langs_off.clone(),
            spell_scope: (c.spell_quotes, c.spell_quote_callouts),
            module_plugins: c.module_plugins,
            plugins: c.plugins.clone(),
            module_vlinks: c.module_vlinks,
            vlinks: crate::vlinks::Opts::of(c),
            module_larp: c.module_larp,
            larp_galaxy: c.larp_galaxy,
            larp_galaxy_solar_systems: c.larp_galaxy_solar_systems,
            larp_typewriter: c.larp_typewriter,
            ui_font_size: c.ui_font_size.to_bits(),
            anim: [
                c.animations,
                c.anim_menus,
                c.anim_slide,
                c.anim_tree,
                c.anim_zoom,
                c.anim_caret,
            ],
            anim_speed: c.anim_speed.to_bits(),
            fonts: [
                c.editor_font.clone(),
                c.editor_font_file.clone(),
                c.preview_font.clone(),
                c.preview_font_file.clone(),
            ],
            preview_same_font: c.preview_same_font,
            ligatures: [
                c.module_ligatures,
                c.ligatures_in_code,
                c.ligatures_in_preview,
            ],
            inline_html: c.module_inline_html,
            lenient_math: c.math_lenient_inline,
            live: c.module_live,
            soft_breaks: c.preview_soft_breaks,
            colors: [c.colors_dark.clone(), c.colors_light.clone()],
            theme_file: c.theme_file.clone(),
            dark: c.theme,
            snippets: c.snippets.clone(),
            professional: (
                c.professional,
                c.pro_theme,
                [
                    c.pro_fonts,
                    c.pro_colors,
                    c.pro_effects,
                    c.pro_overlay,
                    c.pro_newtab,
                    c.pro_larp,
                ],
            ),
            language: c.language.clone(),
        }
    }
}

#[derive(Default)]
pub struct SettingsUi {
    pub open: bool,
    pub section: Section,
    pub search: String,
    pub kb_filter: String,
    pub recording: Option<usize>,
    pub record_replaces: bool,
    pub note: String,
    pub(crate) applied: Applied,
    pub lines_text: std::collections::HashMap<&'static str, String>,
    pub path_states: std::collections::HashMap<(String, PathKind), PathState>,
    pub folders: Option<(u64, Vec<String>)>,
    pub browse: Option<(
        &'static str,
        crossbeam_channel::Receiver<crate::dialogs::Pick>,
    )>,
    pub focus_request: bool,
    pub theme: Option<iron_sheets_core::themes::ThemeFile>,
    pub snippets: Vec<iron_sheets_core::themes::ThemeFile>,
    pub theme_list: Option<Vec<(String, String)>>,
    pub snippet_list: Option<Vec<String>>,
    pub theme_live: crate::theme_load::Live,
    pub jump: Option<&'static str>,
    pub current: Option<&'static str>,
    pub flash: Option<(&'static str, f64)>,
    pub hold: bool,
    pub back: Vec<Place>,
    pub fwd: Vec<Place>,
    pub editing: Option<LineEdit>,
    pub edits_done: Vec<LineEdit>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineEdit {
    pub label: &'static str,
    pub orig: String,
    pub text: String,
    pub fresh: bool,
}

impl LineEdit {
    pub fn new(label: &'static str, text: &str) -> LineEdit {
        LineEdit {
            label,
            orig: text.to_string(),
            text: text.to_string(),
            fresh: true,
        }
    }

    pub fn is(&self, label: &str, value: &str) -> bool {
        self.label == label && self.orig == value
    }
}

impl SettingsUi {
    pub fn start_edit(&mut self, label: &'static str, value: &str) {
        if let Some(prev) = self.editing.replace(LineEdit::new(label, value)) {
            self.edits_done.push(prev);
        }
    }

    pub fn finish_edit(&mut self) {
        if let Some(e) = self.editing.take() {
            self.edits_done.push(e);
        }
    }

    pub fn take_done(&mut self, label: &str) -> Vec<LineEdit> {
        let (mine, rest) = std::mem::take(&mut self.edits_done)
            .into_iter()
            .partition(|e| e.label == label);
        self.edits_done = rest;
        mine
    }
}

pub type Place = (Section, Option<&'static str>);

impl SettingsUi {
    pub fn go(&mut self, section: Section, heading: Option<&'static str>, now: f64) {
        let to = (
            section,
            heading.or_else(|| headings(section).first().copied()),
        );
        let here = (self.section, self.current);
        if to != here {
            self.back.push(here);
            self.fwd.clear();
        }
        self.show(to, heading.map(|_| now));
        self.hold = heading.is_some();
    }

    pub fn go_back(&mut self, now: f64) -> bool {
        let Some(p) = self.back.pop() else {
            return false;
        };
        self.fwd.push((self.section, self.current));
        self.show(p, Some(now));
        true
    }

    pub fn go_forward(&mut self, now: f64) -> bool {
        let Some(p) = self.fwd.pop() else {
            return false;
        };
        self.back.push((self.section, self.current));
        self.show(p, Some(now));
        true
    }

    fn show(&mut self, (section, heading): Place, flash: Option<f64>) {
        let heading = heading.or_else(|| headings(section).first().copied());
        self.section = section;
        self.search.clear();
        self.jump = heading;
        self.current = heading;
        self.hold = heading.is_some();
        self.flash = heading.zip(flash);
    }

    pub fn start_browse(
        &mut self,
        label: &'static str,
    ) -> crossbeam_channel::Sender<crate::dialogs::Pick> {
        let (tx, rx) = crossbeam_channel::bounded(1);
        self.browse = Some((label, rx));
        tx
    }

    pub fn matches(&self, it: &Item) -> bool {
        self.matches_q(&self.search.trim().to_lowercase(), it)
    }

    fn matches_q(&self, q: &str, it: &Item) -> bool {
        let hit = |s: &'static str| {
            let t = tr(s);
            s.to_lowercase().contains(q) || (!std::ptr::eq(s, t) && t.to_lowercase().contains(q))
        };
        q.is_empty()
            || hit(it.label)
            || hit(it.help)
            || hit(it.section.title())
            || places(it.label)
                .iter()
                .any(|(s, h)| hit(s.title()) || hit(h))
            || keywords(it.label).contains(q)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PathState {
    Ok,
    Missing,
    Outside(Option<String>),
}

pub fn expand_home(p: &str) -> PathBuf {
    match p.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
            let home = std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .unwrap_or_default();
            Path::new(&home).join(rest.trim_start_matches(['/', '\\']))
        }
        _ => PathBuf::from(p),
    }
}

pub fn note_folders<'a>(rels: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut out = std::collections::BTreeSet::new();
    for rel in rels {
        let rel = rel.replace('\\', "/");
        let mut at = rel.as_str();
        while let Some(i) = at.rfind('/') {
            at = &at[..i];
            if !out.insert(at.to_string()) {
                break;
            }
        }
    }
    out.into_iter().collect()
}

pub fn path_state(
    entry: &str,
    kind: PathKind,
    base: &Path,
    roots: &[PathBuf],
    folders: &[String],
) -> PathState {
    let entry = entry.trim();
    if entry.is_empty() {
        return PathState::Ok;
    }
    let is = |p: &Path| match kind {
        PathKind::File | PathKind::WsFile => p.is_file(),
        PathKind::Folder | PathKind::WsFolder => p.is_dir(),
    };
    if matches!(kind, PathKind::File | PathKind::Folder) {
        return if is(&base.join(expand_home(entry))) {
            PathState::Ok
        } else {
            PathState::Missing
        };
    }
    let slashed = entry.replace('\\', "/");
    let rel = slashed.trim_matches('/');
    let inside = !rel.is_empty()
        && Path::new(rel).components().all(|c| {
            matches!(
                c,
                std::path::Component::Normal(_) | std::path::Component::CurDir
            )
        });
    if inside && roots.iter().any(|r| is(&r.join(rel))) {
        return PathState::Ok;
    }
    if inside && kind == PathKind::WsFile {
        return PathState::Missing;
    }
    let near = (kind == PathKind::WsFolder && !rel.is_empty())
        .then(|| {
            iron_sheets_core::fuzzy::fuzzy_rank_scores(
                rel,
                folders.iter().map(|f| (f, f.as_str())),
                1,
            )
        })
        .and_then(|v| v.into_iter().next())
        .map(|(f, _)| f.clone());
    PathState::Outside(near)
}

pub fn picked_value(p: &Path, kind: PathKind, roots: &[PathBuf]) -> String {
    let rel = matches!(kind, PathKind::WsFile | PathKind::WsFolder)
        .then(|| roots.iter().find_map(|r| p.strip_prefix(r).ok()))
        .flatten();
    match rel {
        Some(r) => r
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"),
        None => p.display().to_string(),
    }
}

pub fn add_line(list: &mut Vec<String>, entry: &str) -> bool {
    let e = entry.trim();
    if e.is_empty() || list.iter().any(|l| l == e) {
        return false;
    }
    list.push(e.to_string());
    true
}

pub fn edit_line(list: &mut Vec<String>, i: usize, entry: &str) -> bool {
    let e = entry.trim();
    if i >= list.len() || list[i] == e || list.iter().enumerate().any(|(j, l)| j != i && l == e) {
        return false;
    }
    if e.is_empty() {
        list.remove(i);
    } else {
        list[i] = e.to_string();
    }
    true
}

pub fn commit_line(list: &mut Vec<String>, e: &LineEdit) -> bool {
    list.iter()
        .position(|l| *l == e.orig)
        .is_some_and(|i| edit_line(list, i, &e.text))
}

pub fn remove_line(list: &mut Vec<String>, value: &str) -> bool {
    let n = list.len();
    list.retain(|l| l != value);
    list.len() != n
}

pub fn poll_browse(
    s: &mut SettingsUi,
    cfg: &mut AppConfig,
    roots: &[PathBuf],
) -> Result<bool, String> {
    use crate::dialogs::Pick;
    let Some((label, rx)) = &s.browse else {
        return Ok(false);
    };
    let label = *label;
    let pick = match rx.try_recv() {
        Ok(p) => p,
        Err(crossbeam_channel::TryRecvError::Empty) => return Ok(false),
        Err(crossbeam_channel::TryRecvError::Disconnected) => Pick::Cancelled,
    };
    s.browse = None;
    let p = match pick {
        Pick::Folder(p) => p,
        Pick::Files(v) => match v.into_iter().next() {
            Some(p) => p,
            None => return Ok(false),
        },
        Pick::Unavailable | Pick::FilesUnavailable => {
            return Err(tr("No file dialog is available on this system: type the path").into());
        }
        Pick::Cancelled => {
            if let Some(e) = s.editing.as_mut().filter(|e| e.label == label) {
                e.fresh = true;
            }
            return Ok(false);
        }
    };
    s.path_states.clear();
    Ok(
        match ITEMS.iter().find(|i| i.label == label).map(|i| &i.kind) {
            Some(Kind::Path(f, k)) => {
                *f(cfg) = picked_value(&p, *k, roots);
                true
            }
            Some(Kind::Lines(f, Some(k))) => {
                let v = picked_value(&p, *k, roots);
                match s.editing.take_if(|e| e.label == label) {
                    Some(e) => commit_line(f(cfg), &LineEdit { text: v, ..e }),
                    None => add_line(f(cfg), &v),
                }
            }
            _ => false,
        },
    )
}

pub fn matching_items(query: &str) -> usize {
    let s = SettingsUi {
        search: query.to_string(),
        ..Default::default()
    };
    let q = query.trim().to_lowercase();
    ITEMS.iter().filter(|i| s.matches_q(&q, i)).count()
}

pub fn apply<U>(state: &mut AppState<U>, force: bool) {
    apply_inner(&mut state.core_mut(), force);
}

pub(crate) fn apply_inner(state: &mut CoreMut<'_>, force: bool) {
    let now = Applied::of(state.config);
    let old = std::mem::replace(&mut state.settings.applied, now.clone());
    if !force && old == now {
        return;
    }
    if !force && (old.theme_file != now.theme_file || old.dark != now.dark) {
        state.config.themes_rev = 1;
    }
    if force
        || old.ui_font_size != now.ui_font_size
        || old.anim != now.anim
        || old.anim_speed != now.anim_speed
        || old.fonts != now.fonts
        || old.preview_same_font != now.preview_same_font
        || old.ligatures != now.ligatures
        || old.inline_html != now.inline_html
        || old.lenient_math != now.lenient_math
        || old.soft_breaks != now.soft_breaks
        || old.colors != now.colors
        || old.theme_file != now.theme_file
        || old.snippets != now.snippets
        || old.professional != now.professional
        || old.language != now.language
    {
        *state.settings_gen += 1;
    }
    if force || old.keep_undo != now.keep_undo {
        let dir = state.dirs.cache.join("history");
        state
            .docs
            .set_undo_dir(now.keep_undo.then(|| dir.clone()), state.waker);
        if !force && !now.keep_undo {
            state.docs.clear_stored_undo(dir);
        }
    }
    if force || old.language != now.language {
        if let Err(e) = crate::i18n::set_language(&now.language) {
            state.status.error(e);
        }
    }
    if force || old.theme_file != now.theme_file || old.snippets != now.snippets {
        if force || (now.theme_file.is_empty() && now.snippets.is_empty()) {
            let loaded = crate::theme_load::load(state.dirs, &now.theme_file, &now.snippets);
            crate::theme_load::install(state.settings, state.status, state.settings_gen, loaded);
            state.settings.theme_live.rewatch = true;
        } else {
            crate::theme_load::load_async(state);
        }
    } else if old.professional != now.professional {
        state.settings.theme_live.rewatch = true;
    }
    iron_sheets_md::set_inline_html(now.inline_html);
    iron_sheets_md::math::set_lenient(now.lenient_math);
    if !now.live {
        for t in state
            .tabs
            .tabs
            .iter_mut()
            .filter(|t| t.view == iron_sheets_core::config::ViewMode::Live)
        {
            t.view = iron_sheets_core::config::ViewMode::Source;
        }
    }
    set_highlight_limit(now.highlight_limit_kb as usize * 1024);
    crate::docs::set_highlight_big_partial(now.highlight_big_partial);
    if force || old.math_syntax != now.math_syntax {
        state.math.set_syntax(now.math_syntax);
    }
    if force
        || old.module_kanban != now.module_kanban
        || old.module_codehl != now.module_codehl
        || old.module_git != now.module_git
        || old.module_calendar != now.module_calendar
        || old.module_spell != now.module_spell
        || old.module_plugins != now.module_plugins
        || old.module_vlinks != now.module_vlinks
        || old.module_larp != now.module_larp
        || old.professional != now.professional
        || old.ligatures[0] != now.ligatures[0]
    {
        let cx = &mut crate::modules::ModuleCx {
            waker: state.waker,
            commands: state.commands,
        };
        state.modules.sync(crate::modules::DEFS, state.config, cx);
    }
    #[cfg(feature = "spell")]
    if force
        || old.module_spell != now.module_spell
        || old.spell_dirs != now.spell_dirs
        || old.spell_langs_off != now.spell_langs_off
    {
        if let Some(sp) = state
            .modules
            .get_mut::<crate::spell::SpellModule>(crate::modules::SPELL)
        {
            sp.configure(
                &now.spell_dirs,
                &now.spell_langs_off,
                state.dirs.config.join("spell-words.txt"),
            );
        }
    }
    #[cfg(feature = "spell")]
    if let Some(sp) = state
        .modules
        .get_mut::<crate::spell::SpellModule>(crate::modules::SPELL)
    {
        sp.set_scope(now.spell_scope.0, now.spell_scope.1);
    }
    #[cfg(feature = "plugins")]
    if force || old.module_plugins != now.module_plugins || old.plugins != now.plugins {
        if let Some(h) = state
            .modules
            .get_mut::<crate::plugins::PluginHost>(crate::modules::PLUGINS)
        {
            h.configure(
                iron_sheets_core::plugins::plugins_dir(state.dirs),
                now.plugins.clone(),
            );
        }
    }
    if force || old.module_vlinks != now.module_vlinks || old.vlinks != now.vlinks {
        if let Some(v) = state
            .modules
            .get_mut::<crate::vlinks::VLinks>(crate::modules::VLINKS)
        {
            v.configure(now.vlinks.clone());
        }
    }
    state.tree.set_show_hidden(now.show_hidden);
    state.tree.set_hide_os_hidden(now.hide_os);
    state
        .tree
        .set_folder_notes(now.folder_notes, now.folder_note_hide);
    #[cfg(feature = "git")]
    if force || old.module_git != now.module_git || old.excludes != now.excludes {
        if let Some(g) = state
            .modules
            .get_mut::<crate::git::GitModule>(crate::modules::GIT)
        {
            g.set_excludes(&now.excludes);
        }
    }
    let tree_changed = old.excludes != now.excludes || old.hidden != now.hidden;
    if force || old.show_other != now.show_other || tree_changed {
        let shown = crate::state::tree_globs(state.config);
        state
            .tree
            .set_filter(now.show_other, ExcludeSet::new(&shown));
        if force || tree_changed {
            state.tree.set_filter_sig(crate::state::globs_sig(&shown));
        }
        if !force && tree_changed {
            state.flush_tree_cache_async();
        }
        if !force && old.excludes != now.excludes {
            let excludes = ExcludeSet::new(&now.excludes);
            if let Some(w) = state.watcher.as_mut() {
                w.set_excludes(excludes.clone());
            }
            state.restart_indexer(excludes);
        }
    }
    *state.symbol_mode = now.symbol_mode;
    if !force && old.sync_align != now.sync_align {
        for t in &mut state.tabs.tabs {
            t.resync = state.config.sync_scroll;
        }
    }
}

pub fn set_bindings<U>(state: &mut AppState<U>, entry: usize, bindings: &[Shortcut]) {
    set_bindings_inner(&mut state.core_mut(), entry, bindings);
}

fn set_bindings_inner(state: &mut CoreMut<'_>, entry: usize, bindings: &[Shortcut]) {
    let id = state.keymap.entries[entry].id;
    if bindings == state.keymap.entries[entry].default.as_slice() {
        state.config.keybindings.remove(id);
    } else {
        state.config.keybindings.insert(
            id.to_string(),
            bindings.iter().map(format_shortcut).collect(),
        );
    }
    *state.keymap = Keymap::build(&state.config.keybindings);
    state.touch_config();
}

pub fn reset_all_bindings<U>(state: &mut AppState<U>) {
    reset_all_bindings_inner(&mut state.core_mut());
}

fn reset_all_bindings_inner(state: &mut CoreMut<'_>) {
    state.config.keybindings.clear();
    *state.keymap = Keymap::build(&state.config.keybindings);
    state.touch_config();
}

pub fn sidebar_layout(list: &[String]) -> Vec<(SidebarView, bool)> {
    let mut out: Vec<(SidebarView, bool)> = Vec::with_capacity(SidebarView::ALL.len());
    for e in list {
        let (id, shown) = e
            .strip_prefix('-')
            .map_or((e.as_str(), true), |id| (id, false));
        if let Some(&v) = SidebarView::ALL.iter().find(|v| v.id() == id) {
            if !out.iter().any(|o| o.0 == v) {
                out.push((v, shown));
            }
        }
    }
    for &v in SidebarView::ALL {
        if !out.iter().any(|o| o.0 == v) {
            out.push((v, true));
        }
    }
    out
}

fn store_layout(l: &[(SidebarView, bool)]) -> Vec<String> {
    l.iter()
        .map(|&(v, shown)| {
            if shown {
                v.id().to_string()
            } else {
                format!("-{}", v.id())
            }
        })
        .collect()
}

pub fn move_sidebar_view(list: &mut Vec<String>, v: SidebarView, delta: isize) {
    let mut l = sidebar_layout(list);
    if let Some(i) = l.iter().position(|o| o.0 == v) {
        if let Some(j) = i.checked_add_signed(delta).filter(|&j| j < l.len()) {
            l.swap(i, j);
        }
    }
    *list = store_layout(&l);
}

pub fn set_sidebar_view_shown(list: &mut Vec<String>, v: SidebarView, shown: bool) {
    let mut l = sidebar_layout(list);
    if let Some(o) = l.iter_mut().find(|o| o.0 == v) {
        o.1 = shown;
    }
    *list = store_layout(&l);
}

const HIDDEN: &str = crate::tr_noop!("{name} hidden. Show it again in Settings > {section}");

fn hidden_note(status: &mut crate::state::Status, name: &str) {
    status.info(fill(
        tr(HIDDEN),
        &[("name", name), ("section", tr(Section::Toolbars.title()))],
    ));
}

pub(crate) fn hide_button(state: &mut CoreMut<'_>, label: &str) {
    let Some((label, f)) = ITEMS.iter().find_map(|it| match it.kind {
        Kind::Bool(f) if it.label == label => Some((it.label, f)),
        _ => None,
    }) else {
        return;
    };
    *f(state.config) = false;
    state.touch_config();
    hidden_note(state.status, tr(label).trim());
}

pub fn hide_sidebar_view<U>(state: &mut AppState<U>, v: SidebarView, name: &str) {
    let shown = sidebar_layout(&state.config.sidebar_views)
        .iter()
        .filter(|o| o.1 && o.0 != v)
        .count();
    if shown == 0 {
        return;
    }
    set_sidebar_view_shown(&mut state.config.sidebar_views, v, false);
    if state.sidebar_view == v {
        state.sidebar_view = state.first_sidebar_view();
    }
    state.touch_config();
    hidden_note(&mut state.status, name);
}

pub fn reset_all<U>(state: &mut AppState<U>) {
    reset_all_inner(&mut state.core_mut());
}

fn reset_all_inner(state: &mut CoreMut<'_>) {
    let keep = AppConfig {
        last_workspace: state.config.last_workspace.clone(),
        window: state.config.window,
        settings_window: state.config.settings_window,
        collab_window: state.config.collab_window,
        sidebar_visible: state.config.sidebar_visible,
        sidebar_width: state.config.sidebar_width,
        ..Default::default()
    };
    *state.config = keep;
    *state.keymap = Keymap::build(&state.config.keybindings);
    state.touch_config();
}

pub fn handle_captured<U>(state: &mut AppState<U>, captured: Captured) -> bool {
    handle_captured_inner(&mut state.core_mut(), captured)
}

fn handle_captured_inner(state: &mut CoreMut<'_>, captured: Captured) -> bool {
    let Some(entry) = state.settings.recording else {
        return false;
    };
    match captured {
        Captured::Nothing => {}
        Captured::Cancelled => {
            state.settings.recording = None;
            state.settings.record_replaces = false;
            state.settings.note = tr("Recording cancelled").into();
        }
        Captured::Key(sc) => {
            state.settings.recording = None;
            let replace = std::mem::take(&mut state.settings.record_replaces);
            match bindable(&sc) {
                Err(m) => {
                    state.settings.note = fill(
                        tr("{shortcut} not set: {reason}"),
                        &[("shortcut", &format_shortcut(&sc)), ("reason", tr(m))],
                    )
                }
                Ok(()) => {
                    let mut v = state.keymap.bindings[entry].clone();
                    if replace {
                        v.clear();
                    }
                    if !v.contains(&sc) {
                        v.push(sc);
                    }
                    let others = state.keymap.others_with(&sc, entry);
                    let text = format_shortcut(&sc);
                    set_bindings_inner(state, entry, &v);
                    state.settings.note = if others.is_empty() {
                        fill(
                            tr("{shortcut} set for {command}"),
                            &[
                                ("shortcut", &text),
                                ("command", tr(state.keymap.entries[entry].title)),
                            ],
                        )
                    } else {
                        let names: Vec<&str> = others
                            .iter()
                            .map(|&i| tr(state.keymap.entries[i].title))
                            .collect();
                        fill(
                            tr("Conflict: {shortcut} is also used by {commands}"),
                            &[("shortcut", &text), ("commands", &names.join(", "))],
                        )
                    };
                }
            }
        }
    }
    true
}

pub fn keyboard_rows(keymap: &Keymap, filter: &str) -> Vec<usize> {
    let q = filter.trim().to_lowercase();
    (0..keymap.entries.len())
        .filter(|&i| {
            let e = &keymap.entries[i];
            q.is_empty()
                || e.title.to_lowercase().contains(&q)
                || tr(e.title).to_lowercase().contains(&q)
                || e.id.contains(&q)
                || keymap.bindings[i]
                    .iter()
                    .any(|b| format_shortcut(b).to_lowercase().contains(&q))
        })
        .collect()
}

pub fn matching_commands(query: &str) -> usize {
    let q = query.trim().to_lowercase();
    all_commands()
        .iter()
        .filter(|c| c.title.to_lowercase().contains(&q) || tr(c.title).to_lowercase().contains(&q))
        .count()
}

fn keywords(label: &str) -> &'static str {
    match label {
        "Markdown preview engine" | "Typst embeds show" => "typst pdf compile",
        "Render math in Markdown"
        | "Math syntax"
        | "Lenient inline math"
        | "Fallback math syntax for empty blocks" => "typst latex formula equation",
        "Embeds" | "Maximum embed depth" | "Maximum embed height (rows)" => {
            "transclusion embed note"
        }
        "Page embed width (% of pane)" | "Default page embed height (px, 0 = natural)" => {
            "pdf typst page embed size"
        }
        "Use system fonts" | "Symbol panel insert mode" => "typst",
        _ => "",
    }
}

pub fn places(label: &str) -> Vec<(Section, &'static str)> {
    LAYOUT
        .iter()
        .flat_map(|(s, heads)| {
            heads
                .iter()
                .filter(|(_, labels)| labels.contains(&label))
                .map(move |(h, _)| (*s, *h))
        })
        .collect()
}

pub fn visible_items(search: &SettingsUi, section: Section) -> Vec<(&'static str, &'static Item)> {
    let q = search.search.trim().to_lowercase();
    let searching = !q.is_empty();
    LAYOUT
        .iter()
        .filter(|(s, _)| searching || *s == section)
        .flat_map(|(s, heads)| {
            heads.iter().flat_map(move |(h, labels)| {
                labels.iter().filter_map(move |l| {
                    ITEMS
                        .iter()
                        .find(|i| i.label == *l && (!searching || i.section == *s))
                        .map(|i| (*h, i))
                })
            })
        })
        .filter(|(h, i)| {
            !searching
                || search.matches_q(&q, i)
                || h.to_lowercase().contains(&q)
                || tr(h).to_lowercase().contains(&q)
        })
        .collect()
}

pub fn headings(section: Section) -> Vec<&'static str> {
    LAYOUT
        .iter()
        .filter(|(s, _)| *s == section)
        .flat_map(|(_, heads)| heads.iter())
        .filter(|(_, labels)| labels.iter().any(|l| ITEMS.iter().any(|i| i.label == *l)))
        .map(|(h, _)| *h)
        .collect()
}

pub fn remove_binding<U>(state: &mut AppState<U>, entry: usize, binding: usize) {
    remove_binding_inner(&mut state.core_mut(), entry, binding);
}

fn remove_binding_inner(state: &mut CoreMut<'_>, entry: usize, binding: usize) {
    let mut v = state.keymap.bindings[entry].clone();
    if binding < v.len() {
        v.remove(binding);
    }
    set_bindings_inner(state, entry, &v);
}

pub fn reset_binding<U>(state: &mut AppState<U>, entry: usize) {
    reset_binding_inner(&mut state.core_mut(), entry);
}

fn reset_binding_inner(state: &mut CoreMut<'_>, entry: usize) {
    let d: Vec<Shortcut> = state.keymap.entries[entry].default.into_iter().collect();
    set_bindings_inner(state, entry, &d);
}

pub fn toggle_recording(ui: &mut SettingsUi, entry: usize) {
    ui.record_replaces = false;
    ui.recording = if ui.recording == Some(entry) {
        None
    } else {
        Some(entry)
    };
    ui.note.clear();
}

pub fn example(label: &str, cfg: &AppConfig) -> Option<String> {
    #[cfg(feature = "calendar")]
    if matches!(label.trim(), "Daily note name" | "Daily notes folder") {
        let today = crate::calendar::Ymd::today();
        let name = crate::calendar::format_name(&cfg.daily_format, today);
        let folder = cfg.daily_folder.trim().trim_matches(['/', '\\']);
        let p = if folder.is_empty() {
            format!("{name}.md")
        } else {
            format!("{folder}/{name}.md")
        };
        let note = if !crate::calendar::format_pins_one_day(&cfg.daily_format) {
            tr("Today: {path} (the name does not pin down one day, so the default is used)")
        } else {
            tr("Today: {path}")
        };
        return Some(fill(note, &[("path", &p)]));
    }
    let _ = (label, cfg);
    None
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "calendar")]
    #[test]
    fn daily_name_settings_show_todays_path() {
        let today = crate::calendar::format_name("YYYY-MM-DD", crate::calendar::Ymd::today());
        let mut cfg = AppConfig {
            daily_folder: "journal/".into(),
            daily_format: "YYYY-MM-DD".into(),
            ..Default::default()
        };
        assert_eq!(
            example("    Daily note name", &cfg).as_deref(),
            Some(format!("Today: journal/{today}.md").as_str())
        );
        cfg.daily_format = "MMMM".into();
        assert!(
            example("    Daily notes folder", &cfg)
                .is_some_and(|e| e.contains(&today) && e.contains("default"))
        );
        assert_eq!(example("Show line numbers", &cfg), None);
    }

    use super::*;

    #[test]
    fn caret_colours_parse_like_the_colour_picker_writes_them() {
        assert_eq!(parse_rgb("#ff8000"), Some([255, 128, 0]));
        assert_eq!(parse_rgb(" #FF8000 "), Some([255, 128, 0]));
        assert_eq!(parse_rgb("#f80"), Some([255, 136, 0]));
        for bad in [
            "", "ff8000", "#ff80", "#ff80001", "#gg0000", "#ffé00", "#+f+f+f", "#+ff",
        ] {
            assert_eq!(parse_rgb(bad), None, "{bad}");
        }
    }

    #[test]
    fn path_rows_report_missing_outside_and_the_nearest_folder() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("vault");
        std::fs::create_dir_all(root.join("notes/sub")).expect("mkdir");
        std::fs::write(root.join("notes/a.md"), "").expect("write");
        let roots = [root.clone()];
        let folders = note_folders(["notes/sub/x.md", "notes/a.md", "other\\y.md"].into_iter());
        assert_eq!(folders, ["notes", "notes/sub", "other"]);
        let ws = |e: &str| path_state(e, PathKind::WsFolder, &root, &roots, &folders);
        assert_eq!(ws(""), PathState::Ok);
        assert_eq!(ws("notes/"), PathState::Ok);
        assert_eq!(ws("note"), PathState::Outside(Some("notes".into())));
        assert_eq!(ws("zzz"), PathState::Outside(None));
        assert_eq!(ws("/"), PathState::Outside(None));
        assert_eq!(ws("/notes"), PathState::Ok, "vlinks trims the slashes too");
        assert_eq!(ws("notes/.."), PathState::Outside(None));
        std::fs::create_dir_all(dir.path().join("elsewhere")).expect("mkdir");
        assert_eq!(ws("../elsewhere"), PathState::Outside(None));
        assert_eq!(
            path_state("notes/b.md", PathKind::WsFile, &root, &roots, &folders),
            PathState::Missing
        );
        let abs = root.join("notes").display().to_string();
        assert_eq!(ws(&abs), PathState::Outside(None));
        assert_eq!(
            path_state("notes/a.md", PathKind::WsFile, &root, &roots, &folders),
            PathState::Ok
        );
        assert_eq!(
            path_state(&abs, PathKind::Folder, &root, &roots, &folders),
            PathState::Ok
        );
        assert_eq!(
            path_state(&abs, PathKind::File, &root, &roots, &folders),
            PathState::Missing
        );
        assert_eq!(
            path_state("notes/a.md", PathKind::File, &root, &roots, &folders),
            PathState::Ok,
            "a relative file is looked up under the base folder"
        );
        assert_eq!(
            picked_value(&root.join("notes").join("sub"), PathKind::WsFolder, &roots),
            "notes/sub"
        );
        assert_eq!(
            picked_value(&root, PathKind::WsFolder, &roots),
            "",
            "the workspace folder itself"
        );
        assert_eq!(
            picked_value(&root.join("x"), PathKind::Folder, &roots),
            root.join("x").display().to_string()
        );
    }

    #[test]
    fn a_list_item_is_edited_in_place() {
        let mut l: Vec<String> = ["a", "b", "c"].map(String::from).to_vec();
        assert!(edit_line(&mut l, 1, "  bb "));
        assert_eq!(l, ["a", "bb", "c"]);
        assert!(!edit_line(&mut l, 1, "bb"), "unchanged");
        assert!(!edit_line(&mut l, 1, "c"), "no duplicate");
        assert_eq!(l, ["a", "bb", "c"]);
        assert!(edit_line(&mut l, 0, "  "), "empty removes the item");
        assert_eq!(l, ["bb", "c"]);
        assert!(!edit_line(&mut l, 9, "x"), "stale index");
        assert_eq!(l, ["bb", "c"]);
    }

    #[test]
    fn edits_find_their_item_by_its_text_and_a_new_edit_keeps_the_old_one() {
        let mut l: Vec<String> = ["a", "b", "c"].map(String::from).to_vec();
        let mut s = SettingsUi::default();
        s.start_edit("L", "c");
        s.editing.as_mut().expect("editing").text = "c2".into();
        s.start_edit("L", "a");
        assert!(s.editing.as_ref().is_some_and(|e| e.is("L", "a")));
        assert!(remove_line(&mut l, "b"), "another action in the same frame");
        for e in s.take_done("L") {
            assert!(commit_line(&mut l, &e));
        }
        assert_eq!(l, ["a", "c2"]);
        assert!(s.edits_done.is_empty());
        let gone = LineEdit {
            text: "x".into(),
            ..LineEdit::new("L", "zzz")
        };
        assert!(!commit_line(&mut l, &gone), "its item is gone");
        assert_eq!(l, ["a", "c2"]);
    }

    #[test]
    fn a_cancelled_browse_gives_the_focus_back_to_the_edit() {
        use crate::dialogs::Pick;
        let mut cfg = AppConfig::default();
        let mut s = SettingsUi::default();
        s.start_edit("    Only these folders", "a");
        s.editing.as_mut().expect("editing").fresh = false;
        let tx = s.start_browse("    Only these folders");
        tx.send(Pick::Cancelled).expect("send");
        assert_eq!(poll_browse(&mut s, &mut cfg, &[]), Ok(false));
        assert!(s.editing.as_ref().is_some_and(|e| e.fresh));
    }

    #[test]
    fn browse_while_editing_a_path_item_replaces_that_item() {
        use crate::dialogs::Pick;
        let root = PathBuf::from("/w");
        let mut cfg = AppConfig {
            vlinks_folders: vec!["a".into(), "b".into()],
            ..Default::default()
        };
        let mut s = SettingsUi {
            editing: Some(LineEdit::new("    Only these folders", "a")),
            ..Default::default()
        };
        let tx = s.start_browse("    Only these folders");
        tx.send(Pick::Folder(root.join("c"))).expect("send");
        assert_eq!(poll_browse(&mut s, &mut cfg, &[root]), Ok(true));
        assert_eq!(cfg.vlinks_folders, ["c", "b"]);
        assert!(s.editing.is_none(), "the edit is done");
    }

    #[test]
    fn browse_result_fills_the_row_it_was_started_for() {
        use crate::dialogs::Pick;
        let root = PathBuf::from("/w");
        let mut cfg = AppConfig::default();
        let mut s = SettingsUi::default();
        let send = |s: &mut SettingsUi, label: &'static str, p: Pick| {
            s.start_browse(label).send(p).expect("send");
        };
        assert_eq!(poll_browse(&mut s, &mut cfg, std::slice::from_ref(&root)), Ok(false));
        send(
            &mut s,
            "    Only these folders",
            Pick::Folder(root.join("a").join("b")),
        );
        assert_eq!(poll_browse(&mut s, &mut cfg, std::slice::from_ref(&root)), Ok(true));
        assert_eq!(cfg.vlinks_folders, ["a/b"]);
        assert!(s.browse.is_none());
        send(
            &mut s,
            "    Only these folders",
            Pick::Folder(root.join("a").join("b")),
        );
        assert_eq!(
            poll_browse(&mut s, &mut cfg, std::slice::from_ref(&root)),
            Ok(false),
            "no duplicate"
        );
        send(
            &mut s,
            "New-tab background images",
            Pick::Files(vec![PathBuf::from("/i.png")]),
        );
        assert_eq!(poll_browse(&mut s, &mut cfg, std::slice::from_ref(&root)), Ok(true));
        assert_eq!(
            cfg.newtab_images,
            [PathBuf::from("/i.png").display().to_string()]
        );
        send(&mut s, "New-tab background images", Pick::Cancelled);
        assert_eq!(poll_browse(&mut s, &mut cfg, std::slice::from_ref(&root)), Ok(false));
        send(&mut s, "New-tab background images", Pick::FilesUnavailable);
        assert!(poll_browse(&mut s, &mut cfg, std::slice::from_ref(&root)).is_err());
        drop(s.start_browse("New-tab background images"));
        assert_eq!(poll_browse(&mut s, &mut cfg, &[root]), Ok(false));
        assert!(s.browse.is_none(), "a dead picker thread frees the button");
    }

    #[test]
    fn every_option_is_placed_once_on_its_page() {
        for it in ITEMS {
            let pages: Vec<Section> = places(it.label).into_iter().map(|(s, _)| s).collect();
            assert_eq!(
                pages.iter().filter(|s| **s == it.section).count(),
                1,
                "{:?} once on its own page",
                it.label
            );
            for p in &pages {
                assert_eq!(
                    pages.iter().filter(|s| *s == p).count(),
                    1,
                    "{:?} twice on a page",
                    it.label
                );
            }
        }
        assert!(headings(Section::Appearance).contains(&"Colors"));
        let s = SettingsUi {
            search: "caret".into(),
            ..Default::default()
        };
        assert!(
            visible_items(&s, Section::General)
                .iter()
                .any(|(h, _)| *h == "Caret"),
            "search finds by heading too"
        );
    }
    use crate::keys::{Key, Mods};

    #[test]
    fn related_rows_share_a_heading() {
        for l in [
            "Animations: caret",
            "Caret glide (ms)",
            "Caret trail",
            "Trail length (ms)",
            "Trail opacity",
            "Trail width (fraction of caret height)",
        ] {
            let p = places(l);
            assert!(p.contains(&(Section::Appearance, "Animations")), "{l}");
            assert!(p.contains(&(Section::Editor, "Caret")), "{l}");
        }
        assert!(places("Animations: file tree").contains(&(Section::Files, "File tree")));
        assert!(places("Custom title bar").contains(&(Section::Toolbars, "Title bar")));
    }

    #[test]
    fn settings_history_goes_back_and_forward() {
        let mut s = SettingsUi::default();
        s.go(Section::Appearance, Some("Animations"), 1.0);
        assert_eq!(
            (s.section, s.current, s.jump),
            (Section::Appearance, Some("Animations"), Some("Animations"))
        );
        assert!(s.flash.is_some_and(|f| f == ("Animations", 1.0)));
        s.go(Section::Editor, Some("Caret"), 2.0);
        assert!(s.go_back(3.0));
        assert_eq!(
            (s.section, s.jump),
            (Section::Appearance, Some("Animations"))
        );
        assert!(s.go_back(4.0));
        assert_eq!(s.section, Section::General);
        assert!(!s.go_back(5.0), "nothing before the start");
        assert!(s.go_forward(6.0) && s.go_forward(6.0));
        assert_eq!((s.section, s.current), (Section::Editor, Some("Caret")));
        assert!(!s.go_forward(7.0));
        assert!(s.go_back(8.0));
        s.go(Section::Files, None, 9.0);
        assert!(s.fwd.is_empty(), "a new place drops the forward list");
        assert_eq!(s.current, headings(Section::Files).first().copied());
        assert!(s.flash.is_none(), "a section change does not flash");
        assert!(!s.hold, "nor holds the heading mark against scrolling");
        let n = s.back.len();
        s.go(Section::Files, None, 10.0);
        assert_eq!(s.back.len(), n, "the same place adds no entry");
        s.search = "font".into();
        s.go(Section::Keyboard, None, 11.0);
        assert!(s.search.is_empty() && s.current.is_none());
    }

    #[test]
    fn rows_of_compiled_out_features_are_absent() {
        let has = |label: &str| ITEMS.iter().any(|i| i.label == label);
        assert_eq!(has("Code highlighting"), cfg!(feature = "codehl"));
        assert_eq!(has("Render Mermaid diagrams"), cfg!(feature = "mermaid"));
        assert_eq!(has("Re-render Mermaid diagrams"), cfg!(feature = "mermaid"));
    }

    #[test]
    fn sidebar_layout_defaults_ignores_unknown_and_appends_missing() {
        let all: Vec<_> = SidebarView::ALL.iter().map(|&v| (v, true)).collect();
        assert_eq!(sidebar_layout(&[]), all);
        let l = sidebar_layout(&[
            "outline".into(),
            "bogus".into(),
            "-search".into(),
            "outline".into(),
            "-files".into(),
        ]);
        assert_eq!(
            l[0],
            (SidebarView::Outline, true),
            "first, a repeat is ignored"
        );
        assert_eq!(l[1], (SidebarView::Search, false));
        assert_eq!(l[2], (SidebarView::Files, false), "Files can be hidden");
        assert_eq!(l.len(), all.len(), "the missing views are appended");
        assert!(l[3..].iter().all(|o| o.1));
    }

    #[test]
    fn choosing_a_theme_or_mode_ends_a_pending_theme_migration() {
        let (_d, mut state) = crate::test_support::state_with(&[]);
        state.config.themes_rev = 0;
        apply(&mut state, true);
        assert_eq!(state.config.themes_rev, 0, "startup keeps the retry");
        state.config.theme = iron_sheets_core::config::ThemePref::Dark;
        apply(&mut state, false);
        assert_eq!(state.config.themes_rev, 1);
        state.config.themes_rev = 0;
        state.config.theme_file = "sepia".into();
        apply(&mut state, false);
        assert_eq!(state.config.themes_rev, 1);
    }

    #[test]
    fn start_view_is_the_first_shown_available_view() {
        let (_d, mut state) = crate::test_support::state_with(&[]);
        assert_eq!(state.first_sidebar_view(), SidebarView::Files);
        state.config.sidebar_views = vec!["-files".into(), "-search".into()];
        assert_eq!(state.first_sidebar_view(), SidebarView::Outline);
        state.config.sidebar_views = SidebarView::ALL
            .iter()
            .map(|v| format!("-{}", v.id()))
            .collect();
        assert_eq!(state.first_sidebar_view(), SidebarView::Files, "all hidden");
        #[cfg(feature = "calendar")]
        {
            state.config.sidebar_views = vec!["-files".into(), "calendar".into()];
            state.config.module_calendar = false;
            apply(&mut state, true);
            assert_eq!(state.first_sidebar_view(), SidebarView::Search);
        }
    }

    #[test]
    fn hide_button_turns_the_row_off_and_says_where_to_restore_it() {
        let (_d, mut state) = crate::test_support::state_with(&[]);
        let g = state.config_gen;
        hide_button(&mut state.core_mut(), "    Split button");
        assert!(!state.config.toolbar_mode_split);
        assert!(state.config_gen > g, "saved");
        let msg = &state.status.current().map(|m| m.text.clone());
        assert!(
            msg.as_deref()
                .is_some_and(|m| m.starts_with("Split button hidden") && m.contains("Toolbars")),
            "{msg:?}"
        );
        for label in [
            "Toolbar: back and forward buttons",
            "Toolbar: new tab button",
            "Toolbar: view mode buttons",
            "Toolbar: sync button",
            "    Source button",
            "    Live button",
            "    Split button",
            "    Preview button",
            "Menu bar: sidebar button",
            "Status bar: workspace name",
            "Status bar: note count",
            "Status bar: save state",
            "Status bar: word and character count",
            "Status bar: cursor position",
        ] {
            assert!(
                ITEMS
                    .iter()
                    .any(|it| it.label == label && matches!(it.kind, Kind::Bool(_))),
                "{label:?} is a switch in Settings"
            );
        }
    }

    #[test]
    fn hiding_the_current_sidebar_view_moves_to_the_first_shown_one() {
        let (_d, mut state) = crate::test_support::state_with(&[]);
        state.sidebar_view = SidebarView::Files;
        hide_sidebar_view(&mut state, SidebarView::Files, "Files");
        assert!(sidebar_layout(&state.config.sidebar_views).contains(&(SidebarView::Files, false)));
        assert_eq!(state.sidebar_view, SidebarView::Search);
        state.config.sidebar_views = SidebarView::ALL
            .iter()
            .filter(|&&v| v != SidebarView::Links)
            .map(|v| format!("-{}", v.id()))
            .collect();
        hide_sidebar_view(&mut state, SidebarView::Links, "Links");
        assert!(
            sidebar_layout(&state.config.sidebar_views).contains(&(SidebarView::Links, true)),
            "the last shown view stays"
        );
        assert!(
            state
                .status
                .current()
                .is_some_and(|m| m.text.starts_with("Files hidden"))
        );
    }

    #[test]
    fn sidebar_views_move_and_hide() {
        let mut l: Vec<String> = Vec::new();
        move_sidebar_view(&mut l, SidebarView::Search, -1);
        assert_eq!(sidebar_layout(&l)[0].0, SidebarView::Search);
        move_sidebar_view(&mut l, SidebarView::Search, -1);
        assert_eq!(
            sidebar_layout(&l)[0].0,
            SidebarView::Search,
            "stays at the front"
        );
        move_sidebar_view(&mut l, SidebarView::Search, 1);
        assert_eq!(sidebar_layout(&l)[1].0, SidebarView::Search);
        set_sidebar_view_shown(&mut l, SidebarView::Outline, false);
        assert!(sidebar_layout(&l).contains(&(SidebarView::Outline, false)));
        set_sidebar_view_shown(&mut l, SidebarView::Files, false);
        assert!(sidebar_layout(&l).contains(&(SidebarView::Files, false)));
        set_sidebar_view_shown(&mut l, SidebarView::Files, true);
        set_sidebar_view_shown(&mut l, SidebarView::Outline, true);
        assert!(sidebar_layout(&l).iter().all(|o| o.1));
    }

    #[test]
    fn search_matches_label_help_and_section() {
        assert_eq!(matching_items("zzzz"), 0);
        assert!(matching_items("") >= 18);
        assert!(matching_items("autosave") >= 2);
        assert!(matching_items("Typst") >= 2);
    }

    #[test]
    fn typst_rows_are_on_the_typst_page_too_and_search_lists_each_once() {
        let page: Vec<&str> = visible_items(&SettingsUi::default(), Section::Typst)
            .iter()
            .map(|(_, i)| i.label)
            .collect();
        assert!(page.contains(&"Render math in Markdown"), "{page:?}");
        assert!(page.contains(&"Math syntax"), "{page:?}");
        let s = SettingsUi {
            search: "typst".into(),
            ..Default::default()
        };
        let found: Vec<&str> = visible_items(&s, Section::General)
            .iter()
            .map(|(_, i)| i.label)
            .collect();
        assert!(found.contains(&"Render math in Markdown"), "{found:?}");
        let mut seen = std::collections::HashSet::new();
        assert!(found.iter().all(|l| seen.insert(*l)), "{found:?}");
        let latex = SettingsUi {
            search: "latex".into(),
            ..Default::default()
        };
        assert!(
            visible_items(&latex, Section::General)
                .iter()
                .any(|(_, i)| i.label == "Math syntax")
        );
    }

    #[test]
    fn every_item_has_a_label_and_valid_range() {
        for it in ITEMS {
            assert!(!it.label.is_empty());
            match &it.kind {
                Kind::F32(_, lo, hi) => assert!(lo < hi, "{}", it.label),
                Kind::U32(_, lo, hi) => assert!(lo < hi, "{}", it.label),
                _ => {}
            }
        }
        let mut labels: Vec<_> = ITEMS.iter().map(|i| i.label).collect();
        labels.sort();
        labels.dedup();
        assert_eq!(labels.len(), ITEMS.len(), "duplicate labels");
        for s in Section::ALL {
            if s != Section::Keyboard {
                assert!(ITEMS.iter().any(|i| i.section == s), "{s:?}");
            }
        }
    }

    #[test]
    fn highlight_limit_alone_is_a_change() {
        let a = AppConfig::default();
        let b = AppConfig {
            highlight_limit_kb: a.highlight_limit_kb + 1,
            ..AppConfig::default()
        };
        assert!(Applied::of(&a) != Applied::of(&b));
    }

    #[test]
    fn highlight_limit_applies_when_it_is_the_only_change() {
        let (_dir, mut st) = crate::test_support::state_with(&[("a.md", "x")]);
        apply(&mut st, true);
        let mut ok = false;
        for kb in 100..200u32 {
            st.config.highlight_limit_kb = kb;
            apply(&mut st, false);
            if highlight_limit() == kb as usize * 1024 {
                ok = true;
                break;
            }
        }
        assert!(
            ok,
            "changing only highlight_limit_kb must reach the global limit"
        );
    }

    #[test]
    fn math_syntax_is_an_option_and_applies_live() {
        use std::sync::{Arc, Mutex};
        assert!(ITEMS.iter().any(|i| matches!(i.kind, Kind::MathSyntax)));
        let a = AppConfig::default();
        let b = AppConfig {
            math_syntax: MathSyntax::Latex,
            ..AppConfig::default()
        };
        assert!(Applied::of(&a) != Applied::of(&b));

        struct Rec(Arc<Mutex<MathSyntax>>);
        impl crate::services::MathRenderer for Rec {
            fn math(
                &self,
                _: &str,
                _: bool,
                _: f32,
                _: [u8; 4],
                _: f32,
            ) -> crate::services::MathResult {
                crate::services::MathResult::Unavailable
            }
            fn set_syntax(&self, syntax: MathSyntax) {
                *self.0.lock().unwrap() = syntax;
            }
        }
        let seen = Arc::new(Mutex::new(MathSyntax::Typst));
        let (_dir, mut st) = crate::test_support::state_with(&[("a.md", "x")]);
        st.math = Box::new(Rec(seen.clone()));
        apply(&mut st, true);
        assert_eq!(*seen.lock().unwrap(), MathSyntax::Auto);
        st.config.math_syntax = MathSyntax::Latex;
        apply(&mut st, false);
        assert_eq!(
            *seen.lock().unwrap(),
            MathSyntax::Latex,
            "switching the syntax must reach the renderer without a restart"
        );
        st.config.math_syntax = MathSyntax::Typst;
        apply(&mut st, false);
        assert_eq!(*seen.lock().unwrap(), MathSyntax::Typst);
    }

    #[test]
    fn derived_settings_bump_the_generation_once_and_others_do_not() {
        let (_dir, mut st) = crate::test_support::state_with(&[("a.md", "x")]);
        apply(&mut st, true);
        let g = st.settings_gen;
        apply(&mut st, false);
        assert_eq!(st.settings_gen, g, "nothing changed");
        st.config.status_counts = false;
        st.config.toolbar_new_tab = false;
        apply(&mut st, false);
        assert_eq!(
            st.settings_gen, g,
            "plain bools are read directly, no rebuild"
        );
        for change in [
            |c: &mut AppConfig| c.editor_font = "hack".into(),
            |c: &mut AppConfig| c.preview_font_file = "x.ttf".into(),
            |c: &mut AppConfig| c.preview_same_font = true,
            |c: &mut AppConfig| c.ui_font_size = 15.0,
            |c: &mut AppConfig| {
                c.colors_light.insert("accent".into(), "#112233".into());
            },
        ] {
            let before = st.settings_gen;
            change(&mut st.config);
            apply(&mut st, false);
            assert_eq!(st.settings_gen, before + 1);
            apply(&mut st, false);
            assert_eq!(st.settings_gen, before + 1);
        }
    }

    #[test]
    fn colour_items_match_the_colour_table() {
        let items: Vec<&str> = ITEMS
            .iter()
            .filter_map(|i| {
                if let Kind::Color(k) = i.kind {
                    Some(k)
                } else {
                    None
                }
            })
            .collect();
        let keys: Vec<&str> = crate::theme_model::settings_keys().map(|k| k.key).collect();
        assert_eq!(items, keys);
        for (it, k) in ITEMS
            .iter()
            .filter(|i| matches!(i.kind, Kind::Color(_)))
            .zip(crate::theme_model::settings_keys())
        {
            assert_eq!(it.label, k.label);
        }
        assert!(
            matching_items("status bar") >= 5
                && matching_items("font") >= 5
                && matching_items("colour") >= 10
        );
    }

    #[test]
    fn keyboard_filter_matches_title_id_and_shortcut() {
        let k = Keymap::defaults();
        assert_eq!(keyboard_rows(&k, "").len(), k.entries.len());
        let save = k.index_of("file.save").expect("id");
        assert!(keyboard_rows(&k, "ctrl+s").contains(&save));
        assert!(keyboard_rows(&k, "file.save").contains(&save));
        assert!(keyboard_rows(&k, "zzzz").is_empty());
    }

    #[test]
    fn recording_toggles_and_clears_note() {
        let mut ui = SettingsUi {
            note: "x".into(),
            ..Default::default()
        };
        toggle_recording(&mut ui, 3);
        assert_eq!(ui.recording, Some(3));
        assert!(ui.note.is_empty());
        toggle_recording(&mut ui, 3);
        assert_eq!(ui.recording, None);
    }

    #[test]
    fn unbindable_shortcut_is_rejected_text() {
        assert!(bindable(&Shortcut::new(Mods::NONE, Key::A)).is_err());
    }

    #[test]
    fn exclude_globs_updates_watcher_and_indexer_without_blocking() {
        let (_dir, mut st) =
            crate::test_support::state_with(&[("keep.md", "ok"), ("drafts/skip.md", "no")]);
        let gen0 = st.runtime_gen;
        apply(&mut st, true);
        st.config.exclude_globs = vec!["drafts".into()];
        apply(&mut st, false);
        assert_eq!(st.runtime_gen, gen0, "tree and watcher stay alive in place");
        assert!(st.indexer.wait_idle(std::time::Duration::from_secs(10)));
        let idx = st.indexer.index();
        let g = idx.read();
        assert!(g.by_path(&st.vault_path("keep.md")).is_some());
        assert!(
            g.by_path(&st.vault_path("drafts/skip.md")).is_none(),
            "excluded file dropped from index"
        );
    }

    #[test]
    fn exclude_globs_updates_tree_cache_config_hash_and_persists_cosmetic_edits() {
        let (_dir, mut st) =
            crate::test_support::state_with(&[("keep.md", "ok"), ("drafts/skip.md", "no")]);
        apply(&mut st, true);
        st.tree.wait_idle();
        st.flush_tree_cache();
        let cache_file = st.store.tree_cache_file(&st.workspace.name);
        assert!(cache_file.exists());

        let ws_name = std::mem::take(&mut st.workspace.name);
        let (_, snap0) = {
            let mut probe = iron_sheets_core::tree::TreeModel::new(
                st.workspace.roots.clone(),
                st.config.show_hidden_files,
            );
            probe.set_expanded(&st.workspace.roots[0], true);
            probe.set_filter_sig(crate::state::globs_sig(&st.config.exclude_globs));
            probe.rows();
            probe.cache_snapshot().expect("baseline snap")
        };
        st.config.exclude_globs = vec!["drafts".into()];
        apply(&mut st, false);
        st.tree.wait_idle();
        let (_, snap1) = st.tree.cache_snapshot().expect("updated snap");
        assert_ne!(
            snap1.config_hash(),
            snap0.config_hash(),
            "apply must update tree cache config_hash"
        );

        st.workspace.name = ws_name;
        st.flush_tree_cache();
        st.config.exclude_globs = vec!["drafts".into(), "# cosmetic".into()];
        apply(&mut st, false);
        st.wait_persist_idle();
        assert!(
            st.tree.cache_snapshot().is_none(),
            "cosmetic edit flushed asynchronously"
        );

        let mut fresh_new = iron_sheets_core::tree::TreeModel::new(
            st.workspace.roots.clone(),
            st.config.show_hidden_files,
        );
        fresh_new.set_filter(
            st.config.show_other_files,
            ExcludeSet::new(&st.config.exclude_globs),
        );
        fresh_new.set_filter_sig(crate::state::globs_sig(&st.config.exclude_globs));
        fresh_new.set_expanded(&st.workspace.roots[0], true);
        assert_eq!(
            fresh_new.seed_from_cache(&cache_file),
            1,
            "persisted cache matches updated filter_sig"
        );

        let mut fresh_old = iron_sheets_core::tree::TreeModel::new(
            st.workspace.roots.clone(),
            st.config.show_hidden_files,
        );
        fresh_old.set_filter(st.config.show_other_files, ExcludeSet::new(&["drafts"]));
        fresh_old.set_filter_sig(crate::state::globs_sig(&["drafts".into()]));
        fresh_old.set_expanded(&st.workspace.roots[0], true);
        assert_eq!(
            fresh_old.seed_from_cache(&cache_file),
            0,
            "old filter_sig no longer matches persisted cache"
        );
    }
}
