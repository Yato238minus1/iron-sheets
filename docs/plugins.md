# Writing and installing an iron sheets plugin

A plugin is a WebAssembly module plus a `plugin.toml` manifest inside `<plugins>/<id>/`. The host sends it one event at a time as JSON and acts on the JSON it answers with. A plugin never runs on a frame, never paints, and never touches files directly: it asks the host, which checks every request against the permissions you approved.

Design and decisions: [plans/plugins.md](plans/plugins.md), [adr/appcore-plugins-host.md](adr/appcore-plugins-host.md); open limits: [issues/appcore-plugins-unstated-contracts.md](issues/appcore-plugins-unstated-contracts.md).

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

Click **Settings > Plugins > Open plugins folder** (or run **Plugins: open folder** from the command palette) to open the folder directly.

## 3. Build a plugin

`plugins/sample-wordcount/` is a complete standalone plugin (its own cargo workspace with an empty `[workspace]` table and zero external dependencies, depending only on the local `plugins/sdk/` crate `iron-sheets-plugin-sdk`). It counts words in the active note (command), logs saves, highlights `TODO` in the editor (decorations), and lists notes containing `TODO` in the Plugins sidebar view (panel).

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
```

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

## 5. Install and approve

1. **Settings**: Open **Settings > Plugins** and click **Install plugin…**. Choose either a single `.wasm` file (carrying `iron-sheets.manifest`) or a `plugin.toml` file (with its `.wasm` next to it).
2. **Drag-and-drop**: Drag and drop a `.wasm` or `plugin.toml` file directly onto the iron sheets window. The status bar reports success or any validation error, and reloads plugins if the Plugins module is on.
3. **Manual install**: Copy `plugin.toml` and the `.wasm` into `<plugins>/<id>/`, then click **Reload** in **Settings > Plugins** (or run **Plugins: reload**).

A newly installed plugin (or one asking for more permissions than before) waits in **not approved** state. Click **Review** on the `"1 new plugin"` toast or open **Settings > Plugins** and click **Enable**.

## The manifest

```toml
id = "word-count"            # [a-z0-9-]{1,40}, equal to the folder name
name = "Word count"          # shown with every toast, panel and palette row (40 characters)
version = "0.1.0"            # optional, shown in Settings
api = 1                      # any other value is refused ("needs a newer iron sheets")
wasm = "plugin.wasm"         # default; a plain file name in the folder, at most 8 MB

[permissions]
read = false                 # notes, the index, paths in events, panel rows that open notes
write = false                # edits, insert at the caret, new notes
network = false              # true is refused

[events]                     # the host sends only what you subscribe to
save = false
doc_changed = false
index = false
decorate = false             # needs read
panel = false

[[commands]]                 # palette rows; shown before the plugin ever runs
id = "count"                 # same rule as the plugin id; runs as "word-count/count"
title = "Word count: count words in note"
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
| `{"type":"doc_changed","path":"/notes/a.md","version":4}` | the active note changed; 300 ms debounce, newest version per note | `doc_changed` |
| `{"type":"index_changed","generation":7}` | files changed; 1 s debounce | `index` |
| `{"type":"decorate","items":[{"key":123,"text":"A paragraph","skip":[[0,2]]}]}` | paragraphs the editor lays out and has no answer for | `decorate` + read |
| `{"type":"panel_row","row":4}` | a click on a row of your panel that has neither `path` nor `cmd` | `panel` |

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
  "invalidate_decorations": true
}
```

| Field | Effect | Needs |
|---|---|---|
| `toast` | a toast `"<plugin name>: text"` (200 characters) | - |
| `decorations` | styles (`squiggle`, `underline`, `highlight`) on the asked paragraphs | `decorate` event |
| `panel` | replaces your panel in the Plugins sidebar view | - (rows with `path` need `read`) |
| `edits` | one undoable step per note; dropped when `version` differs or the note has unsaved changes | `write` |
| `insert` | typed at the caret of the active note | `write` |
| `create` | a new note (plain file name, `.md` added if missing, never overwrites: `Name 1.md`), then opened; `dir` empty = first root | `write` |
| `open` | opens a note inside the roots (`line` 0-based) | `read` |
| `invalidate_decorations` | every paragraph is asked again (ignored in a `decorate` reply) | - |

Paths are absolute or relative to the first root; `..` and anything outside the workspace roots or inside the config folder is refused. A denied field is a log line in **Settings > Plugins**; the rest of the reply still applies.

## Host requests

| Request | Answer | Needs |
|---|---|---|
| `{"type":"read_note","path":"a.md"}` | the saved text as a JSON string (CRLF and BOM normalised, at most 4 MB); unsaved edits are not visible | `read` |
| `{"type":"list_notes","under":null}` | `[{"path":"/notes/a.md","title":"A"}]`, sorted by path; `under` limits it to a folder | `read` |
| `{"type":"links","path":"a.md"}` | `["/notes/b.md"]`: resolved outgoing links | `read` |
| `{"type":"backlinks","path":"a.md"}` | the notes linking here | `read` |
| `{"type":"log","text":"..."}` | `null`; the line shows in **Settings > Plugins** (last 20, 200 characters) | - |

## Decorations

The editor asks only for laid-out, non-empty paragraphs it has no answer for, batched (at most 64 paragraphs or 256 KB per event). The host caches your answer by the paragraph's text (and `skip`): typing in a paragraph asks for that paragraph again, scrolling over seen text asks nothing. So an answer must depend only on `text` and `skip`; when it depends on something else (a word list you changed), reply `"invalidate_decorations": true` from any other event. `skip` lists ranges the editor already styles (code, links); leave them alone. Answer only keys you were asked; ranges must be inside the text, on character boundaries, non-empty, sorted and disjoint, or the whole reply fails.

## The panel

The Plugins tab in the sidebar header (or the palette, **Show plugin panels**) opens the Plugins view while the plugins module is on: one section per enabled plugin that subscribes to `panel` or has sent one, headed `"<plugin name> · <title>"`. Opening the view starts every enabled `panel` plugin that has not run yet (its `start` reply can carry the first panel). Each `panel` in any reply replaces the whole panel. A row with `path` opens that note (`read` only; a path outside the roots is dropped with a log line), a row with `cmd` runs that command of yours (it must be declared in the manifest, else it is dropped), any other row sends `panel_row` if you subscribe to `panel`, else it is plain text. A row whose `path` or `cmd` was dropped does nothing, and a click that reaches the host after you sent a newer panel is dropped (logged), so `row` always indexes the panel you sent last. Arrow keys move between rows that do something, Enter runs. Text is plain (control and invisible characters are removed). A failed plugin's section shows its reason with **Retry**.

## Limits, failure, and debugging

| Limit | Value |
|---|---|
| fuel per call (the only timeout) | 190 M instructions, about 250 ms in a release build; a host request costs 10 000 + its length |
| memory | 64 MB, one memory, one table of at most 100 000 entries |
| event, reply, request | 1 MB each; `read_note` answers up to 4 MB |
| decorations | 10 000 per reply |
| panel | 5 000 rows, title 100 characters, row text 500 characters |
| edits | 1 000 per reply |
| toast | 200 characters |

Over a cap is a failure, not a truncation. A trap, running out of fuel or memory, a non-zero return, or a missing or invalid reply stops the plugin: its store is dropped, its commands and decorations go, its panel shows the reason, and a toast `"Plugin X stopped: reason"` offers **Retry**. Nothing retries by itself.

For debugging:

- **Logs**: Send `{"type":"log","text":"..."}` via `host(...)`; the last 20 lines (and any denied reply fields) appear under that plugin in **Settings > Plugins**.
- **Slow calls**: A plugin whose last call took over 100 ms is marked `"slow: N ms per call"` in **Settings > Plugins**.
- **Edit-rebuild-retry loop**: **Retry** (from the toast, panel, or **Settings > Plugins**) reloads the `.wasm` file from disk, so rebuilding and pressing **Retry** is the fast edit loop. **Reload** (**Settings > Plugins** or palette **Plugins: reload**) re-reads every `plugin.toml` manifest; there is no file watcher on the plugins folder. If you packaged a single-file `.wasm` with `iron-sheets.manifest` and changed its manifest, reinstall the `.wasm` (via **Install plugin…** or drag-and-drop) so the updated `plugin.toml` is extracted.
- **Per-plugin folder**: Click **Open folder** on any plugin row in **Settings > Plugins** to inspect its installed `plugin.toml` and `.wasm` directly.

Work that scans many notes (the sample's panel reads up to 200 notes per event) must stay within one call's fuel; split it over several events if it grows.
