# Writing and installing an iron sheets plugin

A plugin is a WebAssembly module plus a `plugin.toml` manifest inside `<plugins>/<id>/`. The host sends it one event at a time as JSON and acts on the JSON it answers with. A plugin never runs on a frame, never paints, and never touches files directly: it asks the host, which checks every request against the permissions you approved.

Architecture record: [adr/plugins-extensible-api.md](adr/plugins-extensible-api.md). Complete extensible API reference (GPU shaders, draw lists, UI surfaces, theme/assets, network, editor queries, input events): **[plugin-api.md](plugin-api.md)**.

## 1. Enable the `plugins` build feature

Plugin support is compiled only when the cargo feature `plugins` is enabled:

```sh
cargo run -p iron-sheets --features plugins
```

In the app, turn on **Settings > Plugins > Plugins** to start the plugin host.

## 2. Plugin folder paths

Installed plugins live in `<config>/plugins/<id>/`:

| OS | Default plugins folder |
|---|---|
| Linux | `~/.config/iron-sheets/plugins/` (or `$XDG_CONFIG_HOME/iron-sheets/plugins/`) |
| Windows | `%APPDATA%\iron-sheets\config\plugins\` |
| macOS | `~/Library/Application Support/iron-sheets/plugins/` |
| Custom (`IRON_SHEETS_HOME`) | `$IRON_SHEETS_HOME/config/plugins/` |

Click **Settings > Plugins > Open plugins folder** (or run **Plugins: open folder** from the command palette) to open the folder directly; a missing folder is created first, and the file manager is started on a background thread (a failure shows as an error in the status bar).

## 3. Build a plugin

`plugins/sample-chess/` is a second sample with a dependency (`shakmaty`, GPL-3.0-or-later, pinned to `=0.30.1` so it builds on Rust 1.95): a chess board in a dock pane (grid panel), the game kept as PGN in a ` ```chess ` block of a note, moves written as edits (also into unsaved and shared notes), see [Chess](#the-chess-sample).

`plugins/sample-wordcount/` is a complete standalone plugin (its own cargo workspace with an empty `[workspace]` table and zero external dependencies, depending only on the local `plugins/sdk/` crate `iron-sheets-plugin-sdk`). It counts words in the active note (command), logs saves, highlights `TODO` with a tooltip in Source, Live and Preview (one decoration answer for every surface) and squiggles `FIXME` only in the editor (`"surfaces": ["source", "live"]`), counts the words of a selection from the context menu of every surface (`target = "all"`; the toast names the `surface` of the event), and lists notes containing `TODO` in the Plugins sidebar view (panel).

`iron-sheets-plugin-sdk` (`plugins/sdk/`) encapsulates all `unsafe` WebAssembly FFI (`args`, `reply`, `host`, `iron_call`, and the `iron-sheets.manifest` custom section) so plugin authors write 100% safe Rust (`#![deny(unsafe_code)]`):

- Add `iron-sheets-plugin-sdk = { path = "../sdk" }` to `Cargo.toml`.
- Call `iron_sheets_plugin_sdk::export!(handle, "../plugin.toml");` to generate the `iron_call` export and embed `plugin.toml` in the `iron-sheets.manifest` custom section on `wasm32`.
- Implement `fn handle(ev: &str) -> String` and use `iron_sheets_plugin_sdk::request(req: &str) -> Option<String>` for synchronous host requests (returning `None` on host errors and in non-`wasm32` unit tests).

```sh
rustup target add wasm32-unknown-unknown        # once
cargo build --manifest-path plugins/sample-wordcount/Cargo.toml --target wasm32-unknown-unknown --release
```

Cargo writes the compiled module to `plugins/sample-wordcount/target/wasm32-unknown-unknown/release/sample_wordcount.wasm` (or under `$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/sample_wordcount.wasm` when `CARGO_TARGET_DIR` is set).

Run the sample's unit tests on the host and its end-to-end integration test in the app:

```sh
cargo test --manifest-path plugins/sample-wordcount/Cargo.toml
cargo test -p iron-sheets --features plugins --test it -- --ignored sample_wordcount
cargo test --manifest-path plugins/sample-chess/Cargo.toml
cargo test -p iron-sheets --features plugins --test it -- --ignored sample_chess --nocapture
```

Without the `wasm32-unknown-unknown` target installed, those two app tests build the plugin with `RUSTC_BOOTSTRAP=1 -Zbuild-std=std,panic_abort` from the toolchain's `rust-src` component (crates.io is used for the standard library's dependencies on the first build).

## 4. Package a plugin (single `.wasm` vs `plugin.toml`)

You can distribute a plugin in two ways:

### Option A: Single-file `.wasm` with custom section (recommended)

With `iron-sheets-plugin-sdk`, `export!(handle, "../plugin.toml")` embeds `plugin.toml` directly inside the `.wasm` binary in a WebAssembly custom section named `iron-sheets.manifest` (with `#[used]` so it survives `lto = true` and `strip = true`):

```rust
#![deny(unsafe_code)]

iron_sheets_plugin_sdk::export!(handle, "../plugin.toml");

fn handle(_ev: &str) -> String {
    let _ = iron_sheets_plugin_sdk::request(r#"{"type":"log","text":"hello"}"#);
    "{}".into()
}
```

Without the SDK (or in another language), emit the `iron-sheets.manifest` custom section directly. In Rust (2024 edition):

```rust
#[cfg(target_arch = "wasm32")]
#[unsafe(link_section = "iron-sheets.manifest")]
#[used]
static MANIFEST: [u8; include_bytes!("../plugin.toml").len()] = *include_bytes!("../plugin.toml");
```

When installing from this `.wasm` file, iron sheets parses the `iron-sheets.manifest` custom section, validates the manifest and `id`, creates `<plugins>/<id>/`, and writes both `plugin.toml` and the `.wasm` file into it. No separate manifest file or manual `.wasm` rename is needed.

### Option B: `plugin.toml` alongside `.wasm`

Keep `plugin.toml` next to the `.wasm` file it names (`wasm = "sample_wordcount.wasm"`, or omit `wasm` to default to `"plugin.wasm"`). When installing `plugin.toml`, iron sheets validates the manifest, reads the referenced `.wasm` from the same folder, creates `<plugins>/<id>/`, and copies both files without requiring a rename to `plugin.wasm`.

## 5. Install, replace, and approve

1. **Settings**: Open **Settings > Plugins** and click **Install plugin…**. Choose either a single `.wasm` file (carrying `iron-sheets.manifest`) or a `plugin.toml` file (with its `.wasm` next to it).
2. **Replace an existing plugin**: On any plugin row in **Settings > Plugins**, click **Replace (.wasm)…** and pick a new `.wasm` (or `plugin.toml`). Iron Sheets validates the new plugin first and reloads plugins afterwards.
   - Same `id` (a newer build): the data the plugin saved (`state.json`, `kv.json`) is kept. Other files in the old folder that the new source does not bring are removed; a single `.wasm` brings no theme, font or texture files. The new files are written to `plugins.new/` next to the plugins folder and swapped in only when complete, so a failure leaves the old plugin as it was. An interrupted swap (`plugins.old/`) is undone when the plugins folder is next read.
   - Different `id`: refused when a plugin with that `id` is already installed. Otherwise the new plugin is installed first, then the old folder goes to the system trash. If that fails, both stay installed and the message says so. The old approval is removed either way.
3. **Uninstall a plugin**: click **Uninstall…** on its row in **Settings > Plugins** and confirm. The plugin stops, its approval is removed (installing it again asks again), and its folder, with the data it saved (`state.json`, `kv.json`), goes to the system trash. This also works for a plugin that failed to load. Without the app: delete its folder.
4. **Drag-and-drop**: Drag and drop a `.wasm` or `plugin.toml` file directly onto the iron sheets window. If a plugin with that `id` is already installed, iron sheets asks before it replaces it (same rules as **Replace**; also for **Install plugin…**). Tick "Always use this option" to replace without asking; **Confirm before replacing a plugin** in **Settings > Plugins** turns the question on again. The status bar reports success or any validation error, and reloads plugins if the Plugins module is on.
5. **Manual install**: Copy `plugin.toml` and the `.wasm` into `<plugins>/<id>/`, then click **Reload** in **Settings > Plugins** (or run **Plugins: reload**).

Installing and replacing run in the background ("Installing…"). Theme files may be at most 1 MB, fonts 8 MB, textures 16 MB and all of them together 64 MB; a larger file is refused before anything is written.

A newly installed plugin (or one asking for more permissions than before) waits in **not approved** state. Click **Review** on the `"1 new plugin"` toast or open **Settings > Plugins** and click **Enable**.

## The manifest

```toml
id = "word-count"            # [a-z0-9-]{1,40}, equal to the folder name
name = "Word count"          # shown with every toast, panel and palette row (40 characters)
version = "0.1.0"            # optional, shown in Settings
api = 1                      # any other value is refused ("needs a newer iron sheets")
wasm = "plugin.wasm"         # default; a plain file name in the folder, at most 8 MB

[permissions]
read = false                 # notes, index, graph, tags, search, paths in events, open/scroll_to
write = false                # edits, insert at caret, new notes, set_selection
visual = false               # GPU shaders, draw_layers, HUDs, toolbar, statusbar, widgets, assets, editor_style
theme = false                # theme_overrides / tints + theme_changed & get_theme
input = false                # tick_hz, keyboard, pointer, scroll, focus, tab_switch, idle
network = false              # HTTP to declared network_domains
network_domains = []         # e.g. ["api.open-meteo.com", "*.github.com"]

[events]                     # the host sends only what you subscribe to
startup = false
tick_hz = 0                  # 0..=60 Hz opt-in frame tick
input = false
tab_switch = false
theme_changed = false
viewport = false
context_menu = false
save = false
doc_changed = false
index = false
decorate = false             # needs read
panel = false
doc_changed_ms = 300         # optional, at least 50: debounce of doc_changed (the shortest of all running plugins applies)

[[commands]]                 # palette rows; shown before the plugin ever runs
id = "count"                 # same rule as the plugin id; runs as "word-count/count"
title = "Word count: count words in note"

[[panes]]                    # dock tabs showing a panel of yours; palette row "<title>" opens one
id = "board"                 # same rule as the plugin id
title = "Chess"              # the tab title
```

### Approval

A new plugin, or one whose manifest asks for more permissions than you granted, does not run. **Settings > Plugins** shows it as `"not approved"` with **Enable** / **Ignore**; the grant is stored in the config (`plugins.<id> = { enabled, read, write }`). Unchecking a permission the manifest asks for stops the plugin again: a plugin never runs with less than it declared. The grant binds to the permission set, not to the wasm file: replacing the `.wasm` keeps the approval.

## The ABI

The module is a plain wasm32 core module (no WASI, no component model). It must export:

| Export | Meaning |
|---|---|
| `memory` | its linear memory |
| `iron_call(len: i32) -> i32` | handle one event of `len` bytes; return 0 (anything else fails the plugin) |

and may import only these three functions from module `"iron"` (any other import is refused at load, with its name):

| Import | Meaning |
|---|---|
| `args(ptr: i32)` | copy the pending bytes (the event, or the answer of the last `host` call) to `ptr` |
| `reply(ptr: i32, len: i32)` | the answer to this `iron_call`, JSON `Reply`; call it exactly once |
| `host(ptr: i32, len: i32) -> i32` | a synchronous request (JSON `HostReq`); returns the answer length, fetched with `args`, or a negative error |

A call goes: the host stores the event, calls `iron_call(len)`; the guest allocates `len` bytes and calls `args` to get them. **Copy the event before the first `host` call**: its answer replaces the pending bytes. `iron-sheets-plugin-sdk` handles this automatically via `export!` and `request`; without the SDK, in raw Rust:

```rust
#[link(wasm_import_module = "iron")]
unsafe extern "C" {
    fn args(ptr: *mut u8);
    fn reply(ptr: *const u8, len: usize);
    fn host(ptr: *const u8, len: usize) -> i32;
}

#[unsafe(no_mangle)]
pub extern "C" fn iron_call(len: usize) -> i32 {
    let mut ev = vec![0u8; len];
    unsafe { args(ev.as_mut_ptr()) };
    let out = b"{}";
    unsafe { reply(out.as_ptr(), out.len()) };
    0
}
```

`host` error codes: `-1` bad request, `-2` denied (no permission, or a path outside the workspace roots), `-3` unavailable (the index is busy or not loaded yet: try again on a later event), `-4` not found, `-5` too large.

## Events

Every event is a JSON object with a `"type"`. Unknown fields may be added in later versions; ignore them.

| Event | When | Needs |
|---|---|---|
| `{"type":"start","roots":["/notes"],"api":1}` | first call after load, Retry, Reload, and when the workspace roots change | - |
| `{"type":"command","cmd":"count","arg":"","active":{"path":"/notes/a.md","version":3,"sel":[0,0]}}` | one of your commands ran (palette or panel row) | the command |
| `{"type":"save","path":"/notes/a.md"}` | a note was saved | `save` |
| `{"type":"doc_changed","path":"/notes/a.md","version":4}` | the active note changed; 300 ms debounce (or `doc_changed_ms`), newest version per note. While a plugin with `doc_changed` and `read` runs, every open note that changes counts (a background tab, an edit by a collaboration peer); a note just opened is not a change, only its later versions (and the active note, as always) | `doc_changed` |
| `{"type":"index_changed","generation":7}` | files changed; 1 s debounce | `index` |
| `{"type":"decorate","items":[{"key":123,"text":"A paragraph","skip":[[0,2]]}]}` | paragraphs the editor lays out and has no answer for | `decorate` + read |
| `{"type":"panel_row","row":4}` | a click on a row of your panel that has neither `path` nor `cmd` | `panel` |
| `{"type":"pane_open","pane":"board","active":{...}}` | the user opened your pane (palette), or a pane tab restored from the last session is shown (`active` is `null` then); `active` is the note that was active before | the pane in `[[panes]]` |
| `{"type":"panel_cell","cell":12,"pane":"board"}` | a click (or Enter) on cell 12 of your pane's grid | the pane |
| `{"type":"panel_row","row":1,"pane":"board"}` | a click on row 1 of your pane | the pane |

Without the `read` permission, paths are empty: `roots` is `[]`, `path` is `""`, `active` is `null`.

Ranges are `[start, end]` byte offsets into the UTF-8 text. `sel` is the primary selection of the active note. Decoration `key`s are `u64`: parse them as integers, not doubles.

## Replies

Every field is optional; `{}` does nothing. Inside `panel`, `title` and each row's `text` are required.

```json
{
  "toast": "42 words",
  "decorations": [{"key": 123, "decos": [{"range": [0, 4], "style": "highlight"}]}],
  "panel": {"title": "Notes with TODO", "rows": [
    {"text": "Ideas (3)", "path": "/notes/Ideas.md"},
    {"text": "Count again", "cmd": "count"},
    {"text": "Plain row"}
  ]},
  "edits": [{"path": "/notes/a.md", "version": 3, "range": [0, 5], "text": "Hello"}],
  "insert": "text at the caret",
  "create": {"dir": "", "name": "New idea.md", "text": "# New idea"},
  "open": {"path": "/notes/a.md", "line": 0},
  "pane": {"id": "board", "title": "White to move", "cols": 8,
    "cells": [{"text": "♜", "fg": "#000000", "bg": "#f0d9b5", "mark": "dot"}],
    "rows": [{"text": "New game"}]},
  "invalidate_decorations": true
}
```

| Field | Effect | Needs |
|---|---|---|
| `toast` | a toast `"<plugin name>: text"` (200 characters) | - |
| `decorations` | styles (`squiggle`, `underline`, `highlight`) on the asked paragraphs | `decorate` event |
| `panel` | replaces your panel in the Plugins sidebar view | - (rows with `path` need `read`) |
| `pane` | replaces the panel of your pane `id` (declared in `[[panes]]`, else dropped with a log line); like `panel` plus an optional grid | - |
| `edits` | one undoable step per note; dropped when `version` differs, or when the note has unsaved changes and you did not read it with `live` at that `version` in the same call | `write` |
| `insert` | typed at the caret of the active note | `write` |
| `create` | a new note (plain file name, `.md` added if missing, never overwrites: `Name 1.md`), then opened; `dir` empty = first root | `write` |
| `open` | opens a note inside the roots (`line` 0-based) | `read` |
| `invalidate_decorations` | every paragraph is asked again (ignored in a `decorate` reply) | - |

Paths are absolute or relative to the first root; `..` and anything outside the workspace roots or inside the config folder is refused. A denied field is a log line in **Settings > Plugins**; the rest of the reply still applies.

## Host requests

| Request | Answer | Needs |
|---|---|---|
| `{"type":"read_note","path":"a.md"}` | the saved text as a JSON string (CRLF and BOM normalised, at most 4 MB); unsaved edits are not visible | `read` |
| `{"type":"read_note","path":"a.md","live":true}` | `{"text":"...","version":7}`: the open buffer with unsaved edits and its version; a note that is not open, or any note while no running plugin subscribes to `doc_changed` with `read`, answers its saved text with `"version":null`. An `edits` reply for that `version` from the same call applies even to an unsaved note | `read` |
| `{"type":"list_notes","under":null}` | `[{"path":"/notes/a.md","title":"A"}]`, sorted by path; `under` limits it to a folder | `read` |
| `{"type":"links","path":"a.md"}` | `["/notes/b.md"]`: resolved outgoing links | `read` |
| `{"type":"backlinks","path":"a.md"}` | the notes linking here | `read` |
| `{"type":"log","text":"..."}` | `null`; the line shows in **Settings > Plugins** (last 20, 200 characters) | - |

## Panes and grids

A pane is a dock tab (drag it next to a note, into the sidebar area or another window like any tab) that shows one panel of yours. Declare it in `[[panes]]`; the palette gets a row with its title, which opens the tab (or focuses it) and sends `pane_open`. Pane tabs are saved with the session and restored; until your plugin answers, the tab shows "Loading...", and a pane of a plugin that is not enabled, failed or missing shows that with a next action.

Reply `pane` with the pane's `id` and the panel fields. `rows` work as in the sidebar panel (they show as buttons under the grid; a plain row sends `panel_row` with `pane`). A grid is `cols` (1-64) and `cells` (at most 4 096; `text` at most 8 characters; `fg`/`bg` as `#rrggbb`; `mark` one of `dot`, `ring`, `frame`); it is drawn as square cells that fill the pane, top-left first. A click or Enter on a cell sends `panel_cell`; arrow keys move a focus frame over the cells. Grids are refused in the sidebar `panel`. Over any cap or with a bad colour the reply fails (not truncated). Clicks and stale replies: a cell click made on a grid you have since replaced still counts if the new grid has the same `cols` and cell count (your re-render after `doc_changed` must not eat the user's click), otherwise it is dropped with a log line; a row click (pane or sidebar) counts only on the panel you sent last, since rows can change meaning without changing count. `pane_open` carries `active` only with the `read` permission.

## The chess sample

`plugins/sample-chess` (Chess) shows how the pieces fit. Palette **Chess** opens the board; **Chess: new game** creates `Chess game.md` with an empty ` ```chess ` block. The board follows the note with a ` ```chess ` block that was active when it opened or that changed last (it reads every changed open note with `live`). A click selects a piece, legal targets get dots (rings for captures), a second click moves; promotion asks for the piece; last move, selection and check are tinted. Mate, stalemate, insufficient material, threefold repetition and the fifty-move rule end the game (the last two at once, without a claim); **Resign** gives the game to the other side. Each move is an edit of the PGN in the note (`edits` from a live read, so it also lands in an unsaved or shared note), so in a live-collaboration share both peers play on the same note: each one replays the PGN, and a move that is not legal (typed by hand, or two moves at once) shows as "Illegal move in the note: ..." and the board stops there until the text is fixed. Comments and variations in the movetext are read but not written back.

## Decorations

The same answer is shown in Source, Live and the Markdown preview (the preview maps the source ranges onto the rendered text and asks the same lines, so it hits the same cache); limit a span with `"surfaces": ["source", "live", "preview"]` and add `"tooltip"` for hover text ([plugin-api.md](plugin-api.md#surfaces-api_minor--1)). The editor asks only for laid-out, non-empty paragraphs it has no answer for, batched (at most 64 paragraphs or 256 KB per event). The host caches your answer by the paragraph's text (and `skip`): typing in a paragraph asks for that paragraph again, scrolling over seen text asks nothing. So an answer must depend only on `text` and `skip`; when it depends on something else (a word list you changed), reply `"invalidate_decorations": true` from any other event. `skip` lists ranges the editor already styles (code, links); leave them alone. Answer only keys you were asked; ranges must be inside the text, on character boundaries, non-empty, sorted and disjoint, or the whole reply fails.

## The panel

The Plugins tab in the sidebar header (or the palette, **Show plugins**) opens the Plugins view while the plugins module is on: one section per enabled plugin that subscribes to `panel` or has sent one, headed `"<plugin name> · <title>"`. Opening the view starts every enabled `panel` plugin that has not run yet (its `start` reply can carry the first panel). Each `panel` in any reply replaces the whole panel. A row with `path` opens that note (`read` only; a path outside the roots is dropped with a log line), a row with `cmd` runs that command of yours (it must be declared in the manifest, else it is dropped), any other row sends `panel_row` if you subscribe to `panel`, else it is plain text. A row whose `path` or `cmd` was dropped does nothing, and a click that reaches the host after you sent a newer panel is dropped (logged), so `row` always indexes the panel you sent last. Arrow keys move between rows that do something, Enter runs. Text is plain (control and invisible characters are removed). A failed plugin's section shows its reason with **Retry**.

## Limits, failure, and debugging

| Limit | Value |
|---|---|
| fuel per call (the only timeout) | 190 M instructions, about 250 ms in a release build; a host request costs 10 000 + its length |
| memory | 64 MB, one memory, one table of at most 100 000 entries |
| event, reply, request | 1 MB each; `read_note` answers up to 4 MB |
| decorations | 10 000 per reply |
| panel | 5 000 rows, title 100 characters, row text 500 characters |
| grid | 64 columns, 4 096 cells, 8 characters per cell |
| edits | 1 000 per reply |
| toast | 200 characters |

Over a cap is a failure, not a truncation. A trap, running out of fuel or memory, a non-zero return, or a missing or invalid reply stops the plugin: its store is dropped, its commands and decorations go, its panel shows the reason, and a toast `"Plugin X stopped: reason"` offers **Retry**. Nothing retries by itself.

For debugging:

- **Logs**: Send `{"type":"log","text":"..."}` via `host(...)`; the last 20 lines (and any denied reply fields) appear under that plugin in **Settings > Plugins**.
- **Slow calls**: A plugin whose last call took over 100 ms is marked `"slow: N ms per call"` in **Settings > Plugins**.
- **Edit-rebuild-retry loop**: **Retry** (from the toast, panel, or **Settings > Plugins**) reloads the `.wasm` file from disk, so rebuilding and pressing **Retry** is the fast edit loop. **Reload** (**Settings > Plugins** or palette **Plugins: reload**) re-reads every `plugin.toml` manifest; there is no file watcher on the plugins folder. If you packaged a single-file `.wasm` with `iron-sheets.manifest` and changed its manifest, reinstall the `.wasm` (via **Install plugin…** or drag-and-drop) so the updated `plugin.toml` is extracted.
- **Per-plugin folder**: Click **Open folder** on any plugin row in **Settings > Plugins** to inspect its installed `plugin.toml` and `.wasm` directly.

See [plugin-api.md](plugin-api.md) for all extended `Event`, `HostReq`, `Reply`, `draw_layers`, `UiWidget`, `theme_overrides`, `network`, and GLSL shader APIs.

Work that scans many notes (the sample's panel reads up to 200 notes per event) must stay within one call's fuel; split it over several events if it grows.
