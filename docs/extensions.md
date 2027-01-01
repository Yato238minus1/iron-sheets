# Extensions: what is extended where, and how

iron sheets has three extension layers. They differ in when the choice is made and what it costs.

| Layer | Chosen | Cost when off | Lives in |
|---|---|---|---|
| a. Cargo feature | at compile time | no code, no dependency | `#[cfg(feature)]` |
| b. Runtime module | per user, in Settings (`module_*`) | not built: no struct, thread or channel | `app-core/src/modules.rs` |
| c. Settings-only switch | per user, in Settings | one `if` | `core/src/config.rs`, `settings_model.rs` |

Third-party code runs only as sandboxed WASM plugins behind the `plugins` feature (off by default; one runtime module;
author guide [docs/plugins.md](plugins.md), API reference [docs/plugin-api.md](plugin-api.md), sample `plugins/sample-wordcount/`).

## a. Cargo features (compile time)

Defined in `crates/app/Cargo.toml` and forwarded to `app-core`, `ui-egui` (and `core`/`md` where needed). The full list with
"without it" is the README Features table; the names are in the `ALL` list in `scripts/check-features.sh`.

| Feature | Default | Adds | Heavy dependency | cfg lives in |
|---|---|---|---|---|
| `typst` | on | `.typ` notes, Typst math, symbol panel | typst 0.15 | app-core, ui-egui `typst_ui/`, `preview/typst.rs` |
| `pdf`, `typst-packages` | on | PDF export, `@preview` downloads | krilla; ureq + native-tls | typst-engine, ui-egui |
| `mermaid` | on | mermaid diagrams | merman, resvg | ui-egui `preview/md/mermaid.rs`, settings rows |
| `codehl` | on | coloured code blocks | syntect, two-face | modules.rs, ui-egui `codehl.rs` |
| `excalidraw` | on | `.excalidraw` viewer, embeds | resvg | core, md, ui-egui |
| `kanban`, `git`, `calendar` | on | the matching view / panel / sidebar tab | chrono (calendar) | app-core module, ui-egui view |
| `spell` | on (module off) | spell check underline | spellbook | `spell.rs`, editor decorations |
| `font-lilex`, `image-extra`, `system-fonts`, `accesskit` | on | font, image formats, font fallback, screen reader | fonts, image codecs, fontique, zbus | ui-egui |
| `wayland`, `x11` | on | Linux windowing | wayland / x11 stacks | ui-egui |
| `quotes` | **off** | random quote at the bottom of the empty-tab page, "New-tab quotes" and "Quotes file" settings | none (tiny) | `app-core/src/newtab.rs`, `ui-egui/src/newtab.rs`, `settings_model.rs` |
| `webview` | **off** | browser tabs (address bar, back/forward, Ctrl+Shift+O); pages embedded in notes show in their box; Linux: page drawn offscreen by a helper process (the same binary with `--webview-helper`) into the tab or box; Windows: in-process WebView2 child window | wry, WebKitGTK 4.1 + GTK (Linux), WebView2 (Windows) | app-core `webview.rs` + `webview/protocol.rs`, ui-egui `webtab.rs` / `webtab_win.rs`, app `webview_helper.rs` |
| `collab` | **off** | share a note by ticket, live P2P editing, presence (remote carets, "N people"), "Shared with me" root | yrs, iroh, tokio, ring | app-core `collab/`, ui-egui `collab.rs`, editor paint hook in `editor/view.rs` |
| `plugins` | **off** (module on) | sandboxed WASM plugins from `<config>/plugins`: palette commands, save/edit/file events, read and write requests, editor decorations, a panel per plugin in the Plugins sidebar view, approval in Settings > Plugins | wasmi (already linked by typst) | app-core `plugins/`, `Command::Plugin`, `SidebarView::Plugins`, ui-egui `settings.rs` row, `sidebar/plugins.rs` |

The config fields of a left-out feature (`module_*`, `newtab_quotes`, `newtab_quotes_file`) stay in `AppConfig`; old configs load
and the value is ignored.

## Switching a feature off at runtime

A feature that is switched off looks like one that is not compiled in. `modules::SWITCHES` is the one table for it: a config
switch and the command ids (or `prefix.`) that belong to it. `command::hidden(config, id)` reads it, and with it the menus, the palette,
the keymap (`Keymap::off`), the shortcut settings, the new-tab page and, through `modules::view_off`, the sidebar views.
A test in `command/tests.rs` fails for a command with a `#[cfg(feature)]` that no switch hides.

- Settings rows that depend on a switch: the heading in `settings_model::HEADS` (every row but the first is hidden), or `row_off` for a row elsewhere.
- Switches without a `Module`: `module_collab`, `module_graph`, `module_terminal`, `module_webview`, `module_excalidraw`, `module_pdf`, `module_office`, `module_svg`, `render_mermaid`, `render_d2`.
- `module_excalidraw`, `module_pdf`, `module_office` and `module_svg` change `FileKind::from_path` for the whole process (`iron_sheets_core::kind::set_off`): it is called from background threads that have no config. A change reloads the open viewers, the tree and the index. Tests that switch them are in their own binary (`crates/app/tests/switches.rs`).

## b. Runtime modules

A module is built only while its `module_*` toggle is on. Code: `crates/app-core/src/modules.rs`.

- `trait Module`: `id`, then optional hooks. All must be cheap; heavy work goes to the module's own worker, started in `start`.
- `DEFS`: one `Def { id, on: |cfg| cfg.module_x, make }` per module. `Registry::sync` builds or drops modules when the config changes.
- `Registry::enabled(ID)`: how UI code asks "is it on?" (the Kanban view, the code highlighter).
- The Settings row for the toggle is in `settings_model.rs`.

| Hook | Called when | Used by |
|---|---|---|
| `start` | once after the first frame, or when enabled | git, spell, plugins, vlinks |
| `on_doc_changed(path, version)` | active doc or its text changed | spell, plugins |
| `on_save(path)` | a note was saved | git, plugins |
| `on_workspace_roots` | roots changed | git, plugins |
| `on_focus_gained` | window regained focus | git |
| `on_fs_event` | file watcher events | git, plugins |
| `on_command(id, path, arg)` | `Command::Module { id, path, arg }` | git, spell |
| `poll`, `in_flight` | every frame (drain channel; debug overlay count) | git, spell, plugins, vlinks |
| `decorate`, `epoch`, `generation` | editor lays out a paragraph | spell (squiggles), plugins, vlinks (link underline) |
| `take_notice` | status bar message | spell, vlinks |
| `as_any(_mut)` | frontend reads the module's model | git, spell, plugins, vlinks (dictionary for the preview, click lookup) |

Marker-only modules (no hooks, the code checks `Registry::enabled`): `kanban`, `codehl`, `ligatures`, `calendar`.

| Module | Default | Cargo feature | What it does |
|---|---|---|---|
| `kanban`, `codehl`, `git`, `calendar` | on | same name | see the feature table above |
| `ligatures` | on | none | ligature glyphs in editor and preview |
| `spell` | off | `spell` | spell-check squiggles in the editor |
| `plugins` | on | `plugins` (off) | WASM plugin host |
| `vlinks` | off | none (`aho-corasick` is already linked) | virtual links: note names, titles, aliases (and headings) shown as links in the editor and preview, Convert to real link (`vlinks.rs`) |
Modules never call each other; they push `Command`s.

## c. Settings-only switches

A field in `AppConfig` plus a row in `settings_model.rs`, read where it matters (via `effective.rs` so professional mode can
override it). Examples: new-tab background image, caret trail, autosave, auto-close brackets, sync scroll. No registry, no cfg.

## How to add one

**Cargo feature**
1. Add `name = [...]` to `crates/app-core/Cargo.toml` and/or `ui-egui/Cargo.toml`; make heavy deps `optional = true` with `dep:`.
2. Forward it in `crates/app/Cargo.toml` (`"iron-sheets-app-core/name", "iron-sheets-ui-egui?/name"`); add to `default` only if it is not niche.
3. Gate the code with `#[cfg(feature = "name")]` (module declaration, Settings rows, callers). Keep config fields.
4. Add a README Features row ("Without it" included).
5. Add the name to `ALL` in `scripts/check-features.sh`.
6. Put `#[cfg(feature = "name")]` on the tests that need it; keep the others running without it.
7. Give it a switch (see "Switching a feature off at runtime").
8. Run `scripts/check-features.sh name` (all-but-one, minimal + one) and the Windows check.

**Runtime module**
1. Add `module_name: bool` to `AppConfig` (default, old-config test).
2. Write `struct Name` implementing `Module`; start threads in `start`, never in `new`.
3. Add a `Def` to `DEFS` (with the cfg of its feature, if any) and add its `module_*` toggle and Settings row; `settings_model.rs` calls `Registry::sync` after Settings changes, which starts or stops the module.
4. Add the Settings toggle row, its options below it under a heading listed in `HEADS`, and its commands and sidebar view to `SWITCHES`.
5. Frontend: ask `Registry::enabled(ID)` or use the hooks (`decorate`, `as_any`).
6. Test enable, disable (no thread left), and the old config without the field.

**Settings-only switch**
1. Field in `AppConfig` with a default and a `#[serde(default)]`-style old-config test.
2. Row in `settings_model.rs`.
3. Read it through `effective.rs` where professional mode must override.

## Which layer?

| The feature... | Layer |
|---|---|
| has a heavy dependency, or few users need it | cargo feature; off by default if niche (like `quotes`) |
| costs something while on (thread, index, memory) but users want to flip it | runtime module (inside a feature if it also has a heavy dependency) |
| is cosmetic or a behaviour tweak with no cost | settings-only switch |

## Candidates for default-off features (assessed, not done)

All are features already, so flipping a default is a one-line change in `default`.

| Candidate | Recommendation |
|---|---|
| `mermaid` | Strong candidate: heavy (merman), niche. Default off if binary size matters more than diagrams working out of the box. |
| `spell` | Module is already off by default and there is no bundled dictionary; the feature could be off by default too. |
| `calendar` | Small; keep on (daily notes are common). |
| `kanban`, `git`, `excalidraw` | Keep on; cheap or core to the target users. |
| New-tab background image | Keep: a setting with no code cost (one decode, only when a path is set). |
| Ligatures, custom title bar, perf overlay | Keep: no dependency, cfg noise outweighs the gain. |
