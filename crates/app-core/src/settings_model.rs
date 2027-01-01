use crate::command::all_commands;
use crate::i18n::{fill, tr};
use crate::keymap::{Captured, Keymap};
use crate::keys::{Shortcut, bindable, format_shortcut, shortcut_label};
use crate::state::{AppState, CoreMut, SidebarView};
pub use iron_sheets_core::config::SymbolInsertMode as InsertMode;
use iron_sheets_core::config::{AppConfig, ChoiceId, MathSyntax, SyncAlign};
use iron_sheets_core::glob::ExcludeSet;
use iron_sheets_core::overrides::workspace_key;
use iron_sheets_core::workspace::Workspace;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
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
            Section::Typst => crate::tr_noop!("Math & Typst"),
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
    WsLines(fn(&mut Workspace) -> &mut Vec<String>, Option<PathKind>),
    WsText(fn(&mut Workspace) -> &mut String),
    #[cfg(feature = "git")]
    GitRepos,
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
    NewtabQuote,
    NewtabImage,
    NewtabButtons,
    AppLinks,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum PathKind {
    File,
    Folder,
    FileOrFolder,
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
    ("lilex", crate::tr_noop!("Lilex (ligatures)")),
    ("hack", "Hack"),
    ("sans", crate::tr_noop!("Ubuntu (sans-serif)")),
];
pub const PREVIEW_FONTS: &[(&str, &str)] = &[
    ("lilex", crate::tr_noop!("Lilex (ligatures)")),
    ("sans", crate::tr_noop!("Ubuntu (sans-serif)")),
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

#[cfg(feature = "d2")]
pub const D2_LAYOUTS: &[(&str, &str)] = &[("", "ELK"), ("dagre", "dagre"), ("tala", "TALA")];

#[cfg(feature = "d2")]
pub const D2_THEMES: &[(&str, &str)] = &[
    ("", crate::tr_noop!("D2 default")),
    ("0", "Neutral Default"),
    ("1", "Neutral Grey"),
    ("3", "Flagship Terrastruct"),
    ("4", "Cool Classics"),
    ("5", "Mixed Berry Blue"),
    ("6", "Grape Soda"),
    ("7", "Aubergine"),
    ("8", "Colorblind Clear"),
    ("100", "Vanilla Nitro Cola"),
    ("101", "Orange Creamsicle"),
    ("102", "Shirley Temple"),
    ("103", "Earth Tones"),
    ("104", "Everglade Green"),
    ("105", "Buttered Toast"),
    ("300", "Terminal"),
    ("301", "Terminal Grayscale"),
    ("302", "Origami"),
    ("303", "C4"),
    ("200", "Dark Mauve"),
    ("201", "Dark Flagship Terrastruct"),
];

#[cfg(feature = "d2")]
pub const D2_DARK_THEMES: &[(&str, &str)] = &[
    ("", crate::tr_noop!("Dark Mauve (default)")),
    ("201", "Dark Flagship Terrastruct"),
    ("0", "Neutral Default"),
    ("1", "Neutral Grey"),
    ("3", "Flagship Terrastruct"),
    ("4", "Cool Classics"),
    ("5", "Mixed Berry Blue"),
    ("6", "Grape Soda"),
    ("7", "Aubergine"),
    ("8", "Colorblind Clear"),
    ("100", "Vanilla Nitro Cola"),
    ("101", "Orange Creamsicle"),
    ("102", "Shirley Temple"),
    ("103", "Earth Tones"),
    ("104", "Everglade Green"),
    ("105", "Buttered Toast"),
    ("300", "Terminal"),
    ("301", "Terminal Grayscale"),
    ("302", "Origami"),
    ("303", "C4"),
];

#[cfg(feature = "d2")]
pub const D2_PROGRAM_USES: &[(&str, &str)] = &[
    ("", crate::tr_noop!("Never")),
    (
        "unsupported",
        crate::tr_noop!("Only for diagrams the built-in version cannot read"),
    ),
    ("always", crate::tr_noop!("Always")),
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

pub const TREE_HOVER_LINK: &[(&str, &str)] = &[
    ("", crate::tr_noop!("Editor and preview")),
    ("source", crate::tr_noop!("Editor")),
    ("preview", crate::tr_noop!("Preview")),
    ("off", crate::tr_noop!("Off")),
];

pub const DROP_EXTERNAL: &[(&str, &str)] = &[
    ("", crate::tr_noop!("Ask")),
    ("copy", crate::tr_noop!("Copy into the attachment location")),
    ("link", crate::tr_noop!("Link the original file")),
];

pub const NAME_CONFLICT: &[(&str, &str)] = &[
    ("", crate::tr_noop!("Ask")),
    ("keep", crate::tr_noop!("Keep both")),
    ("replace", crate::tr_noop!("Replace")),
    ("rename", crate::tr_noop!("Rename")),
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
    ("bottom", crate::tr_noop!("Bottom of viewport")),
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

pub const WEEK_STARTS: &[(&str, &str)] = &[
    ("", crate::tr_noop!("Follow the calendar language")),
    ("monday", crate::tr_noop!("Monday")),
    ("sunday", crate::tr_noop!("Sunday")),
];

pub const CALENDAR_LANGUAGES: &[(&str, &str)] = &[
    ("", crate::tr_noop!("Follow the app language")),
    ("en", "English"),
    ("de", "Deutsch"),
];

pub const UNTITLED_VIEWS: &[(&str, &str)] = &[
    ("live", crate::tr_noop!("Live")),
    ("source", crate::tr_noop!("Source")),
    ("split", crate::tr_noop!("Split")),
];

pub const UNTITLED_UNITS: &[(&str, &str)] = &[
    ("starts", crate::tr_noop!("App starts")),
    ("days", crate::tr_noop!("Days")),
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

pub const MORE: &str = "\u{1}more";

pub static LAYOUT: &[(Section, &[Heading])] = &[
    (
        S::General,
        &[
            (
                crate::tr_noop!("Startup & session"),
                &[
                    "Restore session",
                    "Default view mode",
                    "View for untitled notes",
                    "Ask about unused untitled notes after",
                    "    Counted in",
                ],
            ),
            (
                crate::tr_noop!("Saving"),
                &[
                    "Autosave",
                    "Autosave delay (ms)",
                    "Confirm before moving to trash",
                    "Confirm before adding a dropped folder",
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
                    "Mouse back/forward buttons",
                    "iron-sheets links",
                ],
            ),
            (crate::tr_noop!("Updates"), &["Automatic updates"]),
            (
                crate::tr_noop!("Import & export"),
                &["Export settings", "Import settings"],
            ),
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
                    MORE,
                    "    Professional theme",
                    "    Use default fonts and sizes",
                    "    Ignore colour overrides, themes and snippets",
                    "    Hide the caret trail",
                    "    Hide the performance overlay",
                    "    Hide new-tab images and quotes",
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
                    "High contrast",
                    MORE,
                    "Editor background",
                    "Editor text",
                    "Link colour",
                    "Virtual link colour",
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
                    "Follow the system's animation setting",
                    "Animation speed",
                    MORE,
                    "Animations: menus",
                    "Animations: sidebar slide",
                    "Animations: file tree",
                    "Animations: zoom",
                    "Pulse search hits when jumping",
                ],
            ),
            (
                crate::tr_noop!("New-tab page"),
                &[
                    "New-tab buttons",
                    "Recent notes in an empty tab",
                    "Show 'Open random note'",
                    MORE,
                    "New-tab quotes",
                    "Quotes file",
                    "    New-tab quote",
                    "New-tab background images",
                    "    New-tab background image",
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
                    "Show line numbers",
                    "Indent guides",
                    "Minimap",
                    "    Minimap width",
                    "    Minimap zoom",
                    "    Render characters as blocks",
                    MORE,
                    "Code block background in Source view",
                    "End space (fraction of viewport)",
                    "Top space (fraction of viewport)",
                    "Line spacing",
                    "    Heading line spacing",
                    "    List line spacing",
                    "    Wrapped lines use the same spacing",
                    "    Wrapped line spacing",
                ],
            ),
            (
                crate::tr_noop!("Typing"),
                &[
                    "Tab width",
                    "Insert spaces for Tab",
                    "Auto-close brackets and quotes",
                    MORE,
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
                    MORE,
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
                &["Editable embed depth", "Show embeds in Source"],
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
                ],
            ),
            (
                crate::tr_noop!("Embeds & hover"),
                &[
                    "Embeds",
                    "Page preview on hover",
                    "Trust remote content",
                    MORE,
                    "Typst embeds show",
                    "Maximum embed depth",
                    "Maximum embed height (rows)",
                    "Page embed width (% of pane)",
                    "Default page embed height (px, 0 = natural)",
                    "Trusted folders",
                ],
            ),
            (
                crate::tr_noop!("Diagrams"),
                &["Render Mermaid diagrams", "Re-render diagrams"],
            ),
            (
                crate::tr_noop!("D2 diagrams"),
                &[
                    "Render D2 diagrams",
                    "Autoplay D2 animations",
                    "D2 animation speed",
                    "D2 layout engine",
                    "D2 theme (light)",
                    "D2 theme (dark)",
                    "Hand-drawn D2 diagrams",
                    MORE,
                    "D2 program",
                    "D2 program file",
                ],
            ),
        ],
    ),
    (
        S::Toolbars,
        &[
            (
                crate::tr_noop!("Tab bar"),
                &[
                    "View mode buttons",
                    "    Source button",
                    "    Live button",
                    "    Split button",
                    "    Preview button",
                    MORE,
                    "Cycling skips hidden view modes",
                    "Sync button",
                    "New tab button",
                    "Back and forward buttons",
                    "Sidebar button",
                ],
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
                    "Reveal the opened note in the file tree",
                    "Hide files hidden by the OS",
                    "Show non-note files",
                    "Exclude patterns",
                    MORE,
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
                    "Highlight the target of a hovered link in the tree",
                    "List notes in folder tooltips",
                    "Hide extensions in file tree",
                    "Ellipsis position (%)",
                    "Folder indent (px)",
                ],
            ),
            (crate::tr_noop!("Links"), &["Update links on rename"]),
            (
                crate::tr_noop!("Attachments"),
                &[
                    "Attachment location",
                    "Attachment subfolder name",
                    "Attachment specific folder",
                    "Files dropped into a note from outside the workspace",
                ],
            ),
        ],
    ),
    (
        S::Typst,
        &[
            (
                crate::tr_noop!("Math"),
                &[
                    "Render math in Markdown",
                    "Math syntax",
                    "Fallback math syntax for empty blocks",
                    "Lenient inline math",
                    MORE,
                    "Label display math with its syntax",
                    "Label inline math with its syntax",
                    "Syntax labels only in Auto mode",
                    "Syntax labels in the source view too",
                ],
            ),
            (
                crate::tr_noop!("Typst"),
                &[
                    "Markdown preview engine",
                    "Symbol panel insert mode",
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
                    MORE,
                    "    Ligatures in code",
                    "    Ligatures in preview",
                ],
            ),
            (crate::tr_noop!("Code highlighting"), &["Code highlighting"]),
            (crate::tr_noop!("Kanban boards"), &["Kanban boards"]),
            (
                crate::tr_noop!("Git"),
                &[
                    "Git integration",
                    MORE,
                    "    Git author name",
                    "    Git author email",
                    "    Author name in this workspace",
                    "    Author email in this workspace",
                    "    Repositories in the Git panel",
                    "    Look for repositories only in these folders",
                    "    Never look for repositories in these folders",
                ],
            ),
            (
                crate::tr_noop!("Calendar"),
                &[
                    "Calendar",
                    MORE,
                    "    Daily notes folder",
                    "    Daily notes workspace folder",
                    "    Daily note name",
                    "    Daily note template",
                    "    Calendar language",
                    "    First day of the week",
                    "    Daily notes in subfolders",
                ],
            ),
            (
                crate::tr_noop!("Spell check"),
                &[
                    "Spell check",
                    MORE,
                    "    Check spelling inside quotation marks",
                    "    Check spelling in quote callouts",
                    "    Check partly formatted words whole",
                    "    Dictionary folders",
                    "    Spell check languages",
                    "    Download dictionaries",
                    "    Personal word list",
                ],
            ),
            (
                crate::tr_noop!("Graph view"),
                &[
                    "Graph view",
                    MORE,
                    "Graph colour groups",
                    "Graph: show orphans",
                    "Graph: attachments and missing notes",
                    "Graph: colour by tag",
                    "Graph: tag gravity",
                    "Graph: always animate",
                ],
            ),
            (
                crate::tr_noop!("Virtual links"),
                &[
                    crate::tr_noop!("Virtual links"),
                    MORE,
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
                crate::tr_noop!("Collaboration"),
                &[
                    "Live collaboration",
                    MORE,
                    "Name shown to collaborators",
                    "Your caret colour",
                    "Animate other people's carets",
                    "Show other people's carets in the preview",
                    "Mark other people's carets on the scroll bar",
                    "When a host stops sharing",
                ],
            ),
            (
                crate::tr_noop!("Terminal"),
                &["Terminal", MORE, "Terminal shell"],
            ),
            (
                crate::tr_noop!("Browser tabs"),
                &[
                    "Browser tabs",
                    MORE,
                    "Open web links in a browser tab",
                    "Search engine",
                    "    Custom search address",
                ],
            ),
            (
                crate::tr_noop!("Other file types"),
                &[
                    "Excalidraw drawings",
                    "PDF viewer",
                    "Office documents and tables",
                    "SVG pictures",
                ],
            ),
        ],
    ),
    #[cfg(feature = "plugins")]
    (
        S::Plugins,
        &[(
            crate::tr_noop!("Plugins"),
            &[
                "Plugins",
                "Confirm before replacing a plugin",
                "Installed plugins",
            ],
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
        crate::tr_noop!("Built-in theme or a file from the themes folder; each has light and dark"),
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
        crate::tr_noop!("Colour files from the snippets folder, laid over the theme by name"),
        false,
        Kind::Snippets,
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Professional mode"),
        crate::tr_noop!(
            "Light theme, default fonts, no caret trail or new-tab extras; adjustable below"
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
        crate::tr_noop!("    Use default fonts and sizes"),
        crate::tr_noop!("Professional mode uses the default fonts and font sizes"),
        false,
        Kind::Bool(|c| &mut c.pro_fonts),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("    Ignore colour overrides, themes and snippets"),
        crate::tr_noop!("Professional mode ignores your colours, theme file and snippets"),
        false,
        Kind::Bool(|c| &mut c.pro_colors),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("    Hide the caret trail"),
        crate::tr_noop!("Professional mode turns the caret trail off"),
        false,
        Kind::Bool(|c| &mut c.pro_effects),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("    Hide the performance overlay"),
        crate::tr_noop!("Professional mode hides the F12 performance overlay"),
        false,
        Kind::Bool(|c| &mut c.pro_overlay),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("    Hide new-tab images and quotes"),
        crate::tr_noop!("Professional mode hides the new-tab background image and quote"),
        false,
        Kind::Bool(|c| &mut c.pro_newtab),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("High contrast"),
        crate::tr_noop!(
            "Stronger text and border colours; always on while Windows uses a contrast theme"
        ),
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
        crate::tr_noop!("Confirm before adding a dropped folder"),
        crate::tr_noop!("Ask before a folder dropped on the window becomes a workspace folder"),
        false,
        Kind::Bool(|c| &mut c.confirm_drop_folder),
    ),
    item(
        S::General,
        crate::tr_noop!("Keep the tab of a deleted note"),
        crate::tr_noop!("A deleted note's tab stays open and shows the new-tab page"),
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
        crate::tr_noop!("View for untitled notes"),
        crate::tr_noop!("View for new untitled notes while the default is Preview"),
        false,
        Kind::Choice(|c| &mut c.untitled_view, UNTITLED_VIEWS),
    ),
    item(
        S::General,
        crate::tr_noop!("Ask about unused untitled notes after"),
        crate::tr_noop!(
            "Offers to move untitled notes to the trash that were not opened or changed for so long; 0 = never"
        ),
        false,
        Kind::U32(|c| &mut c.untitled_keep, 0, 10_000),
    ),
    item(
        S::General,
        crate::tr_noop!("    Counted in"),
        crate::tr_noop!("Count app starts or days since an untitled note was last used"),
        false,
        Kind::Choice(|c| &mut c.untitled_keep_unit, UNTITLED_UNITS),
    ),
    #[cfg(feature = "updater")]
    item(
        S::General,
        crate::tr_noop!("Automatic updates"),
        crate::tr_noop!("Check GitHub for a new release once a day"),
        false,
        Kind::Choice(|c| &mut c.update_mode, UPDATE_MODES),
    ),
    item(
        S::General,
        crate::tr_noop!("Split view: a mode for each half"),
        crate::tr_noop!("Choose Source, Live or Preview per half; off: Source | Preview"),
        false,
        Kind::Bool(|c| &mut c.split_each_half),
    ),
    item(
        S::General,
        crate::tr_noop!("Unfocused panes keep their view mode"),
        crate::tr_noop!("Off: unfocused panes show only the preview"),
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
        crate::tr_noop!("Which point stays aligned in split view: top, caret line or bottom"),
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
        S::Extensions,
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
        S::Extensions,
        crate::tr_noop!("Open web links in a browser tab"),
        crate::tr_noop!("Off: the system browser. On: a browser tab in its own window"),
        false,
        Kind::Bool(|c| &mut c.web_links_in_tab),
    ),
    #[cfg(feature = "webview")]
    item(
        S::Extensions,
        crate::tr_noop!("Search engine"),
        crate::tr_noop!("Searches address-bar text in a browser tab that is not a web address"),
        false,
        Kind::Choice(|c| &mut c.web_search, SEARCH_ENGINES),
    ),
    #[cfg(feature = "webview")]
    item(
        S::Extensions,
        crate::tr_noop!("    Custom search address"),
        crate::tr_noop!(
            "For Custom: %s stands for the search words, e.g. https://example.org/search?q=%s"
        ),
        false,
        Kind::Text(|c| &mut c.web_search_url),
    ),
    item(
        S::General,
        crate::tr_noop!("Export settings"),
        crate::tr_noop!(
            "Save your settings, shortcuts and this workspace's settings to a JSON file"
        ),
        false,
        Kind::Action(crate::tr_noop!("Export settings..."), || {
            crate::command::Command::ExportSettings
        }),
    ),
    item(
        S::General,
        crate::tr_noop!("Import settings"),
        crate::tr_noop!("Replace your settings with an exported file or a config.json"),
        false,
        Kind::Action(crate::tr_noop!("Import settings..."), || {
            crate::command::Command::ImportSettings
        }),
    ),
    item(
        S::General,
        crate::tr_noop!("iron-sheets links"),
        crate::tr_noop!("Let the system open iron-sheets:// links in this program"),
        false,
        Kind::AppLinks,
    ),
    #[cfg(feature = "collab")]
    item(
        S::Extensions,
        crate::tr_noop!("Name shown to collaborators"),
        crate::tr_noop!("Shown at your caret in shared notes; empty = Guest and a short id"),
        false,
        Kind::Text(|c| &mut c.collab_name),
    ),
    #[cfg(feature = "collab")]
    item(
        S::Extensions,
        crate::tr_noop!("Your caret colour"),
        crate::tr_noop!("Colour of your caret and name in shared notes; empty = picked for you"),
        false,
        Kind::Rgb(|c| &mut c.collab_color),
    ),
    #[cfg(feature = "collab")]
    item(
        S::Extensions,
        crate::tr_noop!("Animate other people's carets"),
        crate::tr_noop!("Off: other people's carets do not animate"),
        false,
        Kind::Bool(|c| &mut c.collab_caret_anim),
    ),
    #[cfg(feature = "collab")]
    item(
        S::Extensions,
        crate::tr_noop!("Show other people's carets in the preview"),
        crate::tr_noop!("Also draw other people's carets in the Markdown preview"),
        false,
        Kind::Bool(|c| &mut c.collab_preview_carets),
    ),
    #[cfg(feature = "collab")]
    item(
        S::Extensions,
        crate::tr_noop!("Mark other people's carets on the scroll bar"),
        crate::tr_noop!("Mark other people's carets on the editor's scroll bar"),
        false,
        Kind::Bool(|c| &mut c.collab_scrollbar_marks),
    ),
    #[cfg(feature = "collab")]
    item(
        S::Extensions,
        crate::tr_noop!("When a host stops sharing"),
        crate::tr_noop!("What happens to your copy when someone stops sharing with you"),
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
        crate::tr_noop!("New-tab quotes, one per line, optional ' - author'; empty = built-in"),
        false,
        Kind::Path(|c| &mut c.newtab_quotes_file, PathKind::File),
    ),
    #[cfg(feature = "quotes")]
    item(
        S::Appearance,
        crate::tr_noop!("    New-tab quote"),
        crate::tr_noop!("Random: one per tab; a chosen quote shows on every new tab"),
        false,
        Kind::NewtabQuote,
    ),
    item(
        S::Appearance,
        crate::tr_noop!("New-tab background images"),
        crate::tr_noop!("Dimmed images behind an empty tab, one picked at random per tab"),
        false,
        Kind::Lines(|c| &mut c.newtab_images, Some(PathKind::FileOrFolder)),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("    New-tab background image"),
        crate::tr_noop!("Random: one per tab; a chosen image shows on every new tab"),
        false,
        Kind::NewtabImage,
    ),
    item(
        S::Appearance,
        crate::tr_noop!("New-tab buttons"),
        crate::tr_noop!("Buttons on an empty tab; the arrows or dragging reorder them"),
        false,
        Kind::NewtabButtons,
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
        crate::tr_noop!("Recent notes in an empty tab"),
        crate::tr_noop!("How many recently opened notes an empty tab lists; 0 hides the list"),
        false,
        Kind::U32(|c| &mut c.newtab_recent, 0, 50),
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
        crate::tr_noop!("Follow the system's animation setting"),
        crate::tr_noop!(
            "With animation effects turned off in Windows, show no animations here either"
        ),
        false,
        Kind::Bool(|c| &mut c.follow_system_animations),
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
        S::Editor,
        crate::tr_noop!("Animations: caret"),
        crate::tr_noop!("The text caret gliding to its new place and fading as it blinks"),
        false,
        Kind::Bool(|c| &mut c.anim_caret),
    ),
    item(
        S::Appearance,
        crate::tr_noop!("Pulse search hits when jumping"),
        crate::tr_noop!("A search hit you jump to pulses briefly"),
        false,
        Kind::Bool(|c| &mut c.anim_search_hit),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Caret glide (ms)"),
        crate::tr_noop!("How long the caret glides to its new place (scaled by Animation speed)"),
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
        crate::tr_noop!("How long the trail lags behind the caret (0 = no trail)"),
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
        crate::tr_noop!("The menu bar becomes the title bar, without the system frame"),
        true,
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
        crate::tr_noop!("View mode buttons"),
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
        crate::tr_noop!("Cycling skips hidden view modes"),
        crate::tr_noop!("Cycle view mode skips modes whose button is turned off"),
        false,
        Kind::Bool(|c| &mut c.cycle_skips_hidden),
    ),
    item(
        S::Toolbars,
        crate::tr_noop!("Sync button"),
        crate::tr_noop!("Synchronized scrolling; the View menu and the palette stay"),
        false,
        Kind::Bool(|c| &mut c.toolbar_sync_button),
    ),
    item(
        S::Toolbars,
        crate::tr_noop!("Sidebar views"),
        crate::tr_noop!("Order and visibility of sidebar views; hidden ones stay in the palette"),
        false,
        Kind::SidebarViews,
    ),
    item(
        S::Toolbars,
        crate::tr_noop!("New tab button"),
        crate::tr_noop!("The + next to the tabs; Ctrl+T stays"),
        false,
        Kind::Bool(|c| &mut c.toolbar_new_tab),
    ),
    item(
        S::Toolbars,
        crate::tr_noop!("Back and forward buttons"),
        crate::tr_noop!("The arrows left of the tabs; Alt+Left and Alt+Right stay"),
        false,
        Kind::Bool(|c| &mut c.toolbar_nav_buttons),
    ),
    item(
        S::Toolbars,
        crate::tr_noop!("Sidebar button"),
        crate::tr_noop!("Sidebar toggle left of Back and Forward; Ctrl+B still works"),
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
        crate::tr_noop!("Line spacing"),
        crate::tr_noop!("Line height as a multiple of the font's, in editor and preview"),
        false,
        Kind::F32(|c| &mut c.line_spacing, 0.5, 3.0),
    ),
    item(
        S::Editor,
        crate::tr_noop!("    Heading line spacing"),
        crate::tr_noop!("Multiplies the line spacing on heading lines"),
        false,
        Kind::F32(|c| &mut c.heading_spacing, 0.5, 3.0),
    ),
    item(
        S::Editor,
        crate::tr_noop!("    List line spacing"),
        crate::tr_noop!("Multiplies the line spacing on bullet, numbered and task list lines"),
        false,
        Kind::F32(|c| &mut c.list_spacing, 0.5, 3.0),
    ),
    item(
        S::Editor,
        crate::tr_noop!("    Wrapped lines use the same spacing"),
        crate::tr_noop!("Rows of a wrapped line are as far apart as separate lines"),
        false,
        Kind::Bool(|c| &mut c.wrap_same_spacing),
    ),
    item(
        S::Editor,
        crate::tr_noop!("    Wrapped line spacing"),
        crate::tr_noop!("Row height inside a wrapped line (at most the line spacing)"),
        false,
        Kind::F32(|c| &mut c.wrap_line_spacing, 0.5, 3.0),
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
        crate::tr_noop!("Optional TTF or OTF file used instead, also for bold and italic"),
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
        crate::tr_noop!("Wrap the editor in a centred 900 px column"),
        false,
        Kind::Bool(|c| &mut c.editor_readable_width),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Code block background in Source view"),
        crate::tr_noop!("Whole line fills the row behind code blocks, as in Live"),
        false,
        Kind::Choice(|c| &mut c.source_code_bg, SOURCE_CODE_BG),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Tab width"),
        crate::tr_noop!("Spaces per indent level; a tab character is drawn this wide"),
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
        crate::tr_noop!("Thin vertical lines at each indent level in Source and Live"),
        false,
        Kind::Bool(|c| &mut c.indent_guides),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Minimap"),
        crate::tr_noop!("Overview of the note at the editor's right edge; click or drag to scroll"),
        false,
        Kind::Bool(|c| &mut c.minimap),
    ),
    item(
        S::Editor,
        crate::tr_noop!("    Minimap width"),
        crate::tr_noop!("Width of the minimap in points"),
        false,
        Kind::F32(|c| &mut c.minimap_width, 40.0, 200.0),
    ),
    item(
        S::Editor,
        crate::tr_noop!("    Minimap zoom"),
        crate::tr_noop!("Size of minimap rows: 1 = lines 2 points high, characters 1 point wide"),
        false,
        Kind::F32(|c| &mut c.minimap_zoom, 0.5, 4.0),
    ),
    item(
        S::Editor,
        crate::tr_noop!("    Render characters as blocks"),
        crate::tr_noop!("On: a block per word in its colour. Off: a bar per line"),
        false,
        Kind::Bool(|c| &mut c.minimap_blocks),
    ),
    item(
        S::Editor,
        crate::tr_noop!("End space (fraction of viewport)"),
        crate::tr_noop!("Scroll space below the last line, as a viewport fraction (0 = off)"),
        false,
        Kind::F32(|c| &mut c.end_space, 0.0, 0.9),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Top space (fraction of viewport)"),
        crate::tr_noop!("Scroll space above the first line, as a viewport fraction (0 = off)"),
        false,
        Kind::F32(|c| &mut c.top_space, 0.0, 0.9),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Typewriter mode"),
        crate::tr_noop!("Keep the caret line at a fixed height while typing"),
        false,
        Kind::Bool(|c| &mut c.typewriter),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Typewriter caret height (fraction of viewport)"),
        crate::tr_noop!("Caret height from 0.1 (top) to 0.9 (bottom); 0.5 is centred"),
        false,
        Kind::F32(|c| &mut c.typewriter_height, 0.1, 0.9),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Editable embed depth"),
        crate::tr_noop!("![[Note]] embeds are editable down to this depth; 0 = read-only"),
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
            "Undo works after a restart unless another program changed the note; off deletes it"
        ),
        false,
        Kind::Bool(|c| &mut c.keep_undo_history),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Clear undo histories"),
        crate::tr_noop!(
            "Deletes stored undo histories, open notes' undo steps and the file change list"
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
        crate::tr_noop!("Open completion when typing [[ or #; Ctrl+Space always opens it"),
        false,
        Kind::Bool(|c| &mut c.completion_on_type),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Arrow keys navigate completion popup"),
        crate::tr_noop!("Up/Down pick a completion; off, they move the caret"),
        false,
        Kind::Bool(|c| &mut c.completion_arrow_keys),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Math autocomplete"),
        crate::tr_noop!(
            "Complete Typst symbols or LaTeX commands inside $...$; Tab or Enter accepts"
        ),
        false,
        Kind::Bool(|c| &mut c.math_autocomplete),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Middle-click pastes the selection"),
        crate::tr_noop!("Linux: a middle click pastes the primary selection; off: nothing"),
        false,
        Kind::Bool(|c| &mut c.middle_click_paste),
    ),
    item(
        S::Editor,
        crate::tr_noop!("Double-click on a table opens its source"),
        crate::tr_noop!("Live: double-click a table cell to show the table's Markdown"),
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
        crate::tr_noop!("Big notes: highlight around the viewport only; off: plain text"),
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
        crate::tr_noop!("Draw the editor caret in the preview too"),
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
            "A single newline is a line break (Obsidian); off joins lines (CommonMark)"
        ),
        false,
        Kind::Bool(|c| &mut c.preview_soft_breaks),
    ),
    item(
        S::Preview,
        crate::tr_noop!("Embeds"),
        crate::tr_noop!("How ![[note]] shows: inline, collapsed to its title, or as a link"),
        false,
        Kind::Choice(|c| &mut c.embed_mode, EMBED_MODES),
    ),
    item(
        S::Preview,
        crate::tr_noop!("Page preview on hover"),
        crate::tr_noop!("Show a hovered note link in a popup: with Ctrl, always or never"),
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
        crate::tr_noop!("![[Note]] embeds show at most this many rows"),
        false,
        Kind::U32(|c| &mut c.embed_max_rows, 4, 400),
    ),
    #[cfg(feature = "pdf-view")]
    item(
        S::Preview,
        crate::tr_noop!("Page embed width (% of pane)"),
        crate::tr_noop!("Maximum width of embedded PDF and Typst pages"),
        false,
        Kind::U32(|c| &mut c.page_embed_width, 10, 100),
    ),
    #[cfg(feature = "pdf-view")]
    item(
        S::Preview,
        crate::tr_noop!("Default page embed height (px, 0 = natural)"),
        crate::tr_noop!("Height of PDF and Typst pages without a size; 0 = their own"),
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
        crate::tr_noop!("Optional TTF or OTF file used instead, also for bold and italic"),
        false,
        Kind::Path(|c| &mut c.preview_font_file, PathKind::File),
    ),
    item(
        S::Preview,
        crate::tr_noop!("Trust remote content"),
        crate::tr_noop!(
            "Embedded pages (iframes, videos) and images from the internet load without asking"
        ),
        false,
        Kind::Bool(|c| &mut c.trust_remote),
    ),
    item(
        S::Preview,
        crate::tr_noop!("Trusted folders"),
        crate::tr_noop!(
            "Embedded pages and images from the internet in notes in these folders load without asking"
        ),
        false,
        Kind::Lines(|c| &mut c.trusted_folders, Some(PathKind::Folder)),
    ),
    item(
        S::Typst,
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
        crate::tr_noop!("Re-render diagrams"),
        crate::tr_noop!(
            "Redraw Mermaid/D2 after a typing pause or on save; errors keep the last picture"
        ),
        false,
        Kind::Choice(|c| &mut c.mermaid_render, MERMAID_RENDER),
    ),
    #[cfg(feature = "d2")]
    item(
        S::Preview,
        crate::tr_noop!("Render D2 diagrams"),
        crate::tr_noop!("```d2 blocks as images; off shows the code"),
        false,
        Kind::Bool(|c| &mut c.render_d2),
    ),
    #[cfg(feature = "d2")]
    item(
        S::Preview,
        crate::tr_noop!("Autoplay D2 animations"),
        crate::tr_noop!("Off: a diagram moves only after you press its play button"),
        false,
        Kind::Bool(|c| &mut c.d2_autoplay),
    ),
    #[cfg(feature = "d2")]
    item(
        S::Preview,
        crate::tr_noop!("D2 animation speed"),
        crate::tr_noop!(
            "2 = twice as fast, 0.5 = half as fast; exported files keep the speed of the diagram"
        ),
        false,
        Kind::F32(|c| &mut c.d2_speed, 0.1, 5.0),
    ),
    #[cfg(feature = "d2")]
    item(
        S::Preview,
        crate::tr_noop!("D2 layout engine"),
        crate::tr_noop!("For diagrams that name none; TALA is slow on big diagrams"),
        false,
        Kind::Choice(|c| &mut c.d2_layout, D2_LAYOUTS),
    ),
    #[cfg(feature = "d2")]
    item(
        S::Preview,
        crate::tr_noop!("D2 theme (light)"),
        crate::tr_noop!("For diagrams that name none"),
        false,
        Kind::Choice(|c| &mut c.d2_theme, D2_THEMES),
    ),
    #[cfg(feature = "d2")]
    item(
        S::Preview,
        crate::tr_noop!("D2 theme (dark)"),
        crate::tr_noop!("For diagrams that name none, while the app is dark"),
        false,
        Kind::Choice(|c| &mut c.d2_dark_theme, D2_DARK_THEMES),
    ),
    #[cfg(feature = "d2")]
    item(
        S::Preview,
        crate::tr_noop!("Hand-drawn D2 diagrams"),
        crate::tr_noop!("Sketch look for diagrams that do not choose one"),
        false,
        Kind::Bool(|c| &mut c.d2_sketch),
    ),
    #[cfg(feature = "d2")]
    item(
        S::Preview,
        crate::tr_noop!("D2 program"),
        crate::tr_noop!(
            "Your own d2 program draws diagrams; it cannot read local files, but it loads web pictures"
        ),
        false,
        Kind::Choice(|c| &mut c.d2_program, D2_PROGRAM_USES),
    ),
    #[cfg(feature = "d2")]
    item(
        S::Preview,
        crate::tr_noop!("D2 program file"),
        crate::tr_noop!("Empty = the d2 found on PATH"),
        false,
        Kind::Path(|c| &mut c.d2_program_path, PathKind::File),
    ),
    #[cfg(all(feature = "pdf", feature = "pdf-view"))]
    item(
        S::Typst,
        crate::tr_noop!("Markdown preview engine"),
        crate::tr_noop!("Built-in (fast) or Typst (pages like the PDF export)"),
        false,
        Kind::Choice(|c| &mut c.md_preview_engine, MD_PREVIEW_ENGINES),
    ),
    #[cfg(all(feature = "pdf", feature = "pdf-view"))]
    item(
        S::Preview,
        crate::tr_noop!("Typst embeds show"),
        crate::tr_noop!("Pages: .typ embeds show compiled pages. Source: the Typst code"),
        false,
        Kind::Choice(|c| &mut c.typst_embed, TYPST_EMBEDS),
    ),
    item(
        S::Typst,
        crate::tr_noop!("Math syntax"),
        crate::tr_noop!("Auto detects LaTeX or Typst per formula; .typ notes stay Typst"),
        false,
        Kind::MathSyntax,
    ),
    item(
        S::Typst,
        crate::tr_noop!("Fallback math syntax for empty blocks"),
        crate::tr_noop!("Syntax for symbols inserted into an empty formula (Math syntax Auto)"),
        false,
        Kind::Choice(|c| &mut c.math_empty_syntax, MATH_FALLBACKS),
    ),
    item(
        S::Typst,
        crate::tr_noop!("Lenient inline math"),
        crate::tr_noop!("$NN dot $ (a space before the closing $) is a formula too"),
        false,
        Kind::Bool(|c| &mut c.math_lenient_inline),
    ),
    item(
        S::Typst,
        crate::tr_noop!("Label display math with its syntax"),
        crate::tr_noop!("\"LaTeX\" or \"Typst\" over each $$...$$ formula"),
        false,
        Kind::Bool(|c| &mut c.math_badge_block),
    ),
    item(
        S::Typst,
        crate::tr_noop!("Label inline math with its syntax"),
        crate::tr_noop!("\"L\" or \"T\" at the corner of each $...$ formula"),
        false,
        Kind::Bool(|c| &mut c.math_badge_inline),
    ),
    item(
        S::Typst,
        crate::tr_noop!("Syntax labels only in Auto mode"),
        crate::tr_noop!("With a fixed math syntax every formula has it anyway"),
        false,
        Kind::Bool(|c| &mut c.math_badge_auto_only),
    ),
    item(
        S::Typst,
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
        crate::tr_noop!("Virtual link colour"),
        crate::tr_noop!(
            "Virtual links in the editor and the preview; follows the link colour until set"
        ),
        false,
        Kind::Color("vlink"),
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
        crate::tr_noop!("Files dropped into a note from outside the workspace"),
        crate::tr_noop!(
            "Copy them to the attachment location, link the original, or ask each time"
        ),
        false,
        Kind::Choice(|c| &mut c.drop_external, DROP_EXTERNAL),
    ),
    item(
        S::Files,
        crate::tr_noop!("Dropped or pasted name already exists"),
        crate::tr_noop!(
            "Keep both adds a number, Replace moves the old file to the trash; folders are never replaced"
        ),
        false,
        Kind::Choice(|c| &mut c.name_conflict, NAME_CONFLICT),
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
        crate::tr_noop!("Reveal the opened note in the file tree"),
        crate::tr_noop!("Off: the tree stays put; Ctrl+Shift+R reveals the note on demand"),
        false,
        Kind::Bool(|c| &mut c.tree_follow_active),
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
        crate::tr_noop!(
            "Files and folders with the hidden or system attribute, such as desktop.ini"
        ),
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
        crate::tr_noop!("Highlight the target of a hovered link in the tree"),
        crate::tr_noop!("Outline the file of the wiki link under the mouse pointer"),
        false,
        Kind::Choice(|c| &mut c.tree_hover_link, TREE_HOVER_LINK),
    ),
    item(
        S::Files,
        crate::tr_noop!("List notes in folder tooltips"),
        crate::tr_noop!("Hovering a folder lists the notes inside it (the first 20)"),
        false,
        Kind::Bool(|c| &mut c.tree_folder_tips),
    ),
    item(
        S::Files,
        crate::tr_noop!("Hide extensions in file tree"),
        crate::tr_noop!("Names in the tree and on tabs drop these extensions"),
        false,
        Kind::Lines(|c| &mut c.tree_hide_exts, None),
    ),
    item(
        S::Files,
        crate::tr_noop!("Ellipsis position (%)"),
        crate::tr_noop!("Where long names are shortened: 0 at the start, 100 at the end"),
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
        crate::tr_noop!("Extensions offered for a new note; the last one used is preselected"),
        false,
        Kind::Lines(|c| &mut c.note_exts, None),
    ),
    item(
        S::Files,
        crate::tr_noop!("Exclude patterns"),
        crate::tr_noop!(
            "Left out of everything, search included; globs such as node_modules, *.bak"
        ),
        false,
        Kind::Lines(|c| &mut c.exclude_globs, None),
    ),
    item(
        S::Files,
        crate::tr_noop!("Hidden folders"),
        crate::tr_noop!("Hidden from tree and quick open but indexed, so links work (globs)"),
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
        crate::tr_noop!("Notes with front matter kanban-plugin show as a board in Preview"),
        false,
        Kind::Bool(|c| &mut c.module_kanban),
    ),
    #[cfg(feature = "graph")]
    item(
        S::Extensions,
        crate::tr_noop!("Graph view"),
        crate::tr_noop!("A picture of all notes and the links between them"),
        false,
        Kind::Bool(|c| &mut c.module_graph),
    ),
    #[cfg(feature = "collab")]
    item(
        S::Extensions,
        crate::tr_noop!("Live collaboration"),
        crate::tr_noop!(
            "Share notes with other people and write in them together. Turning it off ends your shares; a joined note stays as a copy"
        ),
        false,
        Kind::Bool(|c| &mut c.module_collab),
    ),
    #[cfg(feature = "terminal")]
    item(
        S::Extensions,
        crate::tr_noop!("Terminal"),
        crate::tr_noop!("A shell in a tab"),
        false,
        Kind::Bool(|c| &mut c.module_terminal),
    ),
    #[cfg(feature = "webview")]
    item(
        S::Extensions,
        crate::tr_noop!("Browser tabs"),
        crate::tr_noop!("Web pages in a tab. Off: links open in the system browser"),
        false,
        Kind::Bool(|c| &mut c.module_webview),
    ),
    #[cfg(feature = "excalidraw")]
    item(
        S::Extensions,
        crate::tr_noop!("Excalidraw drawings"),
        crate::tr_noop!(
            "Show .excalidraw files and their embeds as drawings. Off: .excalidraw.md files are plain notes"
        ),
        false,
        Kind::Bool(|c| &mut c.module_excalidraw),
    ),
    #[cfg(feature = "pdf-view")]
    item(
        S::Extensions,
        crate::tr_noop!("PDF viewer"),
        crate::tr_noop!("Show PDF files in tabs, notes and page previews"),
        false,
        Kind::Bool(|c| &mut c.module_pdf),
    ),
    #[cfg(feature = "office")]
    item(
        S::Extensions,
        crate::tr_noop!("Office documents and tables"),
        crate::tr_noop!("Show Word, Excel, OpenDocument, CSV and similar files"),
        false,
        Kind::Bool(|c| &mut c.module_office),
    ),
    #[cfg(feature = "svg")]
    item(
        S::Extensions,
        crate::tr_noop!("SVG pictures"),
        crate::tr_noop!(
            "Show .svg files and SVG pictures in notes. Off: .svg files are not opened as text and SVG pictures stay empty"
        ),
        false,
        Kind::Bool(|c| &mut c.module_svg),
    ),
    #[cfg(feature = "graph")]
    item(
        S::Extensions,
        crate::tr_noop!("Graph colour groups"),
        crate::tr_noop!("Graph view: a query and a colour per line, e.g. tag:project #f28e2b"),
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
        crate::tr_noop!("Graph view: linked files that are not notes, and missing notes"),
        false,
        Kind::Bool(|c| &mut c.graph_attachments),
    ),
    #[cfg(feature = "graph")]
    item(
        S::Extensions,
        crate::tr_noop!("Graph: colour by tag"),
        crate::tr_noop!("Graph view: notes outside every group get a colour by first tag"),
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
    #[cfg(feature = "graph")]
    item(
        S::Extensions,
        crate::tr_noop!("Graph: always animate"),
        crate::tr_noop!("Graph view: the nodes keep drifting; off: only while settling"),
        false,
        Kind::Bool(|c| &mut c.graph_animate),
    ),
    #[cfg(feature = "codehl")]
    item(
        S::Extensions,
        crate::tr_noop!("Code highlighting"),
        crate::tr_noop!("Colour code blocks in Preview by language"),
        false,
        Kind::Bool(|c| &mut c.module_codehl),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("Live preview"),
        crate::tr_noop!("Live mode: Markdown rendered outside the caret line; off: no Live mode"),
        false,
        Kind::Bool(|c| &mut c.module_live),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("Inline HTML"),
        crate::tr_noop!("Show <kbd>, <sup>, <mark> and similar tags as formatting"),
        false,
        Kind::Bool(|c| &mut c.module_inline_html),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("Ligatures"),
        crate::tr_noop!("Draw -> => != as one glyph (the editor needs a ligature font)"),
        false,
        Kind::Bool(|c| &mut c.module_ligatures),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("    Ligatures in code"),
        crate::tr_noop!("Ligatures: also in code (the preview needs the editor font)"),
        false,
        Kind::Bool(|c| &mut c.ligatures_in_code),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("    Ligatures in preview"),
        crate::tr_noop!(
            "Ligatures: -> => != as arrows in preview text; copying keeps the typed text"
        ),
        false,
        Kind::Bool(|c| &mut c.ligatures_in_preview),
    ),
    #[cfg(feature = "git")]
    item(
        S::Extensions,
        crate::tr_noop!("Git integration"),
        crate::tr_noop!("Branch in the status bar, file badges and gutter diff marks (system git)"),
        false,
        Kind::Bool(|c| &mut c.module_git),
    ),
    #[cfg(feature = "git")]
    item(
        S::Extensions,
        crate::tr_noop!("    Git author name"),
        crate::tr_noop!("Git: name on commits made in the app; empty = Git's user.name"),
        false,
        Kind::Text(|c| &mut c.git_name),
    ),
    #[cfg(feature = "git")]
    item(
        S::Extensions,
        crate::tr_noop!("    Git author email"),
        crate::tr_noop!("Git: email on commits made in the app; empty = Git's user.email"),
        false,
        Kind::Text(|c| &mut c.git_email),
    ),
    #[cfg(feature = "git")]
    item(
        S::Extensions,
        crate::tr_noop!("    Author name in this workspace"),
        crate::tr_noop!("Git: author name for this workspace only; empty = the one above"),
        false,
        Kind::WsText(|w| &mut w.git.name),
    ),
    #[cfg(feature = "git")]
    item(
        S::Extensions,
        crate::tr_noop!("    Author email in this workspace"),
        crate::tr_noop!("Git: author email for this workspace only; empty = the one above"),
        false,
        Kind::WsText(|w| &mut w.git.email),
    ),
    #[cfg(feature = "git")]
    item(
        S::Extensions,
        crate::tr_noop!("    Repositories in the Git panel"),
        crate::tr_noop!("Git: untick a repository to hide it from this workspace's Git panel"),
        false,
        Kind::GitRepos,
    ),
    #[cfg(feature = "git")]
    item(
        S::Extensions,
        crate::tr_noop!("    Look for repositories only in these folders"),
        crate::tr_noop!("Git: use only repositories in these folders; empty = everywhere"),
        false,
        Kind::WsLines(|w| &mut w.git.include, Some(PathKind::WsFolder)),
    ),
    #[cfg(feature = "git")]
    item(
        S::Extensions,
        crate::tr_noop!("    Never look for repositories in these folders"),
        crate::tr_noop!("Git: ignore repositories in these folders and do not search them"),
        false,
        Kind::WsLines(|w| &mut w.git.exclude, Some(PathKind::WsFolder)),
    ),
    #[cfg(feature = "calendar")]
    item(
        S::Extensions,
        crate::tr_noop!("Calendar"),
        crate::tr_noop!("Month grid in the sidebar; a click on a day opens its daily note"),
        false,
        Kind::Bool(|c| &mut c.module_calendar),
    ),
    #[cfg(feature = "spell")]
    item(
        S::Extensions,
        crate::tr_noop!("Spell check"),
        crate::tr_noop!(
            "Underline unknown words in the Markdown editor; right-click for suggestions"
        ),
        false,
        Kind::Bool(|c| &mut c.module_spell),
    ),
    #[cfg(feature = "plugins")]
    item(
        S::Plugins,
        crate::tr_noop!("Plugins"),
        crate::tr_noop!("Run sandboxed WASM plugins from the plugins folder once you enable each"),
        false,
        Kind::Bool(|c| &mut c.module_plugins),
    ),
    #[cfg(feature = "plugins")]
    item(
        S::Plugins,
        crate::tr_noop!("Confirm before replacing a plugin"),
        crate::tr_noop!("Ask when a plugin you install is already installed"),
        false,
        Kind::Bool(|c| &mut c.confirm_plugin_replace),
    ),
    #[cfg(feature = "plugins")]
    item(
        S::Plugins,
        crate::tr_noop!("Installed plugins"),
        crate::tr_noop!("A new plugin, or one asking for more permissions, waits for Enable"),
        false,
        Kind::Plugins,
    ),
    #[cfg(feature = "spell")]
    item(
        S::Extensions,
        crate::tr_noop!("    Check spelling inside quotation marks"),
        crate::tr_noop!("Spell check: also check words between quotation marks"),
        false,
        Kind::Bool(|c| &mut c.spell_quotes),
    ),
    #[cfg(feature = "spell")]
    item(
        S::Extensions,
        crate::tr_noop!("    Check spelling in quote callouts"),
        crate::tr_noop!("Spell check: also check > [!quote] and > [!cite] callouts"),
        false,
        Kind::Bool(|c| &mut c.spell_quote_callouts),
    ),
    #[cfg(feature = "spell")]
    item(
        S::Extensions,
        crate::tr_noop!("    Check partly formatted words whole"),
        crate::tr_noop!("Spell check: check **Cre**ate as Create; off: each part on its own"),
        false,
        Kind::Bool(|c| &mut c.spell_join_formatted),
    ),
    #[cfg(feature = "spell")]
    item(
        S::Extensions,
        crate::tr_noop!("    Dictionary folders"),
        crate::tr_noop!("Spell check: folders with xx_XX.dic + .aff pairs; an earlier folder wins"),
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
            "Spell check: download a LibreOffice Hunspell dictionary into the settings folder"
        ),
        false,
        Kind::SpellDownload,
    ),
    #[cfg(feature = "spell")]
    item(
        S::Extensions,
        crate::tr_noop!("    Personal word list"),
        crate::tr_noop!(
            "Spell check: words from Add to dictionary, one per line (word/endings for forms)"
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
            "Calendar: workspace folder of the daily notes and template; empty = the first"
        ),
        false,
        Kind::DailyRoot,
    ),
    #[cfg(feature = "calendar")]
    item(
        S::Extensions,
        crate::tr_noop!("    Daily note name"),
        crate::tr_noop!(
            "Calendar: name pattern such as YYYY-MM-DD (Moment.js tokens); / makes subfolders"
        ),
        false,
        Kind::Text(|c| &mut c.daily_format),
    ),
    #[cfg(feature = "calendar")]
    item(
        S::Extensions,
        crate::tr_noop!("    Daily note template"),
        crate::tr_noop!(
            "Calendar: note whose text starts a new daily note; empty = a date heading"
        ),
        false,
        Kind::Path(|c| &mut c.daily_template, PathKind::WsFile),
    ),
    #[cfg(feature = "calendar")]
    item(
        S::Extensions,
        crate::tr_noop!("    Calendar language"),
        crate::tr_noop!("Calendar: language of the month and weekday names"),
        false,
        Kind::Choice(|c| &mut c.calendar_language, CALENDAR_LANGUAGES),
    ),
    #[cfg(feature = "calendar")]
    item(
        S::Extensions,
        crate::tr_noop!("    First day of the week"),
        crate::tr_noop!("Calendar: the column the weeks start with"),
        false,
        Kind::Choice(|c| &mut c.calendar_week_start, WEEK_STARTS),
    ),
    #[cfg(feature = "calendar")]
    item(
        S::Extensions,
        crate::tr_noop!("    Daily notes in subfolders"),
        crate::tr_noop!("Calendar: also find daily notes in subfolders of the daily notes folder"),
        false,
        Kind::Bool(|c| &mut c.calendar_subfolders),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("Virtual links"),
        crate::tr_noop!("Note names, titles and aliases in text show as links; nothing is written"),
        false,
        Kind::Bool(|c| &mut c.module_vlinks),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("    Match case"),
        crate::tr_noop!("Virtual links: only text in the same case as the note name"),
        false,
        Kind::Bool(|c| &mut c.vlinks_case_sensitive),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("    Match words"),
        crate::tr_noop!("Virtual links: whole words, word starts, or any part of a word"),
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
        crate::tr_noop!("Virtual links: headings count as names and open the note there"),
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
        crate::tr_noop!("Virtual links: link only to notes in these folders; empty = all"),
        false,
        Kind::Lines(|c| &mut c.vlinks_folders, Some(PathKind::WsFolder)),
    ),
    item(
        S::Extensions,
        crate::tr_noop!("    Excluded folders"),
        crate::tr_noop!("Virtual links: never link to notes in these folders"),
        false,
        Kind::Lines(|c| &mut c.vlinks_exclude_folders, Some(PathKind::WsFolder)),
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
    module_terminal: bool,
    module_webview: bool,
    module_excalidraw: bool,
    module_pdf: bool,
    module_office: bool,
    module_svg: bool,
    commands_off: Vec<bool>,
    spell_dirs: Vec<String>,
    spell_langs_off: Vec<String>,
    spell_scope: (bool, bool, bool),
    module_plugins: bool,
    plugins: std::collections::BTreeMap<String, iron_sheets_core::config::PluginGrant>,
    module_vlinks: bool,
    vlinks: crate::vlinks::Opts,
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
    spacing: [u32; 5],
    colors: [std::collections::BTreeMap<String, String>; 2],
    theme_file: String,
    dark: iron_sheets_core::config::ThemePref,
    snippets: Vec<String>,
    professional: (bool, iron_sheets_core::config::ProTheme, [bool; 5]),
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
            module_terminal: c.module_terminal,
            module_webview: c.module_webview,
            module_excalidraw: c.module_excalidraw,
            module_pdf: c.module_pdf,
            module_office: c.module_office,
            module_svg: c.module_svg,
            commands_off: Keymap::off_in(c),
            spell_dirs: c.spell_dirs.clone(),
            spell_langs_off: c.spell_langs_off.clone(),
            spell_scope: (
                c.spell_quotes,
                c.spell_quote_callouts,
                c.spell_join_formatted,
            ),
            module_plugins: c.module_plugins,
            plugins: c.plugins.clone(),
            module_vlinks: c.module_vlinks,
            vlinks: crate::vlinks::Opts::of(c),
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
            spacing: [
                c.line_spacing,
                c.heading_spacing,
                c.list_spacing,
                c.wrap_line_spacing,
                f32::from(u8::from(c.wrap_same_spacing)),
            ]
            .map(f32::to_bits),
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
    pub defaults: Option<Box<AppConfig>>,
    pub scope_workspace: bool,
    pub row_keys: std::collections::HashMap<&'static str, Vec<String>>,
    pub text_edits: std::collections::HashMap<&'static str, String>,
    pub routed_gen: u64,
    pub transfer: Option<crossbeam_channel::Receiver<Transfer>>,
    pub confirm_reset: bool,
    pub changed_only: bool,
    pub kb_show: KbShow,
    pub kb_closed: Vec<&'static str>,
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum KbShow {
    All,
    #[default]
    Bound,
    Unbound,
}

pub enum Transfer {
    Exported(PathBuf),
    Imported(iron_sheets_core::overrides::SettingsFile),
    Failed(String),
    Unavailable,
    Cancelled,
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
        matches_words(&search_words(&self.search), it)
    }
}

fn plain(s: &str) -> String {
    iron_sheets_core::fuzzy::joined_words(&s.replace('ß', "ss"))
}

fn search_words(query: &str) -> Vec<String> {
    plain(query).split(' ').map(str::to_string).collect()
}

fn matches_words(words: &[String], it: &Item) -> bool {
    if words.iter().all(String::is_empty) {
        return true;
    }
    let mut text = plain(keywords(it.label.trim()));
    let places = places(it.label);
    let titles = places.iter().flat_map(|(s, h)| [s.title(), *h]);
    for s in [it.label, it.help, it.section.title()]
        .into_iter()
        .chain(titles)
    {
        let t = tr(s);
        for part in [s, t]
            .into_iter()
            .take(if std::ptr::eq(s, t) { 1 } else { 2 })
        {
            text.push('\n');
            text.push_str(&plain(part));
        }
    }
    words.iter().all(|w| text.contains(w.as_str()))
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
        PathKind::FileOrFolder => p.exists(),
    };
    if matches!(
        kind,
        PathKind::File | PathKind::Folder | PathKind::FileOrFolder
    ) {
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
        .map(|(f, _)| f)
        .or_else(|| {
            let mut all = folders.iter().filter(|_| kind == PathKind::WsFolder);
            all.find(|f| one_typo(rel, f))
        })
        .cloned();
    PathState::Outside(near)
}

fn one_typo(a: &str, b: &str) -> bool {
    let chars = |s: &str| s.to_lowercase().chars().collect::<Vec<_>>();
    let (a, b) = (chars(a), chars(b));
    let same = |n: usize, m: usize| a.get(n..) == b.get(m..);
    let i = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let swapped = i + 1 < a.len().min(b.len()) && a[i] == b[i + 1] && a[i + 1] == b[i];
    a.len().min(b.len()) > 2
        && (same(i + 1, i + 1)
            || same(i + 1, i)
            || same(i, i + 1)
            || (swapped && same(i + 2, i + 2)))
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
    ws: &mut Workspace,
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
                *f(cfg) = picked_value(&p, *k, &ws.roots);
                true
            }
            Some(Kind::Lines(f, Some(k))) => {
                let v = picked_value(&p, *k, &ws.roots);
                match s.editing.take_if(|e| e.label == label) {
                    Some(e) => commit_line(f(cfg), &LineEdit { text: v, ..e }),
                    None => add_line(f(cfg), &v),
                }
            }
            Some(Kind::WsLines(f, Some(k))) => {
                let v = picked_value(&p, *k, &ws.roots);
                match s.editing.take_if(|e| e.label == label) {
                    Some(e) => commit_line(f(ws), &LineEdit { text: v, ..e }),
                    None => add_line(f(ws), &v),
                }
            }
            _ => false,
        },
    )
}

pub fn matching_items(config: &AppConfig, query: &str) -> usize {
    let words = search_words(query);
    ITEMS
        .iter()
        .filter(|i| !row_off(config, i.label) && matches_words(&words, i))
        .count()
}

pub fn apply<U>(state: &mut AppState<U>, force: bool) {
    apply_inner(&mut state.core_mut(), force);
}

#[cfg(feature = "git")]
pub(crate) fn sync_git(state: &mut CoreMut<'_>, with_roots: bool) {
    if let Some(g) = state
        .modules
        .get_mut::<crate::git::GitModule>(crate::modules::GIT)
    {
        let w = &state.workspace.git;
        if with_roots {
            g.stage_repo_folders(&w.include, &w.exclude);
        } else {
            g.set_repo_folders(&w.include, &w.exclude);
        }
        let (name, email) = crate::git::identity(state.config, w);
        g.set_identity(name, email);
    }
}

pub(crate) fn set_kinds(c: &AppConfig) -> bool {
    use iron_sheets_core::kind::{EXCALIDRAW, OFFICE, PDF, SVG, set_off};
    iron_sheets_md::set_excalidraw(c.module_excalidraw);
    let switches = [
        (c.module_excalidraw, EXCALIDRAW),
        (c.module_pdf, PDF),
        (c.module_office, OFFICE),
        (c.module_svg, SVG),
    ];
    let off = switches.iter().filter(|s| !s.0);
    set_off(off.fold(0, |m, s| m | s.1))
}

fn kinds_changed(state: &mut CoreMut<'_>) {
    let mut reload = Vec::new();
    for d in state.docs.iter_mut() {
        let kind = iron_sheets_core::FileKind::from_path(&d.path);
        if kind == d.kind {
            continue;
        }
        if !kind.is_viewed() && !d.kind.is_viewed() {
            d.kind = kind;
        } else if !d.is_dirty() {
            reload.push(d.path.clone());
        }
    }
    for p in &reload {
        state.docs.discard(p);
    }
    for t in &mut state.tabs.tabs {
        if !t.is_empty() && state.docs.get(&t.path).is_none() {
            t.load_error = None;
        }
    }
    state.docs.prefetch.invalidate_all();
    *state.settings_gen += 1;
    state.tree.kinds_changed();
    state.restart_indexer(ExcludeSet::new(&state.config.exclude_globs));
}

pub(crate) fn apply_inner(state: &mut CoreMut<'_>, force: bool) {
    #[cfg(feature = "git")]
    sync_git(state, false);
    let now = Applied::of(state.config);
    let old = std::mem::replace(&mut state.settings.applied, now.clone());
    if !force && old == now {
        return;
    }
    if set_kinds(state.config) {
        kinds_changed(state);
    }
    if state.keymap.off != now.commands_off {
        *state.keymap = Keymap::of(state.config);
    }
    if !force && old.spacing != now.spacing {
        crate::command::keep_top_lines(state.tabs);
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
        || old.spacing != now.spacing
        || old.colors != now.colors
        || old.theme_file != now.theme_file
        || old.snippets != now.snippets
        || old.professional != now.professional
        || old.language != now.language
    {
        *state.settings_gen += 1;
    }
    let (terms, webs) = (
        old.module_terminal && !now.module_terminal,
        old.module_webview && !now.module_webview,
    );
    let tabs = state.tabs.tabs.iter();
    let ended = tabs.filter(|t| (terms && t.term.is_some()) || (webs && t.web.is_some()));
    let ids: Vec<u64> = ended.map(|t| t.id).collect();
    if !force && !ids.is_empty() {
        state.commands.push(crate::command::Command::CloseTabs(ids));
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
        || old.ligatures[0] != now.ligatures[0]
    {
        let cx = &mut crate::modules::ModuleCx {
            waker: state.waker,
            commands: state.commands,
        };
        #[cfg(feature = "git")]
        if now.module_git && !state.modules.enabled(crate::modules::GIT) {
            let mut g = crate::git::GitModule::new();
            let w = &state.workspace.git;
            g.set_excludes(&now.excludes);
            g.stage_repo_folders(&w.include, &w.exclude);
            let (name, email) = crate::git::identity(state.config, w);
            g.set_identity(name, email);
            state.modules.enable(Box::new(g), cx);
        }
        state.modules.sync(crate::modules::DEFS, state.config, cx);
    }
    #[cfg(feature = "spell")]
    let words = [
        state.dirs.config.join("spell-words.txt"),
        state.store.words_file(&state.workspace.name),
    ];
    #[cfg(feature = "spell")]
    if force
        || old.module_spell != now.module_spell
        || old.spell_dirs != now.spell_dirs
        || old.spell_langs_off != now.spell_langs_off
        || state
            .modules
            .get::<crate::spell::SpellModule>(crate::modules::SPELL)
            .is_some_and(|m| m.words_path(crate::spell::WordList::Workspace) != Some(&words[1]))
    {
        if let Some(sp) = state
            .modules
            .get_mut::<crate::spell::SpellModule>(crate::modules::SPELL)
        {
            sp.configure(&now.spell_dirs, &now.spell_langs_off, words);
        }
    }
    #[cfg(feature = "spell")]
    if let Some(sp) = state
        .modules
        .get_mut::<crate::spell::SpellModule>(crate::modules::SPELL)
    {
        sp.set_scope(now.spell_scope.0, now.spell_scope.1, now.spell_scope.2);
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
        sync_git(state, false);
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
    set_bindings_of(state.config, state.keymap, entry, bindings);
    state.touch_config();
}

pub fn set_bindings_of(
    config: &mut AppConfig,
    keymap: &mut Keymap,
    entry: usize,
    bindings: &[Shortcut],
) {
    let id = keymap.entries[entry].id;
    if bindings == keymap.entries[entry].default.as_slice() {
        config.keybindings.remove(id);
    } else {
        config.keybindings.insert(
            id.to_string(),
            bindings.iter().map(format_shortcut).collect(),
        );
    }
    *keymap = Keymap::of(config);
}

pub fn reset_all_bindings<U>(state: &mut AppState<U>) {
    reset_all_bindings_inner(&mut state.core_mut());
}

fn reset_all_bindings_inner(state: &mut CoreMut<'_>) {
    reset_all_bindings_of(state.config, state.keymap);
    state.touch_config();
}

pub fn reset_all_bindings_of(config: &mut AppConfig, keymap: &mut Keymap) {
    config.keybindings.clear();
    *keymap = Keymap::of(config);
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

pub fn place_sidebar_view(list: &mut Vec<String>, v: SidebarView, at: SidebarView) {
    let mut l = sidebar_layout(list);
    if let (Some(i), Some(j)) = (
        l.iter().position(|o| o.0 == v),
        l.iter().position(|o| o.0 == at),
    ) {
        let o = l.remove(i);
        l.insert(j, o);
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

pub fn reset_item(
    kind: &Kind,
    (cfg, def): (&mut AppConfig, &mut AppConfig),
    ws: &mut Workspace,
    apply: bool,
) -> bool {
    fn one<T: PartialEq + Clone>(a: &mut T, b: &T, apply: bool) -> bool {
        let d = a != b;
        if d && apply {
            *a = b.clone();
        }
        d
    }
    match kind {
        Kind::Bool(f) => one(f(cfg), f(def), apply),
        Kind::F32(f, ..) => one(f(cfg), f(def), apply),
        Kind::U32(f, ..) => one(f(cfg), f(def), apply),
        Kind::Slider(f, ..) => one(f(cfg), f(def), apply),
        Kind::Lines(f, _) => one(f(cfg), f(def), apply),
        Kind::WsLines(f, _) => one(f(ws), &Vec::new(), apply),
        Kind::WsText(f) => one(f(ws), &String::new(), apply),
        #[cfg(feature = "git")]
        Kind::GitRepos => one(&mut ws.git.hidden_repos, &Vec::new(), apply),
        Kind::Path(f, _) | Kind::Text(f) | Kind::Rgb(f) => one(f(cfg), f(def), apply),
        Kind::DailyRoot => one(&mut cfg.daily_root, &def.daily_root, apply),
        Kind::Theme => one(&mut cfg.theme_file, &def.theme_file, apply),
        Kind::Snippets => one(&mut cfg.snippets, &def.snippets, apply),
        Kind::View => one(&mut cfg.default_view, &def.default_view, apply),
        Kind::MathSyntax => one(&mut cfg.math_syntax, &def.math_syntax, apply),
        Kind::SidebarViews => one(&mut cfg.sidebar_views, &def.sidebar_views, apply),
        Kind::NewtabQuote => one(&mut cfg.newtab_quote, &def.newtab_quote, apply),
        Kind::NewtabImage => one(&mut cfg.newtab_image_pick, &def.newtab_image_pick, apply),
        Kind::NewtabButtons => one(&mut cfg.newtab_buttons, &def.newtab_buttons, apply),
        #[cfg(feature = "spell")]
        Kind::SpellLangs => one(&mut cfg.spell_langs_off, &def.spell_langs_off, apply),
        Kind::Choice(f, _) => {
            let (c, d) = (f(cfg), f(def));
            let differs = c.id() != d.id();
            if differs && apply {
                c.set_id(d.id());
            }
            differs
        }
        Kind::Color(key) => {
            let k = *key;
            let mut differs = false;
            for (c, d) in [
                (&mut cfg.colors_dark, &def.colors_dark),
                (&mut cfg.colors_light, &def.colors_light),
            ] {
                differs |= c.get(k) != d.get(k);
                if apply {
                    match d.get(k) {
                        Some(v) => c.insert(k.into(), v.clone()),
                        None => c.remove(k),
                    };
                }
            }
            differs
        }
        _ => false,
    }
}

pub fn reset_all<U>(state: &mut AppState<U>) {
    reset_all_inner(&mut state.core_mut());
}

fn reset_all_inner(state: &mut CoreMut<'_>) {
    if reset_all_of(
        state.config,
        state.config_global,
        &mut state.workspace.settings,
        state.keymap,
    ) {
        *state.session_dirty_at = Some(std::time::Instant::now());
    }
    state.touch_config();
}

pub fn reset_all_of(
    config: &mut AppConfig,
    config_global: &mut AppConfig,
    ws_settings: &mut iron_sheets_core::overrides::Overrides,
    keymap: &mut Keymap,
) -> bool {
    let keep = AppConfig {
        last_workspace: config.last_workspace.clone(),
        window: config.window,
        settings_window: config.settings_window,
        collab_window: config.collab_window,
        panel_windows: config.panel_windows.clone(),
        sidebar_visible: config.sidebar_visible,
        sidebar_width: config.sidebar_width,
        right_sidebar_visible: config.right_sidebar_visible,
        right_sidebar_width: config.right_sidebar_width,
        ..Default::default()
    };
    *config = keep;
    *config_global = config.clone();
    *keymap = Keymap::of(config);
    let pinned = !ws_settings.is_empty();
    ws_settings.clear();
    pinned
}

pub fn row_scope(kind: &Kind) -> Option<bool> {
    keys_scope(&row_keys(kind))
}

pub fn keys_scope(keys: &[String]) -> Option<bool> {
    (!keys.is_empty()).then(|| keys.iter().all(|k| workspace_key(k)))
}

pub fn row_keys(kind: &Kind) -> Vec<String> {
    fn other<T: PartialEq + Copy>(v: &mut T, lo: T, hi: T) {
        *v = if *v == hi { lo } else { hi };
    }
    let def = AppConfig::default();
    let mut c = def.clone();
    match kind {
        Kind::Bool(f) => *f(&mut c) ^= true,
        Kind::F32(f, lo, hi) => other(f(&mut c), *lo, *hi),
        Kind::U32(f, lo, hi) => other(f(&mut c), *lo, *hi),
        Kind::Slider(f, lo, hi) => other(f(&mut c), *lo, *hi),
        Kind::Lines(f, _) => f(&mut c).push("x".into()),
        Kind::Path(f, _) | Kind::Text(f) | Kind::Rgb(f) => f(&mut c).push('x'),
        Kind::Choice(f, opts) => {
            let v = f(&mut c);
            if let Some((id, _)) = opts.iter().find(|o| o.0 != v.id()) {
                v.set_id(id);
            }
        }
        Kind::DailyRoot => c.daily_root.push('x'),
        Kind::Theme => c.theme_file.push('x'),
        Kind::Snippets => c.snippets.push("x".into()),
        Kind::View => other(
            &mut c.default_view,
            iron_sheets_core::config::ViewMode::Source,
            iron_sheets_core::config::ViewMode::Preview,
        ),
        Kind::MathSyntax => other(&mut c.math_syntax, MathSyntax::Auto, MathSyntax::Typst),
        Kind::SidebarViews => c.sidebar_views.push("x".into()),
        Kind::NewtabQuote => c.newtab_quote.push('x'),
        Kind::NewtabImage => c.newtab_image_pick.push('x'),
        Kind::NewtabButtons => c.newtab_buttons.push("x".into()),
        #[cfg(feature = "spell")]
        Kind::SpellLangs => c.spell_langs_off.push("x".into()),
        Kind::Color(key) => {
            c.colors_dark.insert((*key).into(), "#000000".into());
            c.colors_light.insert((*key).into(), "#000000".into());
        }
        _ => return Vec::new(),
    }
    c.diff(&def)
        .map(|m| m.into_iter().map(|(k, _)| k).collect())
        .unwrap_or_default()
}

pub fn export_bytes<U>(state: &mut AppState<U>) -> Result<Vec<u8>, String> {
    state.route_config(false);
    iron_sheets_core::overrides::export(&state.config_global, &state.workspace.settings)
        .map_err(|e| e.to_string())
}

pub fn poll_transfer<U>(state: &mut AppState<U>) {
    let Some(rx) = &state.settings.transfer else {
        return;
    };
    let t = match rx.try_recv() {
        Ok(t) => t,
        Err(crossbeam_channel::TryRecvError::Empty) => return,
        Err(crossbeam_channel::TryRecvError::Disconnected) => Transfer::Cancelled,
    };
    state.settings.transfer = None;
    match t {
        Transfer::Exported(p) => state.status.info(fill(
            tr("Settings exported to {path}"),
            &[("path", &p.display().to_string())],
        )),
        Transfer::Imported(file) => import_file(state, file),
        Transfer::Failed(e) => state.status.error(e),
        Transfer::Unavailable => state.status.error(tr("No native file dialog available")),
        Transfer::Cancelled => {}
    }
}

pub fn import_file<U>(state: &mut AppState<U>, file: iron_sheets_core::overrides::SettingsFile) {
    state.route_config(false);
    let imp = iron_sheets_core::overrides::import(file, &state.config_global);
    state.config_global = imp.global;
    if let Some(w) = imp.workspace {
        state.workspace.settings = w;
    }
    state.session_dirty_at = Some(std::time::Instant::now());
    let (config, _) = state
        .config_global
        .with_overrides(&state.workspace.settings, workspace_key);
    state.config = config;
    state.keymap = Keymap::of(&state.config);
    state.touch_config();
    apply(state, false);
    if imp.ignored.is_empty() {
        state.status.info(tr("Settings imported"));
    } else {
        state.status.error(fill(
            tr("Settings imported; ignored: {list}"),
            &[("list", &imp.ignored.join(", "))],
        ));
    }
}

pub fn handle_captured<U>(state: &mut AppState<U>, captured: Captured) -> bool {
    handle_captured_inner(&mut state.core_mut(), captured)
}

fn handle_captured_inner(state: &mut CoreMut<'_>, captured: Captured) -> bool {
    let (handled, changed) = capture_into(state.settings, state.config, state.keymap, captured);
    if changed {
        state.touch_config();
    }
    handled
}

pub fn capture_into(
    settings: &mut SettingsUi,
    config: &mut AppConfig,
    keymap: &mut Keymap,
    captured: Captured,
) -> (bool, bool) {
    let Some(entry) = settings.recording else {
        return (false, false);
    };
    match captured {
        Captured::Nothing => {}
        Captured::Cancelled => {
            settings.recording = None;
            settings.record_replaces = false;
            settings.note = tr("Recording cancelled").into();
        }
        Captured::Key(sc) => {
            settings.recording = None;
            let replace = std::mem::take(&mut settings.record_replaces);
            match bindable(&sc) {
                Err(m) => {
                    settings.note = fill(
                        tr("{shortcut} not set: {reason}"),
                        &[("shortcut", &shortcut_label(&sc)), ("reason", tr(m))],
                    );
                }
                Ok(()) => {
                    let mut v = keymap.bindings[entry].clone();
                    if replace {
                        v.clear();
                    }
                    if !v.contains(&sc) {
                        v.push(sc);
                    }
                    let others = keymap.others_with(&sc, entry);
                    let text = shortcut_label(&sc);
                    set_bindings_of(config, keymap, entry, &v);
                    settings.note = if others.is_empty() {
                        fill(
                            tr("{shortcut} set for {command}"),
                            &[
                                ("shortcut", &text),
                                ("command", tr(keymap.entries[entry].title)),
                            ],
                        )
                    } else {
                        let names: Vec<&str> = others
                            .iter()
                            .map(|&i| tr(keymap.entries[i].title))
                            .collect();
                        fill(
                            tr("Conflict: {shortcut} is also used by {commands}"),
                            &[("shortcut", &text), ("commands", &names.join(", "))],
                        )
                    };
                    return (true, true);
                }
            }
        }
    }
    (true, false)
}

pub fn keyboard_rows(keymap: &Keymap, filter: &str) -> Vec<usize> {
    let q = filter.trim().to_lowercase();
    (0..keymap.entries.len())
        .filter(|&i| !keymap.off[i])
        .filter(|&i| {
            let e = &keymap.entries[i];
            q.is_empty()
                || e.title.to_lowercase().contains(&q)
                || tr(e.title).to_lowercase().contains(&q)
                || e.id.contains(&q)
                || keymap.bindings[i].iter().any(|b| {
                    format_shortcut(b).to_lowercase().contains(&q)
                        || shortcut_label(b).to_lowercase().contains(&q)
                })
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KbRow {
    Group(&'static str),
    Cmd(usize),
}

pub const KB_GROUPS: [&str; 9] = [
    "File",
    "Edit",
    "View",
    "Go",
    "Workspace",
    "Collaboration",
    "Help",
    crate::tr_noop!("Editor"),
    crate::tr_noop!("Palette only"),
];

pub fn keyboard_groups(keymap: &Keymap, filter: &str, show: KbShow) -> Vec<KbRow> {
    let group_of = |i: usize| {
        let menu = match keymap.entries[i].scope {
            crate::keymap::Scope::Command(c) => all_commands().get(c).and_then(|c| c.menu),
            crate::keymap::Scope::Editor(_) => Some("Editor"),
        };
        KB_GROUPS
            .iter()
            .position(|g| Some(*g) == menu)
            .unwrap_or(KB_GROUPS.len() - 1)
    };
    let searching = !filter.trim().is_empty();
    let mut rows: Vec<(usize, usize)> = keyboard_rows(keymap, filter)
        .into_iter()
        .filter(|&i| match show {
            _ if searching => true,
            KbShow::All => true,
            KbShow::Bound => !keymap.bindings[i].is_empty(),
            KbShow::Unbound => keymap.bindings[i].is_empty(),
        })
        .map(|i| (group_of(i), i))
        .collect();
    rows.sort_by_key(|r| r.0);
    let mut out = Vec::with_capacity(rows.len() + KB_GROUPS.len());
    for (k, (g, i)) in rows.iter().enumerate() {
        if k == 0 || rows[k - 1].0 != *g {
            out.push(KbRow::Group(KB_GROUPS[*g]));
        }
        out.push(KbRow::Cmd(*i));
    }
    out
}

pub fn fold_groups(rows: Vec<KbRow>, closed: &[&str]) -> Vec<KbRow> {
    let mut hide = false;
    rows.into_iter()
        .filter(|r| match r {
            KbRow::Group(g) => {
                hide = closed.contains(g);
                true
            }
            KbRow::Cmd(_) => !hide,
        })
        .collect()
}

pub fn matching_commands(keymap: &Keymap, query: &str) -> usize {
    let q = query.trim().to_lowercase();
    let entries = keymap.entries.iter().zip(&keymap.off);
    entries
        .filter(|(_, off)| !**off)
        .map(|(e, _)| e.title)
        .filter(|t| t.to_lowercase().contains(&q) || tr(t).to_lowercase().contains(&q))
        .count()
}

pub fn shortcut_words(query: &str) -> String {
    let words: Vec<&str> = query
        .split_whitespace()
        .filter(|w| !means_keyboard(w))
        .collect();
    words.join(" ")
}

pub fn means_keyboard(query: &str) -> bool {
    let q = plain(query);
    let words = plain(
        "keyboard shortcuts hotkeys key bindings keybindings \
         Tastatur Tastenkürzel Kürzel Tastenkombination Tastenbelegung Kurzbefehle",
    );
    q.len() > 2 && format!(" {words}").contains(&format!(" {q}"))
}

fn keywords(label: &str) -> &'static str {
    match label {
        "Markdown preview engine" | "Typst embeds show" => "typst pdf compile",
        "Render math in Markdown"
        | "Math syntax"
        | "Lenient inline math"
        | "Fallback math syntax for empty blocks" => "typst latex formula equation",
        "Trust remote content" | "Trusted folders" => "iframe video youtube image network privacy",
        "Embeds" | "Maximum embed depth" | "Maximum embed height (rows)" => {
            "transclusion embed note"
        }
        "Page embed width (% of pane)" | "Default page embed height (px, 0 = natural)" => {
            "pdf typst page embed size"
        }
        "Use system fonts" | "Symbol panel insert mode" => "typst",
        "Restore session" => {
            "open last notes reopen tabs remember previous continue startup \
             letzte Notizen wieder öffnen merken Programmstart"
        }
        "Autosave" | "Autosave delay (ms)" => "auto save automatically sichern",
        "Export settings" | "Import settings" => {
            "backup copy transfer Sicherung sichern übertragen"
        }
        "Confirm before moving to trash" => "delete remove ask warning löschen entfernen Rückfrage",
        "Automatic updates" => "new version upgrade Aktualisierung aktualisieren neue Version",
        "Theme" => "design look skin color colour appearance Design Aussehen Farben",
        "Dark mode" => "night light black white theme design Nachtmodus hell schwarz weiß Design",
        "High contrast" => "accessibility readable Barrierefreiheit lesbar",
        "Language" => "german english translation locale deutsch englisch Übersetzung",
        "UI font size" | "UI zoom" => {
            "text size bigger larger smaller scale größer kleiner Textgröße Schriftgröße"
        }
        "Editor font size" | "Preview font size" => {
            "text size bigger larger smaller zoom größer kleiner Textgröße Schriftgröße"
        }
        "Editor font" | "Preview font" => "typeface family Schriftart",
        "Animations" => "motion effects reduce slow Bewegung Effekte",
        "Wrap long lines" => "word wrap line break soft wrap Zeilenumbruch Umbruch umbrechen",
        "Line spacing" => "line height Zeilenhöhe Zeilenabstand",
        "Tab width" | "Insert spaces for Tab" => "tab size indent indentation Einzug einrücken",
        "Clear undo histories" => "delete history Verlauf",
        "Animations: caret" | "Typewriter mode" => "cursor blink Einfügemarke",
        "Attachment location" | "Attachment subfolder name" | "Attachment specific folder" => {
            "image picture photo screenshot pasted folder Bilder Foto Bildschirmfoto Ordner"
        }
        "Show hidden files" | "Hidden folders" => {
            "dot files invisible verborgen unsichtbar Punktdateien"
        }
        "Daily note name" => "date format journal diary Datumsformat Tagebuch tägliche",
        "Calendar" | "Daily notes folder" => "journal diary Tagebuch tägliche Notiz",
        "First day of the week" => "monday sunday Montag Sonntag",
        "Spell check" | "Spell check languages" => {
            "spelling typo correction dictionary Rechtschreibung Tippfehler Wörterbuch"
        }
        "Status bar: word and character count" => {
            "word count count words Wörter zählen Zeichenzahl"
        }
        "Sidebar views" => "panel hide show icons ausblenden einblenden",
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
    let searching = !search.search.trim().is_empty();
    let words = search_words(&search.search);
    LAYOUT
        .iter()
        .filter(|(s, _)| searching || *s == section)
        .flat_map(|(s, heads)| {
            heads.iter().flat_map(move |(h, labels)| {
                labels.iter().filter_map(move |l| {
                    ITEMS
                        .iter()
                        .find(|i| i.label == *l && i.section == *s)
                        .map(|i| (*h, i))
                })
            })
        })
        .filter(|(_, i)| !searching || matches_words(&words, i))
        .collect()
}

pub fn in_more(section: Section, head: &str, label: &str) -> bool {
    LAYOUT
        .iter()
        .filter(|(s, _)| *s == section)
        .flat_map(|(_, heads)| heads.iter())
        .find(|(h, _)| *h == head)
        .and_then(|(_, ls)| {
            Some((
                ls.iter().position(|l| *l == MORE)?,
                ls.iter().position(|l| *l == label)?,
            ))
        })
        .is_some_and(|(m, i)| i > m)
}

pub fn parent_switch(label: &str) -> Option<fn(&mut AppConfig) -> &mut bool> {
    type Switch = fn(&mut AppConfig) -> &mut bool;
    static PARENTS: std::sync::LazyLock<rustc_hash::FxHashMap<&'static str, Switch>> =
        std::sync::LazyLock::new(|| {
            let switch = |label: &str| {
                ITEMS.iter().find_map(|it| match it.kind {
                    Kind::Bool(f) if it.label == label => Some(f),
                    _ => None,
                })
            };
            let mut m = rustc_hash::FxHashMap::default();
            for (_, heads) in LAYOUT {
                for (_, labels) in *heads {
                    let mut parent = None;
                    for l in *labels {
                        if *l == MORE {
                            continue;
                        }
                        if l.starts_with("    ") {
                            if let Some(f) = parent {
                                m.insert(*l, f);
                            }
                        } else {
                            parent = switch(l);
                        }
                    }
                }
            }
            m
        });
    PARENTS.get(label).copied()
}

type On = fn(&AppConfig) -> bool;

const HEADS: &[(&str, On)] = &[
    ("Ligatures", |c| c.module_ligatures),
    ("Git", |c| c.module_git),
    ("Calendar", |c| c.module_calendar),
    ("Spell check", |c| c.module_spell),
    ("Graph view", |c| c.module_graph),
    ("Virtual links", |c| c.module_vlinks),
    ("Collaboration", |c| c.module_collab),
    ("Terminal", |c| c.module_terminal),
    ("Browser tabs", |c| c.module_webview),
    ("Plugins", |c| c.module_plugins),
    ("D2 diagrams", |c| c.render_d2),
];

pub fn row_off(config: &AppConfig, label: &str) -> bool {
    static NEEDS: std::sync::LazyLock<rustc_hash::FxHashMap<&'static str, On>> =
        std::sync::LazyLock::new(|| {
            let mut m = rustc_hash::FxHashMap::default();
            for (head, labels) in LAYOUT.iter().flat_map(|(_, heads)| heads.iter()) {
                if let Some((_, on)) = HEADS.iter().find(|(h, _)| h == head) {
                    m.extend(labels.iter().skip(1).map(|l| (*l, *on)));
                }
            }
            let pdf: On = |c| c.module_pdf;
            m.extend([
                ("    Live button", (|c| c.module_live) as On),
                ("Virtual link colour", |c| c.module_vlinks),
                ("Re-render diagrams", |c| c.render_mermaid || c.render_d2),
                ("Page embed width (% of pane)", pdf),
                ("Default page embed height (px, 0 = natural)", pdf),
                ("Markdown preview engine", pdf),
                ("Typst embeds show", pdf),
            ]);
            m
        });
    NEEDS.get(label).is_some_and(|on| !on(config))
}

pub fn needs_professional(label: &str) -> bool {
    matches!(
        label.trim_start(),
        "Professional theme"
            | "Use default fonts and sizes"
            | "Ignore colour overrides, themes and snippets"
            | "Hide the caret trail"
            | "Hide the performance overlay"
            | "Hide new-tab images and quotes"
    )
}

pub fn headings(section: Section) -> Vec<&'static str> {
    LAYOUT
        .iter()
        .filter(|(s, _)| *s == section)
        .flat_map(|(_, heads)| heads.iter())
        .filter(|(_, labels)| {
            labels
                .iter()
                .any(|l| ITEMS.iter().any(|i| i.label == *l && i.section == section))
        })
        .map(|(h, _)| *h)
        .collect()
}

pub fn remove_binding<U>(state: &mut AppState<U>, entry: usize, binding: usize) {
    remove_binding_inner(&mut state.core_mut(), entry, binding);
}

fn remove_binding_inner(state: &mut CoreMut<'_>, entry: usize, binding: usize) {
    remove_binding_of(state.config, state.keymap, entry, binding);
    state.touch_config();
}

pub fn remove_binding_of(
    config: &mut AppConfig,
    keymap: &mut Keymap,
    entry: usize,
    binding: usize,
) {
    let mut v = keymap.bindings[entry].clone();
    if binding < v.len() {
        v.remove(binding);
    }
    set_bindings_of(config, keymap, entry, &v);
}

pub fn reset_binding<U>(state: &mut AppState<U>, entry: usize) {
    reset_binding_inner(&mut state.core_mut(), entry);
}

fn reset_binding_inner(state: &mut CoreMut<'_>, entry: usize) {
    reset_binding_of(state.config, state.keymap, entry);
    state.touch_config();
}

pub fn reset_binding_of(config: &mut AppConfig, keymap: &mut Keymap, entry: usize) {
    let d: Vec<Shortcut> = keymap.entries[entry].default.into_iter().collect();
    set_bindings_of(config, keymap, entry, &d);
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

pub fn example(label: &str, cfg: &AppConfig) -> Option<Result<String, String>> {
    #[cfg(feature = "calendar")]
    if matches!(label.trim(), "Daily note name" | "Daily notes folder") {
        let today = crate::calendar::Ymd::today();
        let p = match crate::calendar::daily_path(cfg, Path::new(""), today) {
            Ok(p) => p.to_string_lossy().replace('\\', "/"),
            Err(e) => return Some(Err(e)),
        };
        let note = if !crate::calendar::format_pins_one_day(&cfg.daily_format) {
            tr("Today: {path} (the name does not pin down one day, so the default is used)")
        } else {
            tr("Today: {path}")
        };
        return Some(Ok(fill(note, &[("path", &p)])));
    }
    let _ = (label, cfg);
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn rows_of_the_per_workspace_sections_map_to_workspace_keys_and_others_stay_global() {
        use iron_sheets_core::overrides::WORKSPACE_KEYS;
        const FEATURE_ROWS: [&str; 17] = [
            "newtab_quotes",
            "newtab_quotes_file",
            "newtab_quote",
            "page_embed_width",
            "page_embed_height",
            "render_mermaid",
            "mermaid_render",
            "render_d2",
            "d2_autoplay",
            "d2_speed",
            "d2_layout",
            "d2_theme",
            "d2_dark_theme",
            "d2_sketch",
            "md_preview_engine",
            "typst_embed",
            "hide_os_hidden_files",
        ];
        let mut reached = std::collections::BTreeSet::new();
        for it in ITEMS {
            let keys = row_keys(&it.kind);
            let scope = row_scope(&it.kind);
            match it.section {
                Section::General | Section::Toolbars | Section::Extensions | Section::Keyboard => {
                    assert_ne!(scope, Some(true), "{} is global only", it.label);
                }
                _ => {}
            }
            if matches!(
                it.label,
                "Language"
                    | "Keep undo history after closing"
                    | "Use system fonts"
                    | "Custom title bar"
            ) {
                assert_eq!(scope, Some(false), "{}", it.label);
            }
            if scope == Some(true) {
                reached.extend(keys);
            }
        }
        let missing: Vec<_> = WORKSPACE_KEYS
            .iter()
            .filter(|k| !reached.contains(**k) && !FEATURE_ROWS.contains(*k))
            .collect();
        assert!(missing.is_empty(), "no Settings row sets {missing:?}");
    }

    #[test]
    fn a_workspace_override_stays_in_its_workspace_and_saves_to_its_file() {
        let (_d, mut st) = crate::test_support::state_with(&[]);
        let def = AppConfig::default();
        st.config.show_line_numbers = !def.show_line_numbers;
        assert!(st.route_config(true));
        st.config.tab_width = 6;
        st.route_config(false);
        st.save_config_now();
        st.flush_session();
        assert_eq!(st.config_global.show_line_numbers, def.show_line_numbers);
        let on_disk = AppConfig::load(&st.dirs);
        assert_eq!(on_disk.show_line_numbers, def.show_line_numbers);
        assert_eq!(on_disk.tab_width, 6);
        assert!(
            st.store
                .load("test")
                .unwrap()
                .settings
                .get("show_line_numbers")
                .is_some_and(|v| *v == !def.show_line_numbers)
        );

        st.load_workspace(Workspace::new("other"));
        assert_eq!(st.config.show_line_numbers, def.show_line_numbers);
        assert_eq!(st.config.tab_width, 6);
        st.config.show_line_numbers = def.show_line_numbers;
        let back = st.store.load("test").unwrap();
        st.load_workspace(back);
        assert_eq!(st.config.show_line_numbers, !def.show_line_numbers);
        assert_eq!(st.config.tab_width, 6);
    }

    #[test]
    fn foreign_keys_in_a_workspace_file_are_stripped_and_reported_once() {
        let (_d, mut st) = crate::test_support::state_with(&[]);
        let mut ws = Workspace::new("odd");
        ws.roots = st.workspace.roots.clone();
        ws.settings.insert("sidebar_width".into(), 100.into());
        ws.settings.insert("show_line_numbers".into(), true.into());
        st.store.save(&ws).unwrap();
        st.load_workspace(ws);
        let errors = |st: &AppState| st.status.msgs.iter().filter(|m| m.error).count();
        assert_eq!(errors(&st), 1);
        assert!(!st.workspace.settings.contains_key("sidebar_width"));
        st.config.sidebar_width = 400.0;
        st.save_config_now();
        assert!(
            st.session_dirty_at.is_some(),
            "the stripped file is written back"
        );
        st.flush_session();
        assert_eq!(st.config_global.sidebar_width, 400.0);
        assert!(
            !st.store
                .load("odd")
                .unwrap()
                .settings
                .contains_key("sidebar_width")
        );
        st.status.msgs.clear();
        let again = st.store.load("odd").unwrap();
        st.load_workspace(Workspace::new("other"));
        st.load_workspace(again);
        assert_eq!(errors(&st), 0);
    }

    #[test]
    fn overrides_of_a_fresh_rootless_workspace_are_saved() {
        let dir = tempfile::tempdir().unwrap();
        let opts = crate::state::AppOptions::new(iron_sheets_core::paths::AppDirs::at(dir.path()));
        let mut st = AppState::new(
            std::sync::Arc::new(crate::test_support::NoopWaker),
            opts,
            (),
        );
        assert!(st.workspace.roots.is_empty());
        st.config.show_line_numbers = !st.config.show_line_numbers;
        st.route_config(true);
        st.flush_session();
        let name = st.workspace.name.clone();
        assert!(
            st.store
                .load(&name)
                .is_some_and(|w| w.settings.contains_key("show_line_numbers"))
        );
    }

    #[test]
    fn import_replaces_the_settings_and_reports_ignored_keys() {
        let (_d, mut st) = crate::test_support::state_with(&[]);
        st.config.ui_zoom = 1.5;
        st.route_config(false);
        st.config.show_line_numbers = true;
        st.route_config(true);
        let bytes = export_bytes(&mut st).unwrap();
        st.config.ui_zoom = 1.0;
        st.config.show_line_numbers = false;
        st.route_config(false);
        st.workspace.settings.clear();
        import_file(&mut st, iron_sheets_core::overrides::parse(&bytes).unwrap());
        assert_eq!(st.config.ui_zoom, 1.5);
        assert!(st.config.show_line_numbers);
        assert!(st.workspace.settings.contains_key("show_line_numbers"));
        assert!(
            !st.status.msgs.iter().any(|m| m.error),
            "{:?}",
            st.status.msgs.iter().map(|m| &m.text).collect::<Vec<_>>()
        );

        import_file(
            &mut st,
            iron_sheets_core::overrides::parse(
                br#"{"global": {"tab_width": "wide", "ui_zoom": 2.0}}"#,
            )
            .unwrap(),
        );
        assert_eq!(st.config.ui_zoom, 2.0);
        assert!(
            st.status
                .msgs
                .iter()
                .any(|m| m.error && m.text.contains("tab_width"))
        );
    }

    #[cfg(feature = "calendar")]
    #[test]
    fn daily_name_settings_show_todays_path() {
        let today = crate::calendar::format_name("YYYY-MM-DD", crate::calendar::Ymd::today());
        let mut cfg = AppConfig {
            daily_folder: "journal".into(),
            daily_format: "YYYY-MM-DD".into(),
            ..Default::default()
        };
        assert_eq!(
            example("    Daily note name", &cfg),
            Some(Ok(format!("Today: journal/{today}.md")))
        );
        cfg.daily_format = "MMMM".into();
        assert!(
            example("    Daily notes folder", &cfg)
                .is_some_and(|e| e.is_ok_and(|e| e.contains(&today) && e.contains("default")))
        );
        assert_eq!(example("Show line numbers", &cfg), None);
        for (folder, format) in [
            ("..", "YYYY"),
            ("/abs", "YYYY"),
            ("journal/", "YYYY"),
            ("a", "YYYY-MM-DD/"),
        ] {
            cfg.daily_folder = folder.into();
            cfg.daily_format = format.into();
            assert!(
                example("    Daily notes folder", &cfg)
                    .is_some_and(|e| e.is_err_and(|e| e.contains("must be a relative path"))),
                "{folder} / {format}"
            );
        }
    }

    use super::*;

    #[test]
    fn every_changed_item_resets_to_its_default_alone() {
        let mut def = AppConfig::default();
        let ws = &mut Workspace::default();
        for it in ITEMS {
            let mut cfg = AppConfig::default();
            assert!(
                !reset_item(&it.kind, (&mut cfg, &mut def), ws, false),
                "{} starts at its default",
                it.label
            );
        }
        let mut cfg = AppConfig::default();
        let wrap = ITEMS
            .iter()
            .find(|i| matches!(i.kind, Kind::Bool(_)))
            .expect("a checkbox");
        let Kind::Bool(f) = wrap.kind else {
            unreachable!()
        };
        *f(&mut cfg) = !*f(&mut cfg);
        cfg.tab_width += 1;
        assert!(reset_item(&wrap.kind, (&mut cfg, &mut def), ws, false));
        assert!(reset_item(&wrap.kind, (&mut cfg, &mut def), ws, true));
        assert!(!reset_item(&wrap.kind, (&mut cfg, &mut def), ws, false));
        assert_eq!(cfg.tab_width, def.tab_width + 1, "other settings stay");
        cfg.colors_dark.insert("accent".into(), "#ff0000".into());
        assert!(reset_item(
            &Kind::Color("accent"),
            (&mut cfg, &mut def),
            &mut Workspace::default(),
            true
        ));
        assert!(cfg.colors_dark.is_empty());
    }

    #[cfg(feature = "git")]
    #[test]
    fn workspace_rows_reset_to_empty_alone() {
        let (mut cfg, mut def) = (AppConfig::default(), AppConfig::default());
        let mut ws = Workspace::default();
        ws.git.include = vec!["a".into()];
        ws.git.name = "Ann".into();
        ws.git.hidden_repos = vec!["/r".into()];
        let kind = |label: &str| {
            &ITEMS
                .iter()
                .find(|i| i.label.trim() == label)
                .expect("item")
                .kind
        };
        for label in [
            "Look for repositories only in these folders",
            "Author name in this workspace",
            "Repositories in the Git panel",
        ] {
            let k = kind(label);
            assert!(
                reset_item(k, (&mut cfg, &mut def), &mut ws, false),
                "{label}"
            );
            assert!(reset_item(k, (&mut cfg, &mut def), &mut ws, true));
            assert!(!reset_item(k, (&mut cfg, &mut def), &mut ws, false));
        }
        assert!(ws.git.is_empty());
        ws.git.email = "a@x.org".into();
        let name = kind("Author name in this workspace");
        reset_item(name, (&mut cfg, &mut def), &mut ws, true);
        assert_eq!(ws.git.email, "a@x.org", "other rows stay");
    }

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
        for typo in ["ntoes", "nodes", "Nottes", "noets"] {
            let near = PathState::Outside(Some("notes".into()));
            assert_eq!(ws(typo), near, "{typo}");
        }
        assert_eq!(ws("motel"), PathState::Outside(None), "two letters off");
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
        assert_eq!(
            poll_browse(&mut s, &mut cfg, &mut Workspace::default()),
            Ok(false)
        );
        assert!(s.editing.as_ref().is_some_and(|e| e.fresh));
    }

    #[test]
    fn browse_while_editing_a_path_item_replaces_that_item() {
        use crate::dialogs::Pick;
        let root = PathBuf::from("/w");
        let mut ws = Workspace {
            roots: vec![root.clone()],
            ..Default::default()
        };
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
        assert_eq!(poll_browse(&mut s, &mut cfg, &mut ws), Ok(true));
        assert_eq!(cfg.vlinks_folders, ["c", "b"]);
        assert!(s.editing.is_none(), "the edit is done");
    }

    #[test]
    fn browse_result_fills_the_row_it_was_started_for() {
        use crate::dialogs::Pick;
        let root = PathBuf::from("/w");
        let mut ws = Workspace {
            roots: vec![root.clone()],
            ..Default::default()
        };
        let mut cfg = AppConfig::default();
        let mut s = SettingsUi::default();
        let send = |s: &mut SettingsUi, label: &'static str, p: Pick| {
            s.start_browse(label).send(p).expect("send");
        };
        assert_eq!(poll_browse(&mut s, &mut cfg, &mut ws), Ok(false));
        send(
            &mut s,
            "    Only these folders",
            Pick::Folder(root.join("a").join("b")),
        );
        assert_eq!(poll_browse(&mut s, &mut cfg, &mut ws), Ok(true));
        assert_eq!(cfg.vlinks_folders, ["a/b"]);
        assert!(s.browse.is_none());
        send(
            &mut s,
            "    Only these folders",
            Pick::Folder(root.join("a").join("b")),
        );
        assert_eq!(
            poll_browse(&mut s, &mut cfg, &mut ws),
            Ok(false),
            "no duplicate"
        );
        send(
            &mut s,
            "New-tab background images",
            Pick::Files(vec![PathBuf::from("/i.png")]),
        );
        assert_eq!(poll_browse(&mut s, &mut cfg, &mut ws), Ok(true));
        assert_eq!(
            cfg.newtab_images,
            [PathBuf::from("/i.png").display().to_string()]
        );
        send(&mut s, "New-tab background images", Pick::Cancelled);
        assert_eq!(poll_browse(&mut s, &mut cfg, &mut ws), Ok(false));
        send(&mut s, "New-tab background images", Pick::FilesUnavailable);
        assert!(poll_browse(&mut s, &mut cfg, &mut ws).is_err());
        drop(s.start_browse("New-tab background images"));
        assert_eq!(poll_browse(&mut s, &mut cfg, &mut ws), Ok(false));
        assert!(s.browse.is_none(), "a dead picker thread frees the button");
    }

    #[test]
    fn every_option_is_placed_once_on_its_page() {
        for it in ITEMS {
            assert_eq!(
                places(it.label),
                places(it.label)
                    .into_iter()
                    .filter(|(s, _)| *s == it.section)
                    .take(1)
                    .collect::<Vec<_>>(),
                "{:?} has exactly one home, on its own page",
                it.label
            );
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
            assert_eq!(places(l), [(Section::Editor, "Caret")], "{l}");
        }
        assert_eq!(
            places("Animations: file tree"),
            [(Section::Appearance, "Animations")]
        );
        assert_eq!(
            places("Custom title bar"),
            [(Section::Appearance, "Interface")]
        );
    }

    #[test]
    fn a_closed_keyboard_group_keeps_only_its_header_row() {
        let rows = vec![
            KbRow::Group("File"),
            KbRow::Cmd(1),
            KbRow::Cmd(2),
            KbRow::Group("Edit"),
            KbRow::Cmd(3),
        ];
        assert_eq!(
            fold_groups(rows, &["File"]),
            [KbRow::Group("File"), KbRow::Group("Edit"), KbRow::Cmd(3)]
        );
    }

    #[test]
    fn keyboard_rows_are_grouped_by_menu_and_bound_by_default() {
        let km = Keymap::defaults();
        let rows = keyboard_groups(&km, "", KbShow::default());
        assert_eq!(rows.first(), Some(&KbRow::Group("File")));
        let cmds: Vec<usize> = rows
            .iter()
            .filter_map(|r| match r {
                KbRow::Cmd(i) => Some(*i),
                KbRow::Group(_) => None,
            })
            .collect();
        assert!(cmds.iter().all(|&i| !km.bindings[i].is_empty()));
        let all = keyboard_groups(&km, "", KbShow::All);
        assert!(all.len() > rows.len());
        let groups: Vec<&str> = all
            .iter()
            .filter_map(|r| match r {
                KbRow::Group(g) => Some(*g),
                KbRow::Cmd(_) => None,
            })
            .collect();
        let mut sorted = groups.clone();
        sorted.sort_by_key(|g| KB_GROUPS.iter().position(|k| k == g));
        sorted.dedup();
        assert_eq!(groups, sorted, "each group once, in menu order");
        let unbound = keyboard_groups(&km, "", KbShow::Unbound);
        assert!(unbound.iter().all(|r| match r {
            KbRow::Cmd(i) => km.bindings[*i].is_empty(),
            KbRow::Group(_) => true,
        }));
        assert!(groups.contains(&"Editor"));
        let editor_key = km
            .entries
            .iter()
            .position(|e| matches!(e.scope, crate::keymap::Scope::Editor(_)))
            .expect("editor key");
        let at = all.iter().position(|r| *r == KbRow::Cmd(editor_key));
        let head = at.and_then(|at| {
            all[..at].iter().rev().find_map(|r| match r {
                KbRow::Group(g) => Some(*g),
                KbRow::Cmd(_) => None,
            })
        });
        assert_eq!(head, Some("Editor"));
    }

    #[test]
    fn keyboard_filter_text_searches_bound_and_unbound() {
        let km = Keymap::defaults();
        let unbound = km
            .entries
            .iter()
            .enumerate()
            .find(|(i, e)| km.bindings[*i].is_empty() && e.title.len() > 6)
            .map(|(_, e)| e.title)
            .expect("an unbound command");
        let rows = keyboard_groups(&km, unbound, KbShow::Bound);
        assert!(
            rows.iter()
                .any(|r| matches!(r, KbRow::Cmd(i) if km.entries[*i].title == unbound))
        );
    }

    #[test]
    fn indented_rows_under_a_switch_know_it() {
        let mut c = AppConfig::default();
        let f = parent_switch("    Minimap width").expect("minimap is a switch");
        c.minimap = false;
        assert!(!*f(&mut c));
        c.minimap = true;
        assert!(*f(&mut c));
        assert!(parent_switch("    Heading line spacing").is_none());
        assert!(parent_switch("Minimap").is_none());
    }

    #[test]
    fn rarely_changed_rows_sit_under_more() {
        assert!(!in_more(Section::Appearance, "Colors", "Accent"));
        assert!(in_more(Section::Appearance, "Colors", "Math colour"));
        assert!(in_more(
            Section::Appearance,
            "Theme",
            "    Hide the caret trail"
        ));
        assert!(needs_professional("    Hide the caret trail"));
        assert!(!needs_professional("Professional mode"));
        for (s, heads) in LAYOUT {
            for (h, ls) in *heads {
                let shown = ls.iter().position(|l| *l == MORE).unwrap_or(ls.len());
                assert!(shown <= 8, "{s:?} {h}: {shown} rows before More");
            }
        }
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
    fn a_switched_off_module_keeps_only_its_own_row() {
        for (head, on) in HEADS {
            let labels = LAYOUT
                .iter()
                .flat_map(|(_, heads)| heads.iter())
                .find(|(h, _)| h == head);
            let Some((_, labels)) = labels else { continue };
            let row = |l: &str| ITEMS.iter().find(|i| i.label == l);
            let Some(first) = row(labels[0]) else {
                continue;
            };
            let Kind::Bool(f) = first.kind else {
                panic!("{head}: the first row is its switch");
            };
            let mut c = AppConfig::default();
            for want in [true, false] {
                *f(&mut c) = want;
                assert_eq!(on(&c), want, "{head}: the switch of the first row");
                assert!(!row_off(&c, labels[0]), "{head}: its own row stays");
                for l in labels.iter().skip(1).filter(|l| **l != MORE) {
                    assert_eq!(row_off(&c, l), !want, "{head}: {l}");
                }
            }
        }
    }

    #[test]
    fn rows_of_compiled_out_features_are_absent() {
        let has = |label: &str| ITEMS.iter().any(|i| i.label == label);
        assert_eq!(has("Code highlighting"), cfg!(feature = "codehl"));
        assert_eq!(has("Render Mermaid diagrams"), cfg!(feature = "mermaid"));
        assert_eq!(has("Re-render diagrams"), cfg!(feature = "mermaid"));
        assert_eq!(has("Render D2 diagrams"), cfg!(feature = "d2"));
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
            "Back and forward buttons",
            "New tab button",
            "View mode buttons",
            "Sync button",
            "    Source button",
            "    Live button",
            "    Split button",
            "    Preview button",
            "Sidebar button",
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
    fn a_sidebar_view_dragged_onto_another_takes_its_place() {
        let mut l: Vec<String> = Vec::new();
        let order = |l: &[String]| -> Vec<SidebarView> {
            sidebar_layout(l).into_iter().map(|o| o.0).take(3).collect()
        };
        let [a, b, c] = [
            SidebarView::ALL[0],
            SidebarView::ALL[1],
            SidebarView::ALL[2],
        ];
        place_sidebar_view(&mut l, a, c);
        assert_eq!(order(&l), [b, c, a]);
        place_sidebar_view(&mut l, a, b);
        assert_eq!(order(&l), [a, b, c]);
        set_sidebar_view_shown(&mut l, b, false);
        place_sidebar_view(&mut l, c, a);
        assert_eq!(order(&l), [c, a, b]);
        assert!(
            sidebar_layout(&l).contains(&(b, false)),
            "hidden stays hidden"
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
        assert_eq!(matching_items(&AppConfig::default(), "zzzz"), 0);
        assert!(matching_items(&AppConfig::default(), "") >= 18);
        assert!(matching_items(&AppConfig::default(), "autosave") >= 2);
        assert!(matching_items(&AppConfig::default(), "Typst") >= 2);
    }

    #[test]
    fn everyday_german_words_find_their_setting_in_any_order() {
        let found = |q: &str, label: &str| {
            let words = search_words(q);
            let mut hits = ITEMS.iter().filter(|i| matches_words(&words, i));
            assert!(hits.any(|i| i.label.trim() == label), "{q}: {label}");
        };
        found("größer", "Editor font size");
        found("schriftgrösse", "Editor font size");
        found("Backup", "Export settings");
        found("einzug", "Tab width");
        found("Zeilenumbruch", "Wrap long lines");
        found("bilder ordner", "Attachment location");
        found("verborgen", "Show hidden files");
        assert!(means_keyboard("Tastatur") && means_keyboard("hotkey"));
        assert_eq!(shortcut_words("shortcut Bold"), "Bold");
        assert_eq!(matching_commands(&Keymap::defaults(), "bold"), 1);
        assert!(means_keyboard("key bind") && means_keyboard("Kürzel"));
        assert!(!means_keyboard("dark") && !means_keyboard(" "));
        assert!(!means_keyboard("cut") && !means_keyboard("ding"));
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
        st.math = std::sync::Arc::new(Rec(seen.clone()));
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
            matching_items(&AppConfig::default(), "status bar") >= 5
                && matching_items(&AppConfig::default(), "font") >= 5
                && matching_items(&AppConfig::default(), "colour") >= 10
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
        fresh_new.set_hide_os_hidden(st.config.hide_os_hidden_files);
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
        fresh_old.set_hide_os_hidden(st.config.hide_os_hidden_files);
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
