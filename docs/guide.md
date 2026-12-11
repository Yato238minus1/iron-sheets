# User guide

How each part of iron sheets works, in detail. The [README](../README.md) has the short overview; the cargo features and the measurements behind performance claims are in [features.md](features.md).

## Command line and build options

```sh
cargo run --release
cargo run -p iron-sheets --release -- [FOLDER...] [NOTE...]
cargo run -p iron-sheets --release -- --workspace Work ~/notes ~/projects/docs
cargo run -p iron-sheets --no-default-features --features ui-egui,wayland,x11   # minimal: no Typst, no optional modules (smaller; add `accesskit` to keep screen-reader support)
cargo test --workspace
scripts/check-features.sh   # cargo check of every optional feature, alone and left out
cargo test -p iron-sheets --profile perf --test perf -- --nocapture --test-threads 1   # perf tests: release speed, thin LTO (fat LTO on the test binary is slow and memory-hungry)
```

Release binary size (Linux, default features, stripped): 61.15 MB (fat LTO). The Linux binary needs glibc 2.36 or newer and an lld or mold linker (RELR and identical code folding in `.cargo/config.toml`). Details: [features.md](features.md#binary-size).

Details, limits and measurements per feature: [features.md](features.md). What each feature, module and setting extends, and how to add one: [extensions.md](extensions.md).

A config file that sets `module_kanban`, `module_git` or `module_calendar` (or `newtab_quotes`) still loads in a build without that feature; the setting is ignored.

Folders given on the command line become roots of the current workspace; files open as tabs. Config, workspaces and the session live in the platform config folder (override with `IRON_SHEETS_HOME`).

Linux desktop install: `scripts/install-linux.sh` installs the binary, the desktop entry (`assets/iron-sheets.desktop`) and the icons (`assets/icon.{png,svg}`) to `~/.local`, so launchers and Wayland task bars pick up the app and its icon. Set `PREFIX` / `DESTDIR` for system-wide or package installs (e.g. `PREFIX=/usr DESTDIR="$pkgdir" scripts/install-linux.sh`), or pass `--uninstall` to remove it.

## Features

### Workspaces
instead of a vault:
- first added folder becomes root
- you can put in folders from multiple locations without symlinks

### Markdown
Full GitHub-flavoured support. In the preview a single newline inside a paragraph is a line break, as in Obsidian (Settings > Preview "Line breaks as typed"; off joins the lines with a space, CommonMark). Code spans and blocks use the editor font and ligate exactly as in the source ("Ligatures in code").

Settings > Editor > "Readable line length in editor" wraps the Source, Live and Split editors in the same centred 900 px column as the preview ("Toggle preview full width" turns both off), and "Code block background in Source view: Whole line" fills code rows as Live does: [features.md](features.md#readable-line-length-in-the-editor-whole-line-code-background).

**Image sizes.** `![[pic.png|300]]` / `![[pic.png|300x200]]`, `![alt|300](pic.png)` / `![|300x200](pic.png)` (the last `|` part of the alt text) and `<img src="pic.png" width="300" height="200">` set the shown width (and height) in points, in the preview and for whole-line images in Live preview; one number keeps the aspect ratio, the column width is the limit. Hovering an image alone on its line in Live preview or the preview (in the preview also inside a quote or list item, and an `<img>` tag) shows a handle at its bottom-right corner: dragging it resizes the image (aspect kept) and on release writes the width into the source (`|260`, or `|260x130` when the source gave a height) as one undo step. Images are decoded at the width they are shown at (the fullscreen viewer asks for the full image). [features.md](features.md#image-sizes-resize-handle-and-display-size-decode)

Inline HTML (module "Inline HTML", Settings > Modules, on by default): `<kbd>Ctrl</kbd>` shows as a key, and `<sup>`, `<sub>`, `<mark>`, `<u>`/`<ins>`, `<s>`/`<del>`, `<b>`, `<i>`, `<code>` as formatting, in the preview and in Live preview (a tag pair on one line; the tags hidden while no caret is on the line). Off shows the tags as written. One table (`iron_sheets_md::inline_style`) lists the tags, so another one is a single row there.

### Wiki links
Instead of the usual `()[]`, `[[]]` is also supported. Hovering with CTRL also shows a popup to the linked file.

### iron-sheets links
"Copy iron-sheets link" (file tree context menu, editor context menu, palette `file.copy_app_link`) copies a link such as `iron-sheets://open?root=Notes&path=Projects/Plan.md&line=12`: the name of the workspace folder, the path inside it (always `/`, percent-encoded) and, from the editor or palette, the caret's line. Someone with a workspace folder of the same name and the same layout opens the same note with it, wherever the folder is on their disk. A `#Heading` at the end opens at that heading instead of a line. Such a link opens when clicked in a note (`[text](iron-sheets://open?...)`) or passed on the command line (`iron-sheets --open-link "iron-sheets://open?..."`, which takes nothing else, or as a plain argument; in the workspace that would open anyway). A missing folder or file is a notice with the next step (add the folder, show the folder); a path with `..` or an absolute path is refused. To open them from a browser or another program, press Settings > General > "Register iron-sheets links" once: on Windows it writes `HKCU\Software\Classes\iron-sheets` (current user only), on Linux `~/.local/share/applications/iron-sheets-links.desktop` plus `xdg-mime default`. Nothing is registered without that button. There is no single-instance handover: a link opened from outside starts another window ([issues/appcore-applink-limits.md](issues/appcore-applink-limits.md)).

### Tabs and split leaves
The editor area is an [egui_dock](https://crates.io/crates/egui_dock) area (always on). Drag a tab onto a tab bar (inserts at that slot; a line between the tabs marks where it will land), into a leaf (joins it), onto a leaf's edge (splits), or off the dock / onto the "New window" target over a tab bar's right-hand controls (a native OS window; Escape cancels). The tab menu has Close, Close others, Close tabs to the right, Close all, Copy path, Reveal and "Move to new window" / "Move to main window"; middle-click closes, double-click on free tab-bar space opens a tab, a tree file dropped on a tab bar opens at that slot. Each leaf's tab bar carries the controls of the tab it shows: history arrows and "+" at the left, view mode and Sync at the right (a narrow leaf folds the modes into one "Mode" menu); each leaf's tabs start right after its own controls (a sidebar view docked in the main area has none, so its tab starts at the left edge); an overflowing bar scrolls with the wheel and gets an "Open tabs" menu. The active tab has its editor; a Markdown or Typst tab in another leaf shows its preview read-only (a click activates it). Closing a window closes its tabs (unsaved ones are asked about in the main window); the app counts as focused while any of its windows is. The layout (splits, leaf order, windows with size and, outside Wayland, position) is saved with the session; a window the OS cannot set up within 2 s gives its tabs back to the main window. Measurements: [features.md](features.md#tabs-and-split-leaves).

A tab keeps its Back / Forward history when it is reopened (Ctrl+Shift+T) and after a restart; Back / Forward also bring back each entry's view mode (Split stays Split after a detour through an image). A note or PDF shown again without a target (link, tree, quick open, Back / Forward) comes back where it was left: editor and preview at the same source line (re-applied while images and embeds above load, until the first input), caret, PDF page and zoom. The sideways scroll position comes back as well (a zoomed PDF, the editor with wrapping off, a zoomed Typst preview, wide tables and code blocks in the Markdown preview), when switching tabs and after a restart. After a restart each tab also comes back with its PDF page, zoom (Fit width, Fit height or a scale) and invert, its preview position in Preview view, and its split divider and split pane modes (saved with the session, applied when the tab is first shown). Settings > Editor > "Top space" and "End space" give scrollable room above the first and below the last line in the editor and Markdown preview (fraction of the viewport). A setting that belongs to several topics is shown on each of their Settings pages (Typst > "Typst in Markdown notes" holds the preview engine, Typst embeds and math rows; Editor > Embeds the embed height and Typst embed rows), with "Also in …" links that jump to the other places; search lists each setting once and also finds it by topic words ("typst", "latex", "pdf"). Settings show live examples where a value is a pattern (daily note path for today, where a pasted image would go), and dragging a file from the tree over a note shows the link it will insert. Files and folders dropped from the OS file manager on a tree folder (on a file: its folder; on free tree space: the root) are copied there on a background thread (`name (2).md` on a clash, progress in the status bar, Retry on failure; Wayland windows get no OS drops from winit 0.30, see [issues/tree-drag-out.md](issues/tree-drag-out.md)); "Copy as file" in the tree menu puts the file on the clipboard for a file manager. On Windows a tree item dragged out of the window becomes an Explorer drag (the file is copied where it is dropped) and dropped Explorer files land where the cursor is; on Linux dragging out shows a status hint pointing to "Copy as file". Recent notes (saved with the session) come first in quick open (Ctrl+O, empty query) and on the new-tab page; the commands last run from the command palette come first there.

**Settings lists and shortcuts.** Every item of a Settings list (exclude patterns, hidden extensions, spell folders, virtual-link words and folders, the personal word list) is edited in place: click it or its pencil, Enter keeps the change, Esc drops it, clicking elsewhere keeps it, an empty item is removed; path items keep Browse…, which replaces the item being edited. The command palette sets shortcuts too: Alt+Enter on a command row, or right-click > Set shortcut…, waits for the next key combination (Esc cancels, the palette stays open) and replaces the command's shortcuts with it; a combination another command already has is set and named as a conflict. The same menu removes all shortcuts of the command or resets it to its default; everything is saved like Settings > Keyboard. The sidebar show / hide button sits at the left end of the menu bar (Settings > Toolbars > "Menu bar: sidebar button", right-click > Hide button). The Settings window opens where it was left when that place fits on the main window's monitor, otherwise centred over the main window ([issues/ui-aux-window-multi-monitor.md](issues/ui-aux-window-multi-monitor.md)).

**File tree.** The context menu has "Open in default app" (folders open in the file manager) and "Reveal in file manager", which selects the file or folder in Explorer (Windows) or in a file manager that implements `org.freedesktop.FileManager1` (Linux; otherwise the parent folder opens). Delete moves the focused tree row to the trash, with the same confirmation as the menu; an open note moved to the trash leaves its tab open on the new-tab page (Settings > General "Keep the tab of a deleted note", on by default; off closes the tab). Hovering a row shows its path and its created and modified time (local time; created only where the file system records it). The dates are read on a background thread when a row is hovered (the path shows alone until they arrive) and kept for the last 64 rows. In "Show only this folder", Collapse all folds the folders of that view only; leaving it brings back the whole tree as it was. Settings > Files: "Folder indent (px)" (default 14) and, on Windows, "Hide files hidden by the OS" (on by default: hidden or system attribute, such as `desktop.ini`). Details: [features.md](features.md#file-tree-menu-hidden-files-and-indent).

**Hidden and excluded folders.** "Hide folder" in the tree menu adds the folder to Settings > Files > "Hidden folders": it leaves the tree and quick open, but stays indexed, so `[[links]]` and `![[embeds]]` into it keep working (an `assets` folder with images). "Exclude folder" adds it to "Exclude patterns": left out of the tree, quick open, the index, links and search. Both lists take the same globs and can be edited in Settings. "Folder notes" (Settings > Files, on by default) can be switched off: a folder is then a plain folder and `Foo/Foo.md` a plain row. Details: [features.md](features.md#hidden-folders-folder-search-and-quick-open-matching).

**Quick open finds folders.** With Settings > Files > "Search folders" (on by default) quick open lists folders too (hint "Folder"); Enter shows the folder in the file tree, expanded and focused. Words match in any order (`plan archive` finds `Archive/Plan.md`), `-` and `_` separate words like spaces, accents and Unicode normal forms are ignored (`uber` and `über` find `Über.md`, also when the name is stored decomposed as on macOS), and with several workspace folders the folder's name is part of the path (`work plan`). A note whose name equals the query comes first, then names starting with it, then names containing every word, then path matches.

### Split view
(source | preview, also source-only and preview-only) with **synchronized scrolling** in both directions, block-accurate; both panes move in the same frame (the preview no longer trails the editor by a wheel step: [features.md](features.md#scroll-sync-in-the-same-frame)).

### Live preview
A fourth view mode for Markdown notes (Source / **Live** / Split / Preview; Ctrl+E cycles through it, the palette and View > Editor mode have "Live preview mode", the mode switch (each tab bar, four segments; "+" sits left next to the history arrows) and the compact "Mode" menu have it; Alt+1..4 pick Source / Live / Split / Preview): one editor pane (no scroll sync) that shows the source of every line a caret or selection touches and renders every other line in place: `#` heading markers hidden (headings larger per level, also on the caret line so lines never jump), `**` `*` `~~` `==` and inline-code backticks hidden, `[text](url)` / `[text][ref]` show only the text, `[[Note|alias]]` only the alias (`[[Note]]` the name; Ctrl+click opens it as in Source), `-` `*` `+` bullets as `•`, task boxes as `☐` / `☑`, `>` as a quote bar, rules as a line. The bytes stay where they are (concealed ones get a near-zero-width transparent format), so selection, copy, find and the file are unchanged; the caret never sits in concealed text, because its line is always shown as source (Up/Down into a rendered line put the caret at the char under it, and that line turns to source). Moving the caret lays out only the line it leaves and the one it enters. Blocks outside the caret and selections are shown rendered too: a display formula `$$ ... $$` (one line or several) centred as in the preview (same renderer and bitmap cache, rendered off the UI thread: a box of about its height while it renders, its source in red with the message on hover when it fails, plain source without the `typst` feature or with math in Markdown off); an image alone on its line (`![alt](path)`, `![[pic.png|200]]`) at most as wide as the pane (the preview's image cache and background decode: a box while it loads, a missing file as red source); a fenced code block on the code background with its fences as empty rows; a ` ```mermaid ` fence as its diagram (the preview's renderer and image cache, off the UI thread and debounced after edits: a box while it first renders, the last render while a newer one does, its source in red with the message on hover when it fails, plain code without the `mermaid` feature or with "Render Mermaid diagrams" off; links in it are not clickable here). A click on a rendered formula, image or diagram puts the caret at its first byte and shows its source; Up / Down into a block do the same. Task items show the box without the bullet (numbered ones keep their number: `1. ☐ x`); a click on a rendered box toggles it (`[ ]` / `[x]`, one undo step, the caret stays). Tables are drawn as a grid (header background, column alignment from the delimiter row, cells as inline Markdown only, so a cell `-` or `1.` shows as it is and `\|` as a pipe; columns as wide as their widest cell, and when the table is wider than the pane the widest columns shrink and their cells wrap); each table line stays its own unit as tall as its grid row, only the rows near the view are styled, measured and laid out (columns as wide as the widest cell measured so far, so a wider cell further down widens its column when scrolled to), typing in a cell lays out that row only; a click on a cell puts the caret at the byte under the pointer. The grid stays while the caret edits a cell in place: that cell shows its source (the other cells stay rendered; source wider than the column wraps in the cell), the caret, selection and IME position are drawn in the cell's galley, and the cells are read from the note's text every time (no table model is kept, so grid and text cannot drift). Left / Right step over pipes and padding into the next or previous cell (and row, and out of the table at its ends), Up / Down go to the cell under the caret in the row above or below, Home / End to the cell's ends; Tab / Shift+Tab go to the next / previous cell (Tab in the last cell adds a row), Enter to the same column in the row below (adding a row at the end), Shift+Enter types `<br>`, Esc puts the caret on the line below the table; a typed `|` is escaped (`\|`), Backspace / Delete stop at the cell's ends, a paste of spreadsheet cells (tab-separated) fills cells and adds rows and columns, other pasted lines are joined by `<br>`. When the caret leaves a table this view edited (not by undo / redo, not another note shown in the tab since), the table is padded again (`table::format`) as an undo step of its own (one Ctrl+Z gives the unpadded text back). A selection across cells, or several selections in one table, show the table's source. The right-click menu on a table has a Table submenu (insert row above / below, delete row, insert column left / right, delete column, align left / center / right / none, format table); the palette has the same as `Table: ...` commands (`table.*`), each one undo step, and "Insert table" (3 columns, header and one row, on its own lines, caret in the first cell). Dragging a row or column grip near the pane's top or bottom edge scrolls the pane. The pure table logic is `crates/md/src/table.rs` (cells, motions, Tab / Enter moves, row and column ops, alignment, format, spreadsheet paste). Callouts (`> [!note] Title`, Obsidian's types and colours) show their type as a coloured label (`[!`, `]` and the fold sign hidden) on a background of that colour; the caret's line shows its source as on any quote line. The editor's seam for this: a unit's sections may conceal it and ask for a row height (`Sections::replaced`); the view paints the block over that row and maps any point on it to the unit's first byte. Inline formulas `$x$` (the shared `$` rule: not in code, not `\$`, `$ x $` as Typst writes it) show rendered on every line without a caret: the source is concealed, the first `$` becomes a no-break space as wide as the formula, the line is as tall as the formula needs (text centred, the formula on its baseline, as in the preview; in a heading at the heading's size); the same renderer and bitmap cache as the preview, off the UI thread, looks kept by the formula's text hash; while it renders the source shows, a formula that fails shows its source in red (message on hover), without the `typst` feature or with math off the source shows; a formula being typed is not rendered per keystroke. Front matter (a `---` block at the note's start) is a compact properties block while no caret is in it: the `---` lines thin rows, each `key: value` line with the key dimmed and the value in the text colour (no YAML parser: nested values show as they are), on a faint background; a caret in it shows its source. Still shown as source: tables inside quotes or list items, tables over 64 KB, inline math in table cells or over a line break, footnotes, an inline HTML tag pair over a line break, Excalidraw drawings, remote images, fences inside quotes or list items, a formula with text after its closing `$$` (find marks matches inside a rendered block only when it moves the caret there); notes above the highlight limit (300 KB by default) stay in source with a status bar note. Measurements: [features.md](features.md#live-preview).

**Editable embeds.** A note embed alone on its line (`![[Note]]`, `![[Note#Heading]]`, alias ignored) is a box in Live preview that shows the note (as Live preview) and edits it in place: a click in the box (or Down from the line above, Up from the line below) puts the caret in the embedded note; typing, selection, paste, undo / redo (the embedded note's own history), formatting keys and Ctrl+S act on that note, which gets the dirty mark, autosave and every other open view of it updated live (other tabs on it keep their caret on their text: selections of all views are mapped through every change, `Doc::map_selections`, instead of clamped). Arrow keys at the box's first or last line (Left / Right at its ends) and Esc hand the caret back to the note around it (Esc puts it on the embed's line, which shows its source); a click on the box title does the same, Ctrl+click opens the note. A `#Heading` box shows and edits that heading's section only (found again after every change; an edit reaching out of it, such as Delete at its end, is refused). Boxes are as tall as their note, at most Settings > Preview > "Maximum embed height (rows)" (default 40; then they scroll). Embeds inside embeds are boxes too, editable down to Settings > Editor > "Editable embed depth" (default 2, 0 = read-only boxes), read-only below that and shown down to depth 4, then a one-line hint; a note already shown above (also the note itself) is a one-line "embed cycle" hint. Other states: a missing note is a red line with Create (no Create while the index is still filling), an unreadable one a red line with Retry, a note above 300 KB a read-only box, a note being read (in the background) an empty box of its last height, a removed heading a red line. Source view shows the same box below the embed's line (the line stays source; "Show embeds in Source", default on). Preview is unchanged (read-only embeds). Every box runs the editor's own view over a tab of its own (`crates/ui-egui/src/editor/embed.rs`); only boxes on screen are laid out. Shortcuts: one view has the keyboard at a time (the others are ready for a click); no completion popup, context menu or find inside a box; a selection never spans a box border; the mouse wheel scrolls the note around a box (a box at its maximum height scrolls by its caret or scroll bar). Measurements: [features.md](features.md#editable-embeds).

**Folding headings.** A Markdown heading folds everything up to the next heading of the same or higher level: a triangle left of the heading (on hover, always while folded) in Source, Live and the preview, a "…" after a folded heading; palette "Fold all headings", "Unfold all headings", "Toggle fold at caret". Folds belong to the note (shared by editor and preview, in memory); a caret that moves into a fold (typing, find, go to line, outline) opens it. Details: [features.md](features.md#folding-headings).

**Folding embeds.** Every embed (note, `.typ` source, PDF or Typst page) has a fold triangle in its title row in the preview and in the Source and Live boxes; folded it is its title row only, for the session (the editor per tab, the preview per note), and "Embeds: Collapsed" starts them folded. Page embeds have a title row in the preview too ("» Doc.typ › Page 2 of 3", Ctrl+click opens the file); Settings > Preview > Embeds & hover sets the page width (% of the pane) and a default page height. Details: [features.md](features.md#folding-embeds-and-embed-sizes).

In the preview the arrows of a Mermaid flowchart are hoverable (highlighted, hand cursor) and clickable: a click puts the editor caret on the source line that declares that arrow, and with "Show cursor in preview" a caret on an arrow's line (outside its label text) is drawn along that arrow instead of on a node.

Rendered display formulas, Mermaid diagrams and tables have an "edit source" button (`</>`, top right); a click on a formula or diagram no longer turns it to source, a click on a table cell still edits that cell. Tables drawn as grids have a `+` right of the header (add a column) and under the last row (add a row), a handle on the hovered row (insert above/below, clear, delete) and on the hovered header cell's top border (insert left/right, clear, delete, alignment). Dragging (or Shift+clicking, or Shift+Up / Down) from one cell into another selects a block of cells: Delete or Backspace empties them, Ctrl+C copies them as tab-separated text, typing empties them and writes into the cell under the caret, a paste fills cells from the block's top left (a pasted Markdown table fills them cell by cell too). A double click in a cell selects the word in that cell, a triple click the cell (Settings > Editor > "Double-click on a table opens its source", off by default, shows the table's Markdown instead). Tables are as wide as the pane minus room for their buttons: wide cells wrap, so the buttons stay visible in a narrow pane. A table, or a note embed box, on the note's last line has a line below it on demand: Down from its last row (or out of the box) or a click below it adds the missing line break and puts the caret there; a note nobody edits is never changed.

**Paste.** Ctrl+V of rich text (HTML from a browser or an office program, Windows, X11 and Wayland compositors with the data-control protocol) inserts Markdown: headings, paragraphs, bold / italic / strikethrough, inline code, links, images, lists (nested, numbered), quotes, code blocks and tables (GFM); HTML without such structure (a code editor's coloured code, a plain paragraph) pastes as its plain text. Ctrl+Shift+V (and "Paste as plain text" in the context menu) always pastes the plain text. In Live preview a pasted heading, table or code fence after text on a line starts on its own line, and a Markdown table pasted into a table cell fills the cells.

### Typst
`.typ` notes with a live page preview (incremental compile, diagnostics strip that jumps to the line, click on the page jumps to the source, PDF export; the preview is the PDF viewer, so find, selection, thumbnails and invert work there too; a page embedded in a note, `![[Doc.typ]]` or `![[x.pdf]]`, opens on Ctrl+click, middle-click opens it in a new tab; setting "Typst embeds show" switches `.typ` embeds and hovers to the highlighted source). `$...$` and `$$...$$` in Markdown are **Typst or LaTeX math**, detected per formula by default (setting "Math syntax": Auto, Typst or LaTeX; optional labels say which syntax each display or inline formula was rendered in; with Auto, a symbol inserted from the symbol panel into an empty formula (also an empty inline `$$` with the caret between the dollars) is written in the syntax of "Fallback math syntax for empty blocks", LaTeX by default), rendered as images in the preview, pixel-aligned and with the weight of the body text. The LaTeX converter (`crates/typst-engine/src/latex.rs`, no package needed) covers environments (`pmatrix` `bmatrix` `Bmatrix` `vmatrix` `Vmatrix` `smallmatrix` `array` `cases` `align(*)` `gather` `equation`), plain-TeX `\pmatrix{a & b \cr c & d}`, `\dfrac` `\tfrac` `\cfrac` `\binom`, `\left. \right.`, `\not`, `\boxed`, `\underbrace`/`\overbrace` with labels, `\xrightarrow`, `\substack`, `\hspace`, the font commands, `\phantom`, `\cancel`/`\bcancel`, and about 830 symbol commands (its own table, then the symbol map of the [tex2typst-rs](https://crates.io/crates/tex2typst-rs) crate for commands it does not know); an unknown command shows its error in place of the formula. `$x + y $` and `$ x + y $` count as math; prices like `$5 and $10` stay text (rule in `crates/md/src/math.rs`; setting "Lenient inline math" also takes plain words, `$NN dot $`). A formula that stops compiling while it is edited keeps its last render with the error next to it (preview: a red line under a display formula, a red `!` badge on an inline one, the full message on hover; Live: the badge on the rendered formula); only a formula that never rendered shows the error alone. Text decorations in math (`#underline[...]`, `#overline`, `#strike`, `#highlight`) are never cut off, also next to fractions or big operators. In the editor (Source, and the source of the caret's line in Live) formulas are highlighted by their syntax: Typst math through `typst-syntax` (functions, symbols, attachments `^ _`, strings), LaTeX through a small tokenizer (commands, braces, `^ _ & \\`, numbers, `%` comments, `\begin{env}`), chosen per formula like the renderer ("Math syntax" Auto, Typst or LaTeX); ` ```math ` fences too when code highlighting is on. Inside `$...$` a completion popup (setting Editor > "Math autocomplete", default on) offers Typst symbols with their glyph and math functions after two letters (`alp` → `alpha`, `arrow.r`), or LaTeX commands after `\` (`\alp` → `\alpha`, about 820 commands and 59 snippets); Tab or Enter accepts, a snippet such as `frac($1, $2)` or `\frac{$1}{$2}` then takes the caret to its first placeholder and Tab / Shift+Tab move between them, Esc closes the popup (Ctrl+Space opens it with any prefix). Not yet in `.typ` notes ([plans/math-autocomplete.md](plans/math-autocomplete.md)).

### Draw a symbol
sidebar panel where you draw a symbol (tilted up to about 25 degrees is fine) and get the matching Typst symbols (Ctrl+Z takes back the last stroke); search by name; insert as name, `#sym.name` or character depending on context, and as LaTeX in LaTeX math (`\leq`, `\mathbb{R}` for ℝ, `\mathfrak{g}` for 𝔤).

### Excalidraw to math
with the `excalidraw` and `typst` features: "To math" in a drawing's toolbar (or the right-click menu on the drawing, or the palette's "Convert drawing to math" for the whole drawing) turns handwritten math into Typst and LaTeX. Pick what to convert: All, Rectangle (drag a box), Lasso (draw a loop) or Click elements (click strokes, then Convert); Esc cancels. Freedraw and line strokes are read in the order they were drawn; All reads strokes only, the other modes also take typed text elements (operator words like `sin` stay operators, other text becomes `"..."` / `\text{...}`); formulas inserted by this feature are never read back. The result dialog shows the rendered formula, the Typst and the LaTeX source and every symbol as a button: click one to see its alternatives and pick the right one (the formula is laid out again). Copy (Enter, the default) puts only the math on the clipboard, without `$`, in the syntax picked in the dialog (preset from Settings > Math syntax); Insert into drawing adds the source as a text element below the selection (`.excalidraw` and `.excalidraw.md`, which also gets its `## Text Elements` line; the rest of the file stays byte for byte); Insert into note asks for a note and a heading and adds a display formula at the end of that section (`$$ ... $$` in Markdown, `$ ... $` in `.typ`), one undo step, and opens the note there. Recognition runs off the UI thread; matrices are not recognised (`docs/issues/symrec-expr-limits.md`).

### Editor
syntax highlighting (Markdown and Typst), list continuation, Tab/Shift+Tab indent (Settings > Editor: "Tab width" slider 1-8, default 2, and "Insert spaces for Tab", default on; off types a tab character, painted as wide as the width; list indent uses the width, ordered items at least 4), `#tag` completion (the wiki-link popup lists existing tags, best match then most used; Enter or Tab inserts it; not in code, math, headings or after `[[Note#`), Ctrl+Shift+B/I/K/\` formatting, find and replace (F3) with an optional regular-expression mode (`.*` toggle; `^`/`$` per line, `$1`/`${name}` in the replacement); find also works in Live and in the rendered Preview (Ctrl+F there opens the bar above the preview: matches are marked in the rendered text, the current one is scrolled into view, Enter / F3 / Shift+F3 step, the count shows, replace is off; in Split the editor's matches are marked in the preview too), move line (Ctrl+Shift+Up/Down or Alt+Up/Down), copy line up/down (Alt+Shift+Up/Down), Alt+X / Alt+C cut / copy (the whole line at each caret when nothing is selected), multiple carets: Ctrl+Alt+Up/Down adds a caret on the line above/below (same character column), Ctrl+D selects the word at the caret and then each next occurrence (whole words when a whole word is selected, wrapping at the end), Alt+click adds a caret, Esc keeps only the newest (primary) one; typing, Backspace/Delete, Enter (list continuation at each caret), paste, cut/copy (one line per selection) and every motion key with or without Shift act at all carets, one undo step for all (the three keys are rebindable in Settings > Keyboard shortcuts).

Multiple cursors: Alt+click adds a cursor, Alt+drag a selection, Alt+double-click a word (all cursors blink together; ones that run into each other merge). Ctrl+D adds the next occurrence, Ctrl+Shift+L every occurrence, Ctrl+Alt+Up/Down a cursor above/below, Ctrl+U takes back the last added cursor, Esc keeps only the main one; every key is in Settings > Keyboard.

### Editor engine
The source pane's text widget is the editor view (`crates/ui-egui/src/editor/view.rs`) for every note; egui's `TextEdit` editor was removed in slice S8 ([plans/text-widget.md](plans/text-widget.md)). The view lays out only the visible lines (per-line galleys from `editor/paragraphs.rs`) and edits through one transaction path with delta undo; the undo history is bounded (32 MiB per document). The old `"editor_engine"` config key still loads but has no effect and no Settings row.

Typing, deletion, paste, cut, IME, all cursor motions (character, word, row, line, page, document; Shift selects), Tab / Shift+Tab, line move and copy, formatting shortcuts, bracket auto-close and undo/redo work; commands, find/replace and Kanban moves are undoable in the same history. Everything around the text works as before: wiki-link completion, Ctrl+click and hover preview on links, find highlights, line numbers and Git change marks with the hunk popup, the context menu with spelling suggestions, spell squiggles, code-fence colours, pasted images, dropping a file from the tree and middle-click paste. While a file is dragged over the text (from the tree, or from the OS file manager when it lies in a workspace folder), the link a drop will insert (`[[Note]]`, `![[image.png]]`; several files from the OS give their links separated by spaces, files outside the workspace still open as tabs) is shown faintly in the text at the drop point and follows the pointer; the drop inserts exactly that (Source and Live). The scroll sync follows source lines, also below a line longer than 20 000 characters.

Measurements (keystroke, scroll, open, memory, multiple carets): [features.md](features.md#editor-engine).

Differences from egui's `TextEdit`: Enter keeps the line's indent, and TextEdit's Ctrl+K/U/W/H delete keys are not there. IME is tested with simulated events only; there has been no manual pass with a real input method on Wayland or Windows yet.

### Code files
files of other types the tree shows (`.rs`, `.py`, `.json`, `.toml`, `.sh`, `.js`, `.c`, ...) open as text in the source view (no Live or Preview) and are coloured like a code block of that language (with `codehl` and Settings > Extensions "Code highlighting" on): the language comes from the extension, or from a `#!` line (`#!/usr/bin/env python3`) or the file name (`Makefile`) when there is none. Colours arrive from a background thread a moment after the text; an edit recolours only the block of lines around it. Quick open finds these files while Settings > Files "Show non-note files" is on. Limits: [issues/uiegui-code-file-highlighting.md](issues/uiegui-code-file-highlighting.md).

### Optional syntaxes
code blocks are colored for the languages that ship with syntect (Rust, Bash, Python and many more). any other language is strictly opt-in and never bundled by default, since grammars are third-party files: you build a dump from a `.sublime-syntax`, drop it into `crates/ui-egui/assets/syntax/` (gitignored) and rebuild. how to do that: [optional-syntaxes.md](optional-syntaxes.md)

### Calendar

Sidebar tab "Calendar" (module, Settings, Modules): a month grid with prev/next and Today; days that have a daily note carry a dot, today is outlined. Click a day or press Enter to open its note, creating it when missing (name pattern with Obsidian's Moment.js tokens, e.g. `YYYY-MM-DD dddd`, [details](features.md#calendar)); arrows move the day, Page Up/Down the month, Esc returns to the editor. Palette: 
- "Open today's daily note" (`calendar.today`)
- "Show calendar"
Settings:
- workspace folder (a choice among the workspace's folders; empty or a folder that left the workspace = the first, with a status note); the folder, the template and the day marks use it
- folder (default `Daily`, under that workspace folder)
- name pattern (default `YYYY-MM-DD`, tokens `YYYY`, `MM`, `DD`; `/` makes subfolders)
- optional template note (empty = `# <name>`). 
Weeks start on Monday; word-count and open-task dots are not there yet.

### Change history

Undo survives a restart: each note's undo and redo steps are stored in the cache (`<cache>/history/<hash>.hist`) when it is saved and read back in the background when the note is opened again, but only if the note still holds the text the history ends at (same length and SHA-256 of the text); a note changed by another program starts with a fresh history and the timeline says so. Per note at most 1 000 steps or 4 MB, steps older than 90 days are dropped, the folder is kept under 200 MB. Settings > Editor > Typing: "Keep undo history after closing" (default on; off deletes the stored histories) and "Clear undo histories" (also palette `history.clear`; also clears the open notes' steps and the file-change list, and deletes the stored histories even when keeping is off).

Sidebar tab "History" (clock icon, next to the calendar; palette "Show change history"):
- Timeline: the undo steps of the open note, newest first (when, how: typing, paste, command, ...; bytes added and removed; the start of the removed text), with "Now" between the steps that can be redone (above) and those that can be undone. Arrows move, Enter or a click shows the step as a line diff with "Undo this step", "Restore this version" (the text right after the step, as one new edit) and "Copy"; Delete undoes the selected step; on an undone step Enter redoes up to it; Esc closes the diff, then returns to the editor.
- Undo this step undoes an earlier step and keeps every later edit. If a later edit touched the text that step produced (overlapping or directly next to it), nothing is applied silently: a dialog offers to undo the step together with those later edits, as one new undo step. Ctrl+Z takes it back.
- File changes: notes created, renamed or moved, moved to the trash (by iron sheets) and files deleted by other programs, newest first. Enter or a click: open, rename back, or restore from the system trash (Linux and Windows).

Details and measurements: [features.md](features.md#change-history).

### Graph view

"Open graph view" (View menu, palette) opens a dock tab with every note as a dot and every resolved wiki-link or Markdown link as a line; the same view is in the sidebar strip ("Graph"). Global shows the whole workspace, Local the active note and its neighbours up to the chosen depth (1-3). Drag the background to pan, turn the wheel to zoom around the pointer, hover a dot to light it up with its neighbours and their names, click to open the note (Ctrl+click in a new tab), drag a dot to pin it, right-click to release it. The filter field keeps notes whose name contains the text, `tag:x` (or `#x`, sub-tags too) and `path:x` (workspace folder name and folder); several terms must all match. Toggles: Orphans (notes without links), Attachments and missing notes (linked files and links to notes that do not exist; a click on a missing one creates it), Tag colours, Tag gravity (notes with the same first tag pull together). Settings > Extensions > Graph view: colour groups, one per line as `query #rrggbb` (e.g. `tag:project #f28e2b`); the first match colours a note, else its first tag gets a fixed colour. Measurements: [features.md](features.md#graph).

### Git
stash picker in the Git panel's "…" menu or "Git: stash..." (Enter applies, Ctrl+Enter pops, Alt+Delete drops after asking; on a conflict the stash is kept). "Amend last commit" loads HEAD's message and warns when that commit is already pushed. "Git: file history" (palette or tree context menu) lists the last 200 commits of a note, following renames, and shows any version read-only without writing it to disk. A repository whose own config sets hooks, filters, merge drivers, ssh or gpg commands is refused, never run. Background work only reads: scans never rewrite `.git/index`, no command starts `git gc` or maintenance, and nothing fetches unless you press Fetch, Pull or Push (useful on OneDrive or other synced folders). The app never updates git; with a git older than 2.30 the Git panel says so in one line.

### Icon toolbars
toolbars outside the editor are icons (tab bars, sidebar views, search options, calendar, Git panel, Typst and drawing viewers, Kanban, dialog rows); each has a tooltip with its name and shortcut and the same accessible name. Sidebar views and Git actions that do not fit the pane width go into a "…" menu.

### Spell check
reads Hunspell `.dic`/`.aff` dictionaries from the `hunspell` folder in the config folder and the folders listed in Settings, Extensions (Linux defaults: `~/.config/hunspell`, `/usr/share/hunspell`, `/usr/share/myspell`); nothing is bundled, Settings downloads common languages. Which files go where: [spell.md](spell.md). A word is right if any enabled dictionary accepts it. Checks run on a worker, only for paragraphs on screen, 400 ms after typing stops (50 visible paragraphs of a 100 KB note: 0.4 ms; loading `en_US`: 28 ms). Added words go to `spell-words.txt` in the config folder; Settings lists them for removal. A word with its forms is written `zeilenbasiert/e,es,en,er,em`. Hyphenated German compounds (`Adress-Daten`) are right when their parts are.

### Virtual links
(Settings > Extensions, off by default) text that matches a note's name, title or alias (optionally a heading) is drawn as a link in the editor (Ctrl+click opens it) and in Preview (click); nothing is written to the note and it is no backlink. "Convert virtual link to real link" (palette, or the editor's context menu) writes `[[Note]]` or `[[Note|text]]` as one undo step. Options: match case, whole words / word starts / any part, links to the note itself, headings, minimum length, excluded words, included and excluded folders. The dictionary is built on a worker when the index changes; numbers in [features.md](features.md#virtual-links).

### Terminal
View > New terminal (also the palette, Ctrl+Shift+` or Ctrl+; which is Ctrl+Ö on a German keyboard) opens a terminal tab (feature `terminal`, on by default) running your shell (`$SHELL`; PowerShell on Windows; Settings > General > "Terminal shell" picks another program) in the workspace folder of the active note (else the first workspace folder, else your home folder). It is a dock tab like any other: drag it into a split or a window of its own; several terminals can be open. While it has focus every key goes to the shell (Ctrl+C, Ctrl+D, Ctrl+L, Ctrl+W, ...); only Ctrl+Shift shortcuts (Ctrl+Shift+P palette, Ctrl+Shift+` new terminal) and Ctrl+Tab / Ctrl+Shift+Tab reach the app. Ctrl+Shift+C copies the mouse selection (drag; double-click selects a word), Ctrl+Shift+V (or Ctrl+V) pastes, the wheel scrolls back through 10 000 lines. Closing the tab ends the shell; while a program runs in the foreground (Unix) it asks first. An ended shell shows its exit code with Restart (or Enter); a shell that cannot start shows why with Retry. Terminal tabs are not restored after a restart. Details and limits: [features.md](features.md#terminal).

### Settings
Ctrl+,, or `--settings` at start. Pages (General, Appearance, Editor, Preview, Toolbars, Files & links, Typst, Extensions, Keyboard) with headings; the sidebar lists the open page's headings, marks the one in view while you scroll, and a click jumps there (the heading flashes). The search finds options by name, help text and heading.

### Accessibility

all controls and list rows carry accessible names, roles and selection state (AccessKit); the file tree and lists work with the keyboard; focus is visible; text colours meet WCAG AA contrast in dark, light and high-contrast themes (checked by a test); state is never shown by colour alone. The editor exposes to a screen reader only the text of the lines in view (and the selection within them), for every note: there is no whole-note text node and no SetValue, so a screen reader reads a note by scrolling it. Until slice S8 notes up to 500 KB kept egui's `TextEdit` while a screen reader was connected, which exposed the whole note; that editor is gone.

## Themes, professional mode, new-tab page

**Themes and snippets** (Obsidian-style; author guide and the full key table: [themes.md](themes.md)). Settings > Appearance > Theme lists System, Light, Dark, three built-in themes (High contrast dark, Sepia, Fjord) and every `*.toml` in `<config folder>/themes/` (palette `view.themes_folder`); Settings > Appearance > Snippets switches on colour snippets from `<config folder>/snippets/` (palette `view.snippets_folder`). Every interface, editor and preview colour has a key (41 keys, `#rgb`, `#rrggbb` or `#rrggbbaa`); a file may hold `[colors.dark]` and `[colors.light]` and then follows System / Light / Dark. Layers, bottom to top: built-in colours, theme, snippets (in name order), your own colours from Settings > Appearance > Colors; professional mode ignores all three. Only the chosen files are read (nothing with no theme file and no snippet); while one is in use, its folders are watched and a saved file applies about 150 ms later (read on the watcher thread); "Reload themes and snippets" (`view.reload_themes`) reads them again. Unknown keys, bad colours and text/background pairs below WCAG AA are named once in the status bar; a file that does not parse falls back to the base theme and the status bar names the file and line.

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

**Professional mode** (palette `view.professional`, Settings > Appearance, "Professional mode" in the status bar while on; click it to turn off). Renders with defaults without touching the saved settings (UI zoom and high contrast stay, they are accessibility settings; the font-size, font and preview-font commands do nothing and say so): the Light theme, default fonts and sizes, no colour overrides, theme file or snippets, no caret trail, no F12 overlay and no new-tab extras. Sub-options under the row choose what it changes: the theme (Light, Follow the system, Unchanged) and each of the other five aspects on or off (`pro_theme`, `pro_fonts`, `pro_colors`, `pro_effects`, `pro_overlay`, `pro_newtab` in the config; all on and Light by default). It is one function, `app_core::effective::effective`, that maps the stored config to the config the UI reads (no copy at all while the mode is off). The state persists (`professional` in the config).

**New-tab page.** With the `quotes` feature (off by default) an empty tab shows a random quote at the bottom as one line `quote - author` (just the quote when it has no author). The quote is picked when the tab is created and stays with that tab for its life (switching tabs, resizing or redrawing never picks again; each new tab picks its own; not kept over a restart). Settings > Appearance: switch, "Quotes file" = a text file with one quote per line, optional ` - author` (` — author` and ` -- author` are read too; the last such separator on the line starts the author, so a quote that itself contains ` - ` needs an author), `#` lines are comments; empty = ten built-in public-domain quotes; a relative path for the file or an image is relative to the config folder. "New-tab background images" is a list (Browse adds one): each new tab picks one of them at random and keeps it, scaled to cover and faded into the page colour (an old config's single `newtab_image` is moved into the list when it loads). The image is decoded on a worker thread through the preview's image cache; nothing extra is drawn until it is ready, a failure is one status error. The page has an "Open random note" row (also in the palette and the File menu: a Markdown or Typst note from the index; Settings > Appearance "Show 'Open random note'" hides both). Closing the last tab closes it; a fresh empty tab takes its place (with its own quote and image, and the keyboard, so typing right away starts a note), also when it was the last tab of the last dock pane. Typing on it starts an untitled note; when the default view mode is Preview the note opens in "Untitled notes when the default view is Preview" (Live, Source or Split) so it has an editor.

## Language

Settings > Appearance > Language: Automatic (the system language: German for a `de*` locale, else English), English or
Deutsch. The switch applies at once, without a restart. The whole interface is translated (commands, menus, Settings,
dialogs, panels, status bar, messages); file names the app creates, text written into notes or git, and log lines stay
English. Translating: [translating.md](translating.md).

## Sharing notes and folders (live, peer to peer)

Several people edit one note, or every note of a folder, at the same time, each seeing the others' carets and
selection in their colour. Both need a build with the `collab` feature (off by default):

```sh
cargo run -p iron-sheets --release --features collab
```

1. **Host:** open the note, then **Collaboration > Share note**. For a folder: **Collaboration > Share this note's
   folder**, **Share folder...** (pick it in the system dialog), or right-click a note or folder in the file tree >
   **Share...** (a tab's right-click menu has **Share this note**). The "Live collaboration" panel opens (a sidebar
   view like the calendar: drag its tab into the main area or the other sidebar like any view) with **Copy ticket**
   and **Copy link** (also **Collaboration > Copy ticket**). For a password, type it into "Password (optional)" in
   the panel's Share section before sharing; it is used for that one share.
2. Send the ticket (a long text starting with `iron-sheets-share-2-`) or the link (`iron-sheets://join?ticket=...`)
   to the other person, for example in a chat; tell the password another way (aloud, another messenger).
3. **Guest:** **Collaboration > Join shared note...** opens the panel; paste the ticket or the link into the join
   field (a link becomes its ticket; opening such a link with the app, once Settings > General > "Register
   iron-sheets links" was pressed, fills the field too, it never joins by itself). A share with a password shows a
   Password field. A note opens as a file in `<config>/shared/`, a folder arrives as a folder there with the same
   subfolders and file names (a `.typ` stays `.typ`, a `.txt` stays `.txt`; an extension that is not a plain text
   format gets `.txt` appended), listed in the sidebar as "Shared with me". Notes the host adds to a shared folder
   while it is shared appear on the guests' side too.

No server, account or port forwarding: the apps connect directly (encrypted; a public relay helps when a router blocks
the direct way). The status bar shows "N people" while connected, a shared note's tab title ends in "· shared", small
dots in the people's colours sit on the tab and on the file tree row of the note someone is in, and the panel lists
every share with who is in it and where their caret is (**Go to** jumps there, **Follow** opens the note they are on
and scrolls with them, also to the next note they switch to, until you scroll yourself, press Esc, click "Following
..." in the status bar or **Stop following**). Other people's carets also show in the Markdown preview (Settings >
General > "Show other people's carets in the preview", on by default).
**Stop sharing** (host: in the panel, **Collaboration > Stop sharing or leave this note**, or the right-click menu of
the shared note or folder) or **Leave** (guest) ends it; the host's notes on disk are the originals, Leave deletes the
guest's copies (and the "shared" folder once it is empty). When the host stops sharing, each guest is asked whether to
delete the copy or keep it as their own, with "Always do this" (Settings > General > "When a host stops sharing": Ask,
Delete the copy, Keep the copy). When the host closes one note of a shared folder, only that note stops being shared.

**Chat.** Each share has a Chat section in the panel: type a message, **Enter** sends, **Shift+Enter** starts a new
line. Everyone in the share sees it with your name, colour and the time. While the panel is not visible, its icon (and
its tab, when docked) shows a red count of unread messages. Messages live only in memory while the share runs: nothing
is written to disk, and someone who joins later sees the messages from then on.

**Comments.** Select text in a shared note, then right-click > **Comment** (or **Collaboration > Comment on the
selection** in the palette or menu), type the comment in the panel and press **Enter**. Everyone sees the commented
text highlighted in the comment's colour, in the Source and Live editor and in the Markdown preview, with a small marker
at the right margin: point at it to read the comment, click it to open it in the panel. The range follows everyone's
edits. In the panel each comment shows its thread with **Reply** and **Resolve** (Resolve removes it for everyone; only the comment's author and the host have it).
Comments exist only while the share runs: they are gone when it ends, nothing is saved in the note.

**PDFs.** A PDF is not sent to the others (only text notes are shared), but when everyone has the same PDF file (the
same bytes, for example through a synced folder or an e-mail attachment), its highlights and comments are shared:
select text in the PDF, right-click > **Highlight** or **Comment**. Everyone in the share who opens a PDF with the same
content sees them, whatever the file is called. With several shares running, a PDF's marks go to the share whose
folder holds the PDF; otherwise the PDF needs exactly one running share.

Your name and caret colour: in the panel under "You" or Settings > General ("Name shown to collaborators", "Your
caret colour"). Everyone sees your caret in that colour, with a small flag on top; point at someone's caret to see
their name. "Animate other people's carets" off stops their glide and blink, your own caret keeps its animation.

Good to know: without a password the ticket works like a password (everyone who has it can edit the shared notes while
they are shared); it contains your IP addresses. With a password (at least 8 characters) a leaked ticket alone is
not enough; after 10 wrong passwords in a minute everyone has to wait, longer each time, until someone gets in. Both sides need this version of iron sheets (an older one is told
to update). The host passes edits between the guests. A guest's new notes, renames and deletes are not sent (see
[issues/appcore-collab-folder-shares.md](issues/appcore-collab-folder-shares.md)).

## Shortcuts

| Keys | Action |
|---|---|
| Ctrl+O | Quick open (type `>` for commands, `#` for tags) |
| Ctrl+P | Command palette |
| Ctrl+N | New note (the name field starts empty and shows `Untitled` faintly, used when you confirm it empty; the box next to it picks the extension: the list from Settings > Files > "New note extensions", default md, typ, txt; "Other extension" + `+` adds one to that list; the last one used is preselected; a typed known extension such as `x.typ` wins) |
| Ctrl+S | Save |
| Ctrl+W / Ctrl+Shift+T | Close tab / reopen closed tab |
| Ctrl+Tab / Ctrl+Shift+Tab | Next / previous tab |
| Alt+Left / Alt+Right | Navigate back / forward |
| Ctrl+E | Cycle view mode (source, live (Markdown), split, preview; skips modes whose tab-bar button is hidden unless "Ctrl+E skips hidden view buttons" is off) |
| Alt+1 / Alt+2 / Alt+3 / Alt+4 | Source / Live / Split / Preview mode |
| Ctrl+B or Ctrl+\ | Toggle sidebar |
| F2 | Rename file |
| Ctrl+F / F3 / Shift+F3 | Find in note / next / previous |
| Ctrl+H | Find and replace (focus in the replace field); Enter replaces and goes on, Shift+Enter goes back, Ctrl+Alt+Enter replaces all |
| Mouse back / forward button | Navigate back / forward |
| Ctrl+Shift+F | Search in workspace (toggles: match case, whole word, regular expression `.*`; Help > Regex help lists the syntax) |
| Ctrl+Shift+O | New browser tab (feature `webview`) |
| Ctrl+Shift+` or Ctrl+; (Ctrl+Ö on a German keyboard) | New terminal (feature `terminal`; inside a terminal only Ctrl+Shift shortcuts and Ctrl+Tab reach the app) |
| Ctrl+Shift+P | Command palette (also inside a terminal) |
| Ctrl+Shift+B, Ctrl+I, Ctrl+K, Ctrl+` | Bold, italic, link, inline code |
| Alt+Up / Alt+Down (also Ctrl+Shift+Up/Down) | Move line(s) up / down |
| Alt+Shift+Up / Alt+Shift+Down | Copy line(s) up / down |
| Alt+X / Alt+C | Cut / copy the selection (like Ctrl+X / Ctrl+C); without a selection the whole line at each caret |
| Ctrl+Alt+Up / Ctrl+Alt+Down | Add a caret on the line above / below |
| Ctrl+D | Select the word at the caret, then add the next occurrence |
| Alt+click / Esc | Add a caret / with several carets: keep only the primary one |
| Ctrl+click | Follow link under the cursor (Shift: new tab) |
| Middle-click | Open a note or link in a new tab; on a tab: close it |
| Ctrl+Plus or Ctrl+= / Ctrl+- / Ctrl+0 | UI zoom in / out / reset zoom and font sizes |
| Ctrl+mouse wheel | Editor and preview font size (over a Typst page: page zoom) |
| F11 | Fullscreen on / off |
| F12 | Performance overlay |
| Ctrl+, | Settings (all shortcuts above can be changed there) |

## Code layout

|crate|name|description|
|-|-|-|
|core|iron-sheets-core|config, workspaces, file tree, index, link resolution, search, fuzzy match, watcher (no GUI)|
|md|iron-sheets-md|Markdown -> flat block model, editor highlighter, editing helpers|
|symrec|iron-sheets-symrec|hand-drawn symbol recognizer|
|typst-engine|iron-sheets-typst|Typst world, compile/render workers, math snippets, symbol table|
|app-core|iron-sheets-app-core|framework-free state, commands, models|
|ui-egui|iron-sheets-ui-egui|the egui frontend|
|app|iron-sheets|thin binary + lib over the egui frontend, kittest UI tests|

egui is the only frontend. Feasibility frontends on other UI frameworks (GPUI, iced, makepad, floem, xilem, craft, egui-kit) were built, measured and removed (2026-11); the comparison is in `notes/ui-frameworks-comparison-2026-11.md`, the code is in git history.

Headless UI tests with screenshots live in `crates/app/tests/` (they render headless through kittest and write PNGs to `target/ui-shots/`).

## License details

Every binary distribution must ship [THIRD-PARTY-LICENSES.txt](../THIRD-PARTY-LICENSES.txt) next to the executable. It contains the licenses and notices of the bundled Rust crates, fonts (Typst, egui, Lilex) and syntax definitions, and is generated by `scripts/third-party-licenses.py` (all features, Linux and Windows); `scripts/third-party-licenses.py --check` fails when it is out of date or a dependency's license is not GPL-3.0 compatible.
