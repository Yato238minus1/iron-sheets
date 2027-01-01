# iron sheets

<img src="assets/icon.png" alt="iron sheets icon" width="96" align="right">

iron sheets is a native Markdown and Typst note editor written in Rust (egui). It is built for speed: fast start, fast note opening, smooth typing, thousands of notes. Instead of a single vault, a workspace holds several root folders from anywhere on disk. It runs on Linux (Wayland first, X11 too) and Windows.

The name: iron, because of Rust, and sheets, because it is a note editor. Inspired by [Obsidian](https://obsidian.md/) and [ZenNotes](https://zennotes.org/).

## Build and run

Needs Rust 1.95 or newer (the off-by-default `d2` feature needs 1.98.1).

```sh
cargo run --release                    # start the app
cargo run --release -- ~/notes         # open a folder (or note) right away
cargo test --workspace                 # run all tests
```

The Linux binary needs glibc 2.36+ and the lld or mold linker. More options (minimal build, workspaces on the command line, perf tests): [docs/guide.md](docs/guide.md#command-line-and-build-options).

### Install on Linux

Installs the binary, desktop entry and icons to `~/.local`:

```sh
cargo build -p iron-sheets --release
scripts/install-linux.sh               # --uninstall removes it; PREFIX / DESTDIR for packages
```

### Install on Windows

Each release has a per-user MSI (no admin rights): Start menu entry, "Open with" for `.md`, `.markdown`, `.typ`, `.txt`, `iron-sheets://` links; uninstall asks whether to delete the configuration ([docs/guide.md](docs/guide.md#install-on-windows)).

## What it does

**Editing**
- Four view modes: Source, Live (Markdown rendered around the caret), Split and Preview
- Synchronized scrolling between source and preview, block-accurate
- Multiple carets, find and replace with regular expressions, move and copy lines
- Tables edited as a grid, foldable headings, editable note embeds

**Markdown and links**
- Full GitHub-flavoured Markdown, callouts, inline HTML, Mermaid diagrams
- Copy from the preview keeps formatting, tables, formulas and images in other programs
- Wiki links `[[Note]]`, `[[Note|alias]]`, `[[Note#Heading]]`, `![[embed]]` with hover preview
- Virtual links: note names in the text shown as links, without writing anything

**Typst**
- `.typ` notes with a live page preview and PDF export
- Typst or LaTeX math inside Markdown, detected per formula
- Draw a symbol to find it

**Files and workspaces**
- Several root folders per workspace, background indexing, quick open
- Tabs in split leaves and extra windows; the session is restored on start
- Several windows at once, each on its own workspace ([guide](docs/guide.md#workspaces-and-windows))
- Settings per workspace on top of the global ones, settings export and import ([guide](docs/guide.md#settings))
- Undo history kept across restarts, a timeline per note with undo of any earlier step, a file-change list with restore from the trash
- Git panel, calendar with daily notes, Kanban boards, PDF and Excalidraw viewers
- Graph view of notes and links, global or around the open note, coloured by tag

**Spell check**: Hunspell dictionaries, downloadable in Settings ([docs/spell.md](docs/spell.md))

**Sharing**: edit one note live with others, peer to peer ([how](docs/guide.md#sharing-a-note-live-peer-to-peer))

**Updates**: checks GitHub releases and installs them ([docs/release.md](docs/release.md))

**Customising**: themes and snippets ([docs/themes.md](docs/themes.md)), WASM plugins ([docs/plugins.md](docs/plugins.md)), extra code languages ([docs/optional-syntaxes.md](docs/optional-syntaxes.md))

Every feature in detail: [docs/guide.md](docs/guide.md). Measurements and limits: [docs/features.md](docs/features.md).

## Cargo features

On by default unless marked off. Build a subset with `--no-default-features --features ui-egui,...`. Details: [docs/features.md](docs/features.md#cargo-features).

| Feature | What it adds |
|---|---|
| `ui-egui` | the egui frontend (required) |
| `typst` | `.typ` notes, Typst math, symbol panel, export to PNG, SVG, HTML, Markdown, text |
| `pdf` | PDF export |
| `typst-packages` | `@preview` Typst packages, downloaded |
| `mermaid` | Mermaid diagrams |
| `d2` | D2 diagrams: ` ```d2 ` fences and `.d2` files, editing help, export (off; +35 MB, Rust 1.98.1) |
| `codehl` | syntax colours in code blocks |
| `font-lilex` | the Lilex font, default in the editor and preview (else Hack and Ubuntu) |
| `kanban` | Kanban boards |
| `git` | Git status, diff gutter, Git panel |
| `calendar` | calendar, daily notes and "Insert template" |
| `quotes` | a random quote on the empty tab (off) |
| `spell` | spell check |
| `spell-download` | download dictionaries in Settings |
| `remote-images` | images from the internet in notes, loaded after you agree |
| `updater` | check for and install new releases |
| `wayland`, `x11` | Linux windowing; a Linux build needs one |
| `accesskit` | screen-reader support |
| `image-extra` | gif, webp and bmp images |
| `excalidraw` | `.excalidraw` viewer and embeds; with `typst`, handwritten math to Typst / LaTeX |
| `pdf-view` | PDF viewer tab |
| `office` | read-only tabs for `.xlsx`, `.xls`, `.ods`, `.docx`, `.odt`, `.pptx`; on Windows also the exact pages through an installed Microsoft Office (off) |
| `svg` | `.svg` files as XML source with a live preview; SVG images in Markdown |
| `terminal` | terminal tabs with your shell |
| `webview` | browser tabs (off; Linux needs `libwebkit2gtk-4.1`) |
| `collab` | live note and folder sharing (off) |
| `plugins` | sandboxed WASM plugins (off) |
| `graph` | graph view of notes and links, coloured by tag |
| `system-fonts` | system fallback fonts for CJK, Arabic, Indic, ... |
| `i18n` | German interface and the language setting |
| `opinionated` | alias for the release's opinionated build: default minus `terminal` and `graph`, plus `d2` and `collab` (off) |

## Shortcuts

| Keys | Action |
|---|---|
| Ctrl+O | Quick open (`>` commands, `#` tags) |
| Ctrl+P | Command palette |
| Ctrl+R | Switch workspace |
| Ctrl+N / Ctrl+S | New note / save |
| Ctrl+W / Ctrl+Shift+T | Close tab / reopen closed tab |
| Ctrl+E, Alt+1..4 | Cycle view mode, pick Source / Live / Split / Preview |
| Ctrl+F / Ctrl+H | Find / find and replace |
| Ctrl+Shift+F | Search the workspace |
| Ctrl+Alt+O | Search file names and note contents in one list |
| Ctrl+click | Follow a link |
| Ctrl+B | Toggle sidebar |
| Ctrl+, | Settings (every shortcut can be changed there) |

All shortcuts: [docs/guide.md](docs/guide.md#shortcuts).

## Language

English and German (Settings > Appearance > Language; Automatic follows the system). Adding a language: [docs/translating.md](docs/translating.md).

## Usage of AI

This project has used a lot of AI for its coding and probably has flaws; every feature is tested and the code is supervised by a human. The plans are written by AI, the roadmap by a human.

## License

[GPL-3.0-only](LICENSE). A binary distribution must offer its complete source code under the same license and ship [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt) next to the executable (generated by `scripts/third-party-licenses.py`).
