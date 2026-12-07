# iron sheets

The name is put together from iron, because of rust, and sheets, because it's a note editor.

A native Markdown (and Typst) note editor written in Rust (egui/eframe), inspired by editors like [Obsidian](https://obsidian.md/) and [ZenNotes](https://zennotes.org/). Built for speed: fast start, fast note opening, smooth typing, thousands of notes.

This project has Typst support, so inline math supports the Typst Syntax. There is an auto detection for what you are using, but if you want to specify it directly take a look in the settings under preview. 

Another differentiating feature is the synchronized scrolling in the split view, which works like a charm.

## Build and run

Needs Rust 1.95 or newer. Targets: primaly Linux with Wayland, but X11 and Windows are supported (although not thoroughly tested).

```sh
cargo run --release
# other options -> you dont really need them if you just use the settings
cargo run -p iron-sheets --release -- [FOLDER...] [NOTE...]
cargo run -p iron-sheets --release -- --workspace Work ~/notes ~/projects/docs
cargo run -p iron-sheets --no-default-features --features ui-egui,wayland,x11   # minimal: no Typst, no optional modules (smaller; add `accesskit` to keep screen-reader support)
cargo test --workspace
scripts/check-features.sh   # cargo check of every optional feature, alone and left out
cargo test -p iron-sheets --profile perf --test perf -- --nocapture --test-threads 1   # perf tests: release speed, thin LTO (fat LTO on the test binary is slow and memory-hungry)
```

Release binary size (Linux, default features, stripped): 61.15 MB (fat LTO). The Linux binary needs glibc 2.36 or newer and an lld or mold linker (RELR and identical code folding in `.cargo/config.toml`). Details: [docs/features.md](docs/features.md#binary-size).

Cargo features of `iron-sheets` (on by default unless marked off; `--no-default-features --features ui-egui,...` picks a subset):

| Feature | What it adds |
|---|---|
| `ui-egui` | the egui frontend (required) |
| `typst` | `.typ` notes, Typst math, symbol panel, embedded Typst fonts; Export... to PNG, SVG, HTML, Markdown and text (also for Markdown notes) |
| `pdf` | Typst PDF export (PDF/A, PDF/UA, page range; also for Markdown notes) |
| `typst-packages` | `@preview` Typst packages downloaded over HTTPS |
| `mermaid` | ` ```mermaid ` blocks as diagrams |
| `codehl` | syntax colours in fenced code blocks |
| `font-lilex` | the embedded Lilex editor font (else Hack) |
| `kanban` | Kanban boards |
| `git` | Git status, diff gutter and a Git panel |
| `calendar` | Calendar sidebar tab and daily notes |
| `quotes` | a random quote on the empty-tab page (off by default) |
| `spell` | spell check in the source editor |
| `wayland`, `x11` | Linux windowing backends; a Linux build needs at least one |
| `accesskit` | the screen-reader tree |
| `image-extra` | gif, webp and bmp images |
| `excalidraw` | `.excalidraw` viewer and `![[drawing]]` embeds |
| `pdf-view` | `.pdf` viewer tab (hayro); with `pdf` also the Typst preview and an optional Typst-rendered Markdown preview |
| `webview` | browser tabs (off by default; Linux needs `libwebkit2gtk-4.1`) |
| `collab` | live note sharing, peer to peer (off by default) |
| `plugins` | sandboxed WASM plugins from `<config>/plugins` (off by default): palette commands, editor decorations, a Plugins sidebar panel, reacting to save/edit/index; approved per plugin in Settings > Plugins ([author guide](docs/plugins.md), [plan](docs/plans/plugins.md)) |
| `system-fonts` | lazy system fallback fonts for CJK, Arabic, Indic, ... |
| `i18n` | German interface and Settings > Language (Fluent catalogues; off: English only) |

Details, limits and measurements per feature: [docs/features.md](docs/features.md). What each feature, module and setting extends, and how to add one: [docs/extensions.md](docs/extensions.md).

A config file that sets `module_kanban`, `module_git` or `module_calendar` (or `newtab_quotes`) still loads in a build without that feature; the setting is ignored.

Folders given on the command line become roots of the current workspace; files open as tabs. Config, workspaces and the session live in the platform config folder (override with `IRON_SHEETS_HOME`).

### Linux desktop application

To install the binary, desktop entry (`assets/iron-sheets.desktop`), and icons (`assets/icon.{png,svg}`) to `~/.local` (so launchers and Wayland task bars pick up the app and its icon):

```sh
cargo build -p iron-sheets --release
scripts/install-linux.sh
```

Set `PREFIX` / `DESTDIR` for system-wide or package installs (e.g. `PREFIX=/usr DESTDIR="$pkgdir" scripts/install-linux.sh`), or pass `--uninstall` to remove it.

## Cool Features

### Workspaces
instead of a vault:
- first added folder becomes root
- you can put in folders from multiple locations without symlinks

### Markdown
Full GitHub-flavoured support. In the preview a single newline inside a paragraph is a line break, as in Obsidian (Settings > Preview "Line breaks as typed"; off joins the lines with a space, CommonMark). Code spans and blocks use the editor font and ligate exactly as in the source ("Ligatures in code").

Inline HTML (module "Inline HTML", Settings > Modules, on by default): `<kbd>Ctrl</kbd>` shows as a key, and `<sup>`, `<sub>`, `<mark>`, `<u>`/`<ins>`, `<s>`/`<del>`, `<b>`, `<i>`, `<code>` as formatting, in the preview and in Live preview (a tag pair on one line; the tags hidden while no caret is on the line). Off shows the tags as written. One table (`iron_sheets_md::inline_style`) lists the tags, so another one is a single row there.

### Wiki links
Instead of the usual `()[]`, `[[]]` is also supported. Hovering with CTRL also shows a popup to the linked file.

### Tabs and split leaves
The editor area is an [egui_dock](https://crates.io/crates/egui_dock) area (always on). Drag a tab onto a tab bar (inserts at that slot), into a leaf (joins it), onto a leaf's edge (splits), or off the dock / onto the "New window" target over a tab bar's right-hand controls (a native OS window; Escape cancels). The tab menu has Close, Close others, Close tabs to the right, Close all, Copy path, Reveal and "Move to new window" / "Move to main window"; middle-click closes, double-click on free tab-bar space opens a tab, a tree file dropped on a tab bar opens at that slot. Each leaf's tab bar carries the controls of the tab it shows: history arrows and "+" at the left, view mode and Sync at the right (a narrow leaf folds the modes into one "Mode" menu); an overflowing bar scrolls with the wheel and gets an "Open tabs" menu. The active tab has its editor; a Markdown or Typst tab in another leaf shows its preview read-only (a click activates it). Closing a window closes its tabs (unsaved ones are asked about in the main window); the app counts as focused while any of its windows is. The layout (splits, leaf order, windows with size and, outside Wayland, position) is saved with the session; a window the OS cannot set up within 2 s gives its tabs back to the main window. Measurements: [docs/features.md](docs/features.md#tabs-and-split-leaves).

A tab keeps its Back / Forward history when it is reopened (Ctrl+Shift+T) and after a restart; Back / Forward also bring back each entry's view mode (Split stays Split after a detour through an image). A note or PDF shown again without a target (link, tree, quick open, Back / Forward) comes back where it was left: editor and preview at the same source line (re-applied while images and embeds above load, until the first input), caret, PDF page and zoom. Settings > Editor > "Top space" and "End space" give scrollable room above the first and below the last line in the editor and Markdown preview (fraction of the viewport). A setting that belongs to several topics is shown on each of their Settings pages (Typst > "Typst in Markdown notes" holds the preview engine, Typst embeds and math rows; Editor > Embeds the embed height and Typst embed rows), with "Also in …" links that jump to the other places; search lists each setting once and also finds it by topic words ("typst", "latex", "pdf"). Settings show live examples where a value is a pattern (daily note path for today, where a pasted image would go), and dragging a file from the tree over a note shows the link it will insert. Recent notes (saved with the session) come first in quick open (Ctrl+O, empty query) and on the new-tab page; the commands last run from the command palette come first there.

### Split view
(source | preview, also source-only and preview-only) with **synchronized scrolling** in both directions, block-accurate.

### Live preview
A fourth view mode for Markdown notes (Source / **Live** / Split / Preview; Ctrl+E cycles through it, the palette and View > Editor mode have "Live preview mode", the mode switch (each tab bar, four segments; "+" sits left next to the history arrows) and the compact "Mode" menu have it; Alt+1..4 pick Source / Live / Split / Preview): one editor pane (no scroll sync) that shows the source of every line a caret or selection touches and renders every other line in place: `#` heading markers hidden (headings larger per level, also on the caret line so lines never jump), `**` `*` `~~` `==` and inline-code backticks hidden, `[text](url)` / `[text][ref]` show only the text, `[[Note|alias]]` only the alias (`[[Note]]` the name; Ctrl+click opens it as in Source), `-` `*` `+` bullets as `•`, task boxes as `☐` / `☑`, `>` as a quote bar, rules as a line. The bytes stay where they are (concealed ones get a near-zero-width transparent format), so selection, copy, find and the file are unchanged; the caret never sits in concealed text, because its line is always shown as source (Up/Down into a rendered line put the caret at the char under it, and that line turns to source). Moving the caret lays out only the line it leaves and the one it enters. Blocks outside the caret and selections are shown rendered too: a display formula `$$ ... $$` (one line or several) centred as in the preview (same renderer and bitmap cache, rendered off the UI thread: a box of about its height while it renders, its source in red with the message on hover when it fails, plain source without the `typst` feature or with math in Markdown off); an image alone on its line (`![alt](path)`, `![[pic.png|200]]`) at most as wide as the pane (the preview's image cache and background decode: a box while it loads, a missing file as red source); a fenced code block on the code background with its fences as empty rows; a ` ```mermaid ` fence as its diagram (the preview's renderer and image cache, off the UI thread and debounced after edits: a box while it first renders, the last render while a newer one does, its source in red with the message on hover when it fails, plain code without the `mermaid` feature or with "Render Mermaid diagrams" off; links in it are not clickable here). A click on a rendered formula, image or diagram puts the caret at its first byte and shows its source; Up / Down into a block do the same. Task items show the box without the bullet (numbered ones keep their number: `1. ☐ x`); a click on a rendered box toggles it (`[ ]` / `[x]`, one undo step, the caret stays). Tables are drawn as a grid (header background, column alignment from the delimiter row, cells as inline Markdown only, so a cell `-` or `1.` shows as it is and `\|` as a pipe; columns as wide as their widest cell, and when the table is wider than the pane the widest columns shrink and their cells wrap); each table line stays its own unit as tall as its grid row, only the rows near the view are styled, measured and laid out (columns as wide as the widest cell measured so far, so a wider cell further down widens its column when scrolled to), typing in a cell lays out that row only; a click on a cell puts the caret at the byte under the pointer. The grid stays while the caret edits a cell in place: that cell shows its source (the other cells stay rendered; source wider than the column wraps in the cell), the caret, selection and IME position are drawn in the cell's galley, and the cells are read from the note's text every time (no table model is kept, so grid and text cannot drift). Left / Right step over pipes and padding into the next or previous cell (and row, and out of the table at its ends), Up / Down go to the cell under the caret in the row above or below, Home / End to the cell's ends; Tab / Shift+Tab go to the next / previous cell (Tab in the last cell adds a row), Enter to the same column in the row below (adding a row at the end), Shift+Enter types `<br>`, Esc puts the caret on the line below the table; a typed `|` is escaped (`\|`), Backspace / Delete stop at the cell's ends, a paste of spreadsheet cells (tab-separated) fills cells and adds rows and columns, other pasted lines are joined by `<br>`. When the caret leaves a table this view edited (not by undo / redo, not another note shown in the tab since), the table is padded again (`table::format`) as an undo step of its own (one Ctrl+Z gives the unpadded text back). A selection across cells, or several selections in one table, show the table's source. The right-click menu on a table has a Table submenu (insert row above / below, delete row, insert column left / right, delete column, align left / center / right / none, format table); the palette has the same as `Table: ...` commands (`table.*`), each one undo step, and "Insert table" (3 columns, header and one row, on its own lines, caret in the first cell). Dragging a row or column grip near the pane's top or bottom edge scrolls the pane. The pure table logic is `crates/md/src/table.rs` (cells, motions, Tab / Enter moves, row and column ops, alignment, format, spreadsheet paste). Callouts (`> [!note] Title`, Obsidian's types and colours) show their type as a coloured label (`[!`, `]` and the fold sign hidden) on a background of that colour; the caret's line shows its source as on any quote line. The editor's seam for this: a unit's sections may conceal it and ask for a row height (`Sections::replaced`); the view paints the block over that row and maps any point on it to the unit's first byte. Inline formulas `$x$` (the shared `$` rule: not in code, not `\$`, `$ x $` as Typst writes it) show rendered on every line without a caret: the source is concealed, the first `$` becomes a no-break space as wide as the formula, the line is as tall as the formula needs (text centred, the formula on its baseline, as in the preview; in a heading at the heading's size); the same renderer and bitmap cache as the preview, off the UI thread, looks kept by the formula's text hash; while it renders the source shows, a formula that fails shows its source in red (message on hover), without the `typst` feature or with math off the source shows; a formula being typed is not rendered per keystroke. Front matter (a `---` block at the note's start) is a compact properties block while no caret is in it: the `---` lines thin rows, each `key: value` line with the key dimmed and the value in the text colour (no YAML parser: nested values show as they are), on a faint background; a caret in it shows its source. Still shown as source: tables inside quotes or list items, tables over 64 KB, inline math in table cells or over a line break, footnotes, an inline HTML tag pair over a line break, Excalidraw drawings, remote images, fences inside quotes or list items, a formula with text after its closing `$$` (find marks matches inside a rendered block only when it moves the caret there); notes above the highlight limit (300 KB by default) stay in source with a status bar note. Measurements: [docs/features.md](docs/features.md#live-preview).

**Editable embeds.** A note embed alone on its line (`![[Note]]`, `![[Note#Heading]]`, alias ignored) is a box in Live preview that shows the note (as Live preview) and edits it in place: a click in the box (or Down from the line above, Up from the line below) puts the caret in the embedded note; typing, selection, paste, undo / redo (the embedded note's own history), formatting keys and Ctrl+S act on that note, which gets the dirty mark, autosave and every other open view of it updated live (other tabs on it keep their caret on their text: selections of all views are mapped through every change, `Doc::map_selections`, instead of clamped). Arrow keys at the box's first or last line (Left / Right at its ends) and Esc hand the caret back to the note around it (Esc puts it on the embed's line, which shows its source); a click on the box title does the same, Ctrl+click opens the note. A `#Heading` box shows and edits that heading's section only (found again after every change; an edit reaching out of it, such as Delete at its end, is refused). Boxes are as tall as their note, at most Settings > Preview > "Maximum embed height (rows)" (default 40; then they scroll). Embeds inside embeds are boxes too, editable down to Settings > Editor > "Editable embed depth" (default 2, 0 = read-only boxes), read-only below that and shown down to depth 4, then a one-line hint; a note already shown above (also the note itself) is a one-line "embed cycle" hint. Other states: a missing note is a red line with Create (no Create while the index is still filling), an unreadable one a red line with Retry, a note above 300 KB a read-only box, a note being read (in the background) an empty box of its last height, a removed heading a red line. Source view shows the same box below the embed's line (the line stays source; "Show embeds in Source", default on). Preview is unchanged (read-only embeds). Every box runs the editor's own view over a tab of its own (`crates/ui-egui/src/editor/embed.rs`); only boxes on screen are laid out. Shortcuts: one view has the keyboard at a time (the others are ready for a click); no completion popup, context menu or find inside a box; a selection never spans a box border; the mouse wheel scrolls the note around a box (a box at its maximum height scrolls by its caret or scroll bar). Measurements: [docs/features.md](docs/features.md#editable-embeds).

**Folding embeds.** Every embed (note, `.typ` source, PDF or Typst page) has a fold triangle in its title row in the preview and in the Source and Live boxes; folded it is its title row only, for the session (the editor per tab, the preview per note), and "Embeds: Collapsed" starts them folded. Page embeds have a title row in the preview too ("» Doc.typ › Page 2 of 3", Ctrl+click opens the file); Settings > Preview > Embeds & hover sets the page width (% of the pane) and a default page height. Details: [docs/features.md](docs/features.md#folding-embeds-and-embed-sizes).

Rendered display formulas, Mermaid diagrams and tables have an "edit source" button (`</>`, top right); a click on a formula or diagram no longer turns it to source, a click on a table cell still edits that cell. Tables drawn as grids have a `+` right of the header (add a column) and under the last row (add a row), a handle on the hovered row (insert above/below, clear, delete) and on the hovered header cell's top border (insert left/right, clear, delete, alignment). Dragging (or Shift+clicking) from one cell into another selects a block of cells: Delete empties them, Ctrl+C copies them as tab-separated text, typing empties them and writes into the cell under the caret, a paste fills cells from the block's top left.

### Typst
`.typ` notes with a live page preview (incremental compile, diagnostics strip that jumps to the line, click on the page jumps to the source, PDF export; the preview is the PDF viewer, so find, selection, thumbnails and invert work there too; a page embedded in a note, `![[Doc.typ]]` or `![[x.pdf]]`, opens on Ctrl+click, middle-click opens it in a new tab; setting "Typst embeds show" switches `.typ` embeds and hovers to the highlighted source). `$...$` and `$$...$$` in Markdown are **Typst or LaTeX math**, detected per formula by default (setting "Math syntax": Auto, Typst or LaTeX; optional labels say which syntax each display or inline formula was rendered in), rendered as images in the preview, pixel-aligned and with the weight of the body text. The LaTeX converter (`crates/typst-engine/src/latex.rs`, no package needed) covers environments (`pmatrix` `bmatrix` `Bmatrix` `vmatrix` `Vmatrix` `smallmatrix` `array` `cases` `align(*)` `gather` `equation`), plain-TeX `\pmatrix{a & b \cr c & d}`, `\dfrac` `\tfrac` `\cfrac` `\binom`, `\left. \right.`, `\not`, `\boxed`, `\underbrace`/`\overbrace` with labels, `\xrightarrow`, `\substack`, `\hspace`, the font commands, `\phantom`, `\cancel`/`\bcancel`, and about 830 symbol commands (its own table, then the symbol map of the [tex2typst-rs](https://crates.io/crates/tex2typst-rs) crate for commands it does not know); an unknown command shows its error in place of the formula. `$x + y $` and `$ x + y $` count as math; prices like `$5 and $10` stay text (rule in `crates/md/src/math.rs`; setting "Lenient inline math" also takes plain words, `$NN dot $`).

### Draw a symbol
sidebar panel where you draw a symbol and get the matching Typst symbols (Ctrl+Z takes back the last stroke); search by name; insert as name, `#sym.name` or character depending on context, and as LaTeX in LaTeX math (`\leq`, `\mathbb{R}` for ℝ, `\mathfrak{g}` for 𝔤).

### Editor
syntax highlighting (Markdown and Typst), list continuation, Tab/Shift+Tab indent (Settings > Editor: "Tab width" slider 1-8, default 2, and "Insert spaces for Tab", default on; off types a tab character, painted as wide as the width; list indent uses the width, ordered items at least 4), `#tag` completion (the wiki-link popup lists existing tags, best match then most used; Enter or Tab inserts it; not in code, math, headings or after `[[Note#`), Ctrl+Shift+B/I/K/\` formatting, find and replace (F3) with an optional regular-expression mode (`.*` toggle; `^`/`$` per line, `$1`/`${name}` in the replacement), move line (Ctrl+Shift+Up/Down or Alt+Up/Down), copy line up/down (Alt+Shift+Up/Down), Alt+X / Alt+C cut / copy, multiple carets: Ctrl+Alt+Up/Down adds a caret on the line above/below (same character column), Ctrl+D selects the word at the caret and then each next occurrence (whole words when a whole word is selected, wrapping at the end), Alt+click adds a caret, Esc keeps only the newest (primary) one; typing, Backspace/Delete, Enter (list continuation at each caret), paste, cut/copy (one line per selection) and every motion key with or without Shift act at all carets, one undo step for all (the three keys are rebindable in Settings > Keyboard shortcuts).

Multiple cursors: Alt+click adds a cursor, Alt+drag a selection, Alt+double-click a word (all cursors blink together; ones that run into each other merge). Ctrl+D adds the next occurrence, Ctrl+Shift+L every occurrence, Ctrl+Alt+Up/Down a cursor above/below, Ctrl+U takes back the last added cursor, Esc keeps only the main one; every key is in Settings > Keyboard.

### Editor engine
The source pane's text widget is the editor view (`crates/ui-egui/src/editor/view.rs`) for every note; egui's `TextEdit` editor was removed in slice S8 (docs/plans/text-widget.md). The view lays out only the visible lines (per-line galleys from `editor/paragraphs.rs`) and edits through one transaction path with delta undo; the undo history is bounded (32 MiB per document). The old `"editor_engine"` config key still loads but has no effect and no Settings row.

Typing, deletion, paste, cut, IME, all cursor motions (character, word, row, line, page, document; Shift selects), Tab / Shift+Tab, line move and copy, formatting shortcuts, bracket auto-close and undo/redo work; commands, find/replace and Kanban moves are undoable in the same history. Everything around the text works as before: wiki-link completion, Ctrl+click and hover preview on links, find highlights, line numbers and Git change marks with the hunk popup, the context menu with spelling suggestions, spell squiggles, code-fence colours, pasted images, dropping a file from the tree and middle-click paste. The scroll sync follows source lines, also below a line longer than 20 000 characters.

Measurements (keystroke, scroll, open, memory, multiple carets): [docs/features.md](docs/features.md#editor-engine).

Differences from egui's `TextEdit`: Enter keeps the line's indent, and TextEdit's Ctrl+K/U/W/H delete keys are not there. IME is tested with simulated events only; there has been no manual pass with a real input method on Wayland or Windows yet.

### Optional syntaxes
code blocks are colored for the languages that ship with syntect (Rust, Bash, Python and many more). any other language is strictly opt-in and never bundled by default, since grammars are third-party files: you build a dump from a `.sublime-syntax`, drop it into `crates/ui-egui/assets/syntax/` (gitignored) and rebuild. how to do that: [docs/optional-syntaxes.md](docs/optional-syntaxes.md)

### Calendar

Sidebar tab "Calendar" (module, Settings, Modules): a month grid with prev/next and Today; days that have a daily note carry a dot, today is outlined. Click a day or press Enter to open its note, creating it when missing (name pattern with Obsidian's Moment.js tokens, e.g. `YYYY-MM-DD dddd`, [details](docs/features.md#calendar)); arrows move the day, Page Up/Down the month, Esc returns to the editor. Palette: 
- "Open today's daily note" (`calendar.today`)
- "Show calendar"
Settings:
- workspace folder (a choice among the workspace's folders; empty or a folder that left the workspace = the first, with a status note); the folder, the template and the day marks use it
- folder (default `Daily`, under that workspace folder)
- name pattern (default `YYYY-MM-DD`, tokens `YYYY`, `MM`, `DD`; `/` makes subfolders)
- optional template note (empty = `# <name>`). 
Weeks start on Monday; word-count and open-task dots are not there yet.

### Git
stash picker in the Git panel's "…" menu or "Git: stash..." (Enter applies, Ctrl+Enter pops, Alt+Delete drops after asking; on a conflict the stash is kept). "Amend last commit" loads HEAD's message and warns when that commit is already pushed. "Git: file history" (palette or tree context menu) lists the last 200 commits of a note, following renames, and shows any version read-only without writing it to disk. A repository whose own config sets hooks, filters, merge drivers, ssh or gpg commands is refused, never run.

### Icon toolbars
toolbars outside the editor are icons (tab bars, sidebar views, search options, calendar, Git panel, Typst and drawing viewers, Kanban, dialog rows); each has a tooltip with its name and shortcut and the same accessible name. Sidebar views and Git actions that do not fit the pane width go into a "…" menu.

### Spell check
reads Hunspell `.dic`/`.aff` dictionaries from the folders listed in Settings, Modules (Linux defaults: `~/.config/hunspell`, `/usr/share/hunspell`, `/usr/share/myspell`); nothing is bundled or downloaded. A word is right if any enabled dictionary accepts it. Checks run on a worker, only for paragraphs on screen, 400 ms after typing stops (50 visible paragraphs of a 100 KB note: 0.4 ms; loading `en_US`: 28 ms). Added words go to `spell-words.txt` in the config folder.

### Virtual links
(Settings > Extensions, off by default) text that matches a note's name, title or alias (optionally a heading) is drawn as a link in the editor (Ctrl+click opens it) and in Preview (click); nothing is written to the note and it is no backlink. "Convert virtual link to real link" (palette, or the editor's context menu) writes `[[Note]]` or `[[Note|text]]` as one undo step. Options: match case, whole words / word starts / any part, links to the note itself, headings, minimum length, excluded words, included and excluded folders. The dictionary is built on a worker when the index changes; numbers in [docs/features.md](docs/features.md#virtual-links).

### Settings
Ctrl+,, or `--settings` at start. Pages (General, Appearance, Editor, Preview, Toolbars, Files & links, Typst, Extensions, Keyboard) with headings; the sidebar lists the open page's headings, marks the one in view while you scroll, and a click jumps there (the heading flashes). The search finds options by name, help text and heading.

### Accessibility

all controls and list rows carry accessible names, roles and selection state (AccessKit); the file tree and lists work with the keyboard; focus is visible; text colours meet WCAG AA contrast in dark, light and high-contrast themes (checked by a test); state is never shown by colour alone. The editor exposes to a screen reader only the text of the lines in view (and the selection within them), for every note: there is no whole-note text node and no SetValue, so a screen reader reads a note by scrolling it. Until slice S8 notes up to 500 KB kept egui's `TextEdit` while a screen reader was connected, which exposed the whole note; that editor is gone.

## Themes, professional mode, new-tab page

**Themes and snippets** (Obsidian-style; author guide and the full key table: [docs/themes.md](docs/themes.md)). Settings > Appearance > Theme lists System, Light, Dark, three built-in themes (High contrast dark, Sepia, Fjord) and every `*.toml` in `<config folder>/themes/` (palette `view.themes_folder`); Settings > Appearance > Snippets switches on colour snippets from `<config folder>/snippets/` (palette `view.snippets_folder`). Every interface, editor and preview colour has a key (41 keys, `#rgb`, `#rrggbb` or `#rrggbbaa`); a file may hold `[colors.dark]` and `[colors.light]` and then follows System / Light / Dark. Layers, bottom to top: built-in colours, theme, snippets (in name order), your own colours from Settings > Appearance > Colors; professional mode ignores all three. Only the chosen files are read (nothing with no theme file and no snippet); while one is in use, its folders are watched and a saved file applies about 150 ms later (read on the watcher thread); "Reload themes and snippets" (`view.reload_themes`) reads them again. Unknown keys, bad colours and text/background pairs below WCAG AA are named once in the status bar; a file that does not parse falls back to the base theme and the status bar names the file and line.

```toml
name = "Solarized-ish"   # shown in the list; default: the file name
base = "light"           # "dark" (default) or "light"; ignored when both tables below exist

[colors]                 # all optional; keys: docs/themes.md
accent = "#eee8d5"
editor_bg = "#fdf6e3"
editor_text = "#586e75"
link = "#268bd2"
panel_bg = "#eee8d5"
```

**Professional mode** (palette `view.professional`, Settings > Appearance, "Professional mode" in the status bar while on; click it to turn off). Renders with defaults without touching the saved settings (UI zoom and high contrast stay, they are accessibility settings; the font-size, font and preview-font commands do nothing and say so): the OS theme, default fonts and sizes, no colour overrides or theme file, no caret trail, no F12 overlay and no new-tab extras. It is one function, `app_core::effective::effective`, that maps the stored config to the config the UI reads (no copy at all while the mode is off). The state persists (`professional` in the config).

**New-tab page.** With the `quotes` feature (off by default) an empty tab shows a random quote at the bottom (picked once per tab; Settings > Interface: switch, "Quotes file" = a text file with one quote per line, optional ` — author`, `#` lines are comments; empty = ten built-in public-domain quotes; a relative path for the file or the image is relative to the config folder) and, when "New-tab background image" is set, that image scaled to cover and faded into the page colour. The image is decoded on a worker thread through the preview's image cache; nothing extra is drawn until it is ready, a failure is one status error.

Don't worry you can easily take that out yourself and it will become optional very soon.


## Language

Settings > Appearance > Language: Automatic (the system language: German for a `de*` locale, else English), English or
Deutsch. The switch applies at once, without a restart. The whole interface is translated (commands, menus, Settings,
dialogs, panels, status bar, messages); file names the app creates, text written into notes or git, and log lines stay
English. Translating: [docs/translating.md](docs/translating.md).

## Sharing a note (live, peer to peer)

Two people edit one note at the same time, each seeing the other's caret and selection in their own colour. Both need a
build with the `collab` feature (off by default):

```sh
cargo run -p iron-sheets --release --features collab
```

1. **Host:** open the note, then **File > Share note** (or the palette). The "Shared notes" panel opens with **Copy ticket**.
2. Send the ticket (a long text starting with `iron-sheets-share-1-`) to the other person, for example in a chat.
3. **Guest:** **File > Join shared note...** opens the "Shared notes" panel; paste the ticket into the field at its
   bottom. The note opens as a file in `<config>/shared/`, listed in the sidebar as "Shared with me".

No server, account or port forwarding: the apps connect directly (encrypted; a public relay helps when a router blocks
the direct way). The status bar shows "2 people" while connected. **Stop sharing** (host) or **Leave** (guest) in the
panel ends it; the host's note on disk is the original, the guest keeps a copy.

Good to know: the ticket works like a password (whoever has it can edit the note while it is shared) and contains your
IP addresses. One guest per note for now; a second join with the same ticket replaces the first. The name others see is
Settings > General > "Name shown to collaborators" ("Guest" when empty).

## Shortcuts

| Keys | Action |
|---|---|
| Ctrl+O | Quick open (type `>` for commands, `#` for tags) |
| Ctrl+P | Command palette |
| Ctrl+N | New note |
| Ctrl+S | Save |
| Ctrl+W / Ctrl+Shift+T | Close tab / reopen closed tab |
| Ctrl+Tab / Ctrl+Shift+Tab | Next / previous tab |
| Alt+Left / Alt+Right | Navigate back / forward |
| Ctrl+E | Cycle view mode (source, live (Markdown), split, preview) |
| Alt+1 / Alt+2 / Alt+3 / Alt+4 | Source / Live / Split / Preview mode |
| Ctrl+B or Ctrl+\ | Toggle sidebar |
| F2 | Rename file |
| Ctrl+F / F3 / Shift+F3 | Find in note / next / previous |
| Ctrl+H | Find and replace (focus in the replace field); Enter replaces and goes on, Shift+Enter goes back, Ctrl+Alt+Enter replaces all |
| Mouse back / forward button | Navigate back / forward |
| Ctrl+Shift+F | Search in workspace |
| Ctrl+Shift+O | New browser tab (feature `webview`) |
| Ctrl+Shift+B, Ctrl+I, Ctrl+K, Ctrl+` | Bold, italic, link, inline code |
| Alt+Up / Alt+Down (also Ctrl+Shift+Up/Down) | Move line(s) up / down |
| Alt+Shift+Up / Alt+Shift+Down | Copy line(s) up / down |
| Alt+X / Alt+C | Cut / copy the selection (like Ctrl+X / Ctrl+C) |
| Ctrl+Alt+Up / Ctrl+Alt+Down | Add a caret on the line above / below |
| Ctrl+D | Select the word at the caret, then add the next occurrence |
| Alt+click / Esc | Add a caret / with several carets: keep only the primary one |
| Ctrl+click | Follow link under the cursor (Shift: new tab) |
| Middle-click | Open a note or link in a new tab; on a tab: close it |
| Ctrl+Plus or Ctrl+= / Ctrl+- / Ctrl+0 | UI zoom in / out / reset zoom and font sizes |
| Ctrl+mouse wheel | Editor and preview font size (over a Typst page: page zoom) |
| F12 | Performance overlay |
| Ctrl+, | Settings (all shortcuts above can be changed there) |

## Layout


|crate|name|description|
|-|-|-|
|core|iron-sheets-core|config, workspaces, file tree, index, link resolution, search, fuzzy match, watcher (no GUI)|
|md|iron-sheets-md|Markdown -> flat block model, editor highlighter, editing helpers|
|symrec|iron-sheets-symrec|hand-drawn symbol recognizer|
|typst-engine|iron-sheets-typst|Typst world, compile/render workers, math snippets, symbol table|
|app-core|iron-sheets-app-core|framework-free state, commands, models|
|ui-egui|iron-sheets-ui-egui|the egui frontend|
|app|iron-sheets|thin binary + lib over the egui frontend, kittest UI tests|

egui is the only frontend. Feasibility frontends on other UI frameworks (GPUI, iced, makepad, floem, xilem, craft, egui-kit) were built, measured and removed (2026-11); the comparison is in `docs/notes/ui-frameworks-comparison-2026-11.md`, the code is in git history.

Headless UI tests with screenshots live in `crates/app/tests/` (they render headless through kittest and write PNGs to `target/ui-shots/`).

## Usage of AI

This project has used a lot of AI for its coding and probably has flaws, however every feature is thoroughly tested and the code is supervised by a human.
The plans are written by AI, the roadmap and the majority of the README by human.


## License

iron sheets is licensed under the [GNU General Public License v3.0](LICENSE) (`GPL-3.0-only`). Anyone who distributes a binary must also offer its complete corresponding source code under the same license.

Every binary distribution must ship [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt) next to the executable. It contains the licenses and notices of the bundled Rust crates, fonts (Typst, egui, Lilex) and syntax definitions, and is generated by `scripts/third-party-licenses.py` (all features, Linux and Windows); `scripts/third-party-licenses.py --check` fails when it is out of date or a dependency's license is not GPL-3.0 compatible.
